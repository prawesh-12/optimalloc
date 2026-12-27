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

| Optimalloc against | Rust programs, speed | C and C++ programs, speed | Small tests, speed | Rust programs, memory | C and C++ programs, memory | Small tests, memory |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mailloc | 4% slower | 7% slower | 10% faster | 11% less | 6% less | 13% less |
| mimalloc | 11% faster | 6% slower | 1.6x as fast | 30% less | 27% less | 38% less |
| jemalloc | 10% faster | 23% faster | 2.2x as fast | 5% more | 5% less | 3% less |
| snmalloc | 7% faster | 3% faster | 1.8x as fast | 16% less | 7% less | 32% less |
| rpmalloc | 6% faster | 6% slower | 1.8x as fast | 7% less | 14% more | 18% less |
| glibc | 30% faster | 38% faster | 2.4x as fast | 26% more | 23% more | 13% more |

## Against the best in each test

The best is another allocator from row to row. Won and lost begin at 2%.

|  | speed won | level | lost | memory won | level | lost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Rust programs, 10 rounds | 1 | 11 | 5 | 0 | 0 | 8 |
| C and C++ programs, 10 rounds | 0 | 6 | 19 | 1 | 1 | 23 |
| Small tests, 10 rounds | 30 | 12 | 62 | 4 | 7 | 41 |

## Rust programs

Measured on: AMD EPYC 7763 64-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json, cold (MB/s) | **126.4** | 132.7 | 110.8 | 110.6 | 116.1 | 113.9 | 90.68 | 0.95 mailloc |
| json (MB/s) | **127.5** | 133.2 | 111 | 112.1 | 120.9 | 116.6 | 91.87 | 0.96 mailloc |
| regex, cold (MB/s) | **866.9** | 877.2 | 872.2 | 849.8 | 866.2 | 860.6 | 840.7 | 0.99 mailloc |
| regex (MB/s) | **880.7** | 882.3 | 870.4 | 857.7 | 873.4 | 871 | 832 | 1.00 mailloc |
| syn, cold (MB/s) | **7.62** | 7.483 | 6.843 | 6.3 | 6.571 | 6.623 | 5.294 | 1.02 mailloc |
| syn (MB/s) | **7.735** | 7.511 | 6.814 | 6.405 | 6.737 | 6.75 | 5.373 | 1.03 mailloc |
| http, cold (kreq/s) | **82.3** | 83.58 | 83.05 | 83.64 | 81.53 | 83.44 | 81.81 | 0.98 jemalloc |
| http (kreq/s) | **84.41** | 84.9 | 84.11 | 83.6 | 83.73 | 83.7 | 82.04 | 0.99 mailloc |
| tokio channels, cold (Mmsg/s) | **2.788** | 2.839 | 2.413 | 2.721 | 2.764 | 2.638 | 1.788 | 0.98 mailloc |
| tokio channels (Mmsg/s) | **2.82** | 2.856 | 2.402 | 2.728 | 2.792 | 2.644 | 1.786 | 0.99 mailloc |
| kv store, cold (ops/s) | **77,956** | 77,378 | 77,132 | 67,046 | 70,254 | 71,622 | 61,388 | 1.01 mailloc |
| kv store (ops/s) | **74,103** | 78,025 | 76,446 | 71,371 | 70,221 | 76,384 | 72,197 | 0.95 mailloc |
| http many, cold (req/s) | **60,900** | 59,893 | 55,816 | 58,415 | 57,514 | 58,612 | 46,235 | 1.02 mailloc |
| http many (req/s) | **60,398** | 60,775 | 54,918 | 58,001 | 57,761 | 58,916 | 46,795 | 0.99 mailloc |
| http many, p99 (us, lower is better) | **8344** | 8288 | 9325 | 8716 | 8703 | 8505 | 10,881 | 0.99 mailloc |
| rayon, cold (records/s) | **1,050,387** | 1,438,761 | 772,395 | 784,763 | 931,997 | 980,252 | 595,537 | 0.73 mailloc |
| rayon (records/s) | **1,117,893** | 1,429,595 | 803,194 | 878,100 | 929,522 | 994,355 | 737,488 | 0.78 mailloc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json | **62.05** | 64.6 | 93.65 | 59.25 | 65.8 | 60.3 | 60.8 | 0.95 jemalloc |
| regex | **25.35** | 33.3 | 51.7 | 22.65 | 28.65 | 27.7 | 18.25 | 0.72 glibc |
| syn | **69.1** | 76 | 109.5 | 101 | 79.1 | 86.2 | 65 | 0.94 glibc |
| http | **9.2** | 9.7 | 15.7 | 6.7 | 11.6 | 7.6 | 5.6 | 0.61 glibc |
| tokio channels | **10.15** | 10.85 | 13.6 | 7.15 | 12 | 7.3 | 5.55 | 0.55 glibc |
| kv store | **581.4** | 617.6 | 724.8 | 804.5 | 1050 | 613.8 | 532.8 | 0.92 glibc |
| http many | **30.55** | 40.1 | 35.75 | 23.35 | 31.65 | 56 | 21.6 | 0.71 glibc |
| rayon | **1193** | 1255 | 1269 | 1161 | 1285 | 1359 | 1334 | 0.97 jemalloc |

rpmalloc crashed in rayon in 2 of 10 rounds. Its number comes from the others.

## C and C++ programs

Measured on: AMD EPYC 9V45 96-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cfrac (s, lower is better) | **2.862** | 2.819 | 2.802 | 2.867 | 2.797 | 2.77 | 2.841 | 0.97 rpmalloc |
| espresso (s, lower is better) | **3.017** | 3.006 | 3.031 | 3.054 | 2.962 | 2.968 | 3.324 | 0.98 snmalloc |
| barnes (s, lower is better) | **1.635** | 1.666 | 1.654 | 1.701 | 1.677 | 1.699 | 1.683 | 1.01 mimalloc |
| redis (s, lower is better) | **2.48** | 2.56 | 2.83 | 3.04 | 2.44 | 2.57 | 2.96 | 0.98 snmalloc |
| larsonN (s, lower is better) | **6.395** | 5.893 | 6.181 | 7.26 | 7.178 | 5.547 | 8.047 | 0.87 rpmalloc |
| larsonN-sized (s, lower is better) | **6.44** | 5.866 | 6.062 | 6.599 | 7.367 | 5.576 | 8.189 | 0.87 rpmalloc |
| mstressN (s, lower is better) | **0.1501** | 0.1262 | 0.1194 | 0.3841 | 0.1777 | 0.1925 | 0.1754 | 0.80 mimalloc |
| rptestN (s, lower is better) | **0.1344** | 0.1174 | 0.1199 | 0.1479 | 0.1593 | 0.1234 | 0.3112 | 0.87 mailloc |
| gs (s, lower is better) | **0.2363** | 0.2332 | 0.2351 | 0.2336 | 0.2372 | 0.2315 | 0.2325 | 0.98 rpmalloc |
| alloc-test1 (s, lower is better) | **2.744** | 2.697 | 2.702 | 2.747 | 2.756 | 2.703 | 3.315 | 0.98 mailloc |
| alloc-testN (s, lower is better) | **3.223** | 3.122 | 3.027 | 3.086 | 3.112 | 3.063 | 3.727 | 0.94 mimalloc |
| sh6benchN (s, lower is better) | **0.433** | 0.3028 | 0.3197 | 0.6711 | 0.3643 | 0.3176 | 1.968 | 0.70 mailloc |
| sh8benchN (s, lower is better) | **1.286** | 0.9366 | 0.8418 | 1.989 | 0.9943 | 0.868 | 4.589 | 0.65 mimalloc |
| xmalloc-testN (s, lower is better) | **0.4315** | 0.3555 | 0.3655 | 0.6035 | 0.307 | 0.32 | 2.975 | 0.71 snmalloc |
| cache-scratch1 (s, lower is better) | **0.8963** | 0.8859 | 0.8815 | 0.8909 | 0.89 | 0.8859 | 0.8716 | 0.97 glibc |
| cache-scratchN (s, lower is better) | **0.4716** | 0.4492 | 0.4473 | 0.4334 | 0.4584 | 0.4325 | 0.4347 | 0.92 rpmalloc |
| cache-thrash1 (s, lower is better) | **0.8953** | 0.8957 | 0.8894 | 0.8896 | 0.892 | 0.8879 | 0.8909 | 0.99 rpmalloc |
| cache-thrashN (s, lower is better) | **0.4663** | 0.4449 | 0.4453 | 0.4306 | 0.4561 | 0.4289 | 0.4311 | 0.92 rpmalloc |
| glibc-simple (s, lower is better) | **1.064** | 1.024 | 1.035 | 1.34 | 1.008 | 0.9555 | 2.59 | 0.90 rpmalloc |
| glibc-thread (s, lower is better) | **1.539** | 1.466 | 1.703 | 1.684 | 1.539 | 1.514 | 2.212 | 0.95 mailloc |
| malloc-large (s, lower is better) | **1.018** | 0.9652 | 0.997 | 11.26 | 3.3 | 1.265 | 1.63 | 0.95 mailloc |
| mleak10 (s, lower is better) | **0.1431** | 0.1259 | 0.1285 | 0.131 | 0.141 | 0.1201 | 0.1181 | 0.83 glibc |
| mleak100 (s, lower is better) | **1.203** | 1.164 | 1.188 | 1.284 | 1.201 | 1.164 | 1.161 | 0.97 glibc |
| rbstress1 (s, lower is better) | **3.46** | 3.453 | 3.477 | 3.424 | 3.481 | 3.453 | 3.43 | 0.99 jemalloc |
| rbstressN (s, lower is better) | **4.038** | 4.203 | 4.42 | 4.037 | 4.054 | 4.181 | 3.919 | 0.97 glibc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cfrac | **4.223** | 4.27 | 5.395 | 5.309 | 4.229 | 2.965 | 3.158 | 0.70 rpmalloc |
| espresso | **4.82** | 4.555 | 10.87 | 6.084 | 5.32 | 3.775 | 2.777 | 0.58 glibc |
| barnes | **63.45** | 65.65 | 66.62 | 59.59 | 58.69 | 56.93 | 56.81 | 0.90 glibc |
| redis | **8.945** | 12.17 | 16.87 | 9.939 | 8.701 | 7.877 | 7.439 | 0.83 glibc |
| larsonN | **43.94** | 54.53 | 69.53 | 44.76 | 55.45 | 60.79 | 42.02 | 0.96 glibc |
| larsonN-sized | **43.54** | 55.47 | 68.37 | 47.04 | 56.8 | 60.47 | 42.27 | 0.97 glibc |
| mstressN | **55.62** | 65.79 | 109.7 | 45.74 | 71.13 | 57.62 | 72.83 | 0.82 jemalloc |
| rptestN | **21.52** | 29.22 | 29.52 | 22.49 | 19.6 | 18.24 | 13.54 | 0.63 glibc |
| gs | **35.21** | 35.25 | 35.19 | 35.25 | 35.23 | 35.26 | 35.26 | 1.00 mimalloc |
| alloc-test1 | **15.1** | 17.89 | 17.66 | 12.85 | 15.08 | 13.54 | 14.15 | 0.85 jemalloc |
| alloc-testN | **15.69** | 22.22 | 19.75 | 13.85 | 16 | 15.67 | 15.19 | 0.88 jemalloc |
| sh6benchN | **305.2** | 306.5 | 262.7 | 267.5 | 314 | 298.4 | 413.1 | 0.86 mimalloc |
| sh8benchN | **158.3** | 148.3 | 192.7 | 198.9 | 175.4 | 132 | 169.4 | 0.83 rpmalloc |
| xmalloc-testN | **49.2** | 55.09 | 66.72 | 96.79 | 66.38 | 40.58 | 44.05 | 0.82 rpmalloc |
| cache-scratch1 | **5.492** | 5.594 | 7.551 | 4.488 | 5.385 | 3.963 | 3.678 | 0.67 glibc |
| cache-scratchN | **5.645** | 5.609 | 7.621 | 4.547 | 5.578 | 4.004 | 3.711 | 0.66 glibc |
| cache-thrash1 | **5.494** | 5.586 | 7.545 | 4.457 | 5.326 | 3.967 | 3.688 | 0.67 glibc |
| cache-thrashN | **5.643** | 5.605 | 7.623 | 4.545 | 5.484 | 3.984 | 3.711 | 0.66 glibc |
| glibc-simple | **3.195** | 3.096 | 4.586 | 4.727 | 3.477 | 2.062 | 1.758 | 0.55 glibc |
| glibc-thread | **4.084** | 4.516 | 14.62 | 6.082 | 6.264 | 4.293 | 2.258 | 0.55 glibc |
| malloc-large | **536.5** | 581.7 | 589.7 | 428.8 | 659.3 | 480.1 | 522 | 0.80 jemalloc |
| mleak10 | **3.514** | 3.117 | 4.848 | 5.186 | 3.889 | 2.482 | 2.16 | 0.61 glibc |
| mleak100 | **3.801** | 3.17 | 4.844 | 5.18 | 4 | 2.594 | 2.459 | 0.65 glibc |
| rbstress1 | **126.1** | 121.5 | 120.8 | 108.8 | 110.2 | 131 | 102.3 | 0.81 glibc |
| rbstressN | **107.7** | 110.3 | 116 | 113.1 | 118.7 | 114 | 111 | 1.02 mailloc |

## Small tests

Measured on: AMD EPYC 9V74 80-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pair 16 B, cold (Mops/s) | **428.4** | 276 | 272.9 | 242.9 | 269.2 | 181.6 | 180.3 | 1.55 mailloc |
| pair 16 B (Mops/s) | **470** | 277.6 | 260 | 243.2 | 280.6 | 181.9 | 174.5 | 1.67 snmalloc |
| pair 64 B, cold (Mops/s) | **427.8** | 320.6 | 268.7 | 240.8 | 270.1 | 182.1 | 182.3 | 1.33 mailloc |
| pair 64 B (Mops/s) | **469.7** | 326.4 | 257.3 | 241.1 | 279 | 181.9 | 174.4 | 1.44 mailloc |
| pair 256 B, cold (Mops/s) | **401.7** | 316.2 | 210.3 | 232.5 | 280.5 | 165.7 | 174 | 1.27 mailloc |
| pair 256 B (Mops/s) | **469** | 327.5 | 214.7 | 232.5 | 271.2 | 166 | 172.9 | 1.43 mailloc |
| pair 1 KiB, cold (Mops/s) | **431** | 313.2 | 182.2 | 207.3 | 260 | 147.7 | 173.1 | 1.38 mailloc |
| pair 1 KiB (Mops/s) | **470.4** | 323.9 | 183.2 | 207.6 | 264.1 | 147.4 | 174.1 | 1.45 mailloc |
| pair 4 KiB, cold (Mops/s) | **429.2** | 321 | 71.89 | 142.4 | 185.8 | 120.5 | 66.55 | 1.34 mailloc |
| pair 4 KiB (Mops/s) | **468.3** | 320.6 | 72.23 | 142.8 | 193.3 | 120 | 66.61 | 1.46 mailloc |
| pair 16 KiB, cold (Mops/s) | **341.3** | 220.5 | 53.95 | 53.02 | 165.9 | 128.4 | 66.49 | 1.55 mailloc |
| pair 16 KiB (Mops/s) | **363.9** | 243.7 | 57.18 | 53.27 | 186.4 | 128.5 | 66.66 | 1.49 mailloc |
| pair 64 KiB, cold (Mops/s) | **176.4** | 221.2 | 56.1 | 4.185 | 171.6 | 92.18 | 62.99 | 0.80 mailloc |
| pair 64 KiB (Mops/s) | **199.9** | 243.1 | 57.12 | 4.186 | 189.7 | 92.24 | 63.13 | 0.82 mailloc |
| pair 256 KiB, cold (Mops/s) | **172.4** | 91.98 | 52.47 | 4.159 | 19.04 | 97.17 | 64.59 | 1.77 rpmalloc |
| pair 256 KiB (Mops/s) | **185.2** | 105.6 | 57.08 | 4.165 | 20.31 | 97.22 | 64.89 | 1.75 mailloc |
| pair 1 MiB, cold (Mops/s) | **184.1** | 73.75 | 2.328 | 4.188 | 5.524 | 97.37 | 61.88 | 1.89 rpmalloc |
| pair 1 MiB (Mops/s) | **185.5** | 65.13 | 2.42 | 4.203 | 6.71 | 97.34 | 64.15 | 1.91 rpmalloc |
| bulk 32 B in order, cold (Mops/s) | **147.4** | 180.7 | 140 | 41.45 | 58.66 | 52.07 | 22.69 | 0.82 mailloc |
| bulk 32 B in order (Mops/s) | **195.9** | 214.3 | 177.4 | 51.12 | 108.8 | 66.78 | 24.91 | 0.91 mailloc |
| bulk 32 B shuffled, cold (Mops/s) | **87.32** | 112.6 | 47.17 | 36.32 | 37.73 | 33.68 | 7.891 | 0.78 mailloc |
| bulk 32 B shuffled (Mops/s) | **103.9** | 120.8 | 50.23 | 42.49 | 51.43 | 38.18 | 8.546 | 0.86 mailloc |
| bulk 512 B shuffled, cold (Mops/s) | **34.88** | 41.3 | 25.45 | 6.127 | 7.143 | 8.293 | 4.341 | 0.84 mailloc |
| bulk 512 B shuffled (Mops/s) | **52.43** | 59.67 | 28.62 | 8.846 | 14.1 | 14.44 | 6.12 | 0.88 mailloc |
| churn small, cold (Mops/s) | **113.5** | 116.9 | 71.83 | 102.9 | 115.9 | 108.9 | 83.62 | 0.97 mailloc |
| churn small (Mops/s) | **117.6** | 117.7 | 76.94 | 103.3 | 121.1 | 109.3 | 83.6 | 0.97 snmalloc |
| churn medium, cold (Mops/s) | **103.1** | 112 | 64.69 | 77.91 | 73.86 | 57.65 | 49.53 | 0.92 mailloc |
| churn medium (Mops/s) | **107.7** | 115.2 | 64.5 | 78.84 | 78.49 | 57.75 | 49.89 | 0.94 mailloc |
| churn mixed, cold (Mops/s) | **107.5** | 110.9 | 72.17 | 82.94 | 82.12 | 78.7 | 58.67 | 0.97 mailloc |
| churn mixed (Mops/s) | **113.7** | 115.6 | 73.88 | 84.07 | 84.99 | 78.9 | 59.32 | 0.98 mailloc |
| churn skewed, cold (Mops/s) | **123.7** | 126.7 | 74.61 | 111.9 | 111.8 | 105.4 | 69.57 | 0.98 mailloc |
| churn skewed (Mops/s) | **131.1** | 132 | 75.5 | 113.2 | 118.8 | 107.6 | 69.94 | 0.99 mailloc |
| churn mixed 4 threads, cold (Mops/s) | **223** | 250.5 | 187.1 | 189.7 | 179.9 | 186.8 | 141.7 | 0.89 mailloc |
| churn mixed 4 threads (Mops/s) | **250** | 267.9 | 197.9 | 190.9 | 200.5 | 187.2 | 144.4 | 0.93 mailloc |
| churn mixed 8 threads, cold (Mops/s) | **233.3** | 256.9 | 193.4 | 186.3 | 188.6 | 182.2 | 139.1 | 0.91 mailloc |
| churn mixed 8 threads (Mops/s) | **245.3** | 266.7 | 195.2 | 188.8 | 198.1 | 182.4 | 140.1 | 0.92 mailloc |
| churn mixed 16 threads, cold (Mops/s) | **239** | 253.6 | 189.2 | 183.3 | 192.8 | 180 | 136.7 | 0.94 mailloc |
| churn mixed 16 threads (Mops/s) | **241.6** | 262.9 | 190.4 | 185.1 | 194.5 | 179.8 | 136 | 0.92 mailloc |
| churn skewed 8 threads, cold (Mops/s) | **258.1** | 268.5 | 252.7 | 237 | 230.2 | 215 | 166.5 | 0.96 mailloc |
| churn skewed 8 threads (Mops/s) | **269.4** | 278.3 | 261.1 | 240.2 | 243.8 | 215.1 | 165.4 | 0.97 mailloc |
| churn mixed oversubscribed, cold (Mops/s) | **242.4** | 263.3 | 189.9 | 183.8 | 193.1 | 179.9 | 140.6 | 0.92 mailloc |
| churn mixed oversubscribed (Mops/s) | **243.1** | 262.1 | 189.7 | 185.2 | 191 | 179 | 140.6 | 0.93 mailloc |
| churn large set, cold (Mops/s) | **13.07** | 15.3 | 5.418 | 5.855 | 5.207 | 4.502 | 3.543 | 0.85 mailloc |
| churn large set (Mops/s) | **14.4** | 17.52 | 5.502 | 7.858 | 8.043 | 4.503 | 4.476 | 0.82 mailloc |
| churn with work, cold (Mops/s) | **1.956** | 2.016 | 2.141 | 2.128 | 2.012 | 2.14 | 1.978 | 0.91 mimalloc |
| churn with work (Mops/s) | **1.96** | 2.025 | 2.143 | 2.109 | 2.005 | 2.143 | 1.975 | 0.91 mimalloc |
| larson 8 threads, cold (Mops/s) | **183.5** | 196.3 | 160.6 | 160.1 | 145.7 | 147.8 | 153.7 | 0.93 mailloc |
| larson 8 threads (Mops/s) | **196.1** | 204.4 | 163.3 | 162.4 | 153 | 152.5 | 153.2 | 0.96 mailloc |
| ring 4 threads, cold (Mops/s) | **115.6** | 113.1 | 63.97 | 208.1 | 63.2 | 134.8 | 54.39 | 0.56 jemalloc |
| ring 4 threads (Mops/s) | **124.4** | 174.2 | 68.44 | 216.2 | 87.97 | 138.2 | 55.78 | 0.58 jemalloc |
| ring 8 threads, cold (Mops/s) | **120.6** | 128.5 | 61.7 | 114 | 66.68 | 104.5 | 33.41 | 0.94 mailloc |
| ring 8 threads (Mops/s) | **144.9** | 135.1 | 55.25 | 111.9 | 71.07 | 103.5 | 33.88 | 1.07 mailloc |
| channel 1 pair, cold (Mops/s) | **19.12** | 9.875 | 16.12 | 17.09 | 9.832 | 9.062 | 2.526 | 1.12 jemalloc |
| channel 1 pair (Mops/s) | **9.187** | 8.809 | 16.4 | 16.72 | 9.312 | 8.788 | 2.575 | 0.55 jemalloc |
| channel 4 pairs, cold (Mops/s) | **29.92** | 33.18 | 36.95 | 35.26 | 24.58 | 33.15 | 25.47 | 0.81 mimalloc |
| channel 4 pairs (Mops/s) | **30.44** | 31.94 | 37.37 | 35.85 | 23.68 | 32.71 | 21.92 | 0.81 mimalloc |
| shared table 8 threads, cold (Mops/s) | **62.45** | 84.65 | 50.01 | 73.8 | 30.72 | 56.98 | 8.241 | 0.74 mailloc |
| shared table 8 threads (Mops/s) | **68.35** | 91.46 | 51.64 | 74.97 | 31.88 | 59.9 | 8.381 | 0.75 mailloc |
| thread lifecycle, cold (Mops/s) | **58.32** | 62.62 | 51.53 | 30.86 | 48.37 | 59.76 | 54.62 | 0.93 mailloc |
| thread lifecycle (Mops/s) | **76.76** | 68.87 | 56.83 | 30.54 | 58.88 | 60.23 | 54.31 | 1.11 mailloc |
| worker start, cold (Mops/s) | **11.11** | 4.604 | 33.16 | 1.621 | 5.794 | 2.886 | 2.063 | 0.34 mimalloc |
| worker start (Mops/s) | **30.08** | 58.35 | 68.1 | 2.535 | 6.966 | 6.077 | 2.455 | 0.44 mimalloc |
| cache scratch 8 threads, cold (Mops/s) | **14,296** | 14,344 | 14,310 | 14,428 | 14,218 | 14,521 | 11,920 | 0.98 rpmalloc |
| cache scratch 8 threads (Mops/s) | **14,528** | 14,532 | 14,501 | 14,536 | 14,558 | 14,500 | 12,268 | 1.00 snmalloc |
| cache thrash 8 threads, cold (Mops/s) | **14,122** | 14,423 | 14,315 | 14,485 | 14,020 | 14,367 | 14,489 | 0.97 glibc |
| cache thrash 8 threads (Mops/s) | **14,479** | 14,561 | 14,456 | 14,537 | 14,474 | 14,458 | 13,675 | 0.99 mailloc |
| hash map, cold (Mops/s) | **7.852** | 8.279 | 6.049 | 5.546 | 4.998 | 4.745 | 3.185 | 0.95 mailloc |
| hash map (Mops/s) | **7.789** | 8.358 | 6.088 | 5.823 | 5.908 | 5.054 | 3.466 | 0.93 mailloc |
| btree map, cold (Mops/s) | **4.34** | 4.676 | 3.842 | 3.904 | 3.654 | 3.468 | 2.849 | 0.93 mailloc |
| btree map (Mops/s) | **4.481** | 4.723 | 3.934 | 4.304 | 3.873 | 3.728 | 2.887 | 0.95 mailloc |
| strings, cold (Mops/s) | **6.564** | 6.917 | 6.551 | 5.637 | 6.51 | 6.035 | 5.522 | 0.95 mailloc |
| strings (Mops/s) | **6.689** | 6.978 | 6.616 | 5.748 | 6.819 | 6.118 | 5.847 | 0.96 mailloc |
| linked list, cold (Mops/s) | **150.6** | 179.6 | 148.9 | 65.32 | 89.25 | 92.84 | 29.54 | 0.84 mailloc |
| linked list (Mops/s) | **177.2** | 194.1 | 155.2 | 73.83 | 111.6 | 108.6 | 29.74 | 0.91 mailloc |
| binary trees, cold (Mops/s) | **80.09** | 84.12 | 87.47 | 52.84 | 68.93 | 68.2 | 26.04 | 0.92 mimalloc |
| binary trees (Mops/s) | **92.36** | 98.52 | 101.7 | 55.8 | 82.35 | 71.52 | 26.51 | 0.91 mimalloc |
| tree rewrite, cold (Mops/s) | **135.8** | 113.3 | 104.7 | 53.61 | 98.98 | 78.83 | 33.79 | 1.20 mailloc |
| tree rewrite (Mops/s) | **144.1** | 114.7 | 104.8 | 53.81 | 102.1 | 78.61 | 33.44 | 1.26 mailloc |
| binary trees with work, cold (Mops/s) | **51.48** | 51.86 | 47.92 | 34.88 | 40.18 | 41.65 | 23.5 | 0.99 mailloc |
| binary trees with work (Mops/s) | **51.79** | 52.23 | 47.34 | 34.98 | 39.85 | 41.85 | 23.44 | 0.99 mailloc |
| vec growth, cold (Mops/s) | **1472** | 1387 | 1171 | 275.9 | 657.1 | 193.1 | 1409 | 1.04 glibc |
| vec growth (Mops/s) | **1718** | 1508 | 1297 | 281.1 | 889.6 | 195.8 | 1758 | 0.98 glibc |
| string growth, cold (Mops/s) | **1742** | 1685 | 1694 | 1702 | 1486 | 1060 | 1756 | 0.99 glibc |
| string growth (Mops/s) | **1811** | 1734 | 1725 | 1750 | 1602 | 1072 | 1813 | 1.00 glibc |
| many vectors, cold (Mops/s) | **482.5** | 254 | 244.4 | 220.7 | 243.8 | 312.8 | 296.7 | 1.54 rpmalloc |
| many vectors (Mops/s) | **558.1** | 258.6 | 249.7 | 240.1 | 269.6 | 340.3 | 303.4 | 1.64 rpmalloc |
| realloc random, cold (Mops/s) | **8.79** | 10.05 | 8.017 | 5.224 | 7.479 | 6.352 | 4.783 | 0.87 mailloc |
| realloc random (Mops/s) | **8.962** | 9.93 | 8.07 | 5.344 | 7.534 | 6.377 | 4.69 | 0.90 mailloc |
| medium blocks, cold (Mops/s) | **0.8965** | 1.136 | 0.9095 | 0.437 | 0.44 | 0.967 | 0.21 | 0.79 mailloc |
| medium blocks (Mops/s) | **0.9935** | 1.179 | 0.9365 | 0.5075 | 0.4765 | 1.166 | 0.2095 | 0.84 mailloc |
| large blocks, cold (Mops/s) | **0.092** | 0.089 | 0.088 | 0.001 | 0.008 | 0.001 | 0.0365 | 1.03 mailloc |
| large blocks (Mops/s) | **0.104** | 0.105 | 0.0985 | 0.001 | 0.01 | 0.001 | 0.094 | 0.99 mailloc |
| burst retention (MiB, lower is better) | **14.78** | 109.3 | 264.6 | 268.5 | 263 | 224.2 | 0.203 | 0.01 glibc |
| half freed (MiB, lower is better) | **153.7** | 158 | 156.6 | 156.8 | 155.1 | 153.1 | 183.2 | 1.00 rpmalloc |
| phase churn (MiB, lower is better) | **164.8** | 184.8 | 183 | 157.4 | 151.4 | 197.5 | 138.1 | 0.84 glibc |
| latency churn 1 thread, p50 (ns, lower is better) | **3.125** | 4.219 | 7.516 | 4.617 | 5.156 | 5.867 | 7.508 | 1.35 mailloc |
| latency churn 1 thread, p99 (ns, lower is better) | **5.953** | 6.726 | 10.95 | 17.68 | 8.75 | 8.367 | 13.93 | 1.13 mailloc |
| latency churn 1 thread, p999 (ns, lower is better) | **9.547** | 10.8 | 27.77 | 23.23 | 18.55 | 12.28 | 56.56 | 1.13 mailloc |
| latency churn 8 threads, p50 (ns, lower is better) | **5.328** | 5.625 | 8.922 | 7.359 | 8.297 | 10.02 | 12.05 | 1.06 mailloc |
| latency churn 8 threads, p99 (ns, lower is better) | **10.41** | 10.48 | 15.26 | 28.17 | 15.5 | 15.02 | 24.42 | 1.01 mailloc |
| latency churn 8 threads, p999 (ns, lower is better) | **19.33** | 20.57 | 70.34 | 41.39 | 33.25 | 32.23 | 130.9 | 1.06 mailloc |
| latency remote frees, p50 (ns, lower is better) | **4.688** | 4.39 | 8.938 | 17.22 | 5.938 | 12.98 | 21.91 | 0.94 mailloc |
| latency remote frees, p99 (ns, lower is better) | **78.41** | 313.1 | 121.7 | 47.25 | 346.5 | 25.05 | 205.9 | 0.32 rpmalloc |
| latency remote frees, p999 (ns, lower is better) | **199.2** | 376.8 | 253.8 | 118.6 | 545 | 83.88 | 464.3 | 0.42 rpmalloc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pair 16 B | **3** | 3 | 5.2 | 2.8 | 5.8 | 3.15 | 2.2 | 0.73 glibc |
| pair 64 B | **3** | 3 | 5.1 | 2.8 | 5.8 | 3.1 | 2.25 | 0.75 glibc |
| pair 256 B | **3** | 3 | 5.2 | 2.8 | 5.9 | 3.1 | 2.2 | 0.73 glibc |
| pair 1 KiB | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.2 | 2.25 | 0.75 glibc |
| pair 4 KiB | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.2 | 2.3 | 0.77 glibc |
| pair 16 KiB | **2.5** | 3 | 5.1 | 2.8 | 5.9 | 3.15 | 2.25 | 0.90 glibc |
| pair 64 KiB | **3** | 3 | 5.2 | 2.8 | 5.95 | 3.15 | 2.2 | 0.73 glibc |
| pair 256 KiB | **2.5** | 3 | 5.2 | 2.8 | 5.85 | 3.1 | 2.2 | 0.88 glibc |
| pair 1 MiB | **2.5** | 2.45 | 5.15 | 2.8 | 4.15 | 3.1 | 2.2 | 0.88 glibc |
| bulk 32 B in order | **50.4** | 51.5 | 67.1 | 49.8 | 59.1 | 50.1 | 63.3 | 0.99 jemalloc |
| bulk 32 B shuffled | **50.9** | 51.5 | 67.1 | 49.8 | 59.1 | 50.1 | 63.3 | 0.98 jemalloc |
| bulk 512 B shuffled | **269.2** | 269.6 | 271.2 | 328 | 276.1 | 269.2 | 274.3 | 1.00 rpmalloc |
| churn small | **3.5** | 3.5 | 7.1 | 3.2 | 6.3 | 3.5 | 2.6 | 0.74 glibc |
| churn medium | **6.5** | 8.5 | 11.1 | 6.2 | 9.55 | 6.8 | 5.4 | 0.83 glibc |
| churn mixed | **5.9** | 6.4 | 9.1 | 5.5 | 8.8 | 6 | 4.9 | 0.83 glibc |
| churn skewed | **4.8** | 5 | 15.1 | 5.2 | 7.6 | 6.3 | 3.95 | 0.82 glibc |
| churn mixed 4 threads | **14.35** | 18.8 | 27.25 | 13.9 | 17.6 | 19.4 | 12.9 | 0.90 glibc |
| churn mixed 8 threads | **25.8** | 30.65 | 61.1 | 25.3 | 29.2 | 35.75 | 23.2 | 0.90 glibc |
| churn mixed 16 threads | **53.55** | 51.5 | 117.4 | 48.85 | 52.35 | 70.55 | 44.1 | 0.82 glibc |
| churn skewed 8 threads | **17.6** | 20.95 | 116.2 | 20.2 | 24.55 | 31.9 | 15.45 | 0.88 glibc |
| churn mixed oversubscribed | **52** | 52.2 | 118.3 | 48.45 | 53.7 | 71.5 | 44.3 | 0.85 glibc |
| churn large set | **2104** | 2112 | 2203 | 2510 | 2182 | 2101 | 2103 | 1.00 rpmalloc |
| churn with work | **5.9** | 6.4 | 9.1 | 5.4 | 8.5 | 6 | 4.8 | 0.81 glibc |
| larson 8 threads | **22.5** | 20.8 | 19.2 | 12.55 | 22 | 20.2 | 15.2 | 0.56 jemalloc |
| ring 4 threads | **5.5** | 12.5 | 11.1 | 6.35 | 8.5 | 11.4 | 4.5 | 0.82 glibc |
| ring 8 threads | **8** | 21.95 | 15.2 | 13.85 | 11 | 20.1 | 9.3 | 1.16 glibc |
| channel 1 pair | **3.5** | 3.8 | 7.1 | 3.9 | 6.7 | 6 | 2.75 | 0.79 glibc |
| channel 4 pairs | **6.35** | 6.55 | 11.2 | 7.25 | 8.25 | 14.95 | 4.1 | 0.65 glibc |
| shared table 8 threads | **48.8** | 55.45 | 67.2 | 40.95 | 128.3 | 81.85 | 30.55 | 0.63 glibc |
| thread lifecycle | **5.65** | 6.4 | 12.1 | 4.6 | 9.6 | 6.2 | 3.5 | 0.62 glibc |
| worker start | **24.15** | 32.7 | 23.75 | 25.15 | 36.1 | 47.95 | 19.65 | 0.81 glibc |
| cache scratch 8 threads | **3.1** | 3.15 | 5.05 | 3.9 | 6 | 3.3 | 2.5 | 0.81 glibc |
| cache thrash 8 threads | **3.1** | 3.2 | 5.05 | 3.8 | 6 | 3.35 | 2.4 | 0.77 glibc |
| hash map | **161.4** | 198.9 | 231.2 | 170.7 | 226.1 | 169.6 | 197.6 | 1.05 rpmalloc |
| btree map | **37.3** | 38.6 | 39.1 | 37.3 | 42.35 | 38.8 | 45.15 | 1.00 jemalloc |
| strings | **15.6** | 17.2 | 19.1 | 17 | 20.7 | 17.2 | 16.3 | 1.04 glibc |
| linked list | **26.8** | 28.4 | 35.1 | 34.4 | 51.8 | 34.8 | 32.8 | 1.06 mailloc |
| binary trees | **5.5** | 6.1 | 7.1 | 4.9 | 8.75 | 5.1 | 6.2 | 0.89 jemalloc |
| tree rewrite | **5.1** | 6.1 | 7.1 | 4.9 | 8 | 5.1 | 6.2 | 0.96 jemalloc |
| binary trees with work | **6.1** | 8.2 | 9.2 | 6.9 | 11.8 | 7.1 | 6.2 | 1.02 glibc |
| vec growth | **11.3** | 13.2 | 29.1 | 17.7 | 25.4 | 15.9 | 10 | 0.88 glibc |
| string growth | **7.3** | 11.2 | 21.1 | 9.7 | 14.2 | 11.5 | 6.2 | 0.85 glibc |
| many vectors | **22.8** | 22.4 | 23.1 | 27.5 | 28.5 | 22.4 | 18.4 | 0.81 glibc |
| realloc random | **19.1** | 24.8 | 19.1 | 16.95 | 19.3 | 19.6 | 16.6 | 0.87 glibc |
| medium blocks | **56.8** | 67.55 | 123.1 | 57.4 | 69.7 | 98.3 | 53.2 | 0.94 glibc |
| large blocks | **19.8** | 23.9 | 22.6 | 24.3 | 27.25 | 20.5 | 18.25 | 0.92 glibc |
| burst retention | **265.1** | 265.6 | 269.1 | 271.4 | 267.2 | 267.2 | 266.4 | 1.00 mailloc |
| half freed | **156.7** | 160.3 | 161.1 | 159.7 | 159.2 | 156.2 | 185.5 | 1.00 rpmalloc |
| phase churn | **220.1** | 284.8 | 263.2 | 231.4 | 202.9 | 308.2 | 179.5 | 0.82 glibc |
| latency churn 1 thread | **11.9** | 12.6 | 15.1 | 11.5 | 14.7 | 11.8 | 10.7 | 0.90 glibc |
| latency churn 8 threads | **73.9** | 82.35 | 103.3 | 62.05 | 86.7 | 82.55 | 60.7 | 0.82 glibc |
| latency remote frees | **47.3** | 77.5 | 55.3 | 46.2 | 51.2 | 59.9 | 40.05 | 0.85 glibc |

## An 8 MiB frame

Measured on: AMD EPYC 9V45 96-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

Milliseconds to allocate, fill and free 8 MiB, 60 times in a row.

|  | middle | slowest | middle, no huge pages | slowest, no huge pages |
| --- | ---: | ---: | ---: | ---: |
| optimalloc | 0.06 | 0.43 | 0.08 | 2.36 |
| mailloc | 0.07 | 0.31 | 0.08 | 2.77 |
| mimalloc | 0.07 | 0.47 | 0.08 | 2.76 |
| jemalloc | 2.71 | 3.02 | 2.73 | 3.08 |
| snmalloc | 0.26 | 3.61 | 0.26 | 3.65 |
| rpmalloc | 0.08 | 2.58 | 0.07 | 2.58 |
| glibc | 0.08 | 2.76 | 0.07 | 2.92 |
