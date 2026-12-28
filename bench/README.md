# How the benchmarks work

The benchmarks compare optimalloc with six other allocators. They have four parts:

| Part | What it runs | Where it comes from |
| --- | --- | --- |
| `rust-programs` | 8 programs that use well-known Rust libraries | [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/bench-apps) |
| `c-programs` | 25 C and C++ programs such as Redis | [mimalloc-bench](https://github.com/daanx/mimalloc-bench) |
| `small-tests` | 52 small tests that repeat one thing many times | [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/bench) |
| `frame` | One test that fills 8 MiB again and again | [frame.c](frame.c) |

Only `frame` was written for optimalloc.

## Run them on your computer

1. Run `./bench/setup.sh`. It downloads and builds everything. This takes about 10 minutes and 2 GB.
2. Run `./bench/run.sh`. It runs all four parts. This takes about 2.5 hours.
3. Run `python3 bench/tables.py`. It writes the results into `BENCHMARKS.md` and the main README.

You can also run one part with fewer rounds:

```sh
ROUNDS=2 ./bench/run.sh small-tests
```

`setup.sh` does not install anything on your system. All files go to `~/.cache/optimalloc-bench`. You can delete this folder later.

`run.sh` replaces the results in this repository. Set `OUT` to another folder to keep them.

## Run them on GitHub

1. Fork this repository.
2. Open the Actions page.
3. Choose Benchmarks and press "Run workflow".

## How we measure

- Every measurement starts a new process.
- Every allocator runs once in each round. The order changes from round to round.
- The tables show the middle value of 10 rounds.
- Every allocator uses its default settings.
- [The results folder](results) has every single measurement.

## What to keep in mind

- **Tuning.** optimalloc was tuned with all of these programs. It may do worse with yours.
- **Shared machines.** GitHub runs other jobs on the same machines. A difference of 3% can be chance.
- **Few threads.** The machines have 4 threads. There are no results for large servers.
- **Two versions of mimalloc.** The Rust parts use version 3.5.3. The C parts use the newer 3.7.3.
- **Library size.** The memory of a C program includes the library file. glibc has an advantage of about 0.5 MB here.
- **Compiler flag.** optimalloc and mailloc use an unstable compiler flag for the C programs. It gives them the same fast access to
  thread data that the C allocators have.
- **Missing programs.** rocksdb, lean and the Linux kernel are left out. They take very long to build.
- **Fixed order.** `frame` always runs the allocators in the same order.

## Versions

| Allocator | C programs and `frame` | Rust programs and small tests |
| --- | --- | --- |
| [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc) | commit `aaee078` | commit `aaee078` |
| [mimalloc](https://github.com/microsoft/mimalloc) | 3.7.3 | 3.5.3 |
| [jemalloc](https://github.com/jemalloc/jemalloc) | 5.4.0 | 5.3.1 from [tikv-jemallocator](https://github.com/tikv/jemallocator) 0.7.0 |
| [snmalloc](https://github.com/microsoft/snmalloc) | 0.7.6 | 0.7.6 from `snmalloc-rs` |
| [rpmalloc](https://github.com/mjansson/rpmalloc) | commit `b4dce42` | the crate `rpmalloc` 0.2.2 |
| [glibc](https://sourceware.org/glibc/) | 2.43 from Ubuntu 26.04 | 2.43 from Ubuntu 26.04 |
