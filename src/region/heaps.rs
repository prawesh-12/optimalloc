use super::*;
use crate::heap::{BOXES, HEAP_LEN};

// How many heaps of threads that ended keep their pages.
const WARM: usize = 8;

impl Region {
    // Null when the system has no room. They stand in a row, as `heap::post` picks a box by the place, and
    // two threads that share a box send each other's blocks off one at a time.
    pub(crate) fn new_heap(&self) -> *mut Heap {
        let mut held = self.hold();
        if held.heaps_left == 0 {
            let access = libc::PROT_READ | libc::PROT_WRITE;
            let row = sys::map(BOXES * HEAP_LEN, access);
            if row.is_null() {
                return sys::map(HEAP_LEN, access).cast();
            }
            held.heaps = row;
            held.heaps_left = BOXES;
        }
        let heap = held.heaps;
        held.heaps = heap.wrapping_add(HEAP_LEN);
        held.heaps_left -= 1;
        heap.cast()
    }

    pub(crate) fn add_spare(&self, heap: *mut Heap) {
        let mut held = self.hold();
        // SAFETY: the thread that had it is gone, so it belongs to who holds the lock.
        unsafe { heap::set_next_heap(heap, held.spare) };
        held.spare = heap;
    }

    // False when there are enough of them.
    pub(crate) fn add_warm(&self, heap: *mut Heap) -> bool {
        let mut held = self.hold();
        if held.warms == WARM {
            return false;
        }
        // SAFETY: as in `add_spare`.
        unsafe { heap::set_next_heap(heap, held.warm) };
        held.warm = heap;
        held.warms += 1;
        true
    }

    pub(crate) fn take_spare(&self) -> *mut Heap {
        let mut held = self.hold();
        let (warm, spare) = (held.warm, held.spare);
        // SAFETY: who is in one of the lists belongs to nobody else.
        unsafe {
            if !warm.is_null() {
                held.warm = heap::next_heap(warm);
                held.warms -= 1;
                return warm;
            }
            if !spare.is_null() {
                held.spare = heap::next_heap(spare);
            }
        }
        spare
    }

    // All of them at once, for who looks through them.
    pub(crate) fn take_spares(&self) -> *mut Heap {
        let mut held = self.hold();
        while !held.warm.is_null() {
            let heap = held.warm;
            // SAFETY: as in `take_spare`.
            unsafe {
                held.warm = heap::next_heap(heap);
                heap::set_next_heap(heap, held.spare);
            }
            held.spare = heap;
        }
        held.warms = 0;
        std::mem::replace(&mut held.spare, null_mut())
    }

    // Around a fork, or the child could start with a lock whose holder it does not have.
    pub(crate) fn before_fork(&self) {
        self.lock.lock();
    }

    pub(crate) fn after_fork(&self) {
        self.lock.unlock();
    }

    // The child holds the lock too. A thread that was giving memory back did not come along.
    pub(crate) fn begin_child(&self) {
        // SAFETY: the lock is held since before the fork.
        unsafe { (*self.slices.get()).is_giving = false };
        self.lock.unlock();
    }
}
