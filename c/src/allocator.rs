//! Connects the C functions in `lib.rs` and `cxx.rs` to optimalloc.

use std::alloc::{GlobalAlloc, Layout};
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

use optimalloc::{Optimalloc, c};

pub struct CAllocator;

// Requests above this size or alignment get their own mapping. The allocator does not store the
// length of those, so [`MAPPED`] does.
const MAX_LARGE: usize = 1 << 30;
const MAX_ALIGN: usize = 1 << 16;

/// A block with its own mapping. `at` is 0 while the entry is free.
struct Mapped {
    at: AtomicUsize,
    size: AtomicUsize,
    align: AtomicUsize,
}

// The blocks with their own mapping. There is no lock: after a fork, the child would never get one
// that another thread held. The kernel allows about as many mappings per process by default.
static MAPPED: [Mapped; 1 << 16] = [const {
    Mapped {
        at: AtomicUsize::new(0),
        size: AtomicUsize::new(0),
        align: AtomicUsize::new(0),
    }
}; 1 << 16];

// Marks an entry that is being filled. No block has this address.
const RESERVED: usize = 1;

fn is_mapped(layout: Layout) -> bool {
    layout.size() > MAX_LARGE || layout.align() > MAX_ALIGN
}

/// The entries in which a block may be stored, starting at one that depends on its address.
fn entries_for(block: *mut u8) -> impl Iterator<Item = &'static Mapped> {
    let first = (block.addr() >> 16).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 48;
    (first..first + 1024).map(|at| &MAPPED[at % MAPPED.len()])
}

#[cold]
fn map(layout: Layout, is_zero: bool) -> *mut u8 {
    // SAFETY: the size is not zero.
    let block = unsafe {
        if is_zero {
            Optimalloc.alloc_zeroed(layout)
        } else {
            Optimalloc.alloc(layout)
        }
    };
    if block.is_null() {
        return block;
    }
    for entry in entries_for(block) {
        if entry
            .at
            .compare_exchange(0, RESERVED, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            entry.size.store(layout.size(), Ordering::Relaxed);
            entry.align.store(layout.align(), Ordering::Relaxed);
            entry.at.store(block.addr(), Ordering::Release);
            return block;
        }
    }
    // SAFETY: the block was allocated with this layout just now.
    unsafe { Optimalloc.dealloc(block, layout) };
    null_mut()
}

/// The entry and the layout of a block with its own mapping. `None` if the block is not from this
/// allocator.
#[cold]
fn mapped(block: *mut u8) -> Option<(&'static Mapped, Layout)> {
    let entry =
        entries_for(block).find(|entry| entry.at.load(Ordering::Acquire) == block.addr())?;
    let size = entry.size.load(Ordering::Relaxed);
    let layout = Layout::from_size_align(size, entry.align.load(Ordering::Relaxed)).ok()?;
    Some((entry, layout))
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
            0 => mapped(block.as_ptr()).map(|(_, layout)| layout.size()),
            size => Some(size),
        }
    }

    /// # Safety
    ///
    /// `block` is a live block from this allocator. If the result is not null, only the result is
    /// used from then on.
    pub unsafe fn realloc_unsized(&self, block: NonNull<u8>, size: usize) -> *mut u8 {
        // SAFETY: the block has at least its usable size, and the allocator reads its class or length
        // from the metadata.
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
    if let Some((entry, layout)) = mapped(block) {
        // First, because another thread can get the same address as soon as the memory is unmapped.
        entry.at.store(0, Ordering::Release);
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
