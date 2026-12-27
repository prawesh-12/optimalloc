//! Which size of block a request gets. A free computes the same from the same layout, so no block
//! needs a header that says how large it is.

use crate::sys::OS_PAGE;

pub(crate) const SLICE: usize = 1 << 16;
pub(crate) const CLASSES: usize = TIGHT + 5;
// From here on blocks 64 bytes larger than 1, 2, 4, 8 and 16 KiB, as many programs put a few words in front
// of a buffer of such a size. The next step would waste an eighth.
const TIGHT: usize = MESSAGES + 1;
// Those between threads, apart from the blocks of the program, or a stray write to one could change them.
pub(crate) const MESSAGES: usize = PLAIN + 6;
pub(crate) const MESSAGE: usize = 512;
// From here on blocks of 1 to 32 KiB for who wants an address that is a multiple of as much.
const PLAIN: usize = 80;
pub(crate) const SMALL: usize = 32 * 1024;
// From here on a mapping of its own, so that one block can't fill the region.
const HUGE: usize = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    // A block in a page of blocks of one size.
    Small(usize),
    // So many slices of its own.
    Large(usize),
    Huge,
}

// Steps of 8 up to 128, then eight steps for each doubling, so at most an eighth is wasted.
pub(crate) const fn class_of(size: usize) -> usize {
    if size <= 128 {
        return size.div_ceil(8) - 1;
    }
    let last = size - 1;
    let doubling = last.ilog2() as usize;
    16 + (doubling - 7) * 8 + ((last >> (doubling - 3)) & 7)
}

pub(crate) const fn tight_class_of(size: usize) -> usize {
    let mut step = 0;
    while step < CLASSES - TIGHT {
        let round = SHIFTED_FROM << step;
        if size > round && size <= round + 64 {
            return TIGHT + step;
        }
        step += 1;
    }
    class_of(size)
}

const fn size_of_class(class: usize) -> usize {
    if class >= TIGHT {
        return (SHIFTED_FROM << (class - TIGHT)) + 64;
    }
    if class == MESSAGES {
        return MESSAGE;
    }
    if class >= PLAIN {
        return SHIFTED_FROM << (class - PLAIN);
    }
    if class < 16 {
        return (class + 1) * 8;
    }
    let (doubling, step) = ((class - 16) / 8, (class - 16) % 8);
    (128 << doubling) + ((step + 1) << (4 + doubling))
}

const fn all_sizes() -> [u32; CLASSES] {
    let mut sizes = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        sizes[class] = size_of_class(class) as u32;
        class += 1;
    }
    sizes
}

static SIZES: [u32; CLASSES] = all_sizes();
// By the eighths of what is asked for, as reading is faster than working it out.
static CLASS_OF: [u8; SMALL / 8 + 1] = {
    let mut classes = [0; SMALL / 8 + 1];
    let mut eighths = 1;
    while eighths < classes.len() {
        classes[eighths] = tight_class_of(eighths * 8) as u8;
        eighths += 1;
    }
    classes
};
// 2^32 divided by the size, rounded up: a multiplication finds the block that begins at an offset.
static PARTS: [u32; CLASSES] = {
    let mut parts = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        parts[class] = (1_u64 << 32).div_ceil(size_of_class(class) as u64) as u32;
        class += 1;
    }
    parts
};

// The block that begins at `offset` in a page. For any other offset it is one that begins elsewhere.
#[inline(always)]
pub(crate) fn index(offset: usize, class: usize) -> usize {
    ((offset as u64 * u64::from(PARTS[class])) >> 32) as usize
}

// Large blocks that all start at the same few offsets push each other out of the cache, as only some places
// in it can hold them. So the first one stands a little further in from page to page.
const SHIFTED_FROM: usize = 1024;
const SHIFT: usize = 64;

// From page to page 64 bytes more, and from the start again after so many: a power of two, up to 4 KiB, as
// the first cache holds the same offset of every 4 KiB in one place.
#[inline(always)]
const fn shifts(class: usize) -> usize {
    match class {
        0..40 | PLAIN..TIGHT => 1,
        40..48 | TIGHT => 16,
        48..56 | 88 => 32,
        _ => 64,
    }
}

// How far the first block of the page at `at` may stand from its start.
pub(crate) fn shift(at: usize, class: usize) -> usize {
    ((at / (slices(class) * SLICE)) & (shifts(class) - 1)) * SHIFT
}

#[inline(always)]
pub(crate) const fn size(class: usize) -> usize {
    SIZES[class] as usize
}

// How many slices a page of this class has. Few, as only a page with no block out can go back: at least
// seven blocks fit.
#[inline(always)]
pub(crate) const fn slices(class: usize) -> usize {
    match class {
        0..64 | 80..84 | MESSAGES..90 => 1,
        64..72 | 84 | 90 => 2,
        _ => 4,
    }
}

pub(crate) const MOST_SLICES: usize = slices(PLAIN - 1);

// Caller: `size` is at most `SMALL`.
#[inline(always)]
pub(crate) fn class_of_small(size: usize) -> usize {
    CLASS_OF[size.div_ceil(8)] as usize
}

#[inline(always)]
pub(crate) fn kind(size: usize, align: usize) -> Kind {
    if size <= SMALL && align <= 8 {
        Kind::Small(class_of_small(size))
    } else if size > SMALL && size <= HUGE && align <= SLICE {
        Kind::Large(size.div_ceil(SLICE))
    } else {
        aligned(size, align)
    }
}

fn aligned(size: usize, align: usize) -> Kind {
    let least = if size < align { align } else { size };
    if least <= SMALL && align <= OS_PAGE {
        // Blocks stand side by side from the start of a slice, so one is aligned when its size is.
        let mut class = class_of(least);
        while !self::size(class).is_multiple_of(align) {
            class += 1;
        }
        // A shift is a multiple of 64.
        if align <= SHIFT || shifts(class) == 1 {
            return Kind::Small(class);
        }
        let doubled = least.next_power_of_two().max(SHIFTED_FROM);
        return Kind::Small(PLAIN + (doubled / SHIFTED_FROM).ilog2() as usize);
    }
    if size <= HUGE && align <= SLICE {
        Kind::Large(size.div_ceil(SLICE))
    } else {
        Kind::Huge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_fits_its_block_and_its_alignment() {
        for size in (1..=SMALL + 1).chain([HUGE, HUGE + 1]) {
            for align in [1, 8, 16, 64, 4096, SLICE, 2 * SLICE] {
                match kind(size, align) {
                    Kind::Small(class) => {
                        let block = self::size(class);
                        assert!(
                            block >= size && block.is_multiple_of(align),
                            "{size} {align}"
                        );
                        assert!(
                            align > 8 || size <= 64 || block * 8 <= size * 9 + 64,
                            "{size} wastes {block}"
                        );
                        let len = slices(class) * SLICE;
                        for page in 0..128 {
                            let first = shift(page * len, class);
                            let blocks = (len - first) / block;
                            assert!(first.is_multiple_of(align.min(block)) && blocks >= 7);
                            assert!((0..blocks).all(|at| index(at * block, class) == at));
                        }
                    }
                    Kind::Large(count) => assert!(count * SLICE >= size && align <= SLICE),
                    Kind::Huge => assert!(size > HUGE || align > SLICE),
                }
            }
        }
    }
}
