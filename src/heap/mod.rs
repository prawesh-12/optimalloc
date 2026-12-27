//! What a thread allocates from: for each size a stack of addresses of free blocks, filled from its pages.
//! Nothing is ever written to a free block, apart from the ones that carry addresses to another thread.

mod mail;
mod pages;
mod rest;
mod runs;

use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::bits::next_bit;
use crate::region::{Holes, REGION, Region};
use crate::size::{CLASSES, MESSAGE, MESSAGES, SLICE, index, shift, size, slices};
use crate::sys;
use mail::{clear_piles, has_mail, part_with, post, read_all, read_some, send, send_all};
pub(crate) use pages::next_empty;
use pages::{from_pages, give, thin, unlist};
use rest::tidy;
pub(crate) use rest::{thin_out, tidy_mine};
pub(crate) use runs::{free_run, take_run};
use runs::{give_runs, more};

// Blocks of one size, side by side. Which of them are free stands in `Region::bits_of`.
#[repr(C, align(64))]
pub(crate) struct Page {
    next: *mut Page,
    prev: *mut Page,
    // So many blocks from the start were used once. The rest is untouched, so it has no memory yet.
    begun: u32,
    // Out, also those in a stack or on their way home. The rest of the ones that were begun is free.
    used: u32,
    // No word of the bits before this one has a free block.
    first: u16,
    // Where the first block stands, and how many there are.
    shift: u32,
    blocks: u32,
    class: u8,
    is_listed: bool,
    // Unchanged since `thin` left it.
    is_thin: bool,
}

const _: () = assert!(size_of::<Page>() == 64);

// Where the block stands that goes out next, and where the last one may. A null one stands before the
// first, so what is read says at once whether there was one.
#[derive(Clone, Copy)]
struct Stack {
    top: *mut *mut u8,
    full: *mut *mut u8,
    // The empty place below all others.
    floor: *mut *mut u8,
    // The one that a block must have to go here.
    tag: usize,
}

// One more than the limit a stack begins with, as the first place stays empty, and than it can get.
const SLOTS: usize = 128;
const GROWN_SLOTS: usize = 2048;
// After the heap itself stand the places of all stacks, and then those of the ones that grew.
pub(crate) const HEAP_LEN: usize = (size_of::<Heap>()
    + (FIRST_FLOORS[CLASSES] + FLOORS[CLASSES] + CLASSES * GROWN_SLOTS) * 8)
    .next_multiple_of(sys::OS_PAGE);

pub(crate) struct Heap {
    stacks: [Stack; CLASSES],
    // Which stacks ran empty since they were full last.
    ran_dry: [bool; CLASSES],
    // How many bytes more the ones that grew can hold.
    grown: usize,
    // Pages with room, the one in use first.
    pages: [*mut Page; CLASSES],
    last: [*mut Page; CLASSES],
    // The last freed run of each length, as a program often asks for the same again.
    runs: [Run; RUNS + 1],
    runs_held: usize,
    // Slices taken in one go for the next pages, as a new thread needs many.
    // Those for the smallest blocks apart, as four of them then share a page of `Region::many`.
    ahead: [Ahead; 2],
    taken: usize,
    // How many slices its pages have now, and how many of those the ones with every block out.
    held: usize,
    full: usize,
    next: *mut Heap,
    boxes: [Outbox; BOXES],
    // What other threads freed here, as a chain of `Message`.
    inbox: AtomicUsize,
    // The rest of a chain that was taken from there.
    unread: usize,
    at_a_time: usize,
}

#[derive(Clone, Copy)]
struct Ahead {
    at: *mut u8,
    left: usize,
    is_zero: bool,
}

// A run of slices, and how much of it the last block had.
#[derive(Clone, Copy)]
pub(crate) struct Run {
    pub(crate) at: *mut u8,
    pub(crate) size: usize,
}

// Runs of up to so many slices are kept, and so many slices in all.
pub(crate) const RUNS: usize = 16;

// Blocks of one other heap, until there are enough of them to send.
#[derive(Clone, Copy)]
struct Outbox {
    to: *mut Heap,
    // Where the next one goes in the message for it. Null when there is none.
    place: *mut *mut u8,
    held: usize,
}

pub(crate) const BOXES: usize = 32;

const PLACES: usize = 62;

#[repr(C)]
struct Message {
    // Mixed with `KEY`, as this one stands among the blocks of the program.
    next: usize,
    count: usize,
    blocks: [*mut u8; PLACES],
}

// In the chain, on the address of a block that goes home alone and holds only `next`.
const ALONE: usize = 1;

const _: () = assert!(size_of::<Message>() == MESSAGE);

// Few enough of the large ones that a thread which waits does not hold back much.
const fn limit(class: usize) -> usize {
    if class == MESSAGES {
        return PLACES + 2;
    }
    if size(class) > 4096 {
        return if size(class) > 8192 { 1 } else { 2 };
    }
    let few = within(32 * 1024 / size(class), 8);
    let more = within(12 * 1024 / size(class), SLOTS - 1);
    if few > more { few } else { more }
}

// How many a stack begins with. Most threads do little, and the places of all stacks take memory as well.
const fn first_limit(class: usize) -> usize {
    if limit(class) > 16 && class != MESSAGES {
        16
    } else {
        limit(class)
    }
}

// How many places stand before those of each stack, at first and then with all that `limit` allows.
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

// For a program that frees a size in larger numbers and then wants as many again.
const fn grown_limit(class: usize) -> usize {
    within(128 * 1024 / size(class), GROWN_SLOTS - 1)
}

// For all stacks of a heap, as waves come in one size or two. With many sizes, memory would only lie there.
const MOST_GROWN: usize = 64 * 1024;

const fn within(count: usize, most: usize) -> usize {
    if count > most {
        most
    } else if count < 2 {
        2
    } else {
        count
    }
}

// The heap of a thread that has none yet. Its stacks are empty and full at once, so the usual path need
// not ask.
struct Nobody(Heap);

// SAFETY: it is only read.
unsafe impl Sync for Nobody {}

static NOBODY: Nobody = Nobody(Heap {
    stacks: [Stack {
        top: (&raw const NONE.0).cast_mut(),
        full: (&raw const NONE.0).cast_mut(),
        floor: null_mut(),
        tag: NO_TAG,
    }; CLASSES],
    ran_dry: [false; CLASSES],
    grown: 0,
    pages: [null_mut(); CLASSES],
    last: [null_mut(); CLASSES],
    runs: [Run {
        at: null_mut(),
        size: 0,
    }; RUNS + 1],
    runs_held: RUNS,
    ahead: [Ahead {
        at: null_mut(),
        left: 0,
        is_zero: false,
    }; 2],
    taken: 0,
    full: 0,
    held: 0,
    next: null_mut(),
    boxes: [Outbox {
        to: null_mut(),
        place: null_mut(),
        held: 0,
    }; BOXES],
    inbox: AtomicUsize::new(0),
    unread: 0,
    at_a_time: 0,
});

// No slice has it, not even one without a page.
const NO_TAG: usize = 1;

struct NoBlock(*mut u8);

// SAFETY: it is only read.
unsafe impl Sync for NoBlock {}

static NONE: NoBlock = NoBlock(null_mut());

// What `Row::tag` is for the pages of a class. It stands in the 16 bits that no address uses.
fn tag(heap: *mut Heap, class: usize) -> usize {
    class << 48 | heap.addr()
}

// Whose the page is that `block` is in, and of which class.
// Caller: `block` is in the region.
unsafe fn owner_of(block: *mut u8) -> (*mut Heap, usize) {
    // SAFETY: the caller's.
    let row = unsafe { REGION.row_of(block) };
    (
        row.owner.load(Ordering::Relaxed),
        row.tag.load(Ordering::Relaxed) >> 48,
    )
}

const fn nobody() -> *mut Heap {
    (&raw const NOBODY.0).cast_mut()
}

// An address that was overwritten by accident or on purpose turns into nonsense, and is noticed.
static KEY: AtomicUsize = AtomicUsize::new(0);
static ENDS: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static MINE: Cell<*mut Heap> = const { Cell::new(nobody()) };
}

// Once, before the first block. The region calls it with its lock held.
pub(crate) fn prepare() {
    let mut key = 0_usize;
    // SAFETY: fills `key`. Without the call the key stays 0, which only weakens the check.
    unsafe {
        libc::getrandom(
            (&raw mut key).cast(),
            size_of::<usize>(),
            libc::GRND_NONBLOCK,
        )
    };
    KEY.store(key, Ordering::Relaxed);
    let mut ends = 0;
    // SAFETY: plain functions that live as long as the program.
    unsafe {
        if libc::pthread_key_create(&raw mut ends, Some(thread_ends)) == 0 {
            ENDS.store(ends + 1, Ordering::Relaxed);
        }
        libc::pthread_atfork(Some(before_fork), Some(after_fork), Some(begin_child));
    }
}

extern "C" fn before_fork() {
    REGION.before_fork();
}

extern "C" fn after_fork() {
    REGION.after_fork();
}

extern "C" fn begin_child() {
    REGION.begin_child();
}

extern "C" fn thread_ends(heap: *mut libc::c_void) {
    let heap = heap.cast::<Heap>();
    MINE.set(nobody());
    // SAFETY: the heap of this thread, which allocates no more from it.
    unsafe {
        read_all(heap);
        send_all(heap);
        give_runs(heap);
        // A few keep their pages, as the next thread begins faster with them.
        if !REGION.add_warm(heap) {
            tidy(heap);
            REGION.add_spare(heap);
        }
    }
}

#[cold]
#[inline(never)]
fn begin() -> *mut Heap {
    let mut heap = REGION.take_spare();
    if heap.is_null() {
        heap = REGION.new_heap();
        if heap.is_null() {
            return heap;
        }
        for class in 0..CLASSES {
            // SAFETY: a new mapping that is large enough. All else in a heap begins as zeros.
            unsafe { shrink(heap, class) };
        }
    }
    MINE.set(heap);
    let ends = ENDS.load(Ordering::Relaxed);
    if ends > 0 {
        // SAFETY: the key was made in `prepare`. Not told, the thread only leaves its heap behind.
        unsafe { libc::pthread_setspecific(ends - 1, heap.cast()) };
    }
    heap
}

// The class a block really has, as it may have been made smaller where it stands.
// Caller: `block` came from `allocate`.
pub(crate) unsafe fn class_of(block: *mut u8) -> usize {
    // SAFETY: the caller's.
    unsafe { owner_of(block) }.1
}

#[inline(always)]
pub(crate) fn allocate(class: usize) -> *mut u8 {
    let heap = MINE.get();
    // SAFETY: the heap of this thread, or `NOBODY`, whose stacks are empty. The class is one of ours.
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

// Caller: `heap` is not `NOBODY`.
unsafe fn count(heap: *mut Heap, class: usize) -> usize {
    // SAFETY: the caller's. The top of a stack never leaves its places.
    unsafe {
        (*heap).stacks[class]
            .top
            .offset_from_unsigned((*heap).stacks[class].floor)
    }
}

// Caller: the stack is empty, and nobody else uses `heap`.
unsafe fn shrink(heap: *mut Heap, class: usize) {
    // SAFETY: the caller's. The places stand right after the heap.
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

// Makes room for more, and twice as many from `limit` on. False when it has enough, or never ran empty since it was full last.
// Caller: `heap` is this thread's.
unsafe fn grow(heap: *mut Heap, class: usize) -> bool {
    // SAFETY: the caller's. The places for more stand after those of the stacks as they begin.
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
        let places = heap.add(1).cast::<*mut u8>().add(FIRST_FLOORS[CLASSES]);
        let places = if now < limit(class) {
            places.add(FLOORS[class])
        } else {
            let bytes = (more - now) * size(class);
            if (*heap).grown + bytes > MOST_GROWN {
                return false;
            }
            (*heap).grown += bytes;
            places.add(FLOORS[CLASSES] + class * GROWN_SLOTS)
        };
        let count = count(heap, class);
        if stack.floor != places {
            places
                .add(1)
                .copy_from_nonoverlapping(stack.floor.add(1), count);
        }
        (*heap).stacks[class] = Stack {
            top: places.add(count),
            full: places.add(more),
            floor: places,
            ..stack
        };
    }
    true
}

// Caller: `block` came from `allocate` with this class, and nobody uses it any more.
#[inline(always)]
pub(crate) unsafe fn free(block: *mut u8, class: usize) {
    let heap = MINE.get();
    // SAFETY: the heap of this thread, or `NOBODY`, which owns no page. The class is one of ours.
    unsafe {
        let stack = (&raw mut (*heap).stacks).cast::<Stack>().add(class);
        if REGION.row_of(block).tag.load(Ordering::Relaxed) != (*stack).tag {
            return free_other(block, heap);
        }
        push(block, class, heap);
    }
}

// `free` for who does not know the class. False when `block` is in no page.
// Caller: `block` came from here, or is of somebody else and stays as it is.
#[cfg(feature = "c")]
#[inline(always)]
pub(crate) unsafe fn free_unsized(block: *mut u8) -> bool {
    let heap = MINE.get();
    // SAFETY: the caller's. There is a row for each address, and its tag begins with the class.
    unsafe {
        let tag = REGION.row_of(block).tag.load(Ordering::Relaxed);
        // Those that stand for no page are 0, or have a class that is none.
        if tag.wrapping_sub(1) >> 48 >= CLASSES {
            return false;
        }
        let class = tag >> 48;
        if (*heap).stacks.get_unchecked(class).tag == tag {
            push(block, class, heap);
        } else {
            free_other(block, heap);
        }
    }
    true
}

// Caller: as for `free`. `heap` is this thread's.
#[inline(always)]
unsafe fn push(block: *mut u8, class: usize, heap: *mut Heap) {
    // SAFETY: the caller's.
    unsafe {
        let stack = (&raw mut (*heap).stacks).cast::<Stack>().add(class);
        let top = (*stack).top;
        if top == (*stack).full {
            return make_room(block, class, heap);
        }
        if top.read() == block {
            sys::broken();
        }
        top.add(1).write(block);
        (*stack).top = top.add(1);
    }
}

// A block of another thread, or one that was made smaller where it stands.
// Caller: as for `free`. `heap` is this thread's, or `NOBODY`.
#[inline(never)]
unsafe fn free_other(block: *mut u8, mut heap: *mut Heap) {
    // SAFETY: the caller's.
    unsafe {
        let (owner, class) = owner_of(block);
        if heap == nobody() {
            heap = begin();
            if heap.is_null() {
                return send(owner, block.addr() | ALONE, block.cast());
            }
        }
        // At once, or the blocks of one thread would end up in the pages of all, which then could not go back.
        if owner == heap {
            push(block, class, heap);
        } else {
            post(heap, owner, block, size(class));
        }
    }
}

#[cold]
#[inline(never)]
fn refill(mut heap: *mut Heap, class: usize) -> *mut u8 {
    if heap == nobody() {
        heap = begin();
        if heap.is_null() {
            return null_mut();
        }
        // The heap may be of a thread that ended, and have some.
        return allocate(class);
    }
    REGION.look_at_clock();
    // SAFETY: `heap` is this thread's.
    unsafe {
        (*heap).ran_dry[class] = true;
        // As long as it takes, rather than new memory.
        while has_mail(heap) {
            read_some(heap);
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

// Caller: as for `push`.
#[cold]
#[inline(never)]
unsafe fn make_room(block: *mut u8, class: usize, heap: *mut Heap) {
    // SAFETY: the caller's.
    unsafe {
        if !grow(heap, class) {
            spill(heap, class);
        }
        push(block, class, heap);
        if has_mail(heap) {
            read_some(heap);
        }
    }
}

// Hands the older half back, as the newer one is still in the cache.
// Caller: `heap` is this thread's or a spare one, and the stack is not empty.
unsafe fn spill(heap: *mut Heap, class: usize) {
    // SAFETY: the caller's.
    unsafe {
        let count = count(heap, class);
        let half = count.div_ceil(2);
        let first = (*heap).stacks[class].floor.add(1);
        (*heap).stacks[class].top = first.add(count - half).sub(1);
        give(heap, class, std::slice::from_raw_parts(first, half));
        first.copy_from(first.add(half), count - half);
    }
}

// Caller: `heap` is a spare one, and the lock of the region is held.
pub(crate) unsafe fn next_heap(heap: *mut Heap) -> *mut Heap {
    // SAFETY: the caller's.
    unsafe { (*heap).next }
}

// Caller: as for `next_heap`.
pub(crate) unsafe fn set_next_heap(heap: *mut Heap, next: *mut Heap) {
    // SAFETY: the caller's.
    unsafe { (*heap).next = next };
}
