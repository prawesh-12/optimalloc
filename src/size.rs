//! Size classes. `dealloc` gets the same layout as `alloc` and derives the same class, so blocks
//! need no header.

use crate::sys::OS_PAGE;

pub(crate) const SLICE: usize = 1 << 16;
pub(crate) const CLASSES: usize = PADDED + 5;
// Classes for 1, 2, 4, 8 and 16 KiB plus 64 bytes. Buffers of a power of two with a small header
// are common, and the next regular class would waste an eighth on them.
const PADDED: usize = MESSAGE_CLASS + 1;
// Messages between threads. They have pages of their own, so that an overflow from a program's
// block is less likely to reach them.
pub(crate) const MESSAGE_CLASS: usize = ALIGNED + 6;
pub(crate) const MESSAGE_SIZE: usize = 512;
// Power-of-two classes from 1 to 32 KiB, for requests with a large alignment.
const ALIGNED: usize = 80;
pub(crate) const MAX_SMALL: usize = 32 * 1024;
// Larger requests get their own mapping, so that one block can't fill the region.
const MAX_LARGE: usize = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    // A block in a page of this size class.
    Small(usize),
    // A run of this many slices.
    Large(usize),
    Mapped,
}

// Steps of 8 bytes up to 128, then eight steps per doubling. This wastes at most an eighth.
pub(crate) const fn class_of(size: usize) -> usize {
    if size <= 128 {
        return size.div_ceil(8) - 1;
    }
    let last = size - 1;
    let doubling = last.ilog2() as usize;
    16 + (doubling - 7) * 8 + ((last >> (doubling - 3)) & 7)
}

pub(crate) const fn padded_class_of(size: usize) -> usize {
    let mut step = 0;
    while step < CLASSES - PADDED {
        let round = COLORED_FROM << step;
        if size > round && size <= round + 64 {
            return PADDED + step;
        }
        step += 1;
    }
    class_of(size)
}

const fn size_of_class(class: usize) -> usize {
    if class >= PADDED {
        return (COLORED_FROM << (class - PADDED)) + 64;
    }
    if class == MESSAGE_CLASS {
        return MESSAGE_SIZE;
    }
    if class >= ALIGNED {
        return COLORED_FROM << (class - ALIGNED);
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
// Indexed by the size in 8-byte words, rounded up.
static CLASS_OF: [u8; MAX_SMALL / 8 + 1] = {
    let mut classes = [0; MAX_SMALL / 8 + 1];
    let mut words = 1;
    while words < classes.len() {
        classes[words] = padded_class_of(words * 8) as u8;
        words += 1;
    }
    classes
};
// 2^32 / size, rounded up. `index` multiplies by it instead of dividing.
static RECIPROCALS: [u32; CLASSES] = {
    let mut parts = [0; CLASSES];
    let mut class = 0;
    while class < CLASSES {
        parts[class] = (1_u64 << 32).div_ceil(size_of_class(class) as u64) as u32;
        class += 1;
    }
    parts
};

// The index of the block at `offset` from the first one. If no block starts at `offset`, the result
// is the index of a block that starts elsewhere, so callers multiply back to check.
#[inline(always)]
pub(crate) fn index(offset: usize, class: usize) -> usize {
    ((offset as u64 * u64::from(RECIPROCALS[class])) >> 32) as usize
}

// Cache coloring: if the large blocks of all pages started at the same offsets, they would compete
// for the same cache sets. So the first block starts further in from one page to the next.
const COLORED_FROM: usize = 1024;
const COLOR_STEP: usize = 64;

// The number of different offsets, a power of two. The offsets stay below 4 KiB, the size of one
// way of a typical L1 cache.
#[inline(always)]
const fn color_count(class: usize) -> usize {
    match class {
        0..40 | ALIGNED..PADDED => 1,
        40..48 | PADDED => 16,
        48..56 | 88 => 32,
        _ => 64,
    }
}

// The offset of the first block in the page at address `at`.
pub(crate) fn color(at: usize, class: usize) -> usize {
    ((at / (slices(class) * SLICE)) & (color_count(class) - 1)) * COLOR_STEP
}

#[inline(always)]
pub(crate) const fn size(class: usize) -> usize {
    SIZES[class] as usize
}

// Slices per page. Pages are small because only an empty page can be released. At least seven
// blocks fit.
#[inline(always)]
pub(crate) const fn slices(class: usize) -> usize {
    match class {
        0..64 | 80..84 | MESSAGE_CLASS..90 => 1,
        64..72 | 84 | 90 => 2,
        _ => 4,
    }
}

pub(crate) const MAX_PAGE_SLICES: usize = slices(ALIGNED - 1);

// `size` must be at most `MAX_SMALL`.
#[inline(always)]
pub(crate) fn class_of_small(size: usize) -> usize {
    CLASS_OF[size.div_ceil(8)] as usize
}

#[inline(always)]
pub(crate) fn kind(size: usize, align: usize) -> Kind {
    if size <= MAX_SMALL && align <= 8 {
        Kind::Small(class_of_small(size))
    } else if size > MAX_SMALL && size <= MAX_LARGE && align <= SLICE {
        Kind::Large(size.div_ceil(SLICE))
    } else {
        aligned(size, align)
    }
}

fn aligned(size: usize, align: usize) -> Kind {
    let least = if size < align { align } else { size };
    if least <= MAX_SMALL && align <= OS_PAGE {
        // Without coloring, blocks start at multiples of their size, so a block is aligned if its
        // size is a multiple of the alignment.
        let mut class = class_of(least);
        while !self::size(class).is_multiple_of(align) {
            class += 1;
        }
        // Colors are multiples of 64, so they keep any alignment up to 64.
        if align <= COLOR_STEP || color_count(class) == 1 {
            return Kind::Small(class);
        }
        let doubled = least.next_power_of_two().max(COLORED_FROM);
        return Kind::Small(ALIGNED + (doubled / COLORED_FROM).ilog2() as usize);
    }
    if size <= MAX_LARGE && align <= SLICE {
        Kind::Large(size.div_ceil(SLICE))
    } else {
        Kind::Mapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_fits_its_block_and_its_alignment() {
        for size in (1..=MAX_SMALL + 1).chain([MAX_LARGE, MAX_LARGE + 1]) {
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
                            let first = color(page * len, class);
                            let blocks = (len - first) / block;
                            assert!(first.is_multiple_of(align.min(block)) && blocks >= 7);
                            assert!((0..blocks).all(|at| index(at * block, class) == at));
                        }
                    }
                    Kind::Large(count) => assert!(count * SLICE >= size && align <= SLICE),
                    Kind::Mapped => assert!(size > MAX_LARGE || align > SLICE),
                }
            }
        }
    }
}
