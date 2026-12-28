//! Support for the C library, whose `free` gets an address and no size.

use std::sync::atomic::Ordering;

use crate::heap::{self, Run};
use crate::region::REGION;
use crate::size::{MAX_SMALL, SLICE, padded_class_of, size};

// The value in the class bits of a tag that marks the first slice of a run.
pub(crate) const RUN: usize = 0x7FFF;

/// The largest size that [`allocate`] accepts.
pub const MAX_SIZE: usize = MAX_SMALL;

// Indexed by the size in units of 16 bytes, because C requires blocks to be aligned to 16.
static CLASS_OF: [u8; MAX_SMALL / 16 + 1] = {
    let mut classes = [padded_class_of(16) as u8; MAX_SMALL / 16 + 1];
    let mut at = 1;
    while at < classes.len() {
        classes[at] = padded_class_of(at * 16) as u8;
        at += 1;
    }
    classes
};

/// Allocates at least `size` bytes, aligned to 16. Returns null when there is no memory.
///
/// # Panics
///
/// Panics if `size` is larger than [`MAX_SIZE`]. Use [`crate::Optimalloc`] with a layout for those.
#[inline(always)]
pub fn allocate(size: usize) -> *mut u8 {
    heap::allocate(CLASS_OF[size.div_ceil(16)] as usize)
}

/// The usable size of a block. Returns 0 if the address is not from this allocator, or if the block
/// has its own mapping.
///
/// # Safety
///
/// The allocator must be initialized, which the first allocation does.
#[inline(always)]
pub unsafe fn size_of(block: *mut u8) -> usize {
    // SAFETY: the allocator is initialized, and with this feature the table has an entry for every
    // address.
    let tag = unsafe { REGION.info_of(block) }.tag.load(Ordering::Relaxed);
    match tag >> 48 {
        _ if tag == 0 => 0,
        RUN => (tag & ((1 << 48) - 1)) * SLICE,
        class => size(class),
    }
}

/// Frees a block. Returns `false` and does nothing if [`size_of`] returns 0 for it.
///
/// # Safety
///
/// The allocator must be initialized. If `block` is from this allocator, it must be live, and it is
/// not used again.
#[inline(always)]
pub unsafe fn free(block: *mut u8) -> bool {
    // SAFETY: the caller's guarantees are the ones that both functions need.
    unsafe { heap::free_unsized(block) || free_run(block) }
}

/// # Safety
///
/// As for [`free`].
#[cold]
#[inline(never)]
unsafe fn free_run(block: *mut u8) -> bool {
    // SAFETY: a tag with a count marks the start of a run, and the caller guarantees that it is not
    // used again.
    unsafe {
        let count = size_of(block) / SLICE;
        if count > 0 {
            heap::free_run(Run { at: block, size: 0 }, count);
        }
        count > 0
    }
}
