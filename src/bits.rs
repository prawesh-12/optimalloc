//! Operations on bitsets that are stored as `u64` words.

// The words that `at..at + count` touches, each with a mask of the bits in the range.
fn words(at: usize, count: usize) -> impl Iterator<Item = (usize, u64)> {
    let end = at + count;
    (at / 64..end.div_ceil(64)).map(move |word| {
        let (from, to) = (
            at.max(word * 64) - word * 64,
            end.min(word * 64 + 64) - word * 64,
        );
        (word, (u64::MAX >> (64 - (to - from))) << from)
    })
}

pub(crate) fn set(bits: &mut [u64], at: usize, count: usize) {
    words(at, count).for_each(|(word, mask)| bits[word] |= mask);
}

pub(crate) fn clear(bits: &mut [u64], at: usize, count: usize) {
    words(at, count).for_each(|(word, mask)| bits[word] &= !mask);
}

// The number of positions in `at..at + count` that are set in `one` or in `other`.
pub(crate) fn count_either(one: &[u64], other: &[u64], at: usize, count: usize) -> usize {
    words(at, count)
        .map(|(word, mask)| ((one[word] | other[word]) & mask).count_ones() as usize)
        .sum()
}

// The first position in `at..end` whose bit equals `wanted`, or `end` if there is none.
pub(crate) fn next_bit(bits: &[u64], at: usize, end: usize, wanted: bool) -> usize {
    let mut word = at / 64;
    let mut skip = u64::MAX << (at % 64);
    while word * 64 < end {
        let found = (if wanted { bits[word] } else { !bits[word] }) & skip;
        if found != 0 {
            return (word * 64 + found.trailing_zeros() as usize).min(end);
        }
        skip = u64::MAX;
        word += 1;
    }
    end
}
