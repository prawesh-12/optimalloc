use super::*;
use crate::region::MANY_BELOW;

// How many slices a heap takes ahead, and until it has had so many.
const AHEAD: usize = 8;
const YOUNG: usize = 48;
// From 4 MiB of full pages on a heap gets huge ones. The rest of one would lie there for who fills none.
const LARGE: usize = 64;

// Caller: `heap` is this thread's.
pub(super) unsafe fn more(heap: *mut Heap, class: usize) -> Option<*mut u8> {
    // SAFETY: the caller's.
    unsafe {
        let take = if (*heap).full < LARGE {
            Region::take
        } else {
            Region::take_for_pages
        };
        let count = slices(class);
        if count > 1 {
            return take(&REGION, count, count).map(|(run, _)| run);
        }
        let ahead = &raw mut (*heap).ahead[usize::from(size(class) < MANY_BELOW)];
        if (*ahead).left == 0 {
            let many = if (*heap).taken < YOUNG { AHEAD } else { 1 };
            let ((at, is_zero), left) = match take(&REGION, many, 1) {
                Some(run) => (run, many),
                None => (take(&REGION, 1, 1)?, 1),
            };
            *ahead = Ahead { at, left, is_zero };
            (*heap).taken += left;
        }
        let slice = (*ahead).at;
        (*ahead).at = slice.add(SLICE);
        (*ahead).left -= 1;
        Some(slice)
    }
}

// The run of so many slices that this thread freed last, or a null one.
#[inline(always)]
pub(crate) fn take_run(count: usize) -> Run {
    let heap = MINE.get();
    let none = Run {
        at: null_mut(),
        size: 0,
    };
    if count > RUNS {
        return none;
    }
    // SAFETY: the heap of this thread, or `NOBODY`, which has none and is not written.
    unsafe {
        let run = (*heap).runs[count];
        if !run.at.is_null() {
            (*heap).runs[count] = none;
            (*heap).runs_held -= count;
        }
        run
    }
}

// Caller: has the whole run, which nobody uses any more.
#[inline(always)]
pub(crate) unsafe fn free_run(run: Run, count: usize) {
    let heap = MINE.get();
    // SAFETY: the heap of this thread, or `NOBODY`, which has no room.
    unsafe {
        if count <= RUNS && (*heap).runs[count].at.is_null() && (*heap).runs_held + count <= RUNS {
            (*heap).runs[count] = run;
            (*heap).runs_held += count;
            return;
        }
        if count <= RUNS && heap != nobody() {
            if (*heap).runs[count].at == run.at {
                sys::broken();
            }
            give_runs(heap);
            if (*heap).runs_held + count <= RUNS {
                (*heap).runs[count] = run;
                (*heap).runs_held += count;
                return;
            }
        }
        REGION.give(run.at, count, false);
    }
}

// Caller: `heap` is this thread's or a spare one.
pub(super) unsafe fn give_runs(heap: *mut Heap) {
    for count in 1..=RUNS {
        // SAFETY: the caller's.
        unsafe {
            let run = std::mem::replace(
                &mut (*heap).runs[count],
                Run {
                    at: null_mut(),
                    size: 0,
                },
            );
            if !run.at.is_null() {
                REGION.give(run.at, count, false);
            }
        }
    }
    // SAFETY: the caller's.
    unsafe { (*heap).runs_held = 0 };
}
