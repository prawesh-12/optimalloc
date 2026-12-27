//! The calls to Linux. None of them uses the allocator.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const OS_PAGE: usize = 4096;

pub(crate) fn map(len: usize, access: libc::c_int) -> *mut u8 {
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
    // SAFETY: a new private mapping, at a place the system picks.
    let at = unsafe { libc::mmap(null_mut(), len, access, flags, -1, 0) };
    if at == libc::MAP_FAILED {
        null_mut()
    } else {
        at.cast()
    }
}

// Caller: `at..at + len` is mapped, and nobody uses it any more.
pub(crate) unsafe fn unmap(at: *mut u8, len: usize) {
    // SAFETY: the caller's.
    unsafe { libc::munmap(at.cast(), len) };
}

// Caller: `at` is a whole mapping of `old` bytes that only the caller uses.
pub(crate) unsafe fn remap(at: *mut u8, old: usize, new: usize) -> *mut u8 {
    // SAFETY: the caller's.
    let moved = unsafe { libc::mremap(at.cast(), old, new, libc::MREMAP_MAYMOVE) };
    if moved == libc::MAP_FAILED {
        null_mut()
    } else {
        moved.cast()
    }
}

// `from` stays mapped and reads as zeros. False when this Linux can't, and nothing has changed.
// Caller: both are open parts of the region that only the caller uses, and `to` holds nothing.
pub(crate) unsafe fn shift(from: *mut u8, to: *mut u8, len: usize) -> bool {
    let how = libc::MREMAP_MAYMOVE | libc::MREMAP_FIXED | libc::MREMAP_DONTUNMAP;
    // SAFETY: the caller's.
    unsafe { libc::mremap(from.cast(), len, len, how, to) != libc::MAP_FAILED }
}

// Caller: `at..at + len` belongs to the reserved range.
pub(crate) unsafe fn open(at: *mut u8, len: usize) -> bool {
    // SAFETY: the caller's.
    unsafe { libc::mprotect(at.cast(), len, libc::PROT_READ | libc::PROT_WRITE) == 0 }
}

// Without this, a system that always uses 2 MiB pages fills one for each 64 KiB in use.
// Caller: `at..at + len` belongs to the reserved range.
pub(crate) unsafe fn only_small_pages(at: *mut u8, len: usize) {
    // SAFETY: advice, which leaves what is there as it is.
    unsafe { libc::madvise(at.cast(), len, libc::MADV_NOHUGEPAGE) };
}

// Whoever writes first to a part of it gets a huge page there.
// Caller: `at..at + len` is open, and only the caller uses it.
pub(crate) unsafe fn want_huge(at: *mut u8, len: usize) -> bool {
    // SAFETY: advice, which leaves what is there as it is.
    unsafe { libc::madvise(at.cast(), len, libc::MADV_HUGEPAGE) == 0 }
}

// Fetches a huge page and says how many microseconds it took. Only now, as Linux would fill holes later.
// Caller: `at..at + len` is open, starts at a multiple of `len`, and only the caller uses it.
pub(crate) unsafe fn fetch_huge(at: *mut u8, len: usize) -> u64 {
    let start = now_us();
    // SAFETY: the caller's. Writing nothing to it leaves zeros as they are.
    let is_there = unsafe {
        want_huge(at, len) && libc::madvise(at.cast(), len, libc::MADV_POPULATE_WRITE) == 0
    };
    // SAFETY: the caller's.
    unsafe { only_small_pages(at, len) };
    if is_there { now_us() - start } else { u64::MAX }
}

// Or Linux keeps all of a huge page until memory is short, and reports the part as given back.
// Caller: nobody uses what is in `at..at + len` any more, a part of a huge page.
pub(crate) unsafe fn split_huge(at: *mut u8, len: usize) {
    // SAFETY: the caller's.
    unsafe { libc::madvise(at.cast(), len, libc::MADV_FREE) };
}

// Gives the memory back at once. It reads as zeros from then on. False when it was not taken.
// Caller: nobody uses what is in `at..at + len` any more.
pub(crate) unsafe fn empty(at: *mut u8, len: usize) -> bool {
    // SAFETY: the caller's.
    unsafe { libc::madvise(at.cast(), len, libc::MADV_DONTNEED) == 0 }
}

// As `empty`, for many places at once. Older systems take them one by one.
// Caller: nobody uses what is in any of them any more.
pub(crate) unsafe fn empty_all(all: &[libc::iovec]) {
    let len = all.iter().map(|one| one.iov_len).sum::<usize>();
    // SAFETY: the caller's. The number stands for this process, whatever its id.
    let gone = unsafe {
        libc::syscall(
            libc::SYS_process_madvise,
            PIDFD_SELF,
            all.as_ptr(),
            all.len(),
            libc::MADV_DONTNEED,
            0,
        )
    };
    if gone != len as libc::c_long {
        for one in all {
            // SAFETY: the caller's. Twice does no harm.
            unsafe { empty(one.iov_base.cast(), one.iov_len) };
        }
    }
}

const PIDFD_SELF: libc::c_int = -10_000;

pub(crate) fn now_us() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a place for the answer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000
}

pub(crate) fn now_ms() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a place for the answer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_COARSE, &raw mut now) };
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

pub(crate) fn pause() {
    // SAFETY: lets another thread run.
    unsafe { libc::sched_yield() };
}

// Ends the program without the heap, which can't be trusted any more.
#[cold]
#[inline(never)]
pub(crate) fn broken() -> ! {
    const WHY: &[u8] =
        b"optimalloc: the memory of this program was overwritten, so it stops here\n";
    // SAFETY: writes a constant to the error output, then ends the process.
    unsafe {
        libc::write(2, WHY.as_ptr().cast(), WHY.len());
        libc::abort()
    }
}

// 0 is free, 1 is held, 2 is held and somebody sleeps. `std`'s own may allocate.
pub(crate) struct Lock(AtomicU32);

impl Lock {
    pub(crate) const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    #[inline]
    pub(crate) fn lock(&self) {
        if self
            .0
            .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            self.wait();
        }
    }

    #[cold]
    fn wait(&self) {
        // It is held for well under a microsecond, so sleeping at once would cost more.
        for _ in 0..100 {
            std::hint::spin_loop();
            if self.0.load(Ordering::Relaxed) == 0
                && self
                    .0
                    .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
            {
                return;
            }
        }
        while self.0.swap(2, Ordering::Acquire) != 0 {
            // SAFETY: sleeps only while the value is still 2.
            unsafe {
                libc::syscall(
                    libc::SYS_futex,
                    self.0.as_ptr(),
                    libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
                    2,
                    null_mut::<libc::timespec>(),
                )
            };
        }
    }

    #[inline]
    pub(crate) fn unlock(&self) {
        if self.0.swap(0, Ordering::Release) == 2 {
            // SAFETY: wakes one that sleeps on this address.
            unsafe {
                libc::syscall(
                    libc::SYS_futex,
                    self.0.as_ptr(),
                    libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
                    1,
                )
            };
        }
    }
}

// Asks for what is there, for who needs it soon. It does no harm at an address that is not mapped.
#[inline(always)]
pub(crate) fn fetch(at: usize) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: every such processor has it, and it never faults.
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        _mm_prefetch::<_MM_HINT_T0>(std::ptr::without_provenance(at));
    }
}
