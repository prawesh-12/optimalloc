use super::*;

// Linux may tidy its memory for some milliseconds to find one. After that, none for so long.
const SLOW_US: u64 = 1000;
const NO_HUGE_MS: u64 = 1000;

// Memory to give back, collected for one call to the system, as a call for each takes more than twice as long.
pub(crate) struct Holes {
    all: [libc::iovec; 64],
    count: usize,
}

impl Holes {
    pub(crate) const fn new() -> Self {
        Self {
            all: [libc::iovec {
                iov_base: null_mut(),
                iov_len: 0,
            }; 64],
            count: 0,
        }
    }

    // Caller: as for `Region::empty`, until this is gone.
    pub(crate) unsafe fn add(&mut self, at: *mut u8, len: usize) {
        // SAFETY: the caller's.
        unsafe { REGION.split(at, len) };
        if self.count == self.all.len() {
            self.empty();
        }
        self.all[self.count] = libc::iovec {
            iov_base: at.cast(),
            iov_len: len,
        };
        self.count += 1;
    }

    fn empty(&mut self) {
        // SAFETY: said for each when it was added.
        unsafe { sys::empty_all(&self.all[..std::mem::take(&mut self.count)]) };
    }
}

impl Drop for Holes {
    fn drop(&mut self) {
        self.empty();
    }
}

// The parts of a run that a huge page fits in.
fn whole_parts(run: *mut u8, count: usize) -> (*mut u8, usize) {
    let from = run.map_addr(|at| at.next_multiple_of(HUGE_LEN));
    (
        from,
        ((run.addr() + count * SLICE) & !(HUGE_LEN - 1)).saturating_sub(from.addr()),
    )
}

impl Region {
    // A run for pages, of which all is used soon. So it may come with the rest of a huge page.
    pub(crate) fn take_for_pages(&self, count: usize, step: usize) -> Option<(*mut u8, bool)> {
        let (run, is_zero) = self.take(count, step)?;
        let at = (run.addr() - self.base().addr()) / SLICE;
        let part = at / HUGE;
        if at % HUGE + count > HUGE || !is_zero {
            return Some((run, is_zero));
        }
        let first = part * HUGE;
        let mut held = self.hold();
        let (word, half) = (first / 64, 0xFFFF_FFFF << (first % 64));
        let others = half & !(((1 << count) - 1) << (at % 64));
        let is_cold = (held.used[word] | held.fresh[word] | held.stale[word]) & others == 0;
        if !is_cold || first + HUGE > held.open || sys::now_ms() < held.huge_from {
            return Some((run, is_zero));
        }
        held.used[word] |= others;
        drop(held);
        // SAFETY: open slices, which nobody else can take now.
        let took = unsafe { sys::fetch_huge(self.base().add(first * SLICE), HUGE_LEN) };
        self.mark_huge(run, count * SLICE, true);
        let mut held = self.hold();
        if took > SLOW_US {
            held.huge_from = sys::now_ms() + NO_HUGE_MS;
        }
        held.used[word] &= !others;
        for slice in (first..first + HUGE).filter(|slice| others >> (slice % 64) & 1 == 1) {
            self.add_fresh(&mut held, slice, 1);
        }
        held.lowest = held.lowest.min(first);
        Some((run, is_zero))
    }

    // A run for one block of `size` bytes, and whether it reads as zeros. The memory of `moved` slices may
    // come with who asks.
    pub(crate) fn take_large(
        &self,
        count: usize,
        size: usize,
        moved: usize,
    ) -> Option<(*mut u8, bool)> {
        let step = if count >= BIG { HUGE } else { 1 };
        let (run, is_zero) = self.take_and_move(count, step, moved)?;
        if count >= BIG && sys::now_ms() >= self.hold().huge_from {
            // SAFETY: the caller's run, of which nothing is used now.
            unsafe {
                if is_zero {
                    self.want_huge(run, count);
                } else {
                    // Old small pages go once, and the huge ones that come for them stay with the region.
                    for part in (0..count / HUGE).map(|part| run.add(part * HUGE_LEN)) {
                        if !self.is_huge(part, HUGE_LEN) && self.empty(part, HUGE_LEN) {
                            self.want_huge(part, HUGE);
                        }
                    }
                }
            }
        }
        self.note_run(run, count);
        if !is_zero && count * SLICE - size >= SLICE / 4 {
            let last = (run.addr() - self.base().addr()) / SLICE + count - 1;
            let mut held = self.hold();
            set(&mut held.tails, last, 1);
            // SAFETY: the record of a slice of this run, which has no page.
            unsafe { self.end_of(last).write(size - (count - 1) * SLICE) };
        }
        Some((run, is_zero))
    }

    // Huge pages for the parts that are wholly inside of new slices, as somebody writes to them.
    // Caller: has the slices, and nothing of them was used yet.
    pub(super) unsafe fn want_huge(&self, at: *mut u8, count: usize) {
        let (from, len) = whole_parts(at, count);
        if len > 0 {
            // SAFETY: the caller's.
            unsafe { sys::want_huge(from, len) };
            self.mark_huge(from, len, true);
        }
    }

    pub(super) fn parts(&self, at: *mut u8, len: usize) -> std::ops::Range<usize> {
        let from = at.addr() - self.base().addr();
        from / HUGE_LEN..(from + len).div_ceil(HUGE_LEN)
    }

    fn mark_huge(&self, at: *mut u8, len: usize, is_huge: bool) {
        for part in self.parts(at, len) {
            let (word, bit) = (&self.huge[part / 64], 1 << (part % 64));
            if is_huge {
                word.fetch_or(bit, Ordering::Relaxed)
            } else {
                word.fetch_and(!bit, Ordering::Relaxed)
            };
        }
    }

    // Moves the memory of a run without a copy. False when that can't be, and then nothing has changed.
    // Caller: has both runs, and nothing of `to` was used yet.
    pub(crate) unsafe fn shift(&self, from: *mut u8, to: *mut u8, count: usize) -> bool {
        let len = count * SLICE;
        // SAFETY: the caller's.
        if !unsafe { sys::shift(from, to, len) } {
            return false;
        }
        if self.is_huge(from, len) {
            self.mark_huge(to, len, true);
            // SAFETY: the caller's.
            unsafe { sys::only_small_pages(from, len) };
        } else {
            // Not those at the ends, which others may have a part of.
            let (inner, len) = whole_parts(to, count);
            self.mark_huge(inner, len, false);
        }
        true
    }

    // Whether any of `at..at + len` is on a huge page.
    pub(crate) fn is_huge(&self, at: *mut u8, len: usize) -> bool {
        self.parts(at, len)
            .any(|part| self.huge[part / 64].load(Ordering::Relaxed) >> (part % 64) & 1 == 1)
    }

    // Splits the huge pages that `at..at + len` has a part of.
    // Caller: nobody uses what is in there any more.
    pub(super) unsafe fn split(&self, at: *mut u8, len: usize) {
        for part in self.parts(at, len) {
            let bit = 1 << (part % 64);
            if self.huge[part / 64].load(Ordering::Relaxed) & bit != 0 {
                self.huge[part / 64].fetch_and(!bit, Ordering::Relaxed);
                let start = self.base().addr() + part * HUGE_LEN;
                let (first, end) = (
                    start.max(at.addr()),
                    (start + HUGE_LEN).min(at.addr() + len),
                );
                // SAFETY: the caller's. The second only says that no new huge page is wanted here.
                unsafe {
                    sys::split_huge(at.with_addr(first), end - first);
                    sys::only_small_pages(at.with_addr(start), HUGE_LEN);
                }
            }
        }
    }

    // Gives memory back to the system. False when it was not taken.
    // Caller: nobody uses what is in `at..at + len` any more, which is part of the region.
    pub(crate) unsafe fn empty(&self, at: *mut u8, len: usize) -> bool {
        // SAFETY: the caller's.
        unsafe {
            self.split(at, len);
            sys::empty(at, len)
        }
    }
}
