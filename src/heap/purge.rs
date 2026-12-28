use super::*;

// `purge_all_holes` stops after this time, so that it does not block the caller for long. The next
// call continues.
const MAX_PURGE_MS: u64 = 8;

// The time limit for `drain_unused_heaps`, and the number of messages between two looks at the clock.
const MAX_DRAIN_US: u64 = 500;
const DRAIN_BATCH: usize = 64;

/// Returns everything that a heap has cached: remote frees, runs, the blocks in its stacks, empty
/// pages and reserved slices.
///
/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn flush_heap(heap: *mut Heap) {
    // SAFETY: only the caller uses `heap`, and all of the blocks and pages in it belong to it.
    unsafe {
        drain_inbox(heap);
        release_runs(heap);
        for class in 0..CLASSES {
            while count(heap, class) > 0 {
                let some = count(heap, class).min(STACK_SLOTS / 2);
                let top = (*heap).stacks[class].top.sub(some);
                (*heap).stacks[class].top = top;
                let mut old = [null_mut::<u8>(); STACK_SLOTS / 2];
                old.as_mut_ptr().copy_from_nonoverlapping(top.add(1), some);
                if class == MESSAGE_CLASS {
                    return_messages(heap, &old[..some]);
                } else {
                    return_blocks(heap, class, &old[..some]);
                }
            }
            shrink(heap, class);
        }
        flush_outboxes(heap);
        let mut empty: *mut Page = null_mut();
        for class in 0..CLASSES {
            let mut page = (*heap).pages[class];
            while !page.is_null() {
                let next = (*page).next;
                if (*page).used == 0 {
                    (*heap).held -= slices(class);
                    unlist(heap, page);
                    (*page).next = empty;
                    empty = page;
                }
                page = next;
            }
        }
        REGION.release_pages(empty);
        for reserves in &mut (*heap).reserves {
            if reserves.left > 0 {
                REGION.release(reserves.at, reserves.left, reserves.is_zero);
                reserves.left = 0;
            }
        }
        (*heap).grown_bytes = 0;
        (*heap).taken = 0;
    }
}

/// Purges the holes in all pages of a heap. Returns `false` if it ran out of time.
///
/// # Safety
///
/// Only the caller uses `heap`.
unsafe fn purge_heap(heap: *mut Heap, until: u64) -> bool {
    let mut holes = Holes::new();
    for class in 0..CLASSES {
        if sys::now_ms() >= until {
            return false;
        }
        // SAFETY: the pages in the lists of a heap belong to it.
        unsafe {
            let mut page = (*heap).pages[class];
            while !page.is_null() {
                purge_holes(page, &mut holes);
                page = (*page).next;
            }
        }
    }
    true
}

pub(crate) fn flush_thread_heap() {
    let heap = THREAD_HEAP.get();
    if heap != empty_heap() {
        // SAFETY: `heap` is the heap of this thread.
        unsafe {
            drain_message_pool(heap);
            flush_heap(heap);
        }
    }
}

/// Purges the holes in the pages of this thread, and in the heaps of threads that have exited.
/// Other threads may have freed blocks in those since. Returns `false` if there is more to do.
pub(crate) fn purge_all_holes() -> bool {
    let until = sys::now_ms() + MAX_PURGE_MS;
    let mine = THREAD_HEAP.get();
    // SAFETY: `mine` is the heap of this thread.
    let mut is_done = mine == empty_heap() || unsafe { purge_heap(mine, until) };
    let mut heap = REGION.take_spares();
    while !heap.is_null() {
        // SAFETY: `take_spares` has removed the heap from the lists, so nobody else uses it.
        let next = unsafe {
            flush_heap(heap);
            is_done &= purge_heap(heap, until);
            (*heap).next
        };
        REGION.add_spare(heap);
        heap = next;
    }
    is_done
}

/// Takes back the blocks that were sent to heaps of threads that have exited, so that their pages can
/// be released. Returns `false` if there is more to do.
pub(crate) fn drain_unused_heaps() -> bool {
    let until = sys::now_us() + MAX_DRAIN_US;
    loop {
        let heap = REGION.take_spare_with_frees();
        if heap.is_null() {
            return true;
        }
        // SAFETY: the heap was removed from the lists, so nobody else uses it.
        unsafe {
            while has_remote_frees(heap) {
                if sys::now_us() >= until {
                    REGION.add_spare(heap);
                    return false;
                }
                (*heap).batch = DRAIN_BATCH;
                drain_some(heap);
            }
            retire(heap);
        }
    }
}

/// Makes a heap available to new threads. A few heaps keep their pages, so that new threads start
/// faster.
///
/// # Safety
///
/// Only the caller uses `heap`, and does not use it again.
pub(super) unsafe fn retire(heap: *mut Heap) {
    if !REGION.add_warm(heap) {
        // SAFETY: only the caller uses `heap`.
        unsafe { flush_heap(heap) };
        REGION.add_spare(heap);
    }
}
