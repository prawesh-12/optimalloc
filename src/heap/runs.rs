use super::*;
use crate::region::LARGE_BITMAP_BELOW;

// A heap that has taken fewer than `YOUNG_SLICES` slices takes `RESERVED_SLICES` at a time.
const RESERVED_SLICES: usize = 8;
const YOUNG_SLICES: usize = 48;
// In slices, so 4 MiB. A heap with this much memory in full pages gets huge pages. A smaller one
// would leave most of a huge page unused.
const HUGE_FROM_FULL: usize = 64;

/// Takes the memory for a new page.
///
/// # Safety
///
/// `heap` is the heap of this thread.
pub(super) unsafe fn take_slices(heap: *mut Heap, class: usize) -> Option<*mut u8> {
    // SAFETY: only this thread uses the reserves of its heap.
    unsafe {
        let take = if (*heap).full < HUGE_FROM_FULL {
            Region::take
        } else {
            Region::take_for_pages
        };
        let count = slices(class);
        if count > 1 {
            return take(&REGION, count, count).map(|(run, _)| run);
        }
        let reserves = &raw mut (*heap).reserves[usize::from(size(class) < LARGE_BITMAP_BELOW)];
        if (*reserves).left == 0 {
            let many = if (*heap).taken < YOUNG_SLICES {
                RESERVED_SLICES
            } else {
                1
            };
            let ((at, is_zero), left) = match take(&REGION, many, 1) {
                Some(run) => (run, many),
                None => (take(&REGION, 1, 1)?, 1),
            };
            *reserves = Reserve { at, left, is_zero };
            (*heap).taken += left;
        }
        let slice = (*reserves).at;
        (*reserves).at = slice.add(SLICE);
        (*reserves).left -= 1;
        Some(slice)
    }
}

/// Returns the cached run of this length, or a null one.
#[inline(always)]
pub(crate) fn take_run(count: usize) -> Run {
    let heap = THREAD_HEAP.get();
    let none = Run {
        at: null_mut(),
        size: 0,
    };
    if count > CACHED_SLICES {
        return none;
    }
    // SAFETY: `heap` is the heap of this thread or `EMPTY_HEAP`, which has no cached runs and is
    // not written to.
    unsafe {
        let run = (*heap).runs[count];
        if !run.at.is_null() {
            (*heap).runs[count] = none;
            (*heap).runs_held -= count;
        }
        run
    }
}

/// # Safety
///
/// `run` is a run of `count` slices that is not used again.
#[inline(always)]
pub(crate) unsafe fn free_run(run: Run, count: usize) {
    let heap = THREAD_HEAP.get();
    // SAFETY: `heap` is the heap of this thread or `EMPTY_HEAP`. The latter counts as full, so the
    // run goes to the region.
    unsafe {
        if count <= CACHED_SLICES
            && (*heap).runs[count].at.is_null()
            && (*heap).runs_held + count <= CACHED_SLICES
        {
            (*heap).runs[count] = run;
            (*heap).runs_held += count;
            return;
        }
        if count <= CACHED_SLICES && heap != empty_heap() {
            if (*heap).runs[count].at == run.at {
                sys::abort_corrupted();
            }
            release_runs(heap);
            if (*heap).runs_held + count <= CACHED_SLICES {
                (*heap).runs[count] = run;
                (*heap).runs_held += count;
                return;
            }
        }
        REGION.release(run.at, count, false);
    }
}

/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn release_runs(heap: *mut Heap) {
    for count in 1..=CACHED_SLICES {
        // SAFETY: a cached run is not in use.
        unsafe {
            let run = std::mem::replace(
                &mut (*heap).runs[count],
                Run {
                    at: null_mut(),
                    size: 0,
                },
            );
            if !run.at.is_null() {
                REGION.release(run.at, count, false);
            }
        }
    }
    // SAFETY: only the caller uses `heap`.
    unsafe { (*heap).runs_held = 0 };
}
