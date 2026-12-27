use super::*;

// A frame may be waiting, so `thin_all` stops after this. The next call goes on where it was.
const LONGEST_MS: u64 = 8;

// Caller: nobody else uses `heap`.
pub(super) unsafe fn tidy(heap: *mut Heap) {
    // SAFETY: the caller's.
    unsafe {
        read_all(heap);
        give_runs(heap);
        for class in 0..CLASSES {
            while count(heap, class) > 0 {
                let some = count(heap, class).min(SLOTS / 2);
                let top = (*heap).stacks[class].top.sub(some);
                (*heap).stacks[class].top = top;
                let mut old = [null_mut::<u8>(); SLOTS / 2];
                old.as_mut_ptr().copy_from_nonoverlapping(top.add(1), some);
                if class == MESSAGES {
                    part_with(heap, &old[..some]);
                } else {
                    give(heap, class, &old[..some]);
                }
            }
            shrink(heap, class);
        }
        send_all(heap);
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
        REGION.give_pages(empty);
        for ahead in &mut (*heap).ahead {
            if ahead.left > 0 {
                REGION.give(ahead.at, ahead.left, ahead.is_zero);
                ahead.left = 0;
            }
        }
        (*heap).grown = 0;
        (*heap).taken = 0;
    }
}

// `thin` for all pages of a heap. False when there was no time for all of them.
// Caller: nobody else uses `heap`.
unsafe fn thin_all(heap: *mut Heap, until: u64) -> bool {
    let mut holes = Holes::new();
    for class in 0..CLASSES {
        if sys::now_ms() >= until {
            return false;
        }
        // SAFETY: the caller's.
        unsafe {
            let mut page = (*heap).pages[class];
            while !page.is_null() {
                thin(page, &mut holes);
                page = (*page).next;
            }
        }
    }
    true
}

pub(crate) fn tidy_mine() {
    let heap = MINE.get();
    if heap != nobody() {
        // SAFETY: the heap of this thread.
        unsafe {
            clear_piles(heap);
            tidy(heap);
        }
    }
}

// The holes in the pages of this thread, and all of the heaps of threads that ended, in which others
// may have freed something since. False when there is more to do.
pub(crate) fn thin_out() -> bool {
    let until = sys::now_ms() + LONGEST_MS;
    let mine = MINE.get();
    // SAFETY: the heap of this thread.
    let mut is_done = mine == nobody() || unsafe { thin_all(mine, until) };
    let mut heap = REGION.take_spares();
    while !heap.is_null() {
        // SAFETY: taken out of the list, so nobody else has it.
        let next = unsafe {
            tidy(heap);
            is_done &= thin_all(heap, until);
            (*heap).next
        };
        REGION.add_spare(heap);
        heap = next;
    }
    is_done
}
