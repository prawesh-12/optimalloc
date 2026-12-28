//! A memory allocator for 64-bit Linux.
//!
//! Each thread allocates from its own pages, and every page holds blocks of one size. A block that
//! another thread frees is sent back to the thread that owns its page. Free memory is returned to
//! the kernel after a short delay.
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
use size::{Kind, MAX_SMALL, SLICE, class_of_small, kind};
use sys::OS_PAGE;

// In slices. From 1 MiB on, `realloc` moves the page table entries with `mremap` instead of
// copying.
const MOVE_PAGES_FROM: usize = 16;

/// The allocator. Register it with `#[global_allocator]`.
pub struct Optimalloc;

/// Flushes the free blocks that this thread has cached, and releases its empty pages for other
/// threads to use.
///
/// The memory stays mapped, so this makes no system call per page. Use [`give_back_all`] to return
/// it to the kernel.
pub fn give_back() {
    heap::flush_thread_heap();
}

/// Returns all free memory to the kernel: empty pages, and the unused parts of pages that are still
/// in use.
///
/// This covers the calling thread and threads that have exited, but not other running threads. It
/// takes a few milliseconds and stops after a time limit. It returns `false` if it reached the
/// limit, and then another call continues the work.
///
/// Calling it is optional. Free memory also goes back over time, while the program allocates.
pub fn give_back_all() -> bool {
    heap::flush_thread_heap();
    let is_done = heap::purge_all_holes();
    REGION.purge_all();
    is_done
}

const fn whole_pages(size: usize) -> usize {
    size.next_multiple_of(OS_PAGE)
}

fn map_block(layout: Layout) -> *mut u8 {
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
    // SAFETY: both ranges are inside the new mapping and outside of the block. `more` is at least
    // one page longer than `len + before`, so the second range is not empty.
    unsafe {
        if before > 0 {
            sys::unmap(start, before);
        }
        sys::unmap(block.add(len), more - before - len);
    }
    block
}

// Returns the block, and whether its memory is known to be zeroed.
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
                REGION.clear_tail(run.at, count);
            }
            (run.at, false)
        }
        Kind::Mapped => (map_block(layout), true),
    }
}

#[inline(never)]
fn alloc_slow(layout: Layout) -> *mut u8 {
    allocate(layout).0
}

fn fits_in_place(class: usize, new: usize, size: usize, align: usize) -> bool {
    class == new || (size <= size::size(class) && size * 2 >= size::size(class) && align <= 8)
}

/// # Safety
///
/// `block` was allocated by this allocator with `layout`, and is not used again.
#[inline(never)]
unsafe fn dealloc_slow(block: *mut u8, layout: Layout) {
    // SAFETY: the caller guarantees that `block` belongs to this layout, and the layout decides
    // which of the three kinds it is.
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
            Kind::Mapped => sys::unmap(block, whole_pages(layout.size())),
        }
    }
}

// SAFETY: every block has at least the requested size and alignment, and has one owner until it is
// freed. `dealloc` derives the same size class from the same layout. No method unwinds or allocates
// from itself.
unsafe impl GlobalAlloc for Optimalloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() <= MAX_SMALL && layout.align() <= 8 {
            heap::allocate(class_of_small(layout.size()))
        } else {
            alloc_slow(layout)
        }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let (block, is_zero) = allocate(layout);
        if !is_zero && !block.is_null() {
            // SAFETY: the block has at least `layout.size()` bytes.
            unsafe { block.write_bytes(0, layout.size()) };
        }
        block
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller guarantees that the block was allocated with this layout and is not
        // used again.
        unsafe {
            if layout.size() <= MAX_SMALL && layout.align() <= 8 {
                heap::free(block, class_of_small(layout.size()));
            } else {
                dealloc_slow(block, layout);
            }
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: `GlobalAlloc::realloc` requires that `size` does not overflow when rounded up to
        // the alignment.
        let new = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        // SAFETY: the caller guarantees that `block` was allocated with `layout`. Each arm returns
        // the block itself, or moves its content before it frees it.
        unsafe {
            match (
                kind(layout.size(), layout.align()),
                kind(size, layout.align()),
            ) {
                // Stay in place while the new size fits and still uses at least half of the block.
                (Kind::Small(_), Kind::Small(new))
                    if fits_in_place(heap::class_of(block), new, size, layout.align()) =>
                {
                    return block;
                }
                (Kind::Large(old), Kind::Large(new)) if old == new => {
                    REGION.clear_tail(block, old);
                    return block;
                }
                (Kind::Large(count), Kind::Large(fewer)) if fewer < count => {
                    REGION.release(block.add(fewer * SLICE), count - fewer, false);
                    REGION.tag_run(block, fewer);
                    return block;
                }
                (Kind::Large(count), Kind::Large(more)) => {
                    if REGION.extend(block, count, more) {
                        return block;
                    }
                    if count >= MOVE_PAGES_FROM
                        && let Some((moved, is_cold)) = REGION.take_large(more, size, count)
                    {
                        // If the target already has memory, copying is cheaper than new page
                        // faults.
                        let is_zero = is_cold && REGION.move_pages(block, moved, count);
                        if !is_zero {
                            moved.copy_from_nonoverlapping(block, layout.size());
                        }
                        REGION.release(block, count, is_zero);
                        return moved;
                    }
                }
                (Kind::Mapped, Kind::Mapped) if layout.align() <= OS_PAGE => {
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
