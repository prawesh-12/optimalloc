# The benchmarks

There are four parts:

| Part | What it is | Where it comes from |
| --- | --- | --- |
| `rust-programs` | 8 programs built on well-known Rust libraries: serde_json, regex, syn, hyper, tokio, fjall and rayon | [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/bench-apps) |
| `small-tests` | 52 tests that each stress one thing, such as frees by other threads | [mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/bench) |
| `c-programs` | 25 C and C++ programs, among them Redis and Ghostscript | [mimalloc-bench](https://github.com/daanx/mimalloc-bench) |
| `frame` | 8 MiB allocated, filled and freed 60 times, with huge pages for all and for none | [frame.c](frame.c) |

None of the first three was made by us.

## Run them

```sh
./bench/setup.sh                          # once, about 10 minutes and 2 GB
./bench/run.sh                            # everything, 10 rounds, about 2.5 hours
ROUNDS=2 ./bench/run.sh small-tests       # or one part, and fewer rounds
                                          # setup.sh takes the name of a part as well, and builds less
python3 bench/tables.py                   # makes BENCHMARKS.md, the chart and the table in the README
```

`setup.sh` tells you which tools are missing. It installs nothing. Everything goes to `~/.cache/optimalloc-bench`, and you can
delete that folder when you are done. Set `WORK` for another place, without a space in its path.

`run.sh` writes over our results. To keep them, set `OUT` to another folder, for `run.sh` and for `tables.py`.

After a change to Optimalloc, run `setup.sh` again. It builds only what is new.

## Run them on GitHub

In a copy of this repository, open Actions, choose Benchmarks and press "Run workflow". It costs nothing for a public
repository, and your own machine stays free. The tables are on the page of the run, with all raw numbers to download.

## How we measure

- Each measurement is a new process.
- In each round all allocators take turns, and who begins moves on. So a machine that gets warm hits all of them alike.
- We take the middle of 10 rounds, not the best.
- Every measurement is in [results](results), one line each, so you can check our tables or make your own.
- All allocators run with their default settings.

## Good to know

- Close other programs, and don't let a laptop run on battery. Below 2 or 3%, a difference is often chance.
- mimalloc is 3.7.3 for the C programs, but 3.5.3 for the Rust programs and small tests. That is the copy in mailloc's
  repository, and a second one can't be linked beside it. The newest version may do better there.
- We leave out three programs of mimalloc-bench, rocksdb, lean and the Linux kernel, as they take very long to build.
- Peak memory of the C programs counts the library file as well. glibc has an advantage there of about 0.5 MB, as it is
  loaded in any case.
- For C programs, Optimalloc and mailloc are built with one flag that needs `RUSTC_BOOTSTRAP=1`. It gives them the same fast
  access to thread data that the C and C++ allocators have.
