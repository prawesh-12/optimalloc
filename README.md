# Optimalloc

[![Tests](https://github.com/prawesh-12/optimalloc/actions/workflows/tests.yml/badge.svg)](https://github.com/prawesh-12/optimalloc/actions/workflows/tests.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> [!WARNING]
> **Optimalloc is experimental. Don't use it in production yet.** An error in a memory allocator can crash your program or
> damage its data. This one passes its tests and ThreadSanitizer, but it is very new, and nobody has run it for long.
> Its interface may still change.

Optimalloc is a memory allocator for 64-bit Linux, written in Rust. It takes the place of the system's `malloc`, for a
Rust program with two lines of code, and for any other program without changing it.

![How Optimalloc works, and its speed and memory next to mimalloc and glibc: 11% faster and 30% less memory than mimalloc](assets/optimalloc.png)

The bars are averages of 8 real Rust programs. In C and C++ programs mimalloc is faster, see [how it compares](#how-it-compares).

The name is made of *optimal* and *malloc*. That is the goal, and [the numbers](BENCHMARKS.md) show how close it is.

- **Fast.** On average faster than glibc, jemalloc and snmalloc in all our benchmarks. mailloc is still faster for whole
  programs, and so are mimalloc and rpmalloc for C and C++ programs.
- **Lean.** It gives memory back while your program runs. On average it needs less than most others, but more than glibc.
- **Careful.** It writes nothing into freed memory, and stops the program when a block is freed twice.
- **Small.** About 3,000 lines of Rust. The only dependency is `libc`.

## How it compares

![Average speed and memory of Optimalloc against six other allocators](bench/results/overview.svg)

Right of the line, Optimalloc is better. 1.13× means it is 1.13 times as fast, or the other one needs 1.13 times as much
memory. These are averages of whole groups of tests, measured on GitHub's machines with 4 threads. The same in words:

<!-- overview -->
| Optimalloc against | Rust programs, speed | C and C++ programs, speed | Small tests, speed | Rust programs, memory | C and C++ programs, memory | Small tests, memory |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mailloc | 4% slower | 7% slower | 10% faster | 11% less | 6% less | 13% less |
| mimalloc | 11% faster | 6% slower | 1.6x as fast | 30% less | 27% less | 38% less |
| jemalloc | 10% faster | 23% faster | 2.2x as fast | 5% more | 5% less | 3% less |
| snmalloc | 7% faster | 3% faster | 1.8x as fast | 16% less | 7% less | 32% less |
| rpmalloc | 6% faster | 6% slower | 1.8x as fast | 7% less | 14% more | 18% less |
| glibc | 30% faster | 38% faster | 2.4x as fast | 26% more | 23% more | 13% more |
<!-- /overview -->

Averages hide things. In most single tests one of the others is better than Optimalloc, a different one each time.
**[BENCHMARKS.md](BENCHMARKS.md) lists all of them**, with every number, how we measured and where we lose. You can
[run them yourself](#run-the-benchmarks) with two commands.

## Use it in a Rust program

Add it to your `Cargo.toml`:

```toml
[dependencies]
optimalloc = { git = "https://github.com/prawesh-12/optimalloc" }
```

Then name it as the allocator in your `main.rs`:

```rust
#[global_allocator]
static HEAP: optimalloc::Optimalloc = optimalloc::Optimalloc;
```

That is all. Every allocation of your program now goes through Optimalloc.

If your program also runs on other systems, use it only on Linux:

```rust
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static HEAP: optimalloc::Optimalloc = optimalloc::Optimalloc;
```

### Give memory back in a quiet moment

You never have to do this, because Optimalloc returns free memory by itself while your program allocates. But when your
program is about to do nothing for a while, it can return everything at once:

```rust
optimalloc::give_back_all(); // all that is free, takes some milliseconds
optimalloc::give_back(); // only the empty pages of this thread, and cheap
```

## Use it with any other program

Build the C library and load it before your program:

```sh
git clone https://github.com/prawesh-12/optimalloc && cd optimalloc
./c/build.sh
cp target/release/liboptimalloc.so /tmp/
LD_PRELOAD=/tmp/liboptimalloc.so python3 my_program.py
```

The path in `LD_PRELOAD` must not have a space in it. We tried it with Python, Node, Ruby, git, g++ and Redis.

## What it needs

- 64-bit Linux. On other systems the crate is empty, so use the `cfg` line above.
- An x86-64 processor. Others may work, but we have not tested one.
- Rust 1.94 or newer. We test with 1.94.1 and 1.100.1.

## When to use something else

- **You need years of proof.** Take jemalloc or mimalloc. They run in very large systems.
- **You run on Windows or macOS.**
- **Your program is tiny, and each 100 KB counts.** Stay with glibc. It is in memory already, so it costs nothing extra.
- **You need profiling, statistics or many settings.** Optimalloc has none. jemalloc has the most.

## What is next

- Weeks of use in real programs, and random tests that run for days.
- Linux on ARM, where memory pages can be larger than 4 KiB.
- macOS and Windows.
- Measurements on servers with many cores.

## How it works

Each thread has its own pages, and each page holds blocks of one size. For each size a thread keeps a short stack of
addresses of free blocks. To allocate is to take the top address, and to free is to put one back. Most requests need
nothing more, and no lock.

Which blocks are free is noted in a table apart from the blocks. So Optimalloc never has to write into memory you have freed,
and a bug in your program that writes there can't lead it astray.

[DESIGN.md](DESIGN.md) explains the rest: how blocks travel home, when memory goes back to the system, and how it uses
huge pages.

## What it checks

Optimalloc stops the program with a message when it notices one of these:

- a block that is freed twice, also when others were freed in between,
- an address that was never the start of a block,
- its own notes overwritten by a stray write.

It can't notice everything. It does not catch reading freed memory, and it puts no guard pages between blocks. To hunt for
bugs, use AddressSanitizer.

## Run the tests

```sh
cargo test                 # the tests
./scripts/check.sh         # the same in debug and release, with 20 random seeds, and under ThreadSanitizer
```

The tests let many threads allocate, resize and free at random, and check that no two blocks overlap. They also check that
memory goes back, and that a wrong free stops the program.

## Run the benchmarks

```sh
./bench/setup.sh           # fetches and builds the tests and all other allocators, nothing is installed
ROUNDS=2 ./bench/run.sh    # a first look in about half an hour
python3 bench/tables.py    # makes BENCHMARKS.md from your numbers
```

[bench/README.md](bench/README.md) has the details. Our raw measurements are in [bench/results](bench/results).

## The other allocators

Please look at them too. We measured these versions, all built from their official source:

| Allocator | Official source | Version for C programs | Version for Rust programs |
| --- | --- | --- | --- |
| mailloc | [commonwarexyz/monorepo](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc) | commit `aaee078` | the same |
| mimalloc | [microsoft/mimalloc](https://github.com/microsoft/mimalloc) | 3.7.3 | 3.5.3, the copy in mailloc's repository |
| jemalloc | [jemalloc/jemalloc](https://github.com/jemalloc/jemalloc) | 5.4.0 | 5.3.1, from [tikv/jemallocator](https://github.com/tikv/jemallocator) 0.7.0 |
| snmalloc | [microsoft/snmalloc](https://github.com/microsoft/snmalloc) | 0.7.6 | 0.7.6, from the crate `snmalloc-rs` |
| rpmalloc | [mjansson/rpmalloc](https://github.com/mjansson/rpmalloc) | commit `b4dce42` | the crate [`rpmalloc`](https://crates.io/crates/rpmalloc) 0.2.2 |
| glibc | [sourceware.org/glibc](https://sourceware.org/glibc/) | 2.43, from Ubuntu 26.04 | the same |

## Thanks

Optimalloc's own code was written from scratch, but not its ideas. The ones we learned most from:

- **snmalloc** sends freed blocks home in messages.
- **mimalloc** gives each page its own list of free blocks.
- **mailloc** keeps addresses of free blocks in arrays. Its team also made the tests for Rust programs that we use.
- **tcmalloc** and **jemalloc** have shown in papers and code how to use huge pages and when to give memory back.
- **[mimalloc-bench](https://github.com/daanx/mimalloc-bench)** collects the C and C++ programs that we use.

Two files of the C library come from mailloc. [NOTICE.md](NOTICE.md) says which.

## Contribute

Found a bug, or a program where Optimalloc does badly? Please open an issue and say how to see it for ourselves. For a change
to the allocator, run `./scripts/check.sh` first. If it should make something faster, include the numbers before and
after, for the other tests as well.

## License

[MIT](LICENSE). The two files from mailloc are under MIT or Apache-2.0, as you like.
