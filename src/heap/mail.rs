use super::*;

// So a thread that goes quiet does not hold back much.
const BOX_BYTES: usize = 16 * 1024;

// So few at first that no allocation takes long, then one more each time, and twice as many for who is
// behind: they would go on with blocks that left the cache long ago.
const AT_A_TIME: usize = 2;
const BEHIND: usize = 8;

// Puts a block in the box for the heap it belongs to.
// Caller: `heap` is this thread's or a spare one, and nobody else knows of the block.
#[inline(always)]
pub(super) unsafe fn post(heap: *mut Heap, to: *mut Heap, block: *mut u8, size: usize) {
    // SAFETY: the caller's. A message belongs to who fills it.
    unsafe {
        let out = (&raw mut (*heap).boxes)
            .cast::<Outbox>()
            .add(to.addr() / HEAP_LEN % BOXES);
        if ((*out).to != to || (*out).place.is_null()) && !open_box(heap, out, to) {
            // On its own, as there is no memory for a message.
            return send(to, block.addr() | ALONE, block.cast());
        }
        let next = (*out).place.add(1);
        (*out).place.write(block);
        (*out).place = next;
        (*out).held += size;
        // A message starts at a multiple of its size and ends with its last place.
        if next.addr() % MESSAGE == 0 || (*out).held >= BOX_BYTES {
            send_box(out);
        }
    }
}

// Caller: as for `post`, and `out` is of `heap`.
#[cold]
unsafe fn open_box(heap: *mut Heap, out: *mut Outbox, to: *mut Heap) -> bool {
    // SAFETY: the caller's.
    unsafe {
        send_box(out);
        let message = empty_message(heap);
        if message.is_null() {
            return false;
        }
        (*out).to = to;
        (*out).place = (&raw mut (*message).blocks).cast();
        true
    }
}

// Caller: `heap` is this thread's or a spare one.
unsafe fn empty_message(heap: *mut Heap) -> *mut Message {
    // SAFETY: the caller's. A block of this class is large enough.
    unsafe {
        let stack = &mut (*heap).stacks[MESSAGES];
        let message = stack.top.read();
        if !message.is_null() {
            stack.top = stack.top.sub(1);
            message.cast::<Message>()
        } else if let Some(pile) = take_pile() {
            let count = checked_count(pile);
            stack
                .top
                .add(1)
                .copy_from_nonoverlapping((*pile).blocks.as_ptr(), count);
            stack.top = stack.top.add(count);
            pile
        } else {
            from_pages(heap, MESSAGES).cast()
        }
    }
}

// Caller: `message` was sent to this thread, or is a pile.
unsafe fn checked_count(message: *mut Message) -> usize {
    // SAFETY: the caller's.
    let count = unsafe { (*message).count };
    if count > PLACES {
        sys::broken();
    }
    count
}

// Not sent home but kept, or put on a pile for all threads: an owner that sleeps would hold them for good.
// Caller: `heap` is this thread's or a spare one, and nobody else knows of the message.
unsafe fn keep(heap: *mut Heap, message: *mut Message) {
    // SAFETY: the caller's. A stack of this class has at least so many places.
    unsafe {
        let stack = &mut (*heap).stacks[MESSAGES];
        if stack.top == stack.full {
            stack.top = stack.top.sub(PLACES);
            let blocks = (&raw mut (*message).blocks).cast::<*mut u8>();
            blocks.copy_from_nonoverlapping(stack.top.add(1), PLACES);
            (*message).count = PLACES;
            let _held = REGION.hold();
            let there = REGION.piles.load(Ordering::Relaxed);
            (*message).next = there ^ KEY.load(Ordering::Relaxed);
            REGION.piles.store(message.addr(), Ordering::Relaxed);
        } else {
            stack.top = stack.top.add(1);
            stack.top.write(message.cast());
        }
    }
}

const _: () = assert!(limit(MESSAGES) >= PLACES);

fn take_pile() -> Option<*mut Message> {
    if REGION.piles.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let _held = REGION.hold();
    let there = REGION.piles.load(Ordering::Relaxed);
    if there == 0 {
        return None;
    }
    let pile = REGION.checked(there).cast::<Message>();
    // SAFETY: what is in the chain belongs to who holds the lock.
    let next = unsafe { (*pile).next } ^ KEY.load(Ordering::Relaxed);
    REGION.piles.store(next, Ordering::Relaxed);
    Some(pile)
}

// Sends empty messages home, so their pages can go back.
// Caller: `heap` is this thread's or a spare one, and nobody else knows of these.
pub(super) unsafe fn part_with(heap: *mut Heap, messages: &[*mut u8]) {
    for message in messages {
        // SAFETY: the caller's.
        unsafe {
            let owner = owner_of(*message).0;
            if owner == heap {
                give(heap, MESSAGES, &[*message]);
            } else {
                post(heap, owner, *message, MESSAGE);
            }
        }
    }
}

// Caller: `heap` is this thread's.
pub(super) unsafe fn clear_piles(heap: *mut Heap) {
    while let Some(pile) = take_pile() {
        // SAFETY: the caller's, and the pile is ours now.
        unsafe {
            let count = checked_count(pile);
            let blocks = (*pile).blocks;
            part_with(heap, &blocks[..count]);
            part_with(heap, &[pile.cast()]);
        }
    }
}

// Caller: `out` is of a heap that is this thread's or a spare one.
unsafe fn send_box(out: *mut Outbox) {
    // SAFETY: the caller's. The place is in the message, or right behind it.
    unsafe {
        let place = std::mem::replace(&mut (*out).place, null_mut());
        (*out).held = 0;
        if !place.is_null() {
            let message = place
                .sub(1)
                .map_addr(|at| at & !(MESSAGE - 1))
                .cast::<Message>();
            (*message).count = place.offset_from_unsigned((&raw mut (*message).blocks).cast());
            send((*out).to, message.addr(), message.cast());
        }
    }
}

pub(super) unsafe fn send_all(heap: *mut Heap) {
    for out in 0..BOXES {
        // SAFETY: the caller's.
        unsafe { send_box(&raw mut (*heap).boxes[out]) };
    }
}

// Caller: gives up what is at `link`, which begins with room for the next address.
pub(super) unsafe fn send(to: *mut Heap, link: usize, next: *mut usize) {
    // SAFETY: the caller's. A heap is never unmapped.
    unsafe {
        let mut there = (*to).inbox.load(Ordering::Relaxed);
        loop {
            next.write(there ^ KEY.load(Ordering::Relaxed));
            match (*to).inbox.compare_exchange_weak(
                there,
                link,
                Ordering::Release,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(now) => there = now,
            }
        }
    }
}

// Caller: `heap` is this thread's or a spare one.
pub(super) unsafe fn has_mail(heap: *mut Heap) -> bool {
    // SAFETY: the caller's.
    unsafe { (*heap).unread != 0 || (*heap).inbox.load(Ordering::Relaxed) != 0 }
}

// Caller: `heap` is this thread's or a spare one.
pub(super) unsafe fn read_all(heap: *mut Heap) {
    // SAFETY: the caller's.
    unsafe {
        while has_mail(heap) {
            read_some(heap);
        }
    }
}

// All of a message at once, as each line of it has to come from the cache of another core.
#[inline(always)]
fn fetch(link: usize) {
    if link & ALONE == 0 {
        for line in 0..size_of::<Message>() / 64 {
            sys::fetch(link.wrapping_add(line * 64));
        }
    }
}

// Takes in what other threads freed, a few messages at a time.
// Caller: `heap` is this thread's or a spare one.
pub(super) unsafe fn read_some(heap: *mut Heap) {
    // SAFETY: the caller's. What is in the chain belongs to who took the chain.
    unsafe {
        let mut link = std::mem::take(&mut (*heap).unread);
        if link == 0 {
            link = (*heap).inbox.swap(0, Ordering::Acquire);
        }
        fetch(link);
        for _ in 0..(*heap).at_a_time.max(AT_A_TIME) {
            if link == 0 {
                (*heap).at_a_time = 0;
                return;
            }
            let at = REGION.checked(link & !ALONE);
            let next = at.cast::<usize>().read() ^ KEY.load(Ordering::Relaxed);
            fetch(next);
            if link & ALONE != 0 {
                take_home(heap, &[at]);
            } else {
                let message = at.cast::<Message>();
                let count = checked_count(message);
                take_home(heap, &(&(*message).blocks)[..count]);
                keep(heap, message);
            }
            link = next;
        }
        (*heap).unread = link;
        let last = (*heap).at_a_time.max(AT_A_TIME);
        (*heap).at_a_time = if last < BEHIND { last + 1 } else { last * 2 };
    }
}

// Caller: these were sent to `heap`, which is this thread's or a spare one.
unsafe fn take_home(heap: *mut Heap, all: &[*mut u8]) {
    for block in all {
        let block = REGION.checked(block.addr());
        // SAFETY: the caller's, and an address of the region.
        unsafe {
            let (owner, class) = owner_of(block);
            if owner != heap {
                sys::broken();
            }
            // Their stack also has messages of others, which must not go to the pages of this heap.
            if class == MESSAGES {
                keep(heap, block.cast());
                continue;
            }
            let stack = &raw mut (*heap).stacks[class];
            if (*stack).top == (*stack).full && !grow(heap, class) {
                spill(heap, class);
            }
            (*stack).top = (*stack).top.add(1);
            (*stack).top.write(block);
        }
    }
}
