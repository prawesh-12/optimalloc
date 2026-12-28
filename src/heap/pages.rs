use super::*;

// In slices, so 32 MiB.
const COLORED_BELOW: usize = 512;

/// Refills an empty stack from a page, and returns one more block. Returns null when there is no
/// memory.
///
/// # Safety
///
/// `heap` is the heap of this thread, and its stack for `class` is empty.
pub(super) unsafe fn from_pages(heap: *mut Heap, class: usize) -> *mut u8 {
    // SAFETY: a page in the list of this heap belongs to this thread. Its bitmap has a word for
    // every 64 blocks, and the stack has room for `count` blocks.
    unsafe {
        let mut page = (*heap).pages[class];
        if page.is_null() {
            page = new_page(heap, class);
            if page.is_null() {
                return null_mut();
            }
        }
        let start = REGION.start_of(page);
        let (start, size) = (start.add((*page).color as usize), size(class));
        let free = ((*page).touched - (*page).used) as usize;
        let room = (*heap).stacks[class]
            .full
            .offset_from_unsigned((*heap).stacks[class].floor);
        let count = (room / 2)
            .max(1)
            .min(free + ((*page).blocks - (*page).touched) as usize);
        // Filled from the top down, so that the block with the lowest address is allocated first.
        let mut place = (*heap).stacks[class].floor.add(count);
        let old = free.min(count);
        if old > 0 {
            let bits = REGION.bitmap_of(start, class);
            let (mut word, mut left) = ((*page).first as usize, old);
            loop {
                let mut free_bits = bits.add(word).read();
                let row = start.add(word * 64 * size);
                while free_bits != 0 && left > 0 {
                    place.write(row.add(free_bits.trailing_zeros() as usize * size));
                    place = place.sub(1);
                    free_bits &= free_bits - 1;
                    left -= 1;
                }
                bits.add(word).write(free_bits);
                if left == 0 {
                    break;
                }
                word += 1;
            }
            (*page).first = word as u16;
        }
        let mut block = start.add((*page).touched as usize * size);
        for _ in old..count {
            place.write(block);
            place = place.sub(1);
            block = block.wrapping_add(size);
        }
        (*page).touched += (count - old) as u32;
        (*page).used += count as u32;
        (*page).is_purged = false;
        if (*page).used == (*page).blocks {
            unlist(heap, page);
            (*heap).full += slices(class);
        }
        let top = (*heap).stacks[class].floor.add(count);
        (*heap).stacks[class].top = top.sub(1);
        top.read()
    }
}

/// # Safety
///
/// `heap` is the heap of this thread, and has no page of this class with a free block.
#[cold]
#[inline(never)]
unsafe fn new_page(heap: *mut Heap, class: usize) -> *mut Page {
    // SAFETY: the slices are new, so nobody else uses their metadata.
    unsafe {
        let Some(memory) = take_slices(heap, class) else {
            return null_mut();
        };
        let page = REGION.page_of(memory, class);
        for slice in 0..slices(class) {
            let row = REGION.info_of(memory.add(slice * SLICE));
            row.owner.store(heap, Ordering::Relaxed);
            row.tag.store(tag(heap, class), Ordering::Relaxed);
        }
        // Coloring can cost a page one block, and stops paying off when the data is much larger
        // than the cache.
        let color = if (*heap).held < COLORED_BELOW {
            color(memory.addr(), class)
        } else {
            0
        };
        let blocks = (slices(class) * SLICE - color) / size(class);
        (*heap).held += slices(class);
        page.write(Page {
            next: null_mut(),
            prev: null_mut(),
            touched: 0,
            used: 0,
            first: 0,
            color: color as u32,
            blocks: blocks as u32,
            class: class as u8,
            is_listed: false,
            is_purged: false,
        });
        REGION
            .bitmap_of(memory, class)
            .write_bytes(0, blocks.div_ceil(64));
        list(heap, page);
        page
    }
}

/// Marks blocks as free.
///
/// # Safety
///
/// `word` belongs to the bitmap of a page that only the caller uses.
#[inline(always)]
unsafe fn mark(word: *mut u64, mask: u64) {
    // SAFETY: the caller guarantees that `word` is valid and not shared.
    unsafe {
        let free_bits = word.read();
        // A block that is already free was freed twice.
        if free_bits & mask != 0 {
            sys::abort_corrupted();
        }
        word.write(free_bits | mask);
    }
}

/// Marks `left` blocks as free, from bit `first` of `word` on.
///
/// # Safety
///
/// As for [`mark`], for every word that the range touches.
unsafe fn mark_row(mut word: *mut u64, mut first: usize, mut left: usize) {
    while left > 0 {
        let count = left.min(64 - first);
        // SAFETY: the caller guarantees that the bitmap covers the range.
        unsafe {
            mark(word, (u64::MAX >> (64 - count)) << first);
            word = word.add(1);
        }
        left -= count;
        first = 0;
    }
}

/// Returns blocks to their pages, and releases pages that become empty.
///
/// # Safety
///
/// Only the caller uses `heap`, which owns the pages of these blocks. The blocks are not used
/// again.
pub(super) unsafe fn return_blocks(heap: *mut Heap, class: usize, all: &[*mut u8]) {
    let (size, len) = (size(class), slices(class) * SLICE);
    let tables = REGION.tables(class);
    let mut at = 0;
    while at < all.len() {
        // SAFETY: a page is not released while one of its blocks is in use, so its metadata is
        // valid.
        unsafe {
            let block = all[at];
            debug_assert!(owner_of(block).0 == heap);
            let page = tables.page_of(block);
            // Pages are aligned to their length.
            let offset = (block.addr() & (len - 1)).wrapping_sub((*page).color as usize);
            let first = index(offset, class);
            // Blocks that were allocated in sequence are often freed in sequence, so handle such a
            // row at once.
            let most = (all.len() - at).min(((*page).blocks as usize).saturating_sub(first));
            let mut row = 1;
            while row < most && all[at + row] == block.wrapping_add(row * size) {
                row += 1;
            }
            at += row;
            // Not the address of a block, or of a block that was never handed out.
            if first * size != offset || first + row > (*page).touched as usize {
                sys::abort_corrupted();
            }
            let bits = tables.bitmap_of(block).add(first / 64);
            if row == 1 {
                mark(bits, 1 << (first % 64));
            } else {
                mark_row(bits, first % 64, row);
            }
            let word = (first / 64) as u16;
            if (*page).touched == (*page).used || word < (*page).first {
                (*page).first = word;
            }
            (*page).used -= row as u32;
            (*page).is_purged = false;
            if !(*page).is_listed {
                list(heap, page);
                (*heap).full -= slices(class);
            }
            // Keep one page per class. Otherwise, a program that allocates and frees a single block
            // would take and release a page every time.
            if (*page).used == 0 && !(*page).prev.is_null() {
                unlist(heap, page);
                (*heap).held -= slices(class);
                REGION.release(REGION.start_of(page), slices(class), false);
            }
        }
    }
}

/// Adds a page to the end of its list.
///
/// # Safety
///
/// `heap` and `page` belong to the caller, and `page` is in no list.
pub(super) unsafe fn list(heap: *mut Heap, page: *mut Page) {
    // SAFETY: every page in the list belongs to the same heap.
    unsafe {
        // At the end, so that more of its blocks are free when it is used again. Refilling a stack
        // one block at a time is slow.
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

/// # Safety
///
/// `page` is in a list of `heap`, and only the caller uses `heap`.
pub(super) unsafe fn unlist(heap: *mut Heap, page: *mut Page) {
    // SAFETY: every page in the list belongs to the same heap.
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

/// Collects the free ranges inside of a page that cover whole memory pages.
///
/// # Safety
///
/// Only the caller uses the heap that owns `page`, until `holes` is dropped.
pub(super) unsafe fn purge_holes(page: *mut Page, holes: &mut Holes) {
    // SAFETY: a block that is free in the bitmap, or that was never handed out, is not in use, so
    // its content can go.
    unsafe {
        if std::mem::replace(&mut (*page).is_purged, true) {
            return;
        }
        let class = (*page).class as usize;
        let (size, start) = (size(class), REGION.start_of(page));
        let (touched, len) = ((*page).touched as usize, slices(class) * SLICE);
        let color = (*page).color as usize;
        let bits = std::slice::from_raw_parts(
            REGION.bitmap_of(start, class),
            ((*page).blocks as usize).div_ceil(64),
        );
        let mut at = next_bit(bits, 0, touched, true);
        loop {
            // The space before the first block and after the last one is free as well.
            let end = next_bit(bits, at, touched, false);
            let from = if at == 0 { 0 } else { color + at * size };
            let to = if end == touched {
                len
            } else {
                color + end * size
            };
            let hole = from.next_multiple_of(sys::OS_PAGE)..to & !(sys::OS_PAGE - 1);
            if !hole.is_empty() {
                holes.add(start.add(hole.start), hole.len());
            }
            if end == touched {
                return;
            }
            at = next_bit(bits, end, touched, true);
        }
    }
}

/// The next page of a list, and the number of slices in this one.
///
/// # Safety
///
/// `page` is in the list that `flush_heap` makes.
pub(crate) unsafe fn next_empty(page: *mut Page) -> (*mut Page, usize) {
    // SAFETY: the metadata of a page stays valid until its slices are used again.
    unsafe { ((*page).next, slices((*page).class as usize)) }
}
