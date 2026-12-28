use super::*;

// Free slices are purged after one to two decay periods. The period doubles, up to `MAX_BACKOFF`
// times, when purged memory is needed again soon, and shrinks again when it is not. A program that
// reuses the same memory a few times per second then keeps it.
const DECAY_MS: u64 = 100;
const MAX_BACKOFF: u32 = 3;
// Memory that is needed within this time after a purge counts as purged too early.
const REFAULT_MS: u64 = 50;
// The time limit for purging within one allocation, and the number of slices per system call. The
// lock is not held during the call.
const MAX_PURGE_US: u64 = 500;
const PURGE_CHUNK: usize = 128;
// How often heaps of exited threads are checked for freed blocks, and how soon again if there was no
// time for all of them.
const DRAIN_MS: u64 = 100;
const DRAIN_SOON_MS: u64 = 5;
// In slices. `purge_before_growth` ignores less than this.
const MIN_DIRTY: usize = 64;

impl Region {
    /// Where the end of the block is stored if the block does not fill the last slice of its run.
    /// The slices of a run have no page, so their metadata is unused.
    pub(super) fn tail_of(&self, slice: usize) -> *mut usize {
        // SAFETY: the table has an entry for every slice in the region.
        unsafe {
            self.base()
                .cast::<Page>()
                .byte_sub(GAP)
                .sub(slice + 1)
                .cast()
        }
    }

    /// Notes that a block may now use its run to the end.
    pub(crate) fn clear_tail(&self, run: *mut u8, count: usize) {
        let last = (run.addr() - self.base().addr()) / SLICE + count - 1;
        clear(&mut self.lock().tails, last, 1);
    }

    /// Marks slices as free with old content.
    pub(super) fn mark_dirty(&self, state: &mut SliceState, at: usize, count: usize) {
        let now = sys::now_ms();
        // Nothing was freed for a whole period, so everything that was free before is stale.
        if now.saturating_sub(state.last_free) >= state.decay_ms() {
            state.age_dirty();
        }
        state.last_free = now;
        if state.dirty == 0 {
            self.next_purge
                .store(now + state.decay_ms(), Ordering::Relaxed);
        }
        set(&mut state.fresh, at, count);
        state.dirty += count;
    }

    /// Purges if it is time. Allocations that need no slices call this too, so that a program that
    /// only makes small requests also returns memory.
    pub(crate) fn poll_purge(&self) {
        let now = sys::now_ms();
        if now >= self.next_purge.load(Ordering::Relaxed) {
            self.purge_if_due(self.lock());
        }
        let next = self.next_drain.load(Ordering::Relaxed);
        // One thread does this. The others see the later time.
        if now >= next
            && self
                .next_drain
                .compare_exchange(next, now + DRAIN_MS, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            && !heap::drain_unused_heaps()
        {
            self.next_drain
                .store(now + DRAIN_SOON_MS, Ordering::Relaxed);
        }
    }

    pub(super) fn purge_if_due<'a>(&'a self, mut state: Guard<'a>) {
        let now = sys::now_ms();
        if state.is_purging || now < self.next_purge.load(Ordering::Relaxed) {
            return;
        }
        if now.saturating_sub(state.last_free) >= state.decay_ms() {
            state.age_dirty();
        }
        if state.cursor == 0 {
            state.backoff -= u32::from(state.refault_budget > 0 && state.backoff > 0);
            state.refault_budget = 0;
        }
        let dirty = state.dirty;
        let mut state = self.purge_stale(state, sys::now_us() + MAX_PURGE_US);
        state.refault_budget += dirty.saturating_sub(state.dirty) / 2;
        state.purged_at = now;
        if state.cursor >= state.committed {
            state.cursor = 0;
            state.age_dirty();
            let next_purge = if state.dirty == 0 {
                u64::MAX
            } else {
                now + state.decay_ms()
            };
            self.next_purge.store(next_purge, Ordering::Relaxed);
        }
    }

    /// Called before `count` slices are used that have no memory yet. If the dirty slices together
    /// are fewer than that, they could not serve this request. They are then purged first, which
    /// lowers the peak when a large table grows by copying.
    pub(super) fn purge_before_growth<'a>(
        &'a self,
        mut state: Guard<'a>,
        count: usize,
    ) -> Guard<'a> {
        state.note_refault(count);
        if state.dirty < MIN_DIRTY || count < state.dirty || state.is_purging {
            return state;
        }
        state.age_dirty();
        state.cursor = 0;
        self.purge_stale(state, u64::MAX)
    }

    /// Purges stale slices until the given time. They are marked as used meanwhile, so that the
    /// lock can be released during the system call.
    fn purge_stale<'a>(&'a self, mut state: Guard<'a>, until: u64) -> Guard<'a> {
        state.is_purging = true;
        loop {
            let end = state.committed;
            let at = next(&state.stale, state.cursor, end, true);
            state.cursor = at;
            if at == end || sys::now_us() >= until {
                break;
            }
            let count = next(&state.stale, at, end.min(at + PURGE_CHUNK), false) - at;
            state.claim(at, count);
            drop(state);
            // SAFETY: `claim` has reserved these slices, so no other thread uses them.
            let is_empty = unsafe { self.purge(self.base().add(at * SLICE), count * SLICE) };
            state = self.lock();
            clear(&mut state.used, at, count);
            state.lowest = state.lowest.min(at);
            if !is_empty {
                self.mark_dirty(&mut state, at, count);
            }
            state.cursor = at + count;
        }
        state.is_purging = false;
        state
    }

    pub(crate) fn purge_all(&self) {
        if self.base().is_null() {
            return;
        }
        let mut state = self.lock();
        while state.is_purging {
            // Another thread is purging. It may stop at its time limit, so wait and then purge the
            // rest.
            drop(state);
            sys::pause();
            state = self.lock();
        }
        let mut last = next(&state.tails, 0, state.committed, true);
        while last < state.committed {
            clear(&mut state.tails, last, 1);
            // SAFETY: `tails` marks runs whose block ends before the run does. A block that grows
            // into its tail clears the mark first, with the lock held.
            unsafe {
                let end = self.tail_of(last).read().next_multiple_of(sys::OS_PAGE);
                let at = self.base().add(last * SLICE + end);
                // A tail is smaller than a slice, which is not worth splitting a huge page for.
                if end < SLICE && !self.is_huge(at, SLICE - end) {
                    self.purge(at, SLICE - end);
                }
            }
            last = next(&state.tails, last, state.committed, true);
        }
        if state.dirty == 0 {
            return;
        }
        state.age_dirty();
        state.cursor = 0;
        drop(self.purge_stale(state, u64::MAX));
    }
}

impl SliceState {
    fn decay_ms(&self) -> u64 {
        DECAY_MS << self.backoff
    }

    /// Called when `count` slices without memory are needed. If enough of them were purged only
    /// just before, the period doubles.
    fn note_refault(&mut self, count: usize) {
        if count == 0 || self.refault_budget == 0 || sys::now_ms() - self.purged_at > REFAULT_MS {
            return;
        }
        self.refault_budget = self.refault_budget.saturating_sub(count);
        if self.refault_budget == 0 {
            self.backoff = (self.backoff + 1).min(MAX_BACKOFF);
        }
    }

    pub(super) fn age_dirty(&mut self) {
        for word in 0..self.committed.div_ceil(64) {
            self.stale[word] |= std::mem::take(&mut self.fresh[word]);
        }
    }
}
