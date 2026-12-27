use super::*;

// 32 MiB, in slices.
const SHIFTED_BELOW: usize = 512;

// One block, and more of them in the empty stack.
// Caller: `heap` is this thread's.
pub(super) unsafe fn from_pages(heap: *mut Heap, class: usize) -> *mut u8 {
    // SAFETY: the caller's, and so are the pages in its lists.
    unsafe {
        let mut page = (*heap).pages[class];
        if page.is_null() {
            page = new_page(heap, class);
            if page.is_null() {
                return null_mut();
            }
        }
        let start = REGION.memory_of(page);
        let (start, size) = (start.add((*page).shift as usize), size(class));
        let free = ((*page).begun - (*page).used) as usize;
        let room = (*heap).stacks[class]
            .full
            .offset_from_unsigned((*heap).stacks[class].floor);
        let count = (room / 2)
            .max(1)
            .min(free + ((*page).blocks - (*page).begun) as usize);
        // The lowest goes out first, so that a row of requests walks upwards.
        let mut place = (*heap).stacks[class].floor.add(count);
        let old = free.min(count);
        if old > 0 {
            let bits = REGION.bits_of(start, class);
            let (mut word, mut left) = ((*page).first as usize, old);
            loop {
                let mut there = bits.add(word).read();
                let row = start.add(word * 64 * size);
                while there != 0 && left > 0 {
                    place.write(row.add(there.trailing_zeros() as usize * size));
                    place = place.sub(1);
                    there &= there - 1;
                    left -= 1;
                }
                bits.add(word).write(there);
                if left == 0 {
                    break;
                }
                word += 1;
            }
            (*page).first = word as u16;
        }
        let mut block = start.add((*page).begun as usize * size);
        for _ in old..count {
            place.write(block);
            place = place.sub(1);
            block = block.wrapping_add(size);
        }
        (*page).begun += (count - old) as u32;
        (*page).used += count as u32;
        (*page).is_thin = false;
        if (*page).used == (*page).blocks {
            unlist(heap, page);
            (*heap).full += slices(class);
        }
        let top = (*heap).stacks[class].floor.add(count);
        (*heap).stacks[class].top = top.sub(1);
        top.read()
    }
}

// Caller: `heap` is this thread's, and has no page of this class with room.
#[cold]
#[inline(never)]
unsafe fn new_page(heap: *mut Heap, class: usize) -> *mut Page {
    // SAFETY: the caller's. The slices are new, so their records and bits belong to this page.
    unsafe {
        let Some(memory) = more(heap, class) else {
            return null_mut();
        };
        let page = REGION.page_of(memory, class);
        for slice in 0..slices(class) {
            let row = REGION.row_of(memory.add(slice * SLICE));
            row.owner.store(heap, Ordering::Relaxed);
            row.tag.store(tag(heap, class), Ordering::Relaxed);
        }
        // What does not fit in the cache at all gains little from a shift, and it can cost each page a block.
        let shift = if (*heap).held < SHIFTED_BELOW {
            shift(memory.addr(), class)
        } else {
            0
        };
        let blocks = (slices(class) * SLICE - shift) / size(class);
        (*heap).held += slices(class);
        page.write(Page {
            next: null_mut(),
            prev: null_mut(),
            begun: 0,
            used: 0,
            first: 0,
            shift: shift as u32,
            blocks: blocks as u32,
            class: class as u8,
            is_listed: false,
            is_thin: false,
        });
        REGION
            .bits_of(memory, class)
            .write_bytes(0, blocks.div_ceil(64));
        list(heap, page);
        page
    }
}

// Notes that these are free.
// Caller: `word` is of the bits of a page that nobody else uses.
#[inline(always)]
unsafe fn mark(word: *mut u64, mask: u64) {
    // SAFETY: the caller's.
    unsafe {
        let there = word.read();
        // Freed twice.
        if there & mask != 0 {
            sys::broken();
        }
        word.write(there | mask);
    }
}

// Caller: as for `mark`, and so many bits stand there from `first` on.
unsafe fn mark_row(mut word: *mut u64, mut first: usize, mut left: usize) {
    while left > 0 {
        let count = left.min(64 - first);
        // SAFETY: the caller's.
        unsafe {
            mark(word, (u64::MAX >> (64 - count)) << first);
            word = word.add(1);
        }
        left -= count;
        first = 0;
    }
}

// Hands blocks to their pages.
// Caller: `heap` is this thread's or a spare one, has the pages, and nobody else knows of the blocks.
pub(super) unsafe fn give(heap: *mut Heap, class: usize, all: &[*mut u8]) {
    let (size, len) = (size(class), slices(class) * SLICE);
    let places = REGION.places(class);
    let mut at = 0;
    while at < all.len() {
        // SAFETY: the caller's. A page stays while one of its blocks is out.
        unsafe {
            let block = all[at];
            debug_assert!(owner_of(block).0 == heap);
            let page = places.page_of(block);
            // A page starts at a multiple of its length.
            let offset = (block.addr() & (len - 1)).wrapping_sub((*page).shift as usize);
            let first = index(offset, class);
            // What was allocated in a row is often freed in a row.
            let most = (all.len() - at).min(((*page).blocks as usize).saturating_sub(first));
            let mut row = 1;
            while row < most && all[at + row] == block.wrapping_add(row * size) {
                row += 1;
            }
            at += row;
            // No address of a block, or one that was never handed out.
            if first * size != offset || first + row > (*page).begun as usize {
                sys::broken();
            }
            let bits = places.bits_of(block).add(first / 64);
            if row == 1 {
                mark(bits, 1 << (first % 64));
            } else {
                mark_row(bits, first % 64, row);
            }
            let word = (first / 64) as u16;
            if (*page).begun == (*page).used || word < (*page).first {
                (*page).first = word;
            }
            (*page).used -= row as u32;
            (*page).is_thin = false;
            if !(*page).is_listed {
                list(heap, page);
                (*heap).full -= slices(class);
            }
            // The first page of a class stays, or one block that comes and goes would cost a page each time.
            if (*page).used == 0 && !(*page).prev.is_null() {
                unlist(heap, page);
                (*heap).held -= slices(class);
                REGION.give(REGION.memory_of(page), slices(class), false);
            }
        }
    }
}

// Caller: both are this thread's, and `page` is in no list.
pub(super) unsafe fn list(heap: *mut Heap, page: *mut Page) {
    // SAFETY: the caller's.
    unsafe {
        // Last, so that more is freed in it before its turn comes. One block at a time is slow.
        let class = (*page).class as usize;
        let last = (*heap).last[class];
        (*page).prev = last;
        (*page).next = null_mut();
        (*page).is_listed = true;
        if last.is_null() {
            (*heap).pages[class] = page;
        } else {
            (*last).next = page;
        }
        (*heap).last[class] = page;
    }
}

// Caller: `page` is in a list of `heap`, which is this thread's.
pub(super) unsafe fn unlist(heap: *mut Heap, page: *mut Page) {
    // SAFETY: the caller's.
    unsafe {
        let (prev, next, class) = ((*page).prev, (*page).next, (*page).class as usize);
        if next.is_null() {
            (*heap).last[class] = prev;
        } else {
            (*next).prev = prev;
        }
        if prev.is_null() {
            (*heap).pages[class] = next;
        } else {
            (*prev).next = next;
        }
        (*page).is_listed = false;
    }
}

// Gives back the memory between the blocks that are out.
// Caller: `page` is of a heap that nobody else uses.
pub(super) unsafe fn thin(page: *mut Page, holes: &mut Holes) {
    // SAFETY: the caller's. Nobody uses a block whose bit is set, or that was not begun.
    unsafe {
        if std::mem::replace(&mut (*page).is_thin, true) {
            return;
        }
        let class = (*page).class as usize;
        let (size, start) = (size(class), REGION.memory_of(page));
        let (begun, len) = ((*page).begun as usize, slices(class) * SLICE);
        let shift = (*page).shift as usize;
        let bits = std::slice::from_raw_parts(
            REGION.bits_of(start, class),
            ((*page).blocks as usize).div_ceil(64),
        );
        let mut at = next_bit(bits, 0, begun, true);
        loop {
            // What stands before the first block and after the last one that was begun is free as well.
            let end = next_bit(bits, at, begun, false);
            let from = if at == 0 { 0 } else { shift + at * size };
            let to = if end == begun {
                len
            } else {
                shift + end * size
            };
            let gone = from.next_multiple_of(sys::OS_PAGE)..to & !(sys::OS_PAGE - 1);
            if !gone.is_empty() {
                holes.add(start.add(gone.start), gone.len());
            }
            if end == begun {
                return;
            }
            at = next_bit(bits, end, begun, true);
        }
    }
}

// The next empty page of a list, and how many slices this one has.
// Caller: `page` is in the list that `tidy` made.
pub(crate) unsafe fn next_empty(page: *mut Page) -> (*mut Page, usize) {
    // SAFETY: the caller's.
    unsafe { ((*page).next, slices((*page).class as usize)) }
}
