//! One range of addresses, cut into slices of 64 KiB. The bookkeeping stands apart from the memory it
//! describes, so writing past the end of a block can't reach it.

mod clock;
mod heaps;
mod huge;

use std::cell::UnsafeCell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::bits::{clear, count_either, next_bit as next, set};
use crate::heap::{self, Heap, Page};
use crate::size::{MOST_SLICES, SLICE, size, slices};
use crate::sys::{self, Lock};
pub(crate) use huge::Holes;

// Addresses cost nothing until they are used. Smaller where the system allows less.
const LARGEST: usize = 1 << 38;
const SMALLEST: usize = 1 << 30;
const WORDS: usize = LARGEST / SLICE / 64;
const LONGEST: usize = MOST_SLICES * SLICE;
// The table of pages and the bits of their blocks stand before the slices and grow down, so one address
// finds all of them. Nothing is mapped between, and writing before the first block ends the program.
const GAP: usize = LONGEST;
// How much is opened for use at a time: 64 KiB of the table, the largest page a Linux may have.
const OPENED: usize = 1024;
const _: () = assert!(OPENED * size_of::<Page>() == 64 * 1024);
// The bits of one page: up to 1024 blocks, and up to 8192 where the blocks are smaller than 64 bytes.
const FEW: usize = 128;
const MANY: usize = 1024;
pub(crate) const MANY_BELOW: usize = 64;

// The slices that one huge page of the system holds.
const HUGE: usize = 32;
const HUGE_LEN: usize = HUGE * SLICE;
// From 4 MB on, a run starts where a huge page can, and is on huge pages.
const BIG: usize = 64;

type Bits = [u64; WORDS];

// Read and written only by who holds the lock.
pub(crate) struct Slices {
    open: usize,
    count: usize,
    // No slice below this one is free.
    lowest: usize,
    used: Bits,
    // Free, and may hold old content: since the last round, and since before it.
    fresh: Bits,
    stale: Bits,
    waiting: usize,
    // Half of what went back in the last round, less what was needed again. When it went, and how often that
    // was too soon.
    missing: usize,
    gone_at: u64,
    patience: u32,
    // Last slices of runs that may hold old memory behind the end of the block.
    tails: Bits,
    freed: u64,
    // No huge pages before this time.
    huge_from: u64,
    // Where the search for stale slices goes on.
    at: usize,
    is_giving: bool,
    // Room for the next new ones.
    heaps: *mut u8,
    heaps_left: usize,
    // Heaps whose thread ended. The next thread takes one over with all in it.
    spare: *mut Heap,
    // The ones that still have their pages, and how many.
    warm: *mut Heap,
    warms: usize,
}

// Whose page a slice is in, and what a stack compares to know whether a block may go there.
pub(crate) struct Row {
    pub(crate) owner: AtomicPtr<Heap>,
    pub(crate) tag: AtomicUsize,
}

pub(crate) struct Region {
    base: AtomicPtr<u8>,
    // Where the record of a block at address 0 would be, so that finding one takes few steps.
    table: AtomicPtr<Page>,
    // One for each slice. Apart from the records, as others read it while the owner writes those.
    rows: AtomicPtr<Row>,
    // The same for the bits.
    few: AtomicPtr<u64>,
    many: AtomicPtr<u64>,
    // How long the slices are together.
    end: AtomicUsize,
    lock: Lock,
    // Empty messages for any thread, as a chain. Changed only with the lock held.
    pub(crate) piles: AtomicUsize,
    slices: UnsafeCell<Slices>,
    // From when on there may be something to give back.
    due: AtomicU64,
    // Which parts of `HUGE` slices are on one huge page.
    huge: [AtomicU64; WORDS / HUGE],
}

// SAFETY: `slices` is touched only under `lock`.
unsafe impl Sync for Region {}

// All zeros, or its 2 MiB would stand in the program file and be read from there.
pub(crate) static REGION: Region = Region {
    base: AtomicPtr::new(null_mut()),
    table: AtomicPtr::new(null_mut()),
    rows: AtomicPtr::new(null_mut()),
    few: AtomicPtr::new(null_mut()),
    many: AtomicPtr::new(null_mut()),
    end: AtomicUsize::new(0),
    lock: Lock::new(),
    piles: AtomicUsize::new(0),
    slices: UnsafeCell::new(Slices {
        open: 0,
        count: 0,
        lowest: 0,
        used: [0; WORDS],
        fresh: [0; WORDS],
        stale: [0; WORDS],
        waiting: 0,
        missing: 0,
        gone_at: 0,
        patience: 0,
        tails: [0; WORDS],
        freed: 0,
        huge_from: 0,
        at: 0,
        is_giving: false,
        heaps: null_mut(),
        heaps_left: 0,
        spare: null_mut(),
        warm: null_mut(),
        warms: 0,
    }),
    due: AtomicU64::new(0),
    huge: [const { AtomicU64::new(0) }; WORDS / HUGE],
};

pub(crate) struct Held<'a>(&'a Region);

impl std::ops::Deref for Held<'_> {
    type Target = Slices;
    fn deref(&self) -> &Slices {
        // SAFETY: the lock is held.
        unsafe { &*self.0.slices.get() }
    }
}

impl std::ops::DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Slices {
        // SAFETY: the lock is held.
        unsafe { &mut *self.0.slices.get() }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.lock.unlock();
    }
}

// Where the pages of one class have their records and bits, worked out once for many blocks.
#[derive(Clone, Copy)]
pub(crate) struct Places {
    table: *mut Page,
    bits: *mut u64,
    bits_len: usize,
    whole: usize,
}

impl Places {
    #[inline(always)]
    pub(crate) fn page_of(self, block: *mut u8) -> *mut Page {
        self.table
            .map_addr(|at| at - ((block.addr() / SLICE) & self.whole) * size_of::<Page>())
    }

    #[inline(always)]
    pub(crate) fn bits_of(self, block: *mut u8) -> *mut u64 {
        self.bits
            .map_addr(|at| at - ((block.addr() / SLICE) & self.whole) * self.bits_len)
    }
}

impl Slices {
    // The lowest free run, so that what is in use stays together and the rest can go back.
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

    // Marks a free run as used. Answers how many slices of it may hold old content.
    fn claim(&mut self, at: usize, count: usize) -> usize {
        set(&mut self.used, at, count);
        let old = count_either(&self.fresh, &self.stale, at, count);
        if old > 0 {
            clear(&mut self.fresh, at, count);
            clear(&mut self.stale, at, count);
            self.waiting -= old;
        }
        old
    }
}

impl Region {
    pub(crate) fn hold(&self) -> Held<'_> {
        self.lock.lock();
        Held(self)
    }

    // Null when the system has no room for it.
    #[cold]
    fn prepare(&self) -> *mut u8 {
        let mut held = self.hold();
        let there = self.base.load(Ordering::Relaxed);
        if !there.is_null() {
            return there;
        }
        let mut size = LARGEST;
        while size >= SMALLEST {
            let count = size / SLICE;
            let rows = count * size_of::<Row>();
            let before = rows + count * (size_of::<Page>() + FEW + MANY) + GAP;
            // A little more, so that a page of several slices starts at a multiple of its length.
            let len = before + size + HUGE_LEN;
            let at = sys::map(len, libc::PROT_NONE);
            if at.is_null() {
                size /= 2;
                continue;
            }
            let base = at.map_addr(|at| (at + before).next_multiple_of(HUGE_LEN));
            // SAFETY: `base..base + size` is inside what was mapped, and so is what stands before it.
            let is_open = unsafe {
                sys::only_small_pages(base, size);
                sys::open(base.sub(before), rows)
            };
            if !is_open {
                // SAFETY: nobody knows of it yet.
                unsafe { sys::unmap(at, len) };
                size /= 2;
                continue;
            }
            let first = base.map_addr(|at| at - before - at / SLICE * size_of::<Row>());
            #[cfg(feature = "c")]
            let Some(first) = rows_for_all(first, base, rows) else {
                return null_mut();
            };
            self.rows.store(first.cast(), Ordering::Relaxed);
            held.count = count;
            heap::prepare();
            let table =
                base.map_addr(|at| at - GAP - size_of::<Page>() + at / SLICE * size_of::<Page>());
            self.table.store(table.cast(), Ordering::Relaxed);
            let few =
                base.map_addr(|at| at - GAP - count * size_of::<Page>() - FEW + at / SLICE * FEW);
            self.few.store(few.cast(), Ordering::Relaxed);
            let many = base.map_addr(|at| {
                at - GAP - count * (size_of::<Page>() + FEW) - MANY + at / SLICE * MANY
            });
            self.many.store(many.cast(), Ordering::Relaxed);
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

    // An address that came back from the memory of the program, if it is of the region.
    #[inline(always)]
    pub(crate) fn checked(&self, at: usize) -> *mut u8 {
        let base = self.base();
        // Written once, before the first block.
        if at.wrapping_sub(base.addr()) >= self.end.load(Ordering::Relaxed) {
            sys::broken();
        }
        base.with_addr(at)
    }

    #[inline(always)]
    pub(crate) fn page_of(&self, block: *mut u8, class: usize) -> *mut Page {
        self.places(class).page_of(block)
    }

    // One bit for each block of the page that `block` is in, set while it is free.
    #[inline(always)]
    pub(crate) fn bits_of(&self, block: *mut u8, class: usize) -> *mut u64 {
        self.places(class).bits_of(block)
    }

    // Caller: `block` is in the region.
    #[inline(always)]
    pub(crate) unsafe fn row_of(&self, block: *mut u8) -> &Row {
        let rows = self.rows.load(Ordering::Relaxed);
        // SAFETY: the caller's. Every slice has one.
        unsafe { &*rows.map_addr(|at| at + block.addr() / SLICE * size_of::<Row>()) }
    }

    // Who has a block has seen the region.
    #[inline(always)]
    pub(crate) fn places(&self, class: usize) -> Places {
        let (bits, bits_len) = if size(class) >= MANY_BELOW {
            (&self.few, FEW)
        } else {
            (&self.many, MANY)
        };
        Places {
            table: self.table.load(Ordering::Relaxed),
            bits: bits.load(Ordering::Relaxed),
            bits_len,
            whole: !(slices(class) - 1),
        }
    }

    pub(crate) fn memory_of(&self, page: *mut Page) -> *mut u8 {
        let base = self.base();
        let at = (base.addr() - GAP - page.addr()) / size_of::<Page>() - 1;
        // SAFETY: every page stands for a slice of the region.
        unsafe { base.add(at * SLICE) }
    }

    // A run of `count` slices that starts at a multiple of `step`, and whether it reads as zeros.
    pub(crate) fn take(&self, count: usize, step: usize) -> Option<(*mut u8, bool)> {
        self.take_and_move(count, step, 0)
    }

    // As `take`, for who moves the memory of so many slices there.
    fn take_and_move(&self, count: usize, step: usize, moved: usize) -> Option<(*mut u8, bool)> {
        let mut base = self.base();
        if base.is_null() {
            base = self.prepare();
            if base.is_null() {
                return None;
            }
        }
        let mut held = self.hold();
        let at = held.find(count, step)?;
        if at + count > held.open {
            let more = (at + count).next_multiple_of(OPENED).min(held.count) - held.open;
            let len = held.count * size_of::<Page>();
            // SAFETY: the parts of the region, of the table and of the bits right after what is open.
            let is_open = unsafe {
                let table = base.sub(GAP);
                let few = table.sub(len);
                let parts = [
                    (table, size_of::<Page>()),
                    (few, FEW),
                    (few.sub(held.count * FEW), MANY),
                ];
                parts
                    .iter()
                    .all(|(end, each)| sys::open(end.sub((held.open + more) * each), more * each))
                    && sys::open(base.add(held.open * SLICE), more * SLICE)
            };
            if !is_open {
                return None;
            }
            held.open += more;
        }
        let old = held.claim(at, count);
        self.tick(self.swap(held, (count - old).saturating_sub(moved)));
        // SAFETY: inside the region.
        Some((unsafe { base.add(at * SLICE) }, old == 0))
    }

    // Makes a run longer where it stands, when what follows it is free.
    pub(crate) fn extend(&self, run: *mut u8, count: usize, wanted: usize) -> bool {
        let at = (run.addr() - self.base().addr()) / SLICE;
        let mut held = self.hold();
        let (from, more) = (at + count, wanted - count);
        if from + more > held.open || next(&held.used, from, from + more, true) != from + more {
            return false;
        }
        let old = held.claim(from, more);
        self.note_run(run, wanted);
        clear(&mut held.tails, from - 1, 1);
        let is_huge = old == 0 && wanted >= BIG && sys::now_ms() >= held.huge_from;
        drop(self.swap(held, more - old));
        if is_huge {
            // SAFETY: the new slices are the caller's.
            unsafe { self.want_huge(run.add(count * SLICE), more) };
        }
        true
    }

    // For a free that is not told the size.
    pub(crate) fn note_run(&self, run: *mut u8, count: usize) {
        #[cfg(feature = "c")]
        // SAFETY: the caller has the run, which is in the region.
        unsafe { self.row_of(run) }
            .tag
            .store(crate::c::RUN << 48 | count, Ordering::Relaxed);
        #[cfg(not(feature = "c"))]
        let _ = (run, count);
    }

    // Caller: has the whole run, which nobody uses any more. `is_zero` only when its pages are gone.
    pub(crate) unsafe fn give(&self, run: *mut u8, count: usize, is_zero: bool) {
        let at = (run.addr() - self.base().addr()) / SLICE;
        let mut held = self.hold();
        if next(&held.used, at, at + count, false) != at + count {
            sys::broken();
        }
        clear(&mut held.used, at, count);
        clear(&mut held.tails, at, count);
        if !is_zero {
            self.add_fresh(&mut held, at, count);
        }
        held.lowest = held.lowest.min(at);
        self.tick(held);
    }

    // A whole list with the lock taken once.
    // Caller: has the pages, and no block of them is out.
    pub(crate) unsafe fn give_pages(&self, mut page: *mut Page) {
        if page.is_null() {
            return;
        }
        let mut held = self.hold();
        while !page.is_null() {
            let at = (self.memory_of(page).addr() - self.base().addr()) / SLICE;
            // SAFETY: the caller's.
            let (next, count) = unsafe { heap::next_empty(page) };
            clear(&mut held.used, at, count);
            self.add_fresh(&mut held, at, count);
            held.lowest = held.lowest.min(at);
            page = next;
        }
        self.tick(held);
    }
}

// A row for each address there is, so that a free need not ask first whether a block is ours. Only those of
// the region can be written, and the others take no memory.
#[cfg(feature = "c")]
fn rows_for_all(own: *mut u8, base: *mut u8, len: usize) -> Option<*mut u8> {
    const ADDRESSES: usize = 1 << 47;
    let all = sys::map(ADDRESSES / SLICE * size_of::<Row>(), libc::PROT_READ);
    if all.is_null() {
        return None;
    }
    let from = (base.addr() / SLICE * size_of::<Row>()) & !(sys::OS_PAGE - 1);
    // SAFETY: a part of the mapping, as the region has addresses like all others.
    let is_open = unsafe { sys::open(all.add(from), len + sys::OS_PAGE) };
    let _ = own;
    is_open.then_some(all)
}
