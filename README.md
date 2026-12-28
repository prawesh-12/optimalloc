# optimalloc

[![Tests](https://github.com/prawesh-12/optimalloc/actions/workflows/tests.yml/badge.svg)](https://github.com/prawesh-12/optimalloc/actions/workflows/tests.yml)

optimalloc is a memory allocator for Linux. It is written in Rust.

Every program asks for memory and gives it back later. A memory allocator does this work. You can use optimalloc in place of
the one that comes with your system.

[DESIGN.md](DESIGN.md) explains how it works.

> [!WARNING]
> **Do not use optimalloc in production.** It is an experiment. A bug in a memory allocator can crash your program or damage
> its data.

![A program asks optimalloc for memory. In Rust benchmarks optimalloc is 11% faster than mimalloc and uses 30% less memory. glibc is 15% slower than mimalloc and uses 44% less memory.](assets/optimalloc.png)

The picture shows the average of 8 Rust benchmark programs.

## How fast is it?

optimalloc is fast. It is not the fastest.

<!-- overview -->
| optimalloc against | Rust programs: speed | Rust programs: memory | C and C++ programs: speed | C and C++ programs: memory |
| --- | ---: | ---: | ---: | ---: |
| mailloc | 4% slower | 11% less | 7% slower | 6% less |
| mimalloc | 11% faster | 30% less | 6% slower | 27% less |
| jemalloc | 10% faster | 5% more | 23% faster | 5% less |
| snmalloc | 7% faster | 16% less | 3% faster | 7% less |
| rpmalloc | 6% faster | 7% less | 6% slower | 14% more |
| glibc | 30% faster | 26% more | 38% faster | 23% more |
<!-- /overview -->

- mailloc is faster than optimalloc in both groups.
- glibc uses the least memory in both groups.
- mimalloc and rpmalloc are faster in the C and C++ programs.

Your program can give other results. optimalloc was tuned with the same programs that are in the table. All of them ran on
GitHub machines with 4 threads.

See [all results](BENCHMARKS.md) and [how the benchmarks work](bench/README.md).

## Use it in a Rust program

Add optimalloc to your `Cargo.toml`:

```toml
[dependencies]
optimalloc = { git = "https://github.com/prawesh-12/optimalloc" }
```

Add these lines to your `main.rs`:

```rust
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static HEAP: optimalloc::Optimalloc = optimalloc::Optimalloc;
```

Your program now uses optimalloc for all of its memory.

## Use it with any other program

Build the library and load it before your program starts:

```sh
git clone https://github.com/prawesh-12/optimalloc && cd optimalloc
./c/build.sh
LD_PRELOAD=$PWD/target/release/liboptimalloc.so python3 my_program.py
```

`LD_PRELOAD` tells Linux to use this library in place of the normal `malloc`. The path must not contain a space.

## What you need

- 64-bit Linux on an x86-64 processor
- Rust 1.94 or newer

The Rust tests also pass on ARM. The C library was never tested there.

## How it works

1. Every thread has its own supply of free blocks. Threads rarely wait for each other.
2. A freed block goes back to the thread that owns it.
3. Free memory goes back to Linux after a short time.

## Which errors does it find?

optimalloc stops your program when it finds an error. It cannot find every error:

| Error | Does optimalloc find it? |
| --- | --- |
| Your program frees a block twice | Often |
| Your program frees a wrong address | Sometimes |
| Your program uses a block after it was freed | No |
| Your program writes past the end of a block | No |

AddressSanitizer is the right tool to search for these errors.

## Test it

```sh
cargo test             # runs the tests
./scripts/check.sh     # runs every check
```

GitHub runs every check after each change. It also runs the tests with 200 random seeds every night.

optimalloc was not tested with fuzzing, Miri or loom.

## Thank you

optimalloc uses ideas from these allocators:

- [snmalloc](https://github.com/microsoft/snmalloc) sends freed blocks back in messages.
- [mimalloc](https://github.com/microsoft/mimalloc) keeps free blocks in small pages.
- [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc) stores the addresses of free blocks in arrays.
- [jemalloc](https://github.com/jemalloc/jemalloc) and [tcmalloc](https://github.com/google/tcmalloc) show when to return memory.

The benchmark programs come from mailloc and [mimalloc-bench](https://github.com/daanx/mimalloc-bench). Two files of the C library
are based on mailloc. [NOTICE.md](NOTICE.md) names them.

## Help

Please open an issue if you find a bug. A slow program is also worth an issue. Tell us how to repeat the problem.

Run `./scripts/check.sh` before you open a pull request.

## License

optimalloc uses the [MIT license](LICENSE). The two files based on mailloc use MIT or Apache-2.0.
