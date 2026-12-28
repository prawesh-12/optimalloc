use super::*;

// An outbox is sent when it holds this much, so that a thread that stops freeing does not keep much
// memory of others.
const OUTBOX_BYTES: usize = 16 * 1024;

// How many messages one call processes. It starts low, so that no single allocation takes long, and
// goes up by one per call. From `DOUBLING_FROM` on it doubles, so that a thread that has fallen
// behind catches up.
const MIN_BATCH: usize = 2;
const DOUBLING_FROM: usize = 8;

/// Adds a block to the outbox for the heap that owns it.
///
/// # Safety
///
/// Only the caller uses `heap`. `to` owns `block`, which is not used again.
#[inline(always)]
pub(super) unsafe fn queue_remote(heap: *mut Heap, to: *mut Heap, block: *mut u8, size: usize) {
    // SAFETY: `place` points into a message that this outbox owns, and is not past its last slot.
    unsafe {
        let out = (&raw mut (*heap).outboxes)
            .cast::<Outbox>()
            .add(to.addr() / HEAP_LEN % OUTBOXES);
        if ((*out).to != to || (*out).place.is_null()) && !open_outbox(heap, out, to) {
            // There is no memory for a message, so send the block by itself.
            return send(to, block.addr() | SINGLE, block.cast());
        }
        let next = (*out).place.add(1);
        (*out).place.write(block);
        (*out).place = next;
        (*out).held += size;
        // Messages are aligned to their size, so an aligned address means that the last slot was
        // filled.
        if next.addr() % MESSAGE_SIZE == 0 || (*out).held >= OUTBOX_BYTES {
            flush_outbox(out);
        }
    }
}

/// # Safety
///
/// Only the caller uses `heap`, and `out` is one of its outboxes.
#[cold]
unsafe fn open_outbox(heap: *mut Heap, out: *mut Outbox, to: *mut Heap) -> bool {
    // SAFETY: the message is new and belongs to this heap until it is sent.
    unsafe {
        flush_outbox(out);
        let message = empty_message(heap);
        if message.is_null() {
            return false;
        }
        (*out).to = to;
        (*out).place = (&raw mut (*message).blocks).cast();
        true
    }
}

/// Returns an unused message, or null when there is no memory.
///
/// # Safety
///
/// Only the caller uses `heap`.
unsafe fn empty_message(heap: *mut Heap) -> *mut Message {
    // SAFETY: a block of `MESSAGE_CLASS` has the size of a `Message`. The stack is empty when a
    // pooled message is unpacked, and has at least `MESSAGE_SLOTS` slots.
    unsafe {
        let stack = &mut (*heap).stacks[MESSAGE_CLASS];
        let message = stack.top.read();
        if !message.is_null() {
            stack.top = stack.top.sub(1);
            message.cast::<Message>()
        } else if let Some(pooled) = take_pooled() {
            let count = checked_count(pooled);
            stack
                .top
                .add(1)
                .copy_from_nonoverlapping((*pooled).blocks.as_ptr(), count);
            stack.top = stack.top.add(count);
            pooled
        } else {
            from_pages(heap, MESSAGE_CLASS).cast()
        }
    }
}

/// # Safety
///
/// `message` belongs to the caller.
unsafe fn checked_count(message: *mut Message) -> usize {
    // SAFETY: the caller guarantees that `message` is valid.
    let count = unsafe { (*message).count };
    if count > MESSAGE_SLOTS {
        sys::abort_corrupted();
    }
    count
}

/// Keeps an empty message for later use. When the stack is full, its messages move to a pool that
/// all threads share. They do not go back to their owner, which might be idle and never use them.
///
/// # Safety
///
/// Only the caller uses `heap`, and `message` belongs to the caller.
unsafe fn cache_message(heap: *mut Heap, message: *mut Message) {
    // SAFETY: when the stack is full, it holds at least `MESSAGE_SLOTS` messages, and as many fit
    // into this one.
    unsafe {
        let stack = &mut (*heap).stacks[MESSAGE_CLASS];
        if stack.top == stack.full {
            stack.top = stack.top.sub(MESSAGE_SLOTS);
            let blocks = (&raw mut (*message).blocks).cast::<*mut u8>();
            blocks.copy_from_nonoverlapping(stack.top.add(1), MESSAGE_SLOTS);
            (*message).count = MESSAGE_SLOTS;
            let _guard = REGION.lock();
            let head = REGION.message_pool.load(Ordering::Relaxed);
            (*message).next = head ^ KEY.load(Ordering::Relaxed);
            REGION.message_pool.store(message.addr(), Ordering::Relaxed);
        } else {
            stack.top = stack.top.add(1);
            stack.top.write(message.cast());
        }
    }
}

const _: () = assert!(limit(MESSAGE_CLASS) >= MESSAGE_SLOTS);

fn take_pooled() -> Option<*mut Message> {
    if REGION.message_pool.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let _guard = REGION.lock();
    let head = REGION.message_pool.load(Ordering::Relaxed);
    if head == 0 {
        return None;
    }
    let pooled = REGION.checked_ptr(head).cast::<Message>();
    // SAFETY: the lock protects the pool, and `checked_ptr` has verified the address.
    let next = unsafe { (*pooled).next } ^ KEY.load(Ordering::Relaxed);
    REGION.message_pool.store(next, Ordering::Relaxed);
    Some(pooled)
}

/// Sends empty messages back to the heaps that own them, so that their pages can be released.
///
/// # Safety
///
/// Only the caller uses `heap`, and the messages belong to the caller.
pub(super) unsafe fn return_messages(heap: *mut Heap, messages: &[*mut u8]) {
    for message in messages {
        // SAFETY: a message is a block of a page, so it has an owner.
        unsafe {
            let owner = owner_of(*message).0;
            if owner == heap {
                return_blocks(heap, MESSAGE_CLASS, &[*message]);
            } else {
                queue_remote(heap, owner, *message, MESSAGE_SIZE);
            }
        }
    }
}

/// # Safety
///
/// `heap` is the heap of this thread.
pub(super) unsafe fn drain_message_pool(heap: *mut Heap) {
    while let Some(pooled) = take_pooled() {
        // SAFETY: `take_pooled` has removed the message from the pool, so it belongs to this
        // thread.
        unsafe {
            let count = checked_count(pooled);
            let blocks = (*pooled).blocks;
            return_messages(heap, &blocks[..count]);
            return_messages(heap, &[pooled.cast()]);
        }
    }
}

/// Sends the current message of an outbox, if there is one.
///
/// # Safety
///
/// Only the caller uses the heap that `out` belongs to.
unsafe fn flush_outbox(out: *mut Outbox) {
    // SAFETY: at least one slot is filled, so the slot before `place` is inside of the message.
    unsafe {
        let place = std::mem::replace(&mut (*out).place, null_mut());
        (*out).held = 0;
        if !place.is_null() {
            let message = place
                .sub(1)
                .map_addr(|at| at & !(MESSAGE_SIZE - 1))
                .cast::<Message>();
            (*message).count = place.offset_from_unsigned((&raw mut (*message).blocks).cast());
            send((*out).to, message.addr(), message.cast());
        }
    }
}

/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn flush_outboxes(heap: *mut Heap) {
    for out in 0..OUTBOXES {
        // SAFETY: only the caller uses `heap`.
        unsafe { flush_outbox(&raw mut (*heap).outboxes[out]) };
    }
}

/// Pushes a message or a single block to the inbox of `to`.
///
/// # Safety
///
/// `to` is a heap. `next` points to the first word of the message or block, which belongs to the
/// caller and is not used again.
pub(super) unsafe fn send(to: *mut Heap, link: usize, next: *mut usize) {
    // SAFETY: heaps are never unmapped. The link is written before the exchange makes it visible to
    // the owner.
    unsafe {
        let mut head = (*to).inbox.load(Ordering::Relaxed);
        loop {
            next.write(head ^ KEY.load(Ordering::Relaxed));
            match (*to).inbox.compare_exchange_weak(
                head,
                link,
                Ordering::Release,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(now) => head = now,
            }
        }
    }
}

/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn has_remote_frees(heap: *mut Heap) -> bool {
    // SAFETY: only the caller uses `heap`, apart from the inbox, which is atomic.
    unsafe { (*heap).pending != 0 || (*heap).inbox.load(Ordering::Relaxed) != 0 }
}

/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn drain_inbox(heap: *mut Heap) {
    // SAFETY: only the caller uses `heap`.
    unsafe {
        while has_remote_frees(heap) {
            drain_some(heap);
        }
    }
}

/// Prefetches a whole message. Another thread wrote it, so every line of it is a cache miss.
#[inline(always)]
fn prefetch_message(link: usize) {
    if link & SINGLE == 0 {
        for line in 0..size_of::<Message>() / 64 {
            sys::prefetch(link.wrapping_add(line * 64));
        }
    }
}

/// Processes a batch of messages from other threads.
///
/// # Safety
///
/// Only the caller uses `heap`.
pub(super) unsafe fn drain_some(heap: *mut Heap) {
    // SAFETY: the swap took the whole list, so its messages belong to this thread. `Acquire` pairs
    // with the `Release` in `send`.
    unsafe {
        let mut link = std::mem::take(&mut (*heap).pending);
        if link == 0 {
            link = (*heap).inbox.swap(0, Ordering::Acquire);
        }
        prefetch_message(link);
        for _ in 0..(*heap).batch.max(MIN_BATCH) {
            if link == 0 {
                (*heap).batch = 0;
                return;
            }
            let at = REGION.checked_ptr(link & !SINGLE);
            let next = at.cast::<usize>().read() ^ KEY.load(Ordering::Relaxed);
            prefetch_message(next);
            if link & SINGLE != 0 {
                accept_blocks(heap, &[at]);
            } else {
                let message = at.cast::<Message>();
                let count = checked_count(message);
                accept_blocks(heap, &(&(*message).blocks)[..count]);
                cache_message(heap, message);
            }
            link = next;
        }
        (*heap).pending = link;
        let last = (*heap).batch.max(MIN_BATCH);
        (*heap).batch = if last < DOUBLING_FROM {
            last + 1
        } else {
            last * 2
        };
    }
}

/// Pushes blocks that other threads have freed to the stacks of their owner.
///
/// # Safety
///
/// Only the caller uses `heap`. The blocks were sent to it and are not used again.
unsafe fn accept_blocks(heap: *mut Heap, all: &[*mut u8]) {
    for block in all {
        let block = REGION.checked_ptr(block.addr());
        // SAFETY: `checked_ptr` has verified that the address is in the region. The stack has room
        // after `grow` or `flush_half`.
        unsafe {
            let (owner, class) = owner_of(block);
            if owner != heap {
                sys::abort_corrupted();
            }
            // A stack of messages also holds messages that other heaps own, and `flush_half` must
            // not return those to the pages of this heap.
            if class == MESSAGE_CLASS {
                cache_message(heap, block.cast());
                continue;
            }
            let stack = &raw mut (*heap).stacks[class];
            if (*stack).top == (*stack).full && !grow(heap, class) {
                flush_half(heap, class);
            }
            (*stack).top = (*stack).top.add(1);
            (*stack).top.write(block);
        }
    }
}
