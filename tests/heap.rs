#![cfg(all(target_os = "linux", target_pointer_width = "64"))]
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    reason = "the tests are the caller of the allocator"
)]

use std::alloc::{GlobalAlloc, Layout};
use std::sync::{Barrier, Mutex, mpsc};

use optimalloc::{Optimalloc, give_back, give_back_all};

// The test harness itself also runs on it.
#[global_allocator]
static HEAP: Optimalloc = Optimalloc;

// A block that is filled with its `mark`, so that an overlap with another block is detected.
struct Block {
    at: *mut u8,
    layout: Layout,
    mark: u8,
}

// SAFETY: a block has one owner, and the allocator allows a free from any thread.
unsafe impl Send for Block {}

// Tests run one at a time, because some of them measure the memory of the whole process.
static SERIAL: Mutex<()> = Mutex::new(());

// Set `SEED` to get other random numbers. `scripts/check.sh seeds` runs the tests with many seeds.
fn seed() -> u64 {
    std::env::var("SEED").map_or(0, |seed| seed.parse::<u64>().unwrap() * 7919)
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn layout(&mut self) -> Layout {
        let size = match self.below(100) {
            0..70 => 1 + self.below(512),
            70..90 => 1 + self.below(20_000),
            90..98 => 1 + self.below(300_000),
            98 => 1 + self.below(5_000_000),
            _ => 1 + self.below(12_000_000),
        };
        let align = if self.below(8) == 0 {
            1 << self.below(18)
        } else {
            8
        };
        Layout::from_size_align(size, align).unwrap()
    }
}

impl Block {
    fn new(rng: &mut Rng, is_zero: bool) -> Self {
        let (layout, mark) = (rng.layout(), rng.below(255) as u8 + 1);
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
        // SAFETY: the block has `layout.size()` bytes.
        unsafe { at.write_bytes(mark, layout.size()) };
        block
    }

    fn check(&self, mark: u8) {
        // SAFETY: the block has `layout.size()` bytes, and all of them were written.
        let content = unsafe { std::slice::from_raw_parts(self.at, self.layout.size()) };
        assert!(
            content.iter().all(|byte| *byte == mark),
            "{:?} was overwritten",
            self.layout
        );
    }

    fn resize(&mut self, size: usize) {
        self.check(self.mark);
        // SAFETY: the block was allocated with this layout, and the new size is not zero.
        self.at = unsafe { HEAP.realloc(self.at, self.layout, size) };
        let kept = size.min(self.layout.size());
        self.layout = Layout::from_size_align(size, self.layout.align()).unwrap();
        // SAFETY: the block has at least `kept` bytes.
        let content = unsafe { std::slice::from_raw_parts(self.at, kept) };
        assert!(
            content.iter().all(|byte| *byte == self.mark)
                && self.at.addr().is_multiple_of(self.layout.align())
        );
        // SAFETY: the block now has `size` bytes.
        unsafe { self.at.write_bytes(self.mark, size) };
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        self.check(self.mark);
        // SAFETY: the block was allocated with this layout, and is not used after this.
        unsafe { HEAP.dealloc(self.at, self.layout) };
    }
}

// Threads start, exit and free each other's blocks, while memory is purged.
#[test]
fn no_two_blocks_overlap_whatever_the_threads_do() {
    let _serial = SERIAL.lock().unwrap();
    for round in 0..4_u64 {
        let (sender, receiver): (Vec<_>, Vec<_>) = (0..8).map(|_| mpsc::channel::<Block>()).unzip();
        let threads: Vec<_> = receiver
            .into_iter()
            .enumerate()
            .map(|(me, receiver)| {
                let sender = sender.clone();
                std::thread::spawn(move || {
                    let mut rng = Rng(0x9E37_79B9 + round * 977 + me as u64 * 7919 + seed() * 31);
                    let mut mine: Vec<Block> = Vec::new();
                    for step in 0..if cfg!(debug_assertions) {
                        2_000
                    } else {
                        12_000
                    } {
                        match rng.below(12) {
                            0..5 => {
                                let is_zero = rng.below(4) == 0;
                                mine.push(Block::new(&mut rng, is_zero));
                            }
                            5..8 if !mine.is_empty() => {
                                drop(mine.swap_remove(rng.below(mine.len())))
                            }
                            8 if !mine.is_empty() => {
                                let at = rng.below(mine.len());
                                let larger = (mine[at].layout.size() * 3 / 2).min(30_000_000);
                                mine[at].resize(if rng.below(2) == 0 {
                                    larger
                                } else {
                                    rng.layout().size()
                                });
                            }
                            9..11 if !mine.is_empty() => {
                                let block = mine.swap_remove(rng.below(mine.len()));
                                drop(sender[rng.below(sender.len())].send(block));
                            }
                            _ => drop(receiver.try_iter().take(4).collect::<Vec<_>>()),
                        }
                        if mine.len() > 300 {
                            mine.truncate(100);
                        }
                        if step % 500 == 499 {
                            if rng.below(2) == 0 {
                                give_back();
                            } else {
                                give_back_all();
                            }
                        }
                    }
                })
            })
            .collect();
        drop(sender);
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
    let _serial = SERIAL.lock().unwrap();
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

// Purging the memory between blocks must not change the blocks or lose free ones.
#[test]
fn holes_go_back_and_what_stays_is_unharmed() {
    let _serial = SERIAL.lock().unwrap();
    let mut rng = Rng(77 + seed());
    let fill = |rng: &mut Rng, at: usize| -> Option<Box<[u8]>> {
        Some(
            vec![at as u8; 300 + rng.below(if at.is_multiple_of(20) { 20_000 } else { 900 })]
                .into(),
        )
    };
    let mut blocks: Vec<_> = (0..200_000).map(|at| fill(&mut rng, at)).collect();
    for round in 0..3 {
        let before = resident();
        for block in &mut blocks {
            if rng.below(10) > 0 {
                *block = None;
            }
        }
        while !give_back_all() {}
        // The blocks take 240 MB, and a tenth of them stays. Holes smaller than a memory page can't
        // be purged.
        assert!(
            round > 0 || resident() + 130_000_000 < before,
            "{} of {before}",
            resident()
        );
        for (at, block) in blocks.iter_mut().enumerate() {
            match block {
                Some(block) => assert!(block.iter().all(|byte| *byte == at as u8)),
                None => *block = fill(&mut rng, at),
            }
        }
    }
}

// Messages carry the freed blocks, and they need memory too. That memory must be reused.
#[test]
fn memory_stays_the_same_when_one_thread_allocates_and_another_frees() {
    let _serial = SERIAL.lock().unwrap();
    let (sender, receiver) = mpsc::sync_channel::<Vec<Box<[u8; 24]>>>(0);
    let thread = std::thread::spawn(move || {
        for _ in 0..60 {
            sender
                .send((0..200_000).map(|at| Box::new([at as u8; 24])).collect())
                .unwrap();
        }
    });
    let mut after = Vec::new();
    for blocks in receiver {
        drop(blocks);
        after.push(resident());
    }
    thread.join().unwrap();
    assert!(after[59] < after[9] + 20_000_000, "{after:?}");
}

// Nobody owns these blocks any more, so another thread has to return their memory.
#[test]
fn memory_of_a_thread_that_has_exited_goes_back() {
    let _serial = SERIAL.lock().unwrap();
    let blocks: Vec<Box<[u8; 100]>> =
        std::thread::spawn(|| (0..1_000_000).map(|_| Box::new([1; 100])).collect())
            .join()
            .unwrap();
    let full = resident();
    drop(blocks);
    let start = std::time::Instant::now();
    while resident() + 80_000_000 > full {
        assert!(start.elapsed().as_secs() < 20, "{} of {full}", resident());
        // Memory is only returned while the program allocates.
        drop((0..100).map(|_| vec![1_u8; 3000]).collect::<Vec<_>>());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

// A thread that frees blocks of many others must still send them in batches, not one by one.
#[test]
fn blocks_of_many_threads_go_home_together() {
    let _serial = SERIAL.lock().unwrap();
    let finished = Barrier::new(13);
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..12)
            .map(|_| {
                let (sender, receiver) = mpsc::channel::<Vec<Box<[u8; 24]>>>();
                scope.spawn({
                    let finished = &finished;
                    move || {
                        sender
                            .send((0..50_000).map(|_| Box::new([1; 24])).collect())
                            .unwrap();
                        finished.wait();
                    }
                });
                receiver
            })
            .collect();
        let mut all: Vec<_> = threads
            .iter()
            .map(|receiver| receiver.recv().unwrap())
            .collect();
        let before = resident();
        for _ in 0..50_000 {
            all.iter_mut().for_each(|blocks| drop(blocks.pop()));
        }
        let more = resident().saturating_sub(before);
        finished.wait();
        assert!(more < 20_000_000, "{more}");
    });
}

// Empty messages are mixed between threads. Each one must go back to the heap that owns its page.
#[test]
fn messages_find_their_way_when_memory_goes_back() {
    let _serial = SERIAL.lock().unwrap();
    let (mut senders, receivers): (Vec<_>, Vec<_>) =
        (0..4).map(|_| mpsc::channel::<Vec<Box<u64>>>()).unzip();
    senders.rotate_left(1);
    std::thread::scope(|scope| {
        for (me, (next, receiver)) in senders.into_iter().zip(receivers).enumerate() {
            scope.spawn(move || {
                for round in 0..30 {
                    let mark = round * 4 + me as u64;
                    next.send((0..40_000).map(|_| Box::new(mark)).collect())
                        .unwrap();
                    // If the previous thread has panicked, this fails instead of blocking forever.
                    let blocks = receiver.recv().unwrap();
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

// Runs `wrong` in a child process, and returns the signal that ended it, or 0.
fn exit_signal(wrong: fn(Layout)) -> i32 {
    // SAFETY: only this test runs, so the allocator is not in use by another test. The child only
    // allocates and exits.
    let child = unsafe { libc::fork() };
    if child == 0 {
        wrong(Layout::from_size_align(48, 8).unwrap());
        // SAFETY: `_exit` has no preconditions.
        unsafe { libc::_exit(0) };
    }
    let mut status = 0;
    // SAFETY: `status` is valid for writes, and `child` is a child of this process.
    unsafe { libc::waitpid(child, &raw mut status, 0) };
    if libc::WIFSIGNALED(status) {
        libc::WTERMSIG(status)
    } else {
        0
    }
}

#[test]
fn a_block_freed_twice_ends_the_program_and_a_write_after_a_free_misleads_nobody() {
    let _serial = SERIAL.lock().unwrap();
    // SAFETY: these three closures misuse the allocator on purpose, in a child process.
    let in_a_row = exit_signal(|layout| unsafe {
        let block = HEAP.alloc(layout);
        HEAP.dealloc(block, layout);
        HEAP.dealloc(block, layout);
    });
    // SAFETY: as above.
    let with_others_between = exit_signal(|layout| unsafe {
        let (a, b) = (HEAP.alloc(layout), HEAP.alloc(layout));
        HEAP.dealloc(a, layout);
        HEAP.dealloc(b, layout);
        HEAP.dealloc(a, layout);
        give_back();
    });
    // SAFETY: as above.
    let written_later = exit_signal(|layout| unsafe {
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
