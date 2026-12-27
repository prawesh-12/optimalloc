//! What a C library needs, whose `free` is told an address and nothing else.

use std::sync::atomic::Ordering;

use crate::heap::{self, Run};
use crate::region::REGION;
use crate::size::{SLICE, SMALL, size, tight_class_of};

// Stands in the tag of the first slice of a run, where a page has its class.
pub(crate) const RUN: usize = 0x7FFF;

/// The largest request that `allocate` takes.
pub const LARGEST: usize = SMALL;

// By the sixteenths of what is asked for, as C wants every block at a multiple of 16.
static CLASS_OF: [u8; SMALL / 16 + 1] = {
    let mut classes = [tight_class_of(16) as u8; SMALL / 16 + 1];
    let mut at = 1;
    while at < classes.len() {
        classes[at] = tight_class_of(at * 16) as u8;
        at += 1;
    }
    classes
};

/// A block of at least `size` bytes at a multiple of 16, or null.
///
/// # Panics
///
/// When `size` is above [`LARGEST`]. Those go through [`crate::Optimalloc`] with a layout.
#[inline(always)]
pub fn allocate(size: usize) -> *mut u8 {
    heap::allocate(CLASS_OF[size.div_ceil(16)] as usize)
}

/// How many bytes a block holds. 0 when it is not one of ours, or has a mapping of its own.
///
/// # Safety
///
/// Something must have been allocated before.
#[inline(always)]
pub unsafe fn size_of(block: *mut u8) -> usize {
    // SAFETY: the caller's, and there is a row for each address.
    let tag = unsafe { REGION.row_of(block) }.tag.load(Ordering::Relaxed);
    match tag >> 48 {
        _ if tag == 0 => 0,
        RUN => (tag & ((1 << 48) - 1)) * SLICE,
        class => size(class),
    }
}

/// Frees a block. False, and nothing happens, when `size_of` answers 0 for it.
///
/// # Safety
///
/// `block` came from [`allocate`] or [`crate::Optimalloc`] and nobody uses it any more, or it is not one of ours.
/// Something must have been allocated before.
#[inline(always)]
pub unsafe fn free(block: *mut u8) -> bool {
    // SAFETY: the caller's.
    unsafe { heap::free_unsized(block) || free_run(block) }
}

#[cold]
#[inline(never)]
unsafe fn free_run(block: *mut u8) -> bool {
    // SAFETY: the caller's, and a run has so many slices.
    unsafe {
        let count = size_of(block) / SLICE;
        if count > 0 {
            heap::free_run(Run { at: block, size: 0 }, count);
        }
        count > 0
    }
}
