//! System calls. Nothing here allocates.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(crate) const OS_PAGE: usize = 4096;

/// Runs system calls whose failure is handled here, and leaves `errno` as it was. `free` must not
/// change it.
fn keep_errno<T>(calls: impl FnOnce() -> T) -> T {
    // SAFETY: the address of `errno` is valid for this thread.
    unsafe {
        let errno = libc::__errno_location();
        let before = *errno;
        let answer = calls();
        *errno = before;
        answer
    }
}

pub(crate) fn map(len: usize, access: libc::c_int) -> *mut u8 {
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
    // SAFETY: a new private mapping at an address that the kernel chooses affects no existing
    // memory.
    let at = unsafe { libc::mmap(null_mut(), len, access, flags, -1, 0) };
    if at == libc::MAP_FAILED {
        null_mut()
    } else {
        at.cast()
    }
}

/// # Safety
///
/// `at..at + len` is mapped and not used again.
pub(crate) unsafe fn unmap(at: *mut u8, len: usize) {
    // SAFETY: the caller guarantees that nothing uses the range.
    keep_errno(|| unsafe { libc::munmap(at.cast(), len) });
}

/// Resizes a mapping. It may move.
///
/// # Safety
///
/// `at` is the start of a mapping of `old` bytes that only the caller uses.
pub(crate) unsafe fn remap(at: *mut u8, old: usize, new: usize) -> *mut u8 {
    // SAFETY: the caller owns the whole mapping.
    let moved = unsafe { libc::mremap(at.cast(), old, new, libc::MREMAP_MAYMOVE) };
    if moved == libc::MAP_FAILED {
        null_mut()
    } else {
        moved.cast()
    }
}

/// Linux 6.17 is the first version that can move a range which consists of several mappings, as a run
/// with huge pages does. Older versions fail, and have already unmapped the target by then.
static CAN_MOVE: AtomicBool = AtomicBool::new(false);

/// Checks what the kernel supports. Ends the process if its pages are not 4 KiB, because `purge`
/// would then also discard memory next to the range that it gets.
pub(crate) fn init() {
    // SAFETY: `sysconf` has no preconditions.
    if unsafe { libc::sysconf(libc::_SC_PAGESIZE) } != OS_PAGE as libc::c_long {
        abort(b"optimalloc: this system does not use pages of 4 KiB\n");
    }
    let mut about = std::mem::MaybeUninit::<libc::utsname>::uninit();
    // SAFETY: `uname` fills the struct if it returns 0, and ends the text with a zero.
    let release = unsafe {
        if libc::uname(about.as_mut_ptr()) != 0 {
            return;
        }
        std::ffi::CStr::from_ptr((&raw const (*about.as_ptr()).release).cast())
    };
    CAN_MOVE.store(can_move(release.to_bytes()), Ordering::Relaxed);
}

/// Whether a kernel release such as `6.17.0-19-generic` is 6.17 or newer.
fn can_move(release: &[u8]) -> bool {
    let mut numbers = release.split(|byte| !byte.is_ascii_digit()).map(|part| {
        part.iter().fold(0_u32, |number, digit| {
            number
                .saturating_mul(10)
                .saturating_add(u32::from(digit - b'0'))
        })
    });
    (numbers.next(), numbers.next()) >= (Some(6), Some(17))
}

/// Moves the memory of `from` to `to` without copying it. `from` stays mapped and reads as zeros.
/// Returns `false` if nothing was moved.
///
/// # Safety
///
/// Both ranges are committed and only the caller uses them. `to` reads as zeros.
pub(crate) unsafe fn move_pages(from: *mut u8, to: *mut u8, len: usize) -> bool {
    if !CAN_MOVE.load(Ordering::Relaxed) {
        return false;
    }
    let flags = libc::MREMAP_MAYMOVE | libc::MREMAP_FIXED | libc::MREMAP_DONTUNMAP;
    // SAFETY: the caller owns both ranges, so replacing the mapping at `to` affects nobody else.
    let is_moved = keep_errno(|| unsafe {
        libc::mremap(from.cast(), len, len, flags, to) != libc::MAP_FAILED
    });
    if !is_moved {
        // SAFETY: as above. The kernel moves one mapping after the other, so a part may be gone.
        unsafe { move_back(from, to, len) };
    }
    is_moved
}

/// Copies back what a failed move has already taken from `from`.
///
/// # Safety
///
/// As for [`move_pages`], which has just failed for these ranges.
unsafe fn move_back(from: *mut u8, to: *mut u8, len: usize) {
    // SAFETY: `msync` only reads the state of the mapping. It fails if a part is not mapped.
    if keep_errno(|| unsafe { libc::msync(to.cast(), len, libc::MS_ASYNC) }) != 0 {
        abort(b"optimalloc: the kernel lost memory during mremap, probably at the limit vm.max_map_count\n");
    }
    for at in (0..len).step_by(OS_PAGE) {
        // SAFETY: both ranges are mapped and `len` long. `to` was zero before, so anything else in it
        // came from the same place in `from`.
        unsafe {
            let moved = std::slice::from_raw_parts(to.add(at), OS_PAGE);
            if moved.iter().any(|byte| *byte != 0) {
                from.add(at)
                    .copy_from_nonoverlapping(moved.as_ptr(), OS_PAGE);
            }
        }
    }
}

/// Makes reserved addresses readable and writable.
///
/// # Safety
///
/// `at..at + len` is part of a mapping that this allocator made.
pub(crate) unsafe fn commit(at: *mut u8, len: usize) -> bool {
    // SAFETY: the range belongs to this allocator, and access is only added.
    unsafe { libc::mprotect(at.cast(), len, libc::PROT_READ | libc::PROT_WRITE) == 0 }
}

/// Turns transparent huge pages off for a range. Otherwise, a system that is set to always use them
/// could back every 64 KiB slice with 2 MiB.
///
/// # Safety
///
/// `at..at + len` is part of a mapping that this allocator made.
pub(crate) unsafe fn only_small_pages(at: *mut u8, len: usize) {
    // SAFETY: this advice does not change the content of the range.
    keep_errno(|| unsafe { libc::madvise(at.cast(), len, libc::MADV_NOHUGEPAGE) });
}

/// Asks for huge pages in a range. The kernel supplies them on the first write.
///
/// # Safety
///
/// `at..at + len` is committed and only the caller uses it.
pub(crate) unsafe fn want_huge(at: *mut u8, len: usize) -> bool {
    // SAFETY: this advice does not change the content of the range.
    keep_errno(|| unsafe { libc::madvise(at.cast(), len, libc::MADV_HUGEPAGE) == 0 })
}

/// Backs a range with a huge page now, and returns how many microseconds that took. The range is
/// then excluded from huge pages again, so that the kernel does not refill parts that are purged
/// later.
///
/// # Safety
///
/// `at..at + len` is committed, aligned to `len`, and only the caller uses it.
pub(crate) unsafe fn populate_huge(at: *mut u8, len: usize) -> u64 {
    let start = now_us();
    // SAFETY: the caller owns the range. `MADV_POPULATE_WRITE` faults pages in without changing
    // their content.
    let is_populated = keep_errno(|| unsafe {
        want_huge(at, len) && libc::madvise(at.cast(), len, libc::MADV_POPULATE_WRITE) == 0
    });
    // SAFETY: the caller owns the range.
    unsafe { only_small_pages(at, len) };
    if is_populated {
        now_us() - start
    } else {
        u64::MAX
    }
}

/// Splits the huge page that contains a range. If a part of a huge page is purged without this, the
/// kernel can keep the whole page until memory runs low, and still count the part as returned.
///
/// # Safety
///
/// `at..at + len` is inside of a huge page, and its content is not needed any more.
pub(crate) unsafe fn split_huge(at: *mut u8, len: usize) {
    // SAFETY: `MADV_FREE` may discard the content, which the caller does not need.
    keep_errno(|| unsafe { libc::madvise(at.cast(), len, libc::MADV_FREE) });
}

/// Returns memory to the kernel. It stays mapped and reads as zeros. Returns `false` if the call
/// failed.
///
/// # Safety
///
/// The content of `at..at + len` is not needed any more.
pub(crate) unsafe fn purge(at: *mut u8, len: usize) -> bool {
    // SAFETY: the call discards the content, which the caller does not need.
    keep_errno(|| unsafe { libc::madvise(at.cast(), len, libc::MADV_DONTNEED) == 0 })
}

/// [`purge`] for many ranges with one system call. Kernels that do not support this get one call
/// per range.
///
/// # Safety
///
/// As for [`purge`], for each range.
pub(crate) unsafe fn purge_many(all: &[libc::iovec]) {
    let len = all.iter().map(|one| one.iov_len).sum::<usize>();
    // SAFETY: the call discards the content of the ranges, which the caller does not need.
    // `PIDFD_SELF` refers to this process.
    let purged = keep_errno(|| unsafe {
        libc::syscall(
            libc::SYS_process_madvise,
            PIDFD_SELF,
            all.as_ptr(),
            all.len(),
            libc::MADV_DONTNEED,
            0,
        )
    });
    if purged != len as libc::c_long {
        for one in all {
            // SAFETY: as above. Purging a range a second time has no effect.
            unsafe { purge(one.iov_base.cast(), one.iov_len) };
        }
    }
}

const PIDFD_SELF: libc::c_int = -10_000;

pub(crate) fn now_us() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is valid for writes.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000
}

pub(crate) fn now_ms() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is valid for writes.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_COARSE, &raw mut now) };
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

pub(crate) fn pause() {
    // SAFETY: `sched_yield` has no preconditions.
    unsafe { libc::sched_yield() };
}

/// Ends the process because the state of the heap can't be trusted any more.
#[cold]
#[inline(never)]
pub(crate) fn abort_corrupted() -> ! {
    abort(b"optimalloc: heap corruption (double free, invalid free or overwritten memory)\n")
}

/// Ends the process with a message, without using the heap.
#[cold]
fn abort(why: &[u8]) -> ! {
    // SAFETY: `why` is valid for its length, and `abort` has no preconditions.
    unsafe {
        libc::write(2, why.as_ptr().cast(), why.len());
        libc::abort()
    }
}

// A futex lock: 0 is unlocked, 1 is locked, and 2 is locked with possible waiters. It is a plain
// word, so the fork handlers can lock it in one function and unlock it in another.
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
        // The lock is usually held for less than a microsecond, so spin before sleeping.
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
            // SAFETY: the address is valid, and the kernel only sleeps if the value is still 2.
            keep_errno(|| unsafe {
                libc::syscall(
                    libc::SYS_futex,
                    self.0.as_ptr(),
                    libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
                    2,
                    null_mut::<libc::timespec>(),
                )
            });
        }
    }

    #[inline]
    pub(crate) fn unlock(&self) {
        if self.0.swap(0, Ordering::Release) == 2 {
            // SAFETY: the address is valid. This wakes at most one waiter.
            keep_errno(|| unsafe {
                libc::syscall(
                    libc::SYS_futex,
                    self.0.as_ptr(),
                    libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
                    1,
                )
            });
        }
    }
}

/// Prefetches a cache line. Any address is allowed, also an unmapped one.
#[inline(always)]
pub(crate) fn prefetch(at: usize) {
    #[cfg(not(target_arch = "x86_64"))]
    let _ = at;
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SSE is part of every x86-64 processor, and a prefetch never faults.
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        _mm_prefetch::<_MM_HINT_T0>(std::ptr::without_provenance(at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_only_moved_by_kernels_that_can_move_all_of_it() {
        for (release, expected) in [
            ("6.8.0-31-generic", false),
            ("5.15.0", false),
            ("6.16.12", false),
            ("6.17.0-19-generic", true),
            ("7.0.0-48-generic", true),
            ("10.1", true),
            ("", false),
        ] {
            assert_eq!(can_move(release.as_bytes()), expected, "{release}");
        }
    }

    #[test]
    fn a_move_that_stops_half_way_loses_nothing() {
        const LEN: usize = 16 * OS_PAGE;
        let access = libc::PROT_READ | libc::PROT_WRITE;
        let (from, to) = (map(LEN, access), map(LEN, access));
        assert!(!from.is_null() && !to.is_null());
        // SAFETY: both mappings belong to this test and are `LEN` long.
        unsafe {
            from.write_bytes(7, LEN);
            let flags = libc::MREMAP_MAYMOVE | libc::MREMAP_FIXED | libc::MREMAP_DONTUNMAP;
            assert_eq!(
                libc::mremap(from.cast(), LEN / 2, LEN / 2, flags, to),
                to.cast()
            );
            assert_eq!(from.read(), 0);
            move_back(from, to, LEN);
            assert!(
                std::slice::from_raw_parts(from, LEN)
                    .iter()
                    .all(|byte| *byte == 7)
            );
            unmap(from, LEN);
            unmap(to, LEN);
        }
    }
}
