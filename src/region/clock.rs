use super::*;

// Memory that stays free for one to two of these goes back to the system. Twice as long after each time that
// it was needed again soon, as by a window that draws a few frames a second, and half as long after others.
const REST_MS: u64 = 100;
const MOST_PATIENCE: u32 = 3;
// How long after it went back it still counts as needed again.
const SOON_MS: u64 = 50;
// How long one allocation gives memory back at most, as a frame may be waiting for it, and how much in one
// call to the system.
const LONGEST_US: u64 = 500;
const AT_ONCE: usize = 128;
// So little may always wait.
const FEW_WAIT: usize = 64;

impl Region {
    // Where the block ends in the last slice of its run.
    pub(super) fn end_of(&self, slice: usize) -> *mut usize {
        // SAFETY: every slice of the region has a record.
        unsafe {
            self.base()
                .cast::<Page>()
                .byte_sub(GAP)
                .sub(slice + 1)
                .cast()
        }
    }

    // The block in this run may use all of it from now on.
    pub(crate) fn keep_tail(&self, run: *mut u8, count: usize) {
        let last = (run.addr() - self.base().addr()) / SLICE + count - 1;
        clear(&mut self.hold().tails, last, 1);
    }

    // Notes that `count` slices from `at` on are free and may hold old content.
    pub(super) fn add_fresh(&self, held: &mut Slices, at: usize, count: usize) {
        let now = sys::now_ms();
        // What was free before is old when nothing came for so long.
        if now.saturating_sub(held.freed) >= held.rest() {
            held.turn();
        }
        held.freed = now;
        if held.waiting == 0 {
            self.due.store(now + held.rest(), Ordering::Relaxed);
        }
        set(&mut held.fresh, at, count);
        held.waiting += count;
    }

    // For who allocates, but needs no slices: a program that does little should not keep much either.
    pub(crate) fn look_at_clock(&self) {
        if sys::now_ms() >= self.due.load(Ordering::Relaxed) {
            self.tick(self.hold());
        }
    }

    pub(super) fn tick<'a>(&'a self, mut held: Held<'a>) {
        let now = sys::now_ms();
        if held.is_giving || now < self.due.load(Ordering::Relaxed) {
            return;
        }
        if now.saturating_sub(held.freed) >= held.rest() {
            held.turn();
        }
        if held.at == 0 {
            held.patience -= u32::from(held.missing > 0 && held.patience > 0);
            held.missing = 0;
        }
        let waiting = held.waiting;
        let mut held = self.empty_stale(held, sys::now_us() + LONGEST_US);
        held.missing += waiting.saturating_sub(held.waiting) / 2;
        held.gone_at = now;
        if held.at >= held.open {
            held.at = 0;
            held.turn();
            let due = if held.waiting == 0 {
                u64::MAX
            } else {
                now + held.rest()
            };
            self.due.store(due, Ordering::Relaxed);
        }
    }

    // For who brings `count` slices that were never touched. When that is more than all that waits, it could not
    // be used for this, as with a table that grows by copies, and goes back before the peak gets higher.
    pub(super) fn swap<'a>(&'a self, mut held: Held<'a>, count: usize) -> Held<'a> {
        held.learn(count);
        if held.waiting < FEW_WAIT || count < held.waiting || held.is_giving {
            return held;
        }
        held.turn();
        held.at = 0;
        self.empty_stale(held, u64::MAX)
    }

    // Gives back stale slices until that time. They count as used meanwhile, so the lock is free.
    fn empty_stale<'a>(&'a self, mut held: Held<'a>, until: u64) -> Held<'a> {
        held.is_giving = true;
        loop {
            let end = held.open;
            let at = next(&held.stale, held.at, end, true);
            held.at = at;
            if at == end || sys::now_us() >= until {
                break;
            }
            let count = next(&held.stale, at, end.min(at + AT_ONCE), false) - at;
            held.claim(at, count);
            drop(held);
            // SAFETY: free slices of the open part, which nobody else can take now.
            let is_empty = unsafe { self.empty(self.base().add(at * SLICE), count * SLICE) };
            held = self.hold();
            clear(&mut held.used, at, count);
            held.lowest = held.lowest.min(at);
            if !is_empty {
                self.add_fresh(&mut held, at, count);
            }
            held.at = at + count;
        }
        held.is_giving = false;
        held
    }

    pub(crate) fn empty_all(&self) {
        if self.base().is_null() {
            return;
        }
        let mut held = self.hold();
        while held.is_giving {
            // Another thread gives a part back right now, and may leave the rest.
            drop(held);
            sys::pause();
            held = self.hold();
        }
        let mut last = next(&held.tails, 0, held.open, true);
        while last < held.open {
            clear(&mut held.tails, last, 1);
            // SAFETY: the end of a run that its block does not use. It would say so with the lock held.
            unsafe {
                let end = self.end_of(last).read().next_multiple_of(sys::OS_PAGE);
                let at = self.base().add(last * SLICE + end);
                // Not worth splitting a huge page for.
                if end < SLICE && !self.is_huge(at, SLICE - end) {
                    self.empty(at, SLICE - end);
                }
            }
            last = next(&held.tails, last, held.open, true);
        }
        if held.waiting == 0 {
            return;
        }
        held.turn();
        held.at = 0;
        drop(self.empty_stale(held, u64::MAX));
    }
}

impl Slices {
    fn rest(&self) -> u64 {
        REST_MS << self.patience
    }

    // So many slices are needed that hold nothing. They would have been there, had they not gone back.
    fn learn(&mut self, count: usize) {
        if count == 0 || self.missing == 0 || sys::now_ms() - self.gone_at > SOON_MS {
            return;
        }
        self.missing = self.missing.saturating_sub(count);
        if self.missing == 0 {
            self.patience = (self.patience + 1).min(MOST_PATIENCE);
        }
    }

    pub(super) fn turn(&mut self) {
        for word in 0..self.open.div_ceil(64) {
            self.stale[word] |= std::mem::take(&mut self.fresh[word]);
        }
    }
}
