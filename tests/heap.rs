#![cfg(all(target_os = "linux", target_pointer_width = "64"))]
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    reason = "the tests are the caller of the allocator"
)]

use std::alloc::{GlobalAlloc, Layout};
use std::sync::{Barrier, Mutex, mpsc};

use optimalloc::{Optimalloc, give_back, give_back_all};

// The tests themselves run on it too.
#[global_allocator]
static HEAP: Optimalloc = Optimalloc;

// A block that knows what it was filled with, so any overlap with another one shows.
struct Block {
    at: *mut u8,
    layout: Layout,
    mark: u8,
}

// SAFETY: a block has one owner.
unsafe impl Send for Block {}

// One at a time, as one of them measures the memory of all.
static ALONE: Mutex<()> = Mutex::new(());

// SEED=3 cargo test rolls other dice, and scripts/check.sh does it with many.
fn seed() -> u64 {
    std::env::var("SEED").map_or(0, |seed| seed.parse::<u64>().unwrap() * 7919)
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn layout(&mut self) -> Layout {
        let size = match self.roll(100) {
            0..70 => 1 + self.roll(512),
            70..90 => 1 + self.roll(20_000),
            90..98 => 1 + self.roll(300_000),
            98 => 1 + self.roll(5_000_000),
            _ => 1 + self.roll(12_000_000),
        };
        let align = if self.roll(8) == 0 {
            1 << self.roll(18)
        } else {
            8
        };
        Layout::from_size_align(size, align).unwrap()
    }
}

impl Block {
    fn new(dice: &mut Dice, is_zero: bool) -> Self {
        let (layout, mark) = (dice.layout(), dice.roll(255) as u8 + 1);
        // SAFETY: the size is not zero.
        let at = unsafe {
            if is_zero {
                HEAP.alloc_zeroed(layout)
            } else {
                HEAP.alloc(layout)
            }
        };
        assert!(
            !at.is_null() && at.addr().is_multiple_of(layout.align()),
            "{layout:?}"
        );
        let block = Self { at, layout, mark };
        if is_zero {
            block.check(0);
        }
        // SAFETY: the block is this large.
        unsafe { at.write_bytes(mark, layout.size()) };
        block
    }

    fn check(&self, mark: u8) {
        // SAFETY: the block is this large, and was filled.
        let content = unsafe { std::slice::from_raw_parts(self.at, self.layout.size()) };
        assert!(
            content.iter().all(|byte| *byte == mark),
            "{:?} was overwritten",
            self.layout
        );
    }

    fn resize(&mut self, size: usize) {
        self.check(self.mark);
        // SAFETY: from this allocator, with this layout.
        self.at = unsafe { HEAP.realloc(self.at, self.layout, size) };
        let kept = size.min(self.layout.size());
        self.layout = Layout::from_size_align(size, self.layout.align()).unwrap();
        // SAFETY: `kept` bytes came along.
        let content = unsafe { std::slice::from_raw_parts(self.at, kept) };
        assert!(
            content.iter().all(|byte| *byte == self.mark)
                && self.at.addr().is_multiple_of(self.layout.align())
        );
        // SAFETY: the block is this large now.
        unsafe { self.at.write_bytes(self.mark, size) };
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        self.check(self.mark);
        // SAFETY: from this allocator, with this layout, and gone after this.
        unsafe { HEAP.dealloc(self.at, self.layout) };
    }
}

// Threads that come, go, and free what others made, while memory goes back to the system.
#[test]
fn no_two_blocks_overlap_whatever_the_threads_do() {
    let _alone = ALONE.lock().unwrap();
    for round in 0..4_u64 {
        let (send, hear): (Vec<_>, Vec<_>) = (0..8).map(|_| mpsc::channel::<Block>()).unzip();
        let threads: Vec<_> = hear
            .into_iter()
            .enumerate()
            .map(|(me, hear)| {
                let send = send.clone();
                std::thread::spawn(move || {
                    let mut dice = Dice(0x9E37_79B9 + round * 977 + me as u64 * 7919 + seed() * 31);
                    let mut mine: Vec<Block> = Vec::new();
                    for step in 0..if cfg!(debug_assertions) {
                        2_000
                    } else {
                        12_000
                    } {
                        match dice.roll(12) {
                            0..5 => {
                                let is_zero = dice.roll(4) == 0;
                                mine.push(Block::new(&mut dice, is_zero));
                            }
                            5..8 if !mine.is_empty() => {
                                drop(mine.swap_remove(dice.roll(mine.len())))
                            }
                            8 if !mine.is_empty() => {
                                let at = dice.roll(mine.len());
                                let larger = (mine[at].layout.size() * 3 / 2).min(30_000_000);
                                mine[at].resize(if dice.roll(2) == 0 {
                                    larger
                                } else {
                                    dice.layout().size()
                                });
                            }
                            9..11 if !mine.is_empty() => {
                                let block = mine.swap_remove(dice.roll(mine.len()));
                                drop(send[dice.roll(send.len())].send(block));
                            }
                            _ => drop(hear.try_iter().take(4).collect::<Vec<_>>()),
                        }
                        if mine.len() > 300 {
                            mine.truncate(100);
                        }
                        if step % 500 == 499 {
                            if dice.roll(2) == 0 {
                                give_back();
                            } else {
                                give_back_all();
                            }
                        }
                    }
                })
            })
            .collect();
        drop(send);
        threads
            .into_iter()
            .for_each(|thread| thread.join().unwrap());
    }
}

fn resident() -> usize {
    let about = std::fs::read_to_string("/proc/self/statm").unwrap();
    about.split(' ').nth(1).unwrap().parse::<usize>().unwrap() * 4096
}

#[test]
fn a_huge_block_grows_with_its_content_and_goes_back() {
    let _alone = ALONE.lock().unwrap();
    let mut numbers: Vec<u64> = Vec::new();
    for number in 0..20_000_000 {
        numbers.push(number);
    }
    assert!(numbers.iter().copied().eq(0..20_000_000));
    let full = resident();
    drop(numbers);
    while !give_back_all() {}
    assert!(resident() + 100_000_000 < full);
}

// The memory between blocks goes, and neither the blocks nor the list of free ones may notice.
#[test]
fn holes_go_back_and_what_stays_is_unharmed() {
    let _alone = ALONE.lock().unwrap();
    let mut dice = Dice(77 + seed());
    let fill = |dice: &mut Dice, at: usize| -> Option<Box<[u8]>> {
        Some(
            vec![at as u8; 300 + dice.roll(if at.is_multiple_of(20) { 20_000 } else { 900 })]
                .into(),
        )
    };
    let mut blocks: Vec<_> = (0..200_000).map(|at| fill(&mut dice, at)).collect();
    for round in 0..3 {
        let before = resident();
        for block in &mut blocks {
            if dice.roll(10) > 0 {
                *block = None;
            }
        }
        while !give_back_all() {}
        // Of 240 MB, of which a tenth stays. The rest is between blocks that share a page of the system.
        assert!(
            round > 0 || resident() + 130_000_000 < before,
            "{} of {before}",
            resident()
        );
        for (at, block) in blocks.iter_mut().enumerate() {
            match block {
                Some(block) => assert!(block.iter().all(|byte| *byte == at as u8)),
                None => *block = fill(&mut dice, at),
            }
        }
    }
}

// What a thread sends home comes with a message of its own, which has to find its way back too.
#[test]
fn memory_stays_the_same_when_one_thread_allocates_and_another_frees() {
    let _alone = ALONE.lock().unwrap();
    let (send, hear) = mpsc::sync_channel::<Vec<Box<[u8; 24]>>>(0);
    let thread = std::thread::spawn(move || {
        for _ in 0..60 {
            send.send((0..200_000).map(|at| Box::new([at as u8; 24])).collect())
                .unwrap();
        }
    });
    let mut after = Vec::new();
    for blocks in hear {
        drop(blocks);
        after.push(resident());
    }
    thread.join().unwrap();
    assert!(after[59] < after[9] + 20_000_000, "{after:?}");
}

// Whoever frees what many others made collects it by thread, and must not send each block off alone.
#[test]
fn blocks_of_many_threads_go_home_together() {
    let _alone = ALONE.lock().unwrap();
    let asleep = Barrier::new(13);
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..12)
            .map(|_| {
                let (send, hear) = mpsc::channel::<Vec<Box<[u8; 24]>>>();
                scope.spawn({
                    let asleep = &asleep;
                    move || {
                        send.send((0..50_000).map(|_| Box::new([1; 24])).collect())
                            .unwrap();
                        asleep.wait();
                    }
                });
                hear
            })
            .collect();
        let mut all: Vec<_> = threads.iter().map(|hear| hear.recv().unwrap()).collect();
        let before = resident();
        for _ in 0..50_000 {
            all.iter_mut().for_each(|blocks| drop(blocks.pop()));
        }
        let more = resident().saturating_sub(before);
        asleep.wait();
        assert!(more < 20_000_000, "{more}");
    });
}

// Empty messages of all threads get mixed, and go back to the thread that has their page, not to any other.
#[test]
fn messages_find_their_way_when_memory_goes_back() {
    let _alone = ALONE.lock().unwrap();
    let (mut sends, hears): (Vec<_>, Vec<_>) =
        (0..4).map(|_| mpsc::channel::<Vec<Box<u64>>>()).unzip();
    sends.rotate_left(1);
    std::thread::scope(|scope| {
        for (me, (next, hear)) in sends.into_iter().zip(hears).enumerate() {
            scope.spawn(move || {
                for round in 0..30 {
                    let mark = round * 4 + me as u64;
                    next.send((0..40_000).map(|_| Box::new(mark)).collect())
                        .unwrap();
                    // Fails instead of waiting for good when the thread before this one stopped.
                    let blocks = hear.recv().unwrap();
                    let theirs = round * 4 + (me as u64 + 3) % 4;
                    assert!(blocks.iter().all(|block| **block == theirs));
                    drop(blocks);
                    if round % 4 == me as u64 {
                        give_back_all();
                    }
                }
            });
        }
    });
}

// How a child ends that does `wrong` things with memory.
fn ends(wrong: fn(Layout)) -> i32 {
    // SAFETY: the child only allocates and ends.
    let child = unsafe { libc::fork() };
    if child == 0 {
        wrong(Layout::from_size_align(48, 8).unwrap());
        // SAFETY: as above.
        unsafe { libc::_exit(0) };
    }
    let mut how = 0;
    // SAFETY: waits for the child from above.
    unsafe { libc::waitpid(child, &raw mut how, 0) };
    if libc::WIFSIGNALED(how) {
        libc::WTERMSIG(how)
    } else {
        0
    }
}

#[test]
fn a_block_freed_twice_ends_the_program_and_a_write_after_a_free_misleads_nobody() {
    let _alone = ALONE.lock().unwrap();
    // SAFETY: wrong on purpose, in all three. The heap has to notice, or not to care.
    let in_a_row = ends(|layout| unsafe {
        let block = HEAP.alloc(layout);
        HEAP.dealloc(block, layout);
        HEAP.dealloc(block, layout);
    });
    // SAFETY: as above.
    let with_others_between = ends(|layout| unsafe {
        let (a, b) = (HEAP.alloc(layout), HEAP.alloc(layout));
        HEAP.dealloc(a, layout);
        HEAP.dealloc(b, layout);
        HEAP.dealloc(a, layout);
        give_back();
    });
    // SAFETY: as above.
    let written_later = ends(|layout| unsafe {
        let (a, b) = (HEAP.alloc(layout), HEAP.alloc(layout));
        HEAP.dealloc(a, layout);
        HEAP.dealloc(b, layout);
        b.write_bytes(0x41, layout.size());
        assert!(HEAP.alloc(layout) == b && HEAP.alloc(layout) == a);
    });
    assert_eq!(
        (in_a_row, with_others_between, written_later),
        (libc::SIGABRT, libc::SIGABRT, 0)
    );
}
