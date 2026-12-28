use super::*;
use crate::heap::{HEAP_LEN, OUTBOXES};

// How many heaps of exited threads keep their pages.
const WARM: usize = 8;

impl Region {
    /// Maps a new heap. Returns null if there is no memory.
    ///
    /// Heaps are allocated in groups with consecutive addresses, because `queue_remote` selects an
    /// outbox by the address of the heap. Two heaps that share an outbox would flush each other's
    /// blocks one at a time.
    pub(crate) fn new_heap(&self) -> *mut Heap {
        let mut state = self.lock();
        if state.heaps_left == 0 {
            let access = libc::PROT_READ | libc::PROT_WRITE;
            let row = sys::map(OUTBOXES * HEAP_LEN, access);
            if row.is_null() {
                return sys::map(HEAP_LEN, access).cast();
            }
            state.heaps = row;
            state.heaps_left = OUTBOXES;
        }
        let heap = state.heaps;
        state.heaps = heap.wrapping_add(HEAP_LEN);
        state.heaps_left -= 1;
        heap.cast()
    }

    pub(crate) fn add_spare(&self, heap: *mut Heap) {
        let mut state = self.lock();
        // SAFETY: the thread of this heap has exited, and the lock is held.
        unsafe { heap::set_next_heap(heap, state.spare) };
        state.spare = heap;
    }

    /// Keeps a heap together with its pages. Returns `false` if there are enough of those.
    pub(crate) fn add_warm(&self, heap: *mut Heap) -> bool {
        let mut state = self.lock();
        if state.warms == WARM {
            return false;
        }
        // SAFETY: the thread of this heap has exited, and the lock is held.
        unsafe { heap::set_next_heap(heap, state.warm) };
        state.warm = heap;
        state.warms += 1;
        true
    }

    pub(crate) fn take_spare(&self) -> *mut Heap {
        let mut state = self.lock();
        let (warm, spare) = (state.warm, state.spare);
        // SAFETY: the heaps in both lists belong to no thread, and the lock is held.
        unsafe {
            if !warm.is_null() {
                state.warm = heap::next_heap(warm);
                state.warms -= 1;
                return warm;
            }
            if !spare.is_null() {
                state.spare = heap::next_heap(spare);
            }
        }
        spare
    }

    /// Removes one unused heap to which other threads have sent blocks. Returns null if there is none.
    pub(crate) fn take_spare_with_frees(&self) -> *mut Heap {
        let mut state = self.lock();
        for is_warm in [true, false] {
            let mut before: *mut Heap = null_mut();
            let mut heap = if is_warm { state.warm } else { state.spare };
            while !heap.is_null() {
                // SAFETY: the heaps in both lists belong to no thread, and the lock is held.
                unsafe {
                    let next = heap::next_heap(heap);
                    if !heap::has_remote_frees(heap) {
                        (before, heap) = (heap, next);
                        continue;
                    }
                    if !before.is_null() {
                        heap::set_next_heap(before, next);
                    } else if is_warm {
                        state.warm = next;
                    } else {
                        state.spare = next;
                    }
                }
                state.warms -= usize::from(is_warm);
                return heap;
            }
        }
        null_mut()
    }

    /// Removes all unused heaps from the lists and returns them as one list.
    pub(crate) fn take_spares(&self) -> *mut Heap {
        let mut state = self.lock();
        while !state.warm.is_null() {
            let heap = state.warm;
            // SAFETY: the heaps in both lists belong to no thread, and the lock is held.
            unsafe {
                state.warm = heap::next_heap(heap);
                heap::set_next_heap(heap, state.spare);
            }
            state.spare = heap;
        }
        state.warms = 0;
        std::mem::replace(&mut state.spare, null_mut())
    }

    /// Holds the lock during a fork. Otherwise, the child could get a lock that is held by a thread
    /// that does not exist there.
    pub(crate) fn before_fork(&self) {
        self.lock.lock();
    }

    pub(crate) fn after_fork_parent(&self) {
        self.lock.unlock();
    }

    /// The child also gets the lock in its locked state. If another thread was purging, that thread
    /// does not exist in the child.
    pub(crate) fn after_fork_child(&self) {
        // SAFETY: `before_fork` took the lock.
        unsafe { (*self.state.get()).is_purging = false };
        self.lock.unlock();
    }
}
