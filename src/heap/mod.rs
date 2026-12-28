//! The heap of a thread. For each size class it has a stack of free blocks, which is refilled from
//! the pages of the heap.
//!
//! The allocator does not write to free blocks, with one exception: a block that is sent to another
//! thread without a [`Message`] holds the link to the next one. This happens when there is no memory
//! for a message, or when the sending thread has already exited.

mod pages;
mod purge;
mod remote;
mod runs;

use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::bits::next_bit;
use crate::region::{Holes, REGION, Region};
use crate::size::{CLASSES, MESSAGE_CLASS, MESSAGE_SIZE, SLICE, color, index, size, slices};
use crate::sys;
pub(crate) use pages::next_empty;
use pages::{from_pages, purge_holes, return_blocks, unlist};
use purge::retire;
pub(crate) use purge::{drain_unused_heaps, flush_thread_heap, purge_all_holes};
pub(crate) use remote::has_remote_frees;
use remote::{
    drain_inbox, drain_message_pool, drain_some, flush_outboxes, queue_remote, return_messages,
    send,
};
pub(crate) use runs::{free_run, take_run};
use runs::{release_runs, take_slices};

/// The metadata of a page, which holds blocks of one size class. A separate bitmap says which
/// blocks are free, see `Region::bitmap_of`.
#[repr(C, align(64))]
pub(crate) struct Page {
    next: *mut Page,
    prev: *mut Page,
    // Blocks before this index were handed out at least once. The rest was never written to, so it
    // has no memory yet.
    touched: u32,
    // Blocks that are not free in the bitmap: live ones, and those in a stack or on their way back
    // from another thread.
    used: u32,
    // The first word of the bitmap that may have a free block.
    first: u16,
    // The offset of the first block, and the number of blocks.
    color: u32,
    blocks: u32,
    class: u8,
    is_listed: bool,
    // Nothing has changed since the last `purge_holes`.
    is_purged: bool,
}

const _: () = assert!(size_of::<Page>() == 64);

/// A stack of free blocks. `top` points to the last block, and `full` is the limit for `top`. The
/// slot at `floor` always holds null, so `allocate` detects an empty stack by the value it reads.
#[derive(Clone, Copy)]
struct Stack {
    top: *mut *mut u8,
    full: *mut *mut u8,
    floor: *mut *mut u8,
    // The tag of the slices whose blocks may be pushed here.
    tag: usize,
}

// The space for a stack before and after it has grown beyond `limit`, with the null slot.
const STACK_SLOTS: usize = 128;
const GROWN_SLOTS: usize = 2048;
// The slots of all stacks follow the heap in memory: first the initial ones, then those for
// `limit`, then those for `grown_limit`.
pub(crate) const HEAP_LEN: usize = (size_of::<Heap>()
    + (FIRST_FLOORS[CLASSES] + FLOORS[CLASSES] + CLASSES * GROWN_SLOTS) * 8)
    .next_multiple_of(sys::OS_PAGE);

pub(crate) struct Heap {
    stacks: [Stack; CLASSES],
    // Whether the stack ran empty since it was last full. Only then does it grow.
    ran_dry: [bool; CLASSES],
    // How much more memory the grown stacks can hold than `limit` allows.
    grown_bytes: usize,
    // Pages with free blocks, as a linked list. `pages` is the head and `last` is the tail.
    pages: [*mut Page; CLASSES],
    last: [*mut Page; CLASSES],
    // The last freed run of each length, since programs often request the same size again.
    runs: [Run; CACHED_SLICES + 1],
    runs_held: usize,
    // Slices for the next pages, taken from the region several at a time. Classes below
    // `LARGE_BITMAP_BELOW` have their own reserve, so that their bitmaps are next to each other and
    // share memory pages.
    reserves: [Reserve; 2],
    taken: usize,
    // The number of slices in all pages, and in the pages without a free block.
    held: usize,
    full: usize,
    next: *mut Heap,
    outboxes: [Outbox; OUTBOXES],
    // Blocks that other threads have freed: a linked list of messages. Any thread can push, and
    // only the owner takes the whole list.
    inbox: AtomicUsize,
    // The part of the last list that is not processed yet.
    pending: usize,
    batch: usize,
}

#[derive(Clone, Copy)]
struct Reserve {
    at: *mut u8,
    left: usize,
    is_zero: bool,
}

/// A run of slices, and the size of the block that was in it.
#[derive(Clone, Copy)]
pub(crate) struct Run {
    pub(crate) at: *mut u8,
    pub(crate) size: usize,
}

// A heap caches runs of up to this many slices, and this many slices in total.
pub(crate) const CACHED_SLICES: usize = 16;

/// Collects freed blocks for one other heap, until there are enough for a message.
#[derive(Clone, Copy)]
struct Outbox {
    to: *mut Heap,
    // The next free slot in the current message. Null if there is no message.
    place: *mut *mut u8,
    held: usize,
}

pub(crate) const OUTBOXES: usize = 32;

const MESSAGE_SLOTS: usize = 62;

#[repr(C)]
struct Message {
    // XORed with `KEY`, because a stray write from the program could reach a message.
    next: usize,
    count: usize,
    blocks: [*mut u8; MESSAGE_SLOTS],
}

// A flag in the low bit of a link: the address is a single freed block, not a message.
const SINGLE: usize = 1;

const _: () = assert!(size_of::<Message>() == MESSAGE_SIZE);

/// The normal capacity of a stack. It is small for large classes, so that an idle thread does not
/// hold much memory.
const fn limit(class: usize) -> usize {
    if class == MESSAGE_CLASS {
        return MESSAGE_SLOTS + 2;
    }
    if size(class) > 4096 {
        return if size(class) > 8192 { 1 } else { 2 };
    }
    let few = clamp_limit(32 * 1024 / size(class), 8);
    let more = clamp_limit(12 * 1024 / size(class), STACK_SLOTS - 1);
    if few > more { few } else { more }
}

/// The initial capacity of a stack. Most threads allocate little, and the slots take memory too.
const fn first_limit(class: usize) -> usize {
    if limit(class) > 16 && class != MESSAGE_CLASS {
        16
    } else {
        limit(class)
    }
}

// Where the slots of each class start, for the initial capacity and for `limit`.
static FIRST_FLOORS: [usize; CLASSES + 1] = floors(true);
static FLOORS: [usize; CLASSES + 1] = floors(false);

const fn floors(is_first: bool) -> [usize; CLASSES + 1] {
    let mut floors = [0; CLASSES + 1];
    let mut class = 0;
    while class < CLASSES {
        let limit = if is_first {
            first_limit(class)
        } else {
            limit(class)
        };
        floors[class + 1] = floors[class] + 1 + limit;
        class += 1;
    }
    floors
}

/// The largest capacity of a stack, for programs that free many blocks of one size and then
/// allocate as many again.
const fn grown_limit(class: usize) -> usize {
    clamp_limit(128 * 1024 / size(class), GROWN_SLOTS - 1)
}

// A shared budget for all stacks of a heap, because such bursts usually affect one or two sizes.
const MAX_GROWN_BYTES: usize = 64 * 1024;

const fn clamp_limit(count: usize, most: usize) -> usize {
    if count > most {
        most
    } else if count < 2 {
        2
    } else {
        count
    }
}

/// The heap of a thread that has not allocated yet. Every stack in it is empty and full at the same
/// time, so the fast paths need no check for this case.
struct EmptyHeap(Heap);

// SAFETY: it is never written to.
unsafe impl Sync for EmptyHeap {}

static EMPTY_HEAP: EmptyHeap = EmptyHeap(Heap {
    stacks: [Stack {
        top: (&raw const NULL_SLOT.0).cast_mut(),
        full: (&raw const NULL_SLOT.0).cast_mut(),
        floor: null_mut(),
        tag: NO_TAG,
    }; CLASSES],
    ran_dry: [false; CLASSES],
    grown_bytes: 0,
    pages: [null_mut(); CLASSES],
    last: [null_mut(); CLASSES],
    runs: [Run {
        at: null_mut(),
        size: 0,
    }; CACHED_SLICES + 1],
    runs_held: CACHED_SLICES,
    reserves: [Reserve {
        at: null_mut(),
        left: 0,
        is_zero: false,
    }; 2],
    taken: 0,
    full: 0,
    held: 0,
    next: null_mut(),
    outboxes: [Outbox {
        to: null_mut(),
        place: null_mut(),
        held: 0,
    }; OUTBOXES],
    inbox: AtomicUsize::new(0),
    pending: 0,
    batch: 0,
});

// No slice has this tag. The tag of a slice without a page is 0.
const NO_TAG: usize = 1;

struct NullSlot(*mut u8);

// SAFETY: it is never written to.
unsafe impl Sync for NullSlot {}

static NULL_SLOT: NullSlot = NullSlot(null_mut());

/// The tag of a page: the class in the upper 16 bits, which addresses do not use, and the owner
/// below.
fn tag(heap: *mut Heap, class: usize) -> usize {
    class << 48 | heap.addr()
}

/// The heap that owns the page of `block`, and the size class of the page.
///
/// # Safety
///
/// `block` is in the region.
unsafe fn owner_of(block: *mut u8) -> (*mut Heap, usize) {
    // SAFETY: the caller guarantees that `block` is in the region.
    let row = unsafe { REGION.info_of(block) };
    (
        row.owner.load(Ordering::Relaxed),
        row.tag.load(Ordering::Relaxed) >> 48,
    )
}

const fn empty_heap() -> *mut Heap {
    (&raw const EMPTY_HEAP.0).cast_mut()
}

// A random value. Links that are stored in message memory are XORed with it, so that an overwritten
// link most likely becomes an address outside of the region, which `checked_ptr` rejects.
static KEY: AtomicUsize = AtomicUsize::new(0);
static EXIT_KEY: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static THREAD_HEAP: Cell<*mut Heap> = const { Cell::new(empty_heap()) };
    static HAS_EXITED: Cell<bool> = const { Cell::new(false) };
}

/// Runs once, before the first allocation, with the lock of the region held.
pub(crate) fn init() {
    let mut key = 0_usize;
    // SAFETY: `key` is valid for writes. If the call fails, the key stays 0, which only makes the
    // check weaker.
    unsafe {
        libc::getrandom(
            (&raw mut key).cast(),
            size_of::<usize>(),
            libc::GRND_NONBLOCK,
        )
    };
    KEY.store(key, Ordering::Relaxed);
    let mut exit_key = 0;
    // SAFETY: the handlers are functions in this program and stay valid.
    unsafe {
        if libc::pthread_key_create(&raw mut exit_key, Some(on_thread_exit)) == 0 {
            EXIT_KEY.store(exit_key + 1, Ordering::Relaxed);
        }
        libc::pthread_atfork(
            Some(before_fork),
            Some(after_fork_parent),
            Some(after_fork_child),
        );
    }
}

extern "C" fn before_fork() {
    REGION.before_fork();
}

extern "C" fn after_fork_parent() {
    REGION.after_fork_parent();
}

extern "C" fn after_fork_child() {
    REGION.after_fork_child();
}

extern "C" fn on_thread_exit(heap: *mut libc::c_void) {
    let heap = heap.cast::<Heap>();
    THREAD_HEAP.set(empty_heap());
    HAS_EXITED.set(true);
    // SAFETY: `heap` is the heap of this thread, and the thread no longer allocates from it.
    unsafe {
        drain_inbox(heap);
        flush_outboxes(heap);
        release_runs(heap);
        retire(heap);
    }
}

#[cold]
#[inline(never)]
fn init_thread_heap() -> *mut Heap {
    let mut heap = REGION.take_spare();
    if heap.is_null() {
        heap = REGION.new_heap();
        if heap.is_null() {
            return heap;
        }
        for class in 0..CLASSES {
            // SAFETY: the heap is a new mapping of `HEAP_LEN` bytes. Its other fields start as
            // zeros.
            unsafe { shrink(heap, class) };
        }
    }
    THREAD_HEAP.set(heap);
    let exit_key = EXIT_KEY.load(Ordering::Relaxed);
    if exit_key > 0 {
        // SAFETY: `init` created the key. If this fails, the heap is not reused after the thread
        // exits, which is a leak but not an error.
        unsafe { libc::pthread_setspecific(exit_key - 1, heap.cast()) };
    }
    heap
}

/// The class of the page that `block` is in. It can be larger than the class of its layout, because
/// `realloc` can shrink a block in place.
///
/// # Safety
///
/// `block` is a live block from [`allocate`].
pub(crate) unsafe fn class_of(block: *mut u8) -> usize {
    // SAFETY: a live block is in the region.
    unsafe { owner_of(block) }.1
}

#[inline(always)]
pub(crate) fn allocate(class: usize) -> *mut u8 {
    let heap = THREAD_HEAP.get();
    // SAFETY: `heap` is the heap of this thread or `EMPTY_HEAP`. The slot at `top` is always
    // readable, and `EMPTY_HEAP` has a null in it, so it is not written to. `class` is less than
    // `CLASSES`.
    unsafe {
        let stack = (&raw mut (*heap).stacks).cast::<Stack>().add(class);
        let top = (*stack).top;
        let block = top.read();
        if block.is_null() {
            return refill(heap, class);
        }
        (*stack).top = top.sub(1);
        block
    }
}

/// The number of blocks in a stack.
///
/// # Safety
///
/// `heap` is valid and is not `EMPTY_HEAP`.
unsafe fn count(heap: *mut Heap, class: usize) -> usize {
    // SAFETY: `floor` and `top` point into the slots of the same stack, and `top` is never below
    // `floor`.
    unsafe {
        (*heap).stacks[class]
            .top
            .offset_from_unsigned((*heap).stacks[class].floor)
    }
}

/// Sets a stack to its initial capacity.
///
/// # Safety
///
/// The stack is empty, and only the caller uses `heap`.
unsafe fn shrink(heap: *mut Heap, class: usize) {
    // SAFETY: the slots follow the heap in the same mapping.
    unsafe {
        let floor = heap.add(1).cast::<*mut u8>().add(FIRST_FLOORS[class]);
        (*heap).stacks[class] = Stack {
            top: floor,
            full: floor.add(first_limit(class)),
            floor,
            tag: tag(heap, class),
        };
        (*heap).ran_dry[class] = false;
    }
}

/// Increases the capacity of a stack, first to `limit` and then by doubling. Returns `false` if the
/// stack has reached its maximum, or has not run empty since it was last full.
///
/// # Safety
///
/// `heap` is the heap of this thread.
unsafe fn grow(heap: *mut Heap, class: usize) -> bool {
    // SAFETY: the slots for each capacity have their own place after the heap, and `HEAP_LEN`
    // includes them.
    unsafe {
        let stack = (*heap).stacks[class];
        let now = stack.full.offset_from_unsigned(stack.floor);
        let more = if now < limit(class) {
            limit(class)
        } else {
            (now * 2).min(grown_limit(class))
        };
        if !std::mem::take(&mut (*heap).ran_dry[class]) || more <= now {
            return false;
        }
        let tables = heap.add(1).cast::<*mut u8>().add(FIRST_FLOORS[CLASSES]);
        let tables = if now < limit(class) {
            tables.add(FLOORS[class])
        } else {
            let bytes = (more - now) * size(class);
            if (*heap).grown_bytes + bytes > MAX_GROWN_BYTES {
                return false;
            }
            (*heap).grown_bytes += bytes;
            tables.add(FLOORS[CLASSES] + class * GROWN_SLOTS)
        };
        let count = count(heap, class);
        if stack.floor != tables {
            tables
                .add(1)
                .copy_from_nonoverlapping(stack.floor.add(1), count);
        }
        (*heap).stacks[class] = Stack {
            top: tables.add(count),
            full: tables.add(more),
            floor: tables,
            ..stack
        };
    }
    true
}

/// # Safety
///
/// `block` is a live block from [`allocate`] with this class, and is not used again.
#[inline(always)]
pub(crate) unsafe fn free(block: *mut u8, class: usize) {
    let heap = THREAD_HEAP.get();
    // SAFETY: a live block is in the region, so it has an entry. `heap` is the heap of this thread
    // or `EMPTY_HEAP`, whose tag matches no slice. `class` is less than `CLASSES`.
    unsafe {
        let stack = (&raw mut (*heap).stacks).cast::<Stack>().add(class);
        if REGION.info_of(block).tag.load(Ordering::Relaxed) != (*stack).tag {
            return free_slow(block, heap);
        }
        push(block, class, heap);
    }
}

/// [`free`] for a caller that does not know the class. Returns `false` if `block` is not in a page.
///
/// # Safety
///
/// The allocator is initialized. If `block` is from this allocator, it is live, and it is not used
/// again.
#[cfg(feature = "c")]
#[inline(always)]
pub(crate) unsafe fn free_unsized(block: *mut u8) -> bool {
    let heap = THREAD_HEAP.get();
    // SAFETY: with this feature the table has an entry for every address. `class` is checked before
    // it is used as an index.
    unsafe {
        let tag = REGION.info_of(block).tag.load(Ordering::Relaxed);
        // The tag is 0 for a slice without a page, and its class bits are `c::RUN` for a run.
        if tag.wrapping_sub(1) >> 48 >= CLASSES {
            return false;
        }
        let class = tag >> 48;
        if (*heap).stacks.get_unchecked(class).tag == tag {
            push(block, class, heap);
        } else {
            free_slow(block, heap);
        }
    }
    true
}

/// # Safety
///
/// As for [`free`]. `heap` is the heap of this thread and owns the page of `block`.
#[inline(always)]
unsafe fn push(block: *mut u8, class: usize, heap: *mut Heap) {
    // SAFETY: the slot after `top` is part of the stack, because `top` is below `full`.
    unsafe {
        let stack = (&raw mut (*heap).stacks).cast::<Stack>().add(class);
        let top = (*stack).top;
        if top == (*stack).full {
            return push_full(block, class, heap);
        }
        if top.read() == block {
            sys::abort_corrupted();
        }
        top.add(1).write(block);
        (*stack).top = top.add(1);
    }
}

/// Frees a block that belongs to another thread, or that `realloc` has shrunk in place.
///
/// # Safety
///
/// As for [`free`]. `heap` is the heap of this thread or `EMPTY_HEAP`.
#[inline(never)]
unsafe fn free_slow(block: *mut u8, mut heap: *mut Heap) {
    // SAFETY: a live block is in the region, so its owner is a valid heap. Heaps are never
    // unmapped.
    unsafe {
        let (owner, class) = owner_of(block);
        if heap == empty_heap() {
            // The C library of the system frees memory of its own after `on_thread_exit`. A heap that
            // is created then would never be returned.
            if !HAS_EXITED.get() {
                heap = init_thread_heap();
            }
            if heap.is_null() || heap == empty_heap() {
                return send(owner, block.addr() | SINGLE, block.cast());
            }
        }
        // Remote blocks always go back to their owner. If this thread kept them, the blocks of one
        // thread would spread over the pages of others, and those pages could not be released.
        if owner == heap {
            push(block, class, heap);
        } else {
            queue_remote(heap, owner, block, size(class));
        }
    }
}

#[cold]
#[inline(never)]
fn refill(mut heap: *mut Heap, class: usize) -> *mut u8 {
    if heap == empty_heap() {
        heap = init_thread_heap();
        if heap.is_null() {
            return null_mut();
        }
        // The heap may come from a thread that has exited, and may already have free blocks.
        return allocate(class);
    }
    REGION.poll_purge();
    // SAFETY: `heap` is the heap of this thread.
    unsafe {
        (*heap).ran_dry[class] = true;
        // Prefer blocks that other threads have freed to a new page, even if this takes several
        // batches.
        while has_remote_frees(heap) {
            drain_some(heap);
            if count(heap, class) > 0 {
                return allocate(class);
            }
            if !(*heap).pages[class].is_null() {
                break;
            }
        }
        from_pages(heap, class)
    }
}

/// [`push`] for a full stack.
///
/// # Safety
///
/// As for [`push`].
#[cold]
#[inline(never)]
unsafe fn push_full(block: *mut u8, class: usize, heap: *mut Heap) {
    // SAFETY: the caller's guarantees are the ones that `push` needs. `grow` or `flush_half` makes
    // room for the block.
    unsafe {
        if !grow(heap, class) {
            flush_half(heap, class);
        }
        push(block, class, heap);
        if has_remote_frees(heap) {
            drain_some(heap);
        }
    }
}

/// Returns the older half of a stack to the pages. The newer half is more likely to be in the
/// cache.
///
/// # Safety
///
/// Only the caller uses `heap`, and the stack is not empty.
unsafe fn flush_half(heap: *mut Heap, class: usize) {
    // SAFETY: the slots from `first` to `top` hold blocks that belong to this heap.
    unsafe {
        let count = count(heap, class);
        let half = count.div_ceil(2);
        let first = (*heap).stacks[class].floor.add(1);
        (*heap).stacks[class].top = first.add(count - half).sub(1);
        return_blocks(heap, class, std::slice::from_raw_parts(first, half));
        first.copy_from(first.add(half), count - half);
    }
}

/// # Safety
///
/// `heap` is in a list of unused heaps, and the lock of the region is held.
pub(crate) unsafe fn next_heap(heap: *mut Heap) -> *mut Heap {
    // SAFETY: the lock protects the lists of unused heaps.
    unsafe { (*heap).next }
}

/// # Safety
///
/// `heap` belongs to no thread, and the lock of the region is held.
pub(crate) unsafe fn set_next_heap(heap: *mut Heap, next: *mut Heap) {
    // SAFETY: the lock protects the lists of unused heaps.
    unsafe { (*heap).next = next };
}
