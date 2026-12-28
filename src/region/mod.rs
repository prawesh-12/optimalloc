//! The region: one reserved range of addresses that is divided into slices of 64 KiB.
//!
//! All metadata is in front of the slices, with a gap between them. A write past the end of a block
//! can't reach it.

mod heaps;
mod huge;
mod purge;

use std::cell::UnsafeCell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::bits::{clear, count_either, next_bit as next, set};
use crate::heap::{self, Heap, Page};
use crate::size::{MAX_PAGE_SLICES, SLICE, size, slices};
use crate::sys::{self, Lock};
pub(crate) use huge::Holes;

// Reserved addresses use no memory. If the system refuses this much, `init` tries less.
const MAX_REGION: usize = 1 << 38;
const MIN_REGION: usize = 1 << 30;
const BITSET_WORDS: usize = MAX_REGION / SLICE / 64;
const MAX_PAGE_LEN: usize = MAX_PAGE_SLICES * SLICE;
// The metadata grows downwards from the start of the slices, so the entry of a slice is found from
// its address alone. The gap is never mapped, so a write before the first slice faults.
const GAP: usize = MAX_PAGE_LEN;
// In slices. The page table then grows by 64 KiB at a time, which is the largest page size that
// Linux uses.
const COMMIT_STEP: usize = 1024;
const _: () = assert!(COMMIT_STEP * size_of::<Page>() == 64 * 1024);
// The bitmap of a page in bytes: 1024 blocks, or 8192 in classes below `LARGE_BITMAP_BELOW` bytes.
const BITMAP_LEN: usize = 128;
const LARGE_BITMAP_LEN: usize = 1024;
pub(crate) const LARGE_BITMAP_BELOW: usize = 64;

// Slices per 2 MiB huge page.
const HUGE_SLICES: usize = 32;
const HUGE_LEN: usize = HUGE_SLICES * SLICE;
// In slices, so 4 MiB. Runs of this length are aligned to huge pages and use them.
const HUGE_FROM: usize = 64;

type SliceBits = [u64; BITSET_WORDS];

/// The state of all slices, which the lock of the region protects.
pub(crate) struct SliceState {
    committed: usize,
    count: usize,
    // No slice before this one is free.
    lowest: usize,
    used: SliceBits,
    // Free slices that may hold old content. `fresh` were freed in the current decay period, and
    // `stale` before it.
    fresh: SliceBits,
    stale: SliceBits,
    dirty: usize,
    // For the backoff: half of the slices that the last round purged, minus those that were needed
    // again, and the time of that purge.
    refault_budget: usize,
    purged_at: u64,
    backoff: u32,
    // The last slices of runs whose block ends early, and which may hold old content after it.
    tails: SliceBits,
    last_free: u64,
    // No huge pages are requested before this time.
    huge_after: u64,
    // Where the search for stale slices continues.
    cursor: usize,
    is_purging: bool,
    // Mapped space for new heaps.
    heaps: *mut u8,
    heaps_left: usize,
    // Heaps of threads that have exited. A new thread takes one over, with everything in it.
    spare: *mut Heap,
    // Those that have kept their pages.
    warm: *mut Heap,
    warms: usize,
}

/// Per slice: the heap that owns its page, and the tag that `free` compares with the tag of a
/// stack.
pub(crate) struct SliceInfo {
    pub(crate) owner: AtomicPtr<Heap>,
    pub(crate) tag: AtomicUsize,
}

pub(crate) struct Region {
    base: AtomicPtr<u8>,
    // The metadata of a page is at `table - (address / SLICE) * size_of::<Page>()`. `table` is
    // adjusted so that the address needs no subtraction of `base` first.
    table: AtomicPtr<Page>,
    // One entry per slice. It is separate from `Page` because other threads read it while the owner
    // writes to the page.
    infos: AtomicPtr<SliceInfo>,
    // The bitmaps, addressed like `table`.
    bitmaps: AtomicPtr<u64>,
    large_bitmaps: AtomicPtr<u64>,
    // The length of all slices together.
    end: AtomicUsize,
    lock: Lock,
    // A linked list of unused messages that all threads share. It is only changed with the lock
    // held.
    pub(crate) message_pool: AtomicUsize,
    state: UnsafeCell<SliceState>,
    // The time at which there may be memory to purge.
    next_purge: AtomicU64,
    next_drain: AtomicU64,
    // One bit per 2 MiB: whether a huge page may be there.
    huge: [AtomicU64; BITSET_WORDS / HUGE_SLICES],
}

// SAFETY: `state` is only accessed while `lock` is held, and all other fields are atomic.
unsafe impl Sync for Region {}

// All fields are zero, so this is in `.bss`. With another initial value, 2 MiB would be part of
// every binary.
pub(crate) static REGION: Region = Region {
    base: AtomicPtr::new(null_mut()),
    table: AtomicPtr::new(null_mut()),
    infos: AtomicPtr::new(null_mut()),
    bitmaps: AtomicPtr::new(null_mut()),
    large_bitmaps: AtomicPtr::new(null_mut()),
    end: AtomicUsize::new(0),
    lock: Lock::new(),
    message_pool: AtomicUsize::new(0),
    state: UnsafeCell::new(SliceState {
        committed: 0,
        count: 0,
        lowest: 0,
        used: [0; BITSET_WORDS],
        fresh: [0; BITSET_WORDS],
        stale: [0; BITSET_WORDS],
        dirty: 0,
        refault_budget: 0,
        purged_at: 0,
        backoff: 0,
        tails: [0; BITSET_WORDS],
        last_free: 0,
        huge_after: 0,
        cursor: 0,
        is_purging: false,
        heaps: null_mut(),
        heaps_left: 0,
        spare: null_mut(),
        warm: null_mut(),
        warms: 0,
    }),
    next_purge: AtomicU64::new(0),
    next_drain: AtomicU64::new(0),
    huge: [const { AtomicU64::new(0) }; BITSET_WORDS / HUGE_SLICES],
};

pub(crate) struct Guard<'a>(&'a Region);

impl std::ops::Deref for Guard<'_> {
    type Target = SliceState;
    fn deref(&self) -> &SliceState {
        // SAFETY: the guard holds the lock.
        unsafe { &*self.0.state.get() }
    }
}

impl std::ops::DerefMut for Guard<'_> {
    fn deref_mut(&mut self) -> &mut SliceState {
        // SAFETY: the guard holds the lock, and `&mut self` excludes other references through it.
        unsafe { &mut *self.0.state.get() }
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.lock.unlock();
    }
}

/// The addresses of the metadata for one size class, loaded once for many blocks.
#[derive(Clone, Copy)]
pub(crate) struct PageTables {
    table: *mut Page,
    bits: *mut u64,
    bitmap_len: usize,
    slice_mask: usize,
}

impl PageTables {
    #[inline(always)]
    pub(crate) fn page_of(self, block: *mut u8) -> *mut Page {
        self.table
            .map_addr(|at| at - ((block.addr() / SLICE) & self.slice_mask) * size_of::<Page>())
    }

    #[inline(always)]
    pub(crate) fn bitmap_of(self, block: *mut u8) -> *mut u64 {
        self.bits
            .map_addr(|at| at - ((block.addr() / SLICE) & self.slice_mask) * self.bitmap_len)
    }
}

impl SliceState {
    /// The first free run. Using low addresses first keeps the used memory together, so that the
    /// rest can be purged.
    fn find(&mut self, count: usize, step: usize) -> Option<usize> {
        let mut at = next(&self.used, self.lowest, self.count, false);
        self.lowest = at;
        loop {
            at = at.next_multiple_of(step);
            if at + count > self.count {
                return None;
            }
            let taken = next(&self.used, at, at + count, true);
            if taken == at + count {
                return Some(at);
            }
            at = next(&self.used, taken, self.count, false);
        }
    }

    /// Marks a free run as used, and returns how many of its slices may hold old content.
    fn claim(&mut self, at: usize, count: usize) -> usize {
        set(&mut self.used, at, count);
        let old = count_either(&self.fresh, &self.stale, at, count);
        if old > 0 {
            clear(&mut self.fresh, at, count);
            clear(&mut self.stale, at, count);
            self.dirty -= old;
        }
        old
    }
}

impl Region {
    pub(crate) fn lock(&self) -> Guard<'_> {
        self.lock.lock();
        Guard(self)
    }

    /// Reserves the region. Returns null if the system refuses.
    #[cold]
    fn init(&self) -> *mut u8 {
        let mut state = self.lock();
        let head = self.base.load(Ordering::Relaxed);
        if !head.is_null() {
            return head;
        }
        sys::init();
        let mut size = MAX_REGION;
        while size >= MIN_REGION {
            let count = size / SLICE;
            let infos = count * size_of::<SliceInfo>();
            let before = infos + count * (size_of::<Page>() + BITMAP_LEN + LARGE_BITMAP_LEN) + GAP;
            // The extra length allows `base` to be aligned to a huge page.
            let len = before + size + HUGE_LEN;
            let at = sys::map(len, libc::PROT_NONE);
            if at.is_null() {
                size /= 2;
                continue;
            }
            let base = at.map_addr(|at| (at + before).next_multiple_of(HUGE_LEN));
            // SAFETY: both ranges are inside of the new mapping.
            let is_committed = unsafe {
                sys::only_small_pages(base, size);
                sys::commit(base.sub(before), infos)
            };
            if !is_committed {
                // SAFETY: the mapping is not in use yet.
                unsafe { sys::unmap(at, len) };
                size /= 2;
                continue;
            }
            let first = base.map_addr(|at| at - before - at / SLICE * size_of::<SliceInfo>());
            #[cfg(feature = "c")]
            let Some(first) = map_info_table(first, base, infos) else {
                // SAFETY: the mapping is not in use yet.
                unsafe { sys::unmap(at, len) };
                size /= 2;
                continue;
            };
            self.infos.store(first.cast(), Ordering::Relaxed);
            state.count = count;
            heap::init();
            let table =
                base.map_addr(|at| at - GAP - size_of::<Page>() + at / SLICE * size_of::<Page>());
            self.table.store(table.cast(), Ordering::Relaxed);
            let bitmaps = base.map_addr(|at| {
                at - GAP - count * size_of::<Page>() - BITMAP_LEN + at / SLICE * BITMAP_LEN
            });
            self.bitmaps.store(bitmaps.cast(), Ordering::Relaxed);
            let large_bitmaps = base.map_addr(|at| {
                at - GAP - count * (size_of::<Page>() + BITMAP_LEN) - LARGE_BITMAP_LEN
                    + at / SLICE * LARGE_BITMAP_LEN
            });
            self.large_bitmaps
                .store(large_bitmaps.cast(), Ordering::Relaxed);
            self.end.store(size, Ordering::Relaxed);
            self.base.store(base, Ordering::Release);
            return base;
        }
        null_mut()
    }

    #[inline(always)]
    fn base(&self) -> *mut u8 {
        self.base.load(Ordering::Acquire)
    }

    /// Converts an address that was stored in message memory back to a pointer. Aborts if it is not
    /// in the region.
    #[inline(always)]
    pub(crate) fn checked_ptr(&self, at: usize) -> *mut u8 {
        let base = self.base();
        // `end` is written once, before the first allocation.
        if at.wrapping_sub(base.addr()) >= self.end.load(Ordering::Relaxed) {
            sys::abort_corrupted();
        }
        base.with_addr(at)
    }

    #[inline(always)]
    pub(crate) fn page_of(&self, block: *mut u8, class: usize) -> *mut Page {
        self.tables(class).page_of(block)
    }

    /// The bitmap of the page that `block` is in. A set bit is a free block.
    #[inline(always)]
    pub(crate) fn bitmap_of(&self, block: *mut u8, class: usize) -> *mut u64 {
        self.tables(class).bitmap_of(block)
    }

    /// # Safety
    ///
    /// The region is initialized, and `block` is in it. With the feature `c`, `block` can be any
    /// address.
    #[inline(always)]
    pub(crate) unsafe fn info_of(&self, block: *mut u8) -> &SliceInfo {
        let infos = self.infos.load(Ordering::Relaxed);
        // SAFETY: every slice has an entry, and the entries are atomic.
        unsafe { &*infos.map_addr(|at| at + block.addr() / SLICE * size_of::<SliceInfo>()) }
    }

    // Relaxed is enough here: whoever has a block has already synchronized with `init`.
    #[inline(always)]
    pub(crate) fn tables(&self, class: usize) -> PageTables {
        let (bits, bitmap_len) = if size(class) >= LARGE_BITMAP_BELOW {
            (&self.bitmaps, BITMAP_LEN)
        } else {
            (&self.large_bitmaps, LARGE_BITMAP_LEN)
        };
        PageTables {
            table: self.table.load(Ordering::Relaxed),
            bits: bits.load(Ordering::Relaxed),
            bitmap_len,
            slice_mask: !(slices(class) - 1),
        }
    }

    pub(crate) fn start_of(&self, page: *mut Page) -> *mut u8 {
        let base = self.base();
        let at = (base.addr() - GAP - page.addr()) / size_of::<Page>() - 1;
        // SAFETY: the metadata of a page belongs to a slice, so the result is inside of the region.
        unsafe { base.add(at * SLICE) }
    }

    /// Takes `count` slices, aligned to `step` slices. Also returns whether they are known to be
    /// zeroed.
    pub(crate) fn take(&self, count: usize, step: usize) -> Option<(*mut u8, bool)> {
        self.take_moving(count, step, 0)
    }

    /// [`Self::take`] for a caller that will move the memory of `moved` slices there, so that it
    /// needs less new memory.
    fn take_moving(&self, count: usize, step: usize, moved: usize) -> Option<(*mut u8, bool)> {
        let mut base = self.base();
        if base.is_null() {
            base = self.init();
            if base.is_null() {
                return None;
            }
        }
        let mut state = self.lock();
        let at = state.find(count, step)?;
        if at + count > state.committed {
            let more =
                (at + count).next_multiple_of(COMMIT_STEP).min(state.count) - state.committed;
            let len = state.count * size_of::<Page>();
            // SAFETY: these are the next parts of the slices, the page table and both bitmaps, all
            // inside of the reserved range.
            let is_committed = unsafe {
                let table = base.sub(GAP);
                let bitmaps = table.sub(len);
                let parts = [
                    (table, size_of::<Page>()),
                    (bitmaps, BITMAP_LEN),
                    (bitmaps.sub(state.count * BITMAP_LEN), LARGE_BITMAP_LEN),
                ];
                parts.iter().all(|(end, each)| {
                    sys::commit(end.sub((state.committed + more) * each), more * each)
                }) && sys::commit(base.add(state.committed * SLICE), more * SLICE)
            };
            if !is_committed {
                return None;
            }
            state.committed += more;
        }
        let old = state.claim(at, count);
        self.purge_if_due(self.purge_before_growth(state, (count - old).saturating_sub(moved)));
        // SAFETY: `at` is less than `count`, so this is inside of the region.
        Some((unsafe { base.add(at * SLICE) }, old == 0))
    }

    /// Grows a run in place if the slices after it are free.
    pub(crate) fn extend(&self, run: *mut u8, count: usize, wanted: usize) -> bool {
        let at = (run.addr() - self.base().addr()) / SLICE;
        let mut state = self.lock();
        let (from, more) = (at + count, wanted - count);
        if from + more > state.committed
            || next(&state.used, from, from + more, true) != from + more
        {
            return false;
        }
        let old = state.claim(from, more);
        self.tag_run(run, wanted);
        clear(&mut state.tails, from - 1, 1);
        let is_huge = old == 0 && wanted >= HUGE_FROM && sys::now_ms() >= state.huge_after;
        drop(self.purge_before_growth(state, more - old));
        if is_huge {
            // SAFETY: `claim` has reserved the new slices for the caller.
            unsafe { self.want_huge(run.add(count * SLICE), more) };
        }
        true
    }

    /// Stores the length of a run, for a `free` that gets no size.
    pub(crate) fn tag_run(&self, run: *mut u8, count: usize) {
        #[cfg(feature = "c")]
        // SAFETY: the run is in the region.
        unsafe { self.info_of(run) }
            .tag
            .store(crate::c::RUN << 48 | count, Ordering::Relaxed);
        #[cfg(not(feature = "c"))]
        let _ = (run, count);
    }

    /// # Safety
    ///
    /// `run` is a run of `count` slices that is not used again. `is_zero` is only set if its memory
    /// was purged.
    pub(crate) unsafe fn release(&self, run: *mut u8, count: usize, is_zero: bool) {
        let at = (run.addr() - self.base().addr()) / SLICE;
        let mut state = self.lock();
        if next(&state.used, at, at + count, false) != at + count {
            sys::abort_corrupted();
        }
        clear(&mut state.used, at, count);
        clear(&mut state.tails, at, count);
        if !is_zero {
            self.mark_dirty(&mut state, at, count);
        }
        state.lowest = state.lowest.min(at);
        self.purge_if_due(state);
    }

    /// Releases a list of pages, and takes the lock only once.
    ///
    /// # Safety
    ///
    /// The pages belong to the caller, and none of their blocks is in use.
    pub(crate) unsafe fn release_pages(&self, mut page: *mut Page) {
        if page.is_null() {
            return;
        }
        let mut state = self.lock();
        while !page.is_null() {
            let at = (self.start_of(page).addr() - self.base().addr()) / SLICE;
            // SAFETY: the caller guarantees that the list is valid.
            let (next, count) = unsafe { heap::next_empty(page) };
            clear(&mut state.used, at, count);
            self.mark_dirty(&mut state, at, count);
            state.lowest = state.lowest.min(at);
            page = next;
        }
        self.purge_if_due(state);
    }
}

/// Maps a table with an entry for every address of the process, so that `free` can look up any
/// pointer without a range check. Only the entries of the region are writable. The others read as
/// zero and use no memory.
#[cfg(feature = "c")]
fn map_info_table(own: *mut u8, base: *mut u8, len: usize) -> Option<*mut u8> {
    const ADDRESSES: usize = if cfg!(target_arch = "x86_64") {
        1 << 47
    } else {
        1 << 48
    };
    let all = sys::map(ADDRESSES / SLICE * size_of::<SliceInfo>(), libc::PROT_READ);
    if all.is_null() {
        return None;
    }
    let from = (base.addr() / SLICE * size_of::<SliceInfo>()) & !(sys::OS_PAGE - 1);
    // SAFETY: the region is below `ADDRESSES`, so its entries are inside of this mapping.
    let is_committed = unsafe { sys::commit(all.add(from), len + sys::OS_PAGE) };
    let _ = own;
    is_committed.then_some(all)
}
