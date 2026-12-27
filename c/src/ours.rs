//! Optimalloc behind the functions of `lib.rs` and `cxx.rs`.

use std::alloc::{GlobalAlloc, Layout};
use std::ptr::{NonNull, null_mut};
use std::sync::Mutex;

use optimalloc::{Optimalloc, c};

pub struct Ours;

// Above this size or alignment, a block has a mapping of its own, and only its layout says how long it is.
const LARGEST: usize = 1 << 30;
const MOST_ALIGN: usize = 1 << 16;

// The blocks that have one. A program has few of them, and gets no more when the list is full.
static MAPPED: Mutex<[(usize, usize, usize); 1024]> = Mutex::new([(0, 0, 0); 1024]);

fn is_mapped(layout: Layout) -> bool {
    layout.size() > LARGEST || layout.align() > MOST_ALIGN
}

#[cold]
fn map(layout: Layout, is_zero: bool) -> *mut u8 {
    let Ok(mut all) = MAPPED.lock() else {
        return null_mut();
    };
    let Some(place) = all.iter_mut().find(|(at, ..)| *at == 0) else {
        return null_mut();
    };
    // SAFETY: the size is not zero.
    let block = unsafe {
        if is_zero {
            Optimalloc.alloc_zeroed(layout)
        } else {
            Optimalloc.alloc(layout)
        }
    };
    if !block.is_null() {
        *place = (block.addr(), layout.size(), layout.align());
    }
    block
}

// The layout of a block that has a mapping of its own. None for one that is not ours.
#[cold]
fn mapped(block: *mut u8, is_freed: bool) -> Option<Layout> {
    let mut all = MAPPED.lock().ok()?;
    let place = all
        .iter_mut()
        .find(|(at, ..)| *at == block.addr() && *at != 0)?;
    let layout = Layout::from_size_align(place.1, place.2).ok();
    if is_freed {
        *place = (0, 0, 0);
    }
    layout
}

impl Ours {
    #[inline(always)]
    pub fn malloc(&self, size: usize) -> *mut u8 {
        if size <= c::LARGEST {
            return c::allocate(size);
        }
        self.large(size, false)
    }

    #[cold]
    #[inline(never)]
    fn large(&self, size: usize, is_zero: bool) -> *mut u8 {
        let block = match Layout::from_size_align(size, 16) {
            Ok(layout) if is_mapped(layout) => map(layout, is_zero),
            // SAFETY: the size is not zero.
            Ok(layout) if is_zero => unsafe { Optimalloc.alloc_zeroed(layout) },
            // SAFETY: as above.
            Ok(layout) => unsafe { Optimalloc.alloc(layout) },
            Err(_) => null_mut(),
        };
        if block.is_null() {
            crate::set_errno(libc::ENOMEM);
        }
        block
    }

    #[inline]
    pub fn calloc(&self, count: usize, size: usize) -> *mut u8 {
        let Some(size) = count.checked_mul(size) else {
            crate::set_errno(libc::ENOMEM);
            return null_mut();
        };
        if size > c::LARGEST {
            return self.large(size, true);
        }
        let block = c::allocate(size);
        if !block.is_null() {
            // SAFETY: the block has at least so many bytes.
            unsafe { block.write_bytes(0, size) };
        }
        block
    }

    /// # Safety
    ///
    /// Nobody uses the block any more. One that is not ours stays as it is.
    #[inline(always)]
    pub unsafe fn free_unsized(&self, block: NonNull<u8>) {
        // SAFETY: the caller's. `begin` allocated before the program did.
        unsafe {
            if !c::free(block.as_ptr()) {
                free_mapped(block.as_ptr());
            }
        }
    }

    /// # Safety
    ///
    /// None is needed. It is `unsafe` like the others here.
    pub unsafe fn usable_size(&self, block: NonNull<u8>) -> Option<usize> {
        // SAFETY: `begin` allocated before the program did.
        match unsafe { c::size_of(block.as_ptr()) } {
            0 => mapped(block.as_ptr(), false).map(|layout| layout.size()),
            size => Some(size),
        }
    }

    /// # Safety
    ///
    /// The block is ours, and used only through the answer from now on.
    pub unsafe fn realloc_unsized(&self, block: NonNull<u8>, size: usize) -> *mut u8 {
        // SAFETY: the caller's. What a block holds is a layout that leads back to it.
        unsafe {
            let there = c::size_of(block.as_ptr());
            if there > 0 && size <= LARGEST {
                let layout = Layout::from_size_align_unchecked(there, 16);
                return Optimalloc.realloc(block.as_ptr(), layout, size);
            }
            let Some(there) = self.usable_size(block) else {
                return null_mut();
            };
            let moved = self.malloc(size);
            if !moved.is_null() {
                moved.copy_from_nonoverlapping(block.as_ptr(), there.min(size));
                self.free_unsized(block);
            }
            moved
        }
    }
}

#[cold]
unsafe fn free_mapped(block: *mut u8) {
    if let Some(layout) = mapped(block, true) {
        // SAFETY: the caller's, and it was allocated with this layout.
        unsafe { Optimalloc.dealloc(block, layout) };
    }
}

// SAFETY: it leads to `Optimalloc`, and a block that is freed finds its own size.
unsafe impl GlobalAlloc for Ours {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_mapped(layout) {
            return map(layout, false);
        }
        // SAFETY: the caller's.
        unsafe { Optimalloc.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, _: Layout) {
        // SAFETY: the caller's, and no block is at 0.
        unsafe { self.free_unsized(NonNull::new_unchecked(block)) };
    }
}

// `c::free` needs the region to be there, and a program may free first what it got from somebody else.
extern "C" fn begin() {
    // SAFETY: allocated right here.
    unsafe { c::free(std::hint::black_box(c::allocate(16))) };
}

#[used]
#[unsafe(link_section = ".init_array")]
static BEGIN: extern "C" fn() = begin;
