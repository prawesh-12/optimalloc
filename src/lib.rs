//! A memory allocator for 64-bit Linux. Each thread has pages of blocks of one size, a block goes home to
//! the thread that has its page, and memory that stays free for a while goes back to the system.
//!
//! ```
//! #[global_allocator]
//! static HEAP: optimalloc::Optimalloc = optimalloc::Optimalloc;
//! ```
#![cfg(all(target_os = "linux", target_pointer_width = "64"))]
#![allow(unsafe_code, reason = "an allocator hands out raw memory")]

mod bits;
#[cfg(feature = "c")]
pub mod c;
mod heap;
mod region;
mod size;
mod sys;

use std::alloc::{GlobalAlloc, Layout};
use std::ptr::null_mut;

use heap::Run;
use region::REGION;
use size::{Kind, SLICE, SMALL, class_of_small, kind};
use sys::OS_PAGE;

// From 1 MiB on, moving the pages of a block is faster than copying it.
const SHIFTED: usize = 16;

/// Give it to `#[global_allocator]`, and the whole program allocates from it.
pub struct Optimalloc;

/// Hands back the empty pages of this thread, for others to use. Cheap enough to call often.
pub fn give_back() {
    heap::tidy_mine();
}

/// Gives all that is free to the system: the pages of this thread and of those that ended, and the holes
/// in them. For a quiet moment, as it takes some milliseconds. False when it had no time for all.
///
/// You never have to call this. Memory that stays free goes back by itself while the program allocates.
pub fn give_back_all() -> bool {
    heap::tidy_mine();
    let is_done = heap::thin_out();
    REGION.empty_all();
    is_done
}

const fn whole_pages(size: usize) -> usize {
    size.next_multiple_of(OS_PAGE)
}

fn map_huge(layout: Layout) -> *mut u8 {
    let access = libc::PROT_READ | libc::PROT_WRITE;
    let (len, align) = (whole_pages(layout.size()), layout.align());
    if align <= OS_PAGE {
        return sys::map(len, access);
    }
    let Some(more) = len.checked_add(align) else {
        return null_mut();
    };
    let start = sys::map(more, access);
    if start.is_null() {
        return start;
    }
    let block = start.map_addr(|at| at.next_multiple_of(align));
    let before = block.addr() - start.addr();
    // SAFETY: the two ends of the new mapping around the block. The second is never empty.
    unsafe {
        if before > 0 {
            sys::unmap(start, before);
        }
        sys::unmap(block.add(len), more - before - len);
    }
    block
}

// A block, and whether it reads as zeros.
#[inline(always)]
fn allocate(layout: Layout) -> (*mut u8, bool) {
    match kind(layout.size(), layout.align()) {
        Kind::Small(class) => (heap::allocate(class), false),
        Kind::Large(count) => {
            let run = heap::take_run(count);
            if run.at.is_null() {
                return REGION
                    .take_large(count, layout.size(), 0)
                    .unwrap_or((null_mut(), false));
            }
            if run.size < layout.size() {
                REGION.keep_tail(run.at, count);
            }
            (run.at, false)
        }
        Kind::Huge => (map_huge(layout), true),
    }
}

#[inline(never)]
fn larger(layout: Layout) -> *mut u8 {
    allocate(layout).0
}

fn keeps(class: usize, new: usize, size: usize, align: usize) -> bool {
    class == new || (size <= size::size(class) && size * 2 >= size::size(class) && align <= 8)
}

// Caller: `block` came from here with this layout, and nobody uses it any more.
#[inline(never)]
unsafe fn free_larger(block: *mut u8, layout: Layout) {
    // SAFETY: the caller's.
    unsafe {
        match kind(layout.size(), layout.align()) {
            Kind::Small(class) => heap::free(block, class),
            Kind::Large(count) => heap::free_run(
                Run {
                    at: block,
                    size: layout.size(),
                },
                count,
            ),
            Kind::Huge => sys::unmap(block, whole_pages(layout.size())),
        }
    }
}

// SAFETY: a block is as large and aligned as asked, belongs to one caller until it is freed, and a
// free finds it by the same layout. Nothing here unwinds or allocates.
unsafe impl GlobalAlloc for Optimalloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() <= SMALL && layout.align() <= 8 {
            heap::allocate(class_of_small(layout.size()))
        } else {
            larger(layout)
        }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let (block, is_zero) = allocate(layout);
        if !is_zero && !block.is_null() {
            // SAFETY: the block is at least this large.
            unsafe { block.write_bytes(0, layout.size()) };
        }
        block
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller's: the block came from here with this layout, and is not used any more.
        unsafe {
            if layout.size() <= SMALL && layout.align() <= 8 {
                heap::free(block, class_of_small(layout.size()));
            } else {
                free_larger(block, layout);
            }
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller promises a size that fits a layout.
        let new = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        // SAFETY: the caller's, as for `dealloc`.
        unsafe {
            match (
                kind(layout.size(), layout.align()),
                kind(size, layout.align()),
            ) {
                // It stays where it still fits and fills half of the block.
                (Kind::Small(_), Kind::Small(new))
                    if keeps(heap::class_of(block), new, size, layout.align()) =>
                {
                    return block;
                }
                (Kind::Large(old), Kind::Large(new)) if old == new => {
                    REGION.keep_tail(block, old);
                    return block;
                }
                (Kind::Large(count), Kind::Large(fewer)) if fewer < count => {
                    REGION.give(block.add(fewer * SLICE), count - fewer, false);
                    REGION.note_run(block, fewer);
                    return block;
                }
                (Kind::Large(count), Kind::Large(more)) => {
                    if REGION.extend(block, count, more) {
                        return block;
                    }
                    if count >= SHIFTED
                        && let Some((moved, is_cold)) = REGION.take_large(more, size, count)
                    {
                        // Where memory is there already, a copy costs less than to fetch it again.
                        let is_zero = is_cold && REGION.shift(block, moved, count);
                        if !is_zero {
                            moved.copy_from_nonoverlapping(block, layout.size());
                        }
                        REGION.give(block, count, is_zero);
                        return moved;
                    }
                }
                (Kind::Huge, Kind::Huge) if layout.align() <= OS_PAGE => {
                    return sys::remap(block, whole_pages(layout.size()), whole_pages(size));
                }
                _ => {}
            }
            let moved = self.alloc(new);
            if !moved.is_null() {
                moved.copy_from_nonoverlapping(block, layout.size().min(size));
                self.dealloc(block, layout);
            }
            moved
        }
    }
}
