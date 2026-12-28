use super::*;

// The kernel may compact memory to find a huge page, which can take milliseconds. After a slow
// request, none are requested for `HUGE_BACKOFF_MS`.
const SLOW_HUGE_US: u64 = 1000;
const HUGE_BACKOFF_MS: u64 = 1000;

/// Collects ranges to purge them with one system call.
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

    /// # Safety
    ///
    /// As for [`Region::purge`], until this is flushed or dropped.
    pub(crate) unsafe fn add(&mut self, at: *mut u8, len: usize) {
        // SAFETY: the caller guarantees that the content is not needed.
        unsafe { REGION.split(at, len) };
        if self.count == self.all.len() {
            self.purge();
        }
        self.all[self.count] = libc::iovec {
            iov_base: at.cast(),
            iov_len: len,
        };
        self.count += 1;
    }

    fn purge(&mut self) {
        // SAFETY: `add` requires this for every range.
        unsafe { sys::purge_many(&self.all[..std::mem::take(&mut self.count)]) };
    }
}

impl Drop for Holes {
    fn drop(&mut self) {
        self.purge();
    }
}

/// The part of a run that consists of whole huge pages: its start and length.
fn whole_parts(run: *mut u8, count: usize) -> (*mut u8, usize) {
    let from = run.map_addr(|at| at.next_multiple_of(HUGE_LEN));
    (
        from,
        ((run.addr() + count * SLICE) & !(HUGE_LEN - 1)).saturating_sub(from.addr()),
    )
}

impl Region {
    /// Takes a run for pages of small blocks. If the 2 MiB around it have no memory yet, they are
    /// backed with a huge page.
    pub(crate) fn take_for_pages(&self, count: usize, step: usize) -> Option<(*mut u8, bool)> {
        let (run, is_zero) = self.take(count, step)?;
        let at = (run.addr() - self.base().addr()) / SLICE;
        let part = at / HUGE_SLICES;
        if at % HUGE_SLICES + count > HUGE_SLICES || !is_zero {
            return Some((run, is_zero));
        }
        let first = part * HUGE_SLICES;
        let mut state = self.lock();
        let (word, half) = (first / 64, 0xFFFF_FFFF << (first % 64));
        let others = half & !(((1 << count) - 1) << (at % 64));
        let is_cold = (state.used[word] | state.fresh[word] | state.stale[word]) & others == 0;
        if !is_cold || first + HUGE_SLICES > state.committed || sys::now_ms() < state.huge_after {
            return Some((run, is_zero));
        }
        state.used[word] |= others;
        drop(state);
        // SAFETY: the other slices of this huge page are marked as used, so no other thread takes
        // them.
        let took = unsafe { sys::populate_huge(self.base().add(first * SLICE), HUGE_LEN) };
        self.mark_huge(run, count * SLICE, true);
        let mut state = self.lock();
        if took > SLOW_HUGE_US {
            state.huge_after = sys::now_ms() + HUGE_BACKOFF_MS;
        }
        state.used[word] &= !others;
        for slice in (first..first + HUGE_SLICES).filter(|slice| others >> (slice % 64) & 1 == 1) {
            self.mark_dirty(&mut state, slice, 1);
        }
        state.lowest = state.lowest.min(first);
        Some((run, is_zero))
    }

    /// Takes a run for one block of `size` bytes. Also returns whether it is known to be zeroed.
    /// `moved` is as in `take_moving`.
    pub(crate) fn take_large(
        &self,
        count: usize,
        size: usize,
        moved: usize,
    ) -> Option<(*mut u8, bool)> {
        let step = if count >= HUGE_FROM { HUGE_SLICES } else { 1 };
        let (run, is_zero) = self.take_moving(count, step, moved)?;
        if count >= HUGE_FROM && sys::now_ms() >= self.lock().huge_after {
            // SAFETY: the run is new, so its content is not needed.
            unsafe {
                if is_zero {
                    self.want_huge(run, count);
                } else {
                    // Replace small pages with huge ones once. The region then keeps the huge pages
                    // when the run is freed.
                    for part in (0..count / HUGE_SLICES).map(|part| run.add(part * HUGE_LEN)) {
                        if !self.is_huge(part, HUGE_LEN) && self.purge(part, HUGE_LEN) {
                            self.want_huge(part, HUGE_SLICES);
                        }
                    }
                }
            }
        }
        self.tag_run(run, count);
        if !is_zero && count * SLICE - size >= SLICE / 4 {
            let last = (run.addr() - self.base().addr()) / SLICE + count - 1;
            let mut state = self.lock();
            set(&mut state.tails, last, 1);
            // SAFETY: the slices of a run have no page, so this metadata is unused.
            unsafe { self.tail_of(last).write(size - (count - 1) * SLICE) };
        }
        Some((run, is_zero))
    }

    /// Requests huge pages for the parts of a run that they fit into.
    ///
    /// # Safety
    ///
    /// The run belongs to the caller and was not written to yet.
    pub(super) unsafe fn want_huge(&self, at: *mut u8, count: usize) {
        let (from, len) = whole_parts(at, count);
        if len > 0 {
            // SAFETY: the range is inside of the run.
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

    /// Moves the memory of one run to another without copying it. Returns `false` and changes
    /// nothing if the kernel does not support this.
    ///
    /// # Safety
    ///
    /// Both runs belong to the caller, and `to` was not written to yet.
    pub(crate) unsafe fn move_pages(&self, from: *mut u8, to: *mut u8, count: usize) -> bool {
        let len = count * SLICE;
        // SAFETY: the caller owns both runs.
        if !unsafe { sys::move_pages(from, to, len) } {
            return false;
        }
        if self.is_huge(from, len) {
            self.mark_huge(to, len, true);
            // SAFETY: the caller owns the run.
            unsafe { sys::only_small_pages(from, len) };
        } else {
            // The huge pages at both ends can contain slices of others, so their bits stay as they
            // are.
            let (inner, len) = whole_parts(to, count);
            self.mark_huge(inner, len, false);
        }
        true
    }

    /// Whether any part of the range may be on a huge page.
    pub(crate) fn is_huge(&self, at: *mut u8, len: usize) -> bool {
        self.parts(at, len)
            .any(|part| self.huge[part / 64].load(Ordering::Relaxed) >> (part % 64) & 1 == 1)
    }

    /// Splits the huge pages that overlap with a range.
    ///
    /// # Safety
    ///
    /// The content of the range is not needed any more.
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
                // SAFETY: `split_huge` only gets the part of the huge page that is inside of the
                // range. `only_small_pages` keeps the content.
                unsafe {
                    sys::split_huge(at.with_addr(first), end - first);
                    sys::only_small_pages(at.with_addr(start), HUGE_LEN);
                }
            }
        }
    }

    /// Returns memory to the kernel. Returns `false` if that failed, and the memory then keeps its
    /// content.
    ///
    /// # Safety
    ///
    /// The range is part of the region, and its content is not needed any more.
    pub(crate) unsafe fn purge(&self, at: *mut u8, len: usize) -> bool {
        // SAFETY: the caller guarantees that the content is not needed.
        unsafe {
            self.split(at, len);
            sys::purge(at, len)
        }
    }
}
