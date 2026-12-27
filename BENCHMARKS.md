# Benchmarks

Made by `bench/tables.py` from the measurements in [bench/results](bench/results). [bench/README.md](bench/README.md) says
where the tests come from, how we measure and how to run them yourself.

**The machine:** each part says where it was measured. All allocators take turns on the same machine, so compare them with each
other, but not one part with another. GitHub's machines are shared, so differences of a few percent can be chance. We have no
numbers yet for large servers.

**How to read it:** the numbers are middle values. For speed, more is better, unless the row says otherwise. For memory,
less is better. The last column compares Optimalloc with the best other allocator in that row: 1.10 is 10% better than the
best, and 0.90 is worse. "Cold" is the first pass in a new process, "p99" is the time that 99 of 100 requests stay below.

## On average

| Optimalloc against | Rust programs, speed | Rust programs, memory |
| --- | ---: | ---: |
| mailloc | 13% faster | 14% less |
| mimalloc | 25% faster | 39% less |
| jemalloc | 10% faster | 5% less |
| snmalloc | 8% faster | 15% less |
| rpmalloc | 10% faster | 23% less |
| glibc | 40% faster | 10% more |

## Against the best in each test

The best is another allocator from row to row. Won and lost begin at 2%.

|  | speed won | level | lost | memory won | level | lost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Rust programs, 10 rounds | 6 | 10 | 1 | 1 | 1 | 6 |

## Rust programs

Measured on: 12th Gen Intel(R) Core(TM) i5-12450H, 12 threads, 15 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-48-generic, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json, cold (MB/s) | **251.9** | 253.5 | 229.2 | 220.9 | 234 | 223.6 | 169.6 | 0.99 mailloc |
| json (MB/s) | **258.3** | 257.7 | 225.9 | 230.2 | 243.2 | 230.5 | 171.5 | 1.00 mailloc |
| regex, cold (MB/s) | **1282** | 1290 | 1287 | 1253 | 1282 | 1266 | 1224 | 0.99 mailloc |
| regex (MB/s) | **1301** | 1294 | 1294 | 1264 | 1288 | 1284 | 1225 | 1.01 mailloc |
| syn, cold (MB/s) | **14.23** | 14.2 | 12.76 | 11.93 | 12.58 | 12.48 | 9.45 | 1.00 mailloc |
| syn (MB/s) | **14.37** | 14.41 | 13.04 | 12.29 | 12.76 | 12.93 | 9.736 | 1.00 mailloc |
| http, cold (kreq/s) | **272.2** | 280.9 | 269.3 | 274.1 | 274.2 | 274.6 | 258.2 | 0.97 mailloc |
| http (kreq/s) | **276.8** | 281.8 | 278.9 | 276.2 | 278.3 | 278.2 | 260.9 | 0.98 mailloc |
| tokio channels, cold (Mmsg/s) | **4.369** | 4.349 | 3.716 | 4.364 | 4.226 | 3.841 | 2.628 | 1.00 jemalloc |
| tokio channels (Mmsg/s) | **4.341** | 4.414 | 3.677 | 4.341 | 4.312 | 3.873 | 2.62 | 0.98 mailloc |
| kv store, cold (ops/s) | **337,232** | 188,480 | 152,700 | 281,595 | 313,661 | 297,776 | 249,069 | 1.08 snmalloc |
| kv store (ops/s) | **336,803** | 202,228 | 318,633 | 334,466 | 325,281 | 343,188 | 299,106 | 0.98 rpmalloc |
| http many, cold (req/s) | **295,118** | 281,892 | 249,782 | 278,556 | 277,309 | 264,489 | 194,738 | 1.05 mailloc |
| http many (req/s) | **292,051** | 281,567 | 247,334 | 274,236 | 263,177 | 251,983 | 192,017 | 1.04 mailloc |
| http many, p99 (us, lower is better) | **1762** | 1940 | 2142 | 1872 | 1970 | 2061 | 2730 | 1.06 jemalloc |
| rayon, cold (records/s) | **2,106,097** | 1,052,884 | 754,234 | 1,476,722 | 1,651,106 | 1,725,452 | 1,055,882 | 1.22 rpmalloc |
| rayon (records/s) | **2,169,036** | 1,797,806 | 1,167,230 | 1,552,602 | 1,550,772 | 1,747,019 | 1,248,852 | 1.21 mailloc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json | **58.8** | 61.6 | 90.6 | 59.05 | 62.05 | 60.3 | 60.6 | 1.00 jemalloc |
| regex | **22.95** | 31.2 | 49.35 | 22.55 | 25.6 | 27.8 | 18.1 | 0.79 glibc |
| syn | **66.55** | 74.05 | 107.1 | 92.75 | 76 | 86.2 | 65.1 | 0.98 glibc |
| http | **5.95** | 6.95 | 13.2 | 6.3 | 8.3 | 7.4 | 5.15 | 0.87 glibc |
| tokio channels | **6.5** | 7.6 | 10.9 | 6.9 | 8 | 6.95 | 5.6 | 0.86 glibc |
| kv store | **587.2** | 612.9 | 741.9 | 691 | 817.4 | 615.1 | 532 | 0.91 glibc |
| http many | **33.1** | 46.6 | 67.4 | 26.85 | 33.8 | 91.3 | 24.5 | 0.74 glibc |
| rayon | **1238** | 1289 | 1338 | 1285 | 1437 | 1642 | 1415 | 1.04 jemalloc |

rpmalloc crashed in rayon in 9 of 10 rounds. Its number comes from the others.
