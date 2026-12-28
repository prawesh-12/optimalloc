//! Connects the C functions in `lib.rs` and `cxx.rs` to optimalloc.

use std::alloc::{GlobalAlloc, Layout};
use std::ptr::{NonNull, null_mut};
use std::sync::Mutex;

use optimalloc::{Optimalloc, c};

pub struct CAllocator;

// Requests above this size or alignment get their own mapping. The allocator does not store the
// length of those, so [`MAPPED`] does.
const MAX_LARGE: usize = 1 << 30;
const MAX_ALIGN: usize = 1 << 16;

// The blocks with their own mapping. Such blocks are rare. If the table is full, the allocation
// fails.
static MAPPED: Mutex<[(usize, usize, usize); 1024]> = Mutex::new([(0, 0, 0); 1024]);

fn is_mapped(layout: Layout) -> bool {
    layout.size() > MAX_LARGE || layout.align() > MAX_ALIGN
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

/// The layout of a block with its own mapping. `None` if the block is not from this allocator.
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

impl CAllocator {
    #[inline(always)]
    pub fn malloc(&self, size: usize) -> *mut u8 {
        if size <= c::MAX_SIZE {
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
            // SAFETY: the size is not zero.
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
        if size > c::MAX_SIZE {
            return self.large(size, true);
        }
        let block = c::allocate(size);
        if !block.is_null() {
            // SAFETY: the block has at least `size` bytes.
            unsafe { block.write_bytes(0, size) };
        }
        block
    }

    /// Frees a block. An address that is not from this allocator is ignored.
    ///
    /// # Safety
    ///
    /// If `block` is from this allocator, it is live, and it is not used again.
    #[inline(always)]
    pub unsafe fn free_unsized(&self, block: NonNull<u8>) {
        // SAFETY: `init` has initialized the allocator, and the caller guarantees the rest.
        unsafe {
            if !c::free(block.as_ptr()) {
                free_mapped(block.as_ptr());
            }
        }
    }

    /// # Safety
    ///
    /// If `block` is from this allocator, it is live.
    pub unsafe fn usable_size(&self, block: NonNull<u8>) -> Option<usize> {
        // SAFETY: `init` has initialized the allocator.
        match unsafe { c::size_of(block.as_ptr()) } {
            0 => mapped(block.as_ptr(), false).map(|layout| layout.size()),
            size => Some(size),
        }
    }

    /// # Safety
    ///
    /// `block` is a live block from this allocator. If the result is not null, only the result is
    /// used from then on.
    pub unsafe fn realloc_unsized(&self, block: NonNull<u8>, size: usize) -> *mut u8 {
        // SAFETY: a layout with the usable size leads to the same size class or run, so `realloc`
        // treats the block correctly.
        unsafe {
            let old_size = c::size_of(block.as_ptr());
            if old_size > 0 && size <= MAX_LARGE {
                let layout = Layout::from_size_align_unchecked(old_size, 16);
                return Optimalloc.realloc(block.as_ptr(), layout, size);
            }
            let Some(old_size) = self.usable_size(block) else {
                return null_mut();
            };
            let moved = self.malloc(size);
            if !moved.is_null() {
                moved.copy_from_nonoverlapping(block.as_ptr(), old_size.min(size));
                self.free_unsized(block);
            }
            moved
        }
    }
}

/// # Safety
///
/// As for [`CAllocator::free_unsized`].
#[cold]
unsafe fn free_mapped(block: *mut u8) {
    if let Some(layout) = mapped(block, true) {
        // SAFETY: the block was allocated with this layout, and the caller guarantees that it is
        // not used again.
        unsafe { Optimalloc.dealloc(block, layout) };
    }
}

// SAFETY: all methods forward to `Optimalloc`, and `free_unsized` finds the size of a block by its
// address.
unsafe impl GlobalAlloc for CAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_mapped(layout) {
            return map(layout, false);
        }
        // SAFETY: the caller guarantees a layout with a size that is not zero.
        unsafe { Optimalloc.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, _: Layout) {
        // SAFETY: the caller guarantees a live block, which is never null.
        unsafe { self.free_unsized(NonNull::new_unchecked(block)) };
    }
}

// Initializes the allocator when the library is loaded. `free` requires that, and a program may
// first free a block that another allocator made.
extern "C" fn init() {
    // SAFETY: the block was allocated just now.
    unsafe { c::free(std::hint::black_box(c::allocate(16))) };
}

#[used]
#[unsafe(link_section = ".init_array")]
static INIT: extern "C" fn() = init;
