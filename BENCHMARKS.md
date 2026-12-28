# Benchmark results

See [how the benchmarks work](bench/README.md).

## How to read the tables

- **Speed:** a higher number is better. The row says so when a lower number is better.
- **Memory:** a lower number is better.
- **The last column** compares optimalloc with the best other allocator. 1.10 means 10% better. 0.90 means 10% worse.
- **cold** is the first run in a new process.
- **p99** is the time that 99 of 100 requests stay below.

Each part ran on one machine. Compare the allocators within one part. Do not compare one part with another part.

The script `bench/tables.py` writes this page from [the measurements](bench/results).

## Averages

![Average speed and memory of optimalloc against six other allocators](bench/results/overview.svg)

Bars to the right of the line mean that optimalloc is better.

| optimalloc against | Rust programs, speed | C and C++ programs, speed | Small tests, speed | Rust programs, memory | C and C++ programs, memory | Small tests, memory |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mailloc | 4% slower | 8% slower | 13% faster | 13% less | 6% less | 12% less |
| mimalloc | 9% faster | 7% slower | 1.6x as fast | 30% less | 26% less | 38% less |
| jemalloc | 10% faster | 22% faster | 2.2x as fast | level | 5% less | 3% less |
| snmalloc | 6% faster | 3% faster | 1.7x as fast | 17% less | 8% less | 32% less |
| rpmalloc | 5% faster | 6% slower | 2.3x as fast | 7% less | 14% more | 17% less |
| glibc | 29% faster | 38% faster | 2.3x as fast | 25% more | 24% more | 13% more |

## Against the best allocator in each test

The number of rows in which optimalloc is better than all others, within 2% of the best, or worse.

|  | speed: better | level | worse | memory: better | level | worse |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Rust programs, 10 rounds | 1 | 7 | 9 | 0 | 0 | 8 |
| C and C++ programs, 10 rounds | 0 | 3 | 22 | 0 | 3 | 22 |
| Small tests, 10 rounds | 38 | 17 | 49 | 5 | 6 | 41 |

## Rust programs

Measured on: AMD EPYC 7763 64-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json, cold (MB/s) | **129.5** | 135.3 | 120.7 | 114.1 | 122.2 | 117.3 | 92.65 | 0.96 mailloc |
| json (MB/s) | **131.6** | 137.1 | 119.4 | 118 | 128.4 | 123.3 | 94.58 | 0.96 mailloc |
| regex, cold (MB/s) | **884.1** | 878.9 | 876.5 | 856.1 | 867.8 | 872.2 | 842.3 | 1.01 mailloc |
| regex (MB/s) | **891.8** | 885.5 | 878.6 | 862 | 877.7 | 875.9 | 844 | 1.01 mailloc |
| syn, cold (MB/s) | **7.764** | 7.646 | 7.001 | 6.506 | 6.751 | 6.671 | 5.371 | 1.02 mailloc |
| syn (MB/s) | **7.844** | 7.669 | 7.097 | 6.623 | 6.865 | 6.832 | 5.454 | 1.02 mailloc |
| http, cold (kreq/s) | **83.71** | 85.9 | 84.72 | 83.54 | 82.99 | 84.06 | 83.19 | 0.97 mailloc |
| http (kreq/s) | **85.93** | 86.84 | 85.54 | 83.66 | 85.34 | 84.51 | 83.45 | 0.99 mailloc |
| tokio channels, cold (Mmsg/s) | **2.796** | 2.825 | 2.461 | 2.713 | 2.736 | 2.681 | 1.812 | 0.99 mailloc |
| tokio channels (Mmsg/s) | **2.829** | 2.845 | 2.441 | 2.726 | 2.761 | 2.697 | 1.809 | 0.99 mailloc |
| kv store, cold (ops/s) | **78,174** | 79,109 | 78,143 | 67,837 | 71,594 | 73,090 | 62,873 | 0.99 mailloc |
| kv store (ops/s) | **73,564** | 78,899 | 78,625 | 72,235 | 71,524 | 77,876 | 74,054 | 0.93 mailloc |
| http many, cold (req/s) | **61,325** | 63,059 | 58,327 | 60,251 | 60,271 | 61,522 | 49,245 | 0.97 mailloc |
| http many (req/s) | **61,797** | 63,594 | 58,360 | 60,278 | 61,019 | 61,473 | 49,766 | 0.97 mailloc |
| http many, p99 (us, lower is better) | **8130** | 7879 | 8636 | 8319 | 8277 | 8150 | 10,236 | 0.97 mailloc |
| rayon, cold (records/s) | **1,078,610** | 1,417,322 | 779,256 | 797,799 | 939,595 | 969,784 | 599,282 | 0.76 mailloc |
| rayon (records/s) | **1,186,416** | 1,407,752 | 816,012 | 900,796 | 921,397 | 986,709 | 743,049 | 0.84 mailloc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| json | **62.1** | 64.65 | 93.7 | 58.5 | 65.6 | 60.35 | 60.8 | 0.94 jemalloc |
| regex | **25.35** | 33.25 | 51.7 | 23 | 28.8 | 27.8 | 18.2 | 0.72 glibc |
| syn | **69.05** | 75.9 | 109.6 | 98.85 | 79.05 | 86.2 | 65 | 0.94 glibc |
| http | **9.2** | 9.7 | 15.7 | 6.65 | 11.7 | 7.75 | 5.6 | 0.61 glibc |
| tokio channels | **10.2** | 13.5 | 13.6 | 7.15 | 11.95 | 7.2 | 5.8 | 0.57 glibc |
| kv store | **584.8** | 617 | 723.9 | 1087 | 1050 | 615.5 | 533 | 0.91 glibc |
| http many | **29.45** | 38.6 | 36.75 | 23.25 | 31.65 | 55.85 | 21.6 | 0.73 glibc |
| rayon | **1196** | 1258 | 1268 | 1150 | 1288 | 1367 | 1348 | 0.96 jemalloc |

## C and C++ programs

Measured on: AMD EPYC 9V45 96-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cfrac (s, lower is better) | **2.94** | 2.952 | 2.925 | 3.001 | 2.902 | 2.871 | 2.96 | 0.98 rpmalloc |
| espresso (s, lower is better) | **3.137** | 3.112 | 3.143 | 3.204 | 3.1 | 3.112 | 3.469 | 0.99 snmalloc |
| barnes (s, lower is better) | **1.697** | 1.704 | 1.715 | 1.741 | 1.757 | 1.744 | 1.768 | 1.00 mailloc |
| redis (s, lower is better) | **2.75** | 2.77 | 2.91 | 3.15 | 2.57 | 2.98 | 3.08 | 0.93 snmalloc |
| larsonN (s, lower is better) | **6.581** | 6.056 | 6.528 | 7.454 | 7.614 | 5.875 | 8.445 | 0.89 rpmalloc |
| larsonN-sized (s, lower is better) | **6.585** | 6.139 | 6.575 | 7.001 | 7.592 | 5.97 | 8.495 | 0.91 rpmalloc |
| mstressN (s, lower is better) | **0.1596** | 0.1298 | 0.1202 | 0.3933 | 0.1866 | 0.1968 | 0.1766 | 0.75 mimalloc |
| rptestN (s, lower is better) | **0.141** | 0.119 | 0.1218 | 0.1442 | 0.1516 | 0.1161 | 0.3354 | 0.82 rpmalloc |
| gs (s, lower is better) | **0.2369** | 0.2313 | 0.2313 | 0.235 | 0.2375 | 0.2324 | 0.2325 | 0.98 mailloc |
| alloc-test1 (s, lower is better) | **2.745** | 2.606 | 2.644 | 2.678 | 2.678 | 2.661 | 3.288 | 0.95 mailloc |
| alloc-testN (s, lower is better) | **3.228** | 3.107 | 3.038 | 3.07 | 3.137 | 3.035 | 3.739 | 0.94 rpmalloc |
| sh6benchN (s, lower is better) | **0.4455** | 0.3056 | 0.3256 | 0.6857 | 0.3747 | 0.3258 | 1.998 | 0.69 mailloc |
| sh8benchN (s, lower is better) | **1.33** | 0.9653 | 0.8394 | 2.002 | 1.019 | 0.8879 | 4.74 | 0.63 mimalloc |
| xmalloc-testN (s, lower is better) | **0.436** | 0.3695 | 0.377 | 0.617 | 0.307 | 0.331 | 3.232 | 0.70 snmalloc |
| cache-scratch1 (s, lower is better) | **0.9335** | 0.9111 | 0.9197 | 0.9161 | 0.9265 | 0.9136 | 0.9216 | 0.98 mailloc |
| cache-scratchN (s, lower is better) | **0.4867** | 0.4646 | 0.4635 | 0.4497 | 0.4771 | 0.4489 | 0.4529 | 0.92 rpmalloc |
| cache-thrash1 (s, lower is better) | **0.9385** | 0.9139 | 0.915 | 0.9051 | 0.9208 | 0.9087 | 0.9232 | 0.96 jemalloc |
| cache-thrashN (s, lower is better) | **0.4846** | 0.4604 | 0.465 | 0.4508 | 0.4752 | 0.4455 | 0.4445 | 0.92 glibc |
| glibc-simple (s, lower is better) | **1.109** | 1.047 | 1.061 | 1.356 | 1.03 | 0.9869 | 2.656 | 0.89 rpmalloc |
| glibc-thread (s, lower is better) | **1.583** | 1.521 | 1.761 | 1.739 | 1.594 | 1.564 | 2.275 | 0.96 mailloc |
| malloc-large (s, lower is better) | **0.9644** | 0.8872 | 0.8998 | 11.35 | 3.265 | 1.254 | 1.615 | 0.92 mailloc |
| mleak10 (s, lower is better) | **0.1495** | 0.1293 | 0.1327 | 0.1344 | 0.1422 | 0.1232 | 0.1202 | 0.80 glibc |
| mleak100 (s, lower is better) | **1.212** | 1.194 | 1.211 | 1.31 | 1.262 | 1.197 | 1.174 | 0.97 glibc |
| rbstress1 (s, lower is better) | **3.435** | 3.428 | 3.388 | 3.352 | 3.536 | 3.478 | 3.438 | 0.98 jemalloc |
| rbstressN (s, lower is better) | **3.871** | 4.08 | 3.952 | 4.224 | 4.217 | 4.005 | 3.802 | 0.98 glibc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cfrac | **4.346** | 4.295 | 5.395 | 5.305 | 4.242 | 2.922 | 2.996 | 0.67 rpmalloc |
| espresso | **4.85** | 4.574 | 10.83 | 6.051 | 5.275 | 3.855 | 2.922 | 0.60 glibc |
| barnes | **63.46** | 65.65 | 66.61 | 59.55 | 58.68 | 56.9 | 56.86 | 0.90 glibc |
| redis | **8.98** | 12.12 | 16.88 | 9.941 | 8.756 | 7.834 | 7.424 | 0.83 glibc |
| larsonN | **43.5** | 56.29 | 68.16 | 44.24 | 55.81 | 60.48 | 41.95 | 0.96 glibc |
| larsonN-sized | **44.56** | 55.49 | 67.54 | 45.76 | 62.1 | 59.51 | 42.18 | 0.95 glibc |
| mstressN | **56.03** | 65.26 | 98.67 | 45.86 | 71.47 | 60.26 | 67.7 | 0.82 jemalloc |
| rptestN | **22.4** | 28.72 | 29.55 | 22.78 | 20.45 | 18.82 | 13.38 | 0.60 glibc |
| gs | **35.19** | 35.18 | 35.19 | 35.26 | 35.16 | 35.22 | 35.2 | 1.00 snmalloc |
| alloc-test1 | **15.1** | 17.97 | 17.65 | 12.83 | 15.02 | 13.54 | 14.21 | 0.85 jemalloc |
| alloc-testN | **15.77** | 22.2 | 19.75 | 13.85 | 15.9 | 15.65 | 15.2 | 0.88 jemalloc |
| sh6benchN | **305.2** | 306.5 | 262.7 | 267.5 | 314 | 298.5 | 413.1 | 0.86 mimalloc |
| sh8benchN | **157.3** | 146.5 | 193.7 | 197 | 177.4 | 131.3 | 169.4 | 0.84 rpmalloc |
| xmalloc-testN | **48.87** | 54.48 | 66.72 | 98.49 | 65.63 | 40.77 | 44.08 | 0.83 rpmalloc |
| cache-scratch1 | **5.449** | 5.539 | 7.533 | 4.465 | 5.404 | 3.836 | 3.67 | 0.67 glibc |
| cache-scratchN | **5.703** | 5.602 | 7.564 | 4.553 | 5.582 | 3.992 | 3.711 | 0.65 glibc |
| cache-thrash1 | **5.523** | 5.588 | 7.52 | 4.422 | 5.385 | 3.949 | 3.691 | 0.67 glibc |
| cache-thrashN | **5.578** | 5.613 | 7.633 | 4.539 | 5.465 | 3.992 | 3.711 | 0.67 glibc |
| glibc-simple | **3.117** | 3.098 | 4.58 | 4.701 | 3.525 | 2.188 | 1.758 | 0.56 glibc |
| glibc-thread | **4.148** | 4.516 | 14.7 | 5.992 | 6.201 | 4.262 | 2.258 | 0.54 glibc |
| malloc-large | **536.6** | 581.7 | 589.7 | 428.8 | 653.9 | 480.1 | 522 | 0.80 jemalloc |
| mleak10 | **3.576** | 3.115 | 4.818 | 5.166 | 3.877 | 2.553 | 2.16 | 0.60 glibc |
| mleak100 | **4.189** | 3.15 | 4.805 | 5.199 | 4.02 | 2.65 | 2.361 | 0.56 glibc |
| rbstress1 | **103.4** | 110 | 109 | 118 | 108.1 | 107.9 | 102.3 | 0.99 glibc |
| rbstressN | **106.6** | 111.9 | 114.6 | 114.2 | 117.5 | 113.2 | 107.2 | 1.01 glibc |

## Small tests

Measured on: AMD EPYC 7763 64-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

### Speed

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pair 16 B, cold (Mops/s) | **329.6** | 239.2 | 203 | 199.4 | 224.4 | 144.8 | 145.7 | 1.38 mailloc |
| pair 16 B (Mops/s) | **373.6** | 245.3 | 210.2 | 200.1 | 240.3 | 144.9 | 146.1 | 1.52 mailloc |
| pair 64 B, cold (Mops/s) | **341.2** | 258.2 | 202.7 | 197.7 | 223.2 | 141.5 | 145.8 | 1.32 mailloc |
| pair 64 B (Mops/s) | **372.5** | 262.5 | 208.6 | 198.5 | 242.4 | 142 | 146.1 | 1.42 mailloc |
| pair 256 B, cold (Mops/s) | **337.4** | 255 | 163.1 | 202.3 | 215.1 | 128.1 | 151.9 | 1.32 mailloc |
| pair 256 B (Mops/s) | **373.1** | 262.1 | 170.7 | 201.6 | 229.9 | 128.3 | 152.8 | 1.42 mailloc |
| pair 1 KiB, cold (Mops/s) | **337.6** | 257.7 | 142.2 | 174.9 | 208.5 | 114.3 | 152.7 | 1.31 mailloc |
| pair 1 KiB (Mops/s) | **372.4** | 261.3 | 145.1 | 175.5 | 221.4 | 114.8 | 152.9 | 1.43 mailloc |
| pair 4 KiB, cold (Mops/s) | **337** | 254.8 | 61.88 | 119.9 | 137.2 | 94.09 | 49.23 | 1.32 mailloc |
| pair 4 KiB (Mops/s) | **371.7** | 260 | 62.79 | 120.1 | 145.7 | 94.23 | 49.39 | 1.43 mailloc |
| pair 16 KiB, cold (Mops/s) | **306.9** | 139.6 | 43.4 | 42.08 | 132.9 | 101.7 | 47.85 | 2.20 mailloc |
| pair 16 KiB (Mops/s) | **335.6** | 152.8 | 45.64 | 42.22 | 146.9 | 102.2 | 47.89 | 2.20 mailloc |
| pair 64 KiB, cold (Mops/s) | **121.2** | 142.3 | 43.8 | 2.832 | 115.2 | 79.99 | 47.7 | 0.85 mailloc |
| pair 64 KiB (Mops/s) | **151.6** | 152.4 | 45.76 | 2.833 | 148.5 | 80.22 | 47.84 | 0.99 mailloc |
| pair 256 KiB, cold (Mops/s) | **114.3** | 66.42 | 40.73 | 2.849 | 15.21 | 76.02 | 49.69 | 1.50 rpmalloc |
| pair 256 KiB (Mops/s) | **131** | 76.72 | 45.83 | 2.849 | 16.35 | 77.97 | 50.17 | 1.68 rpmalloc |
| pair 1 MiB, cold (Mops/s) | **116.9** | 59.14 | 1.644 | 2.859 | 6.863 | 75.91 | 48.04 | 1.54 rpmalloc |
| pair 1 MiB (Mops/s) | **120.5** | 44.9 | 1.722 | 2.861 | 7.373 | 76.75 | 48.82 | 1.57 rpmalloc |
| bulk 32 B in order, cold (Mops/s) | **109.4** | 125.3 | 102.9 | 33.09 | 48.85 | 45.12 | 18.64 | 0.87 mailloc |
| bulk 32 B in order (Mops/s) | **161.6** | 159.8 | 134.8 | 40.86 | 104.6 | 57.33 | 20.56 | 1.01 mailloc |
| bulk 32 B shuffled, cold (Mops/s) | **66.84** | 79.06 | 42.22 | 29.5 | 33.63 | 30.09 | 6.965 | 0.85 mailloc |
| bulk 32 B shuffled (Mops/s) | **83.39** | 87.99 | 44.94 | 34.78 | 49.1 | 34.88 | 7.614 | 0.95 mailloc |
| bulk 512 B shuffled, cold (Mops/s) | **26.28** | 31.9 | 22.97 | 5.353 | 6.27 | 7.593 | 4.03 | 0.82 mailloc |
| bulk 512 B shuffled (Mops/s) | **46.02** | 49.83 | 28.79 | 8.081 | 12.95 | 13.61 | 5.437 | 0.92 mailloc |
| churn small, cold (Mops/s) | **87.82** | 69.19 | 64.21 | 83.54 | 85.37 | 84.21 | 66.34 | 1.03 snmalloc |
| churn small (Mops/s) | **94.04** | 69.64 | 68.37 | 84 | 88.36 | 84.53 | 67.13 | 1.06 snmalloc |
| churn medium, cold (Mops/s) | **77.89** | 69.22 | 48.75 | 62.21 | 59.07 | 48.32 | 39.66 | 1.13 mailloc |
| churn medium (Mops/s) | **83.91** | 70.14 | 49.05 | 62.88 | 62.36 | 48.52 | 40.39 | 1.20 mailloc |
| churn mixed, cold (Mops/s) | **80.72** | 68.31 | 56.88 | 64.91 | 63.63 | 62.33 | 47.29 | 1.18 mailloc |
| churn mixed (Mops/s) | **88.29** | 70.15 | 58.12 | 65.63 | 66.53 | 63.16 | 48.2 | 1.26 mailloc |
| churn skewed, cold (Mops/s) | **91.51** | 95.25 | 57.64 | 87.95 | 82.76 | 78.72 | 55.85 | 0.96 mailloc |
| churn skewed (Mops/s) | **101.8** | 101 | 59.09 | 89.28 | 89.95 | 80.2 | 56.06 | 1.01 mailloc |
| churn mixed 4 threads, cold (Mops/s) | **178.6** | 191 | 140.4 | 147.5 | 134.7 | 137.7 | 106 | 0.94 mailloc |
| churn mixed 4 threads (Mops/s) | **200.8** | 205.8 | 144.8 | 148.9 | 148.3 | 138.1 | 107.1 | 0.98 mailloc |
| churn mixed 8 threads, cold (Mops/s) | **183.9** | 195.1 | 144 | 143.8 | 139.9 | 137.3 | 104.6 | 0.94 mailloc |
| churn mixed 8 threads (Mops/s) | **193.9** | 199.7 | 143.8 | 144.7 | 145.9 | 137 | 106.4 | 0.97 mailloc |
| churn mixed 16 threads, cold (Mops/s) | **185.5** | 196 | 142.5 | 142.7 | 141 | 133.6 | 101.6 | 0.95 mailloc |
| churn mixed 16 threads (Mops/s) | **192.4** | 203.9 | 141.7 | 143 | 143.5 | 135.4 | 102.5 | 0.94 mailloc |
| churn skewed 8 threads, cold (Mops/s) | **196.9** | 206.5 | 178.2 | 177.3 | 166.4 | 148.2 | 120.4 | 0.95 mailloc |
| churn skewed 8 threads (Mops/s) | **208.8** | 214 | 181.6 | 179.2 | 172.5 | 148.3 | 119.9 | 0.98 mailloc |
| churn mixed oversubscribed, cold (Mops/s) | **190.8** | 197.6 | 139.9 | 142.7 | 140.2 | 134.5 | 102.2 | 0.97 mailloc |
| churn mixed oversubscribed (Mops/s) | **193** | 201.8 | 140 | 140.3 | 141.8 | 133.2 | 103.9 | 0.96 mailloc |
| churn large set, cold (Mops/s) | **12.79** | 13.32 | 5.018 | 5.119 | 4.264 | 4.251 | 2.962 | 0.96 mailloc |
| churn large set (Mops/s) | **15.2** | 15.11 | 5.178 | 7.365 | 6.72 | 4.16 | 3.717 | 1.01 mailloc |
| churn with work, cold (Mops/s) | **1.777** | 1.778 | 1.763 | 1.762 | 1.755 | 1.769 | 1.747 | 1.00 mailloc |
| churn with work (Mops/s) | **1.789** | 1.788 | 1.772 | 1.778 | 1.765 | 1.769 | 1.76 | 1.00 mailloc |
| larson 8 threads, cold (Mops/s) | **152** | 169 | 121.8 | 131.7 | 119.3 | 117.9 | 130.4 | 0.90 mailloc |
| larson 8 threads (Mops/s) | **170.1** | 171.6 | 125.9 | 137.7 | 126.8 | 119.2 | 134.3 | 0.99 mailloc |
| ring 4 threads, cold (Mops/s) | **97.94** | 100.5 | 52.69 | 163.4 | 49.73 | 112.8 | 49.16 | 0.60 jemalloc |
| ring 4 threads (Mops/s) | **102.4** | 173.1 | 64.18 | 164.3 | 80.55 | 114.2 | 50 | 0.59 mailloc |
| ring 8 threads, cold (Mops/s) | **98.99** | 105 | 56.23 | 90.75 | 61.86 | 90.59 | 30.53 | 0.94 mailloc |
| ring 8 threads (Mops/s) | **137.7** | 121.8 | 52.06 | 89.6 | 69.5 | 90.36 | 31.63 | 1.13 mailloc |
| channel 1 pair, cold (Mops/s) | **22.44** | 15.39 | 16 | 17.77 | 12.09 | 8.984 | 2.712 | 1.26 jemalloc |
| channel 1 pair (Mops/s) | **13.59** | 13.46 | 17.34 | 17.98 | 13.28 | 8.154 | 2.67 | 0.76 jemalloc |
| channel 4 pairs, cold (Mops/s) | **30.27** | 30.64 | 31.09 | 31.36 | 24.08 | 36.09 | 24.4 | 0.84 rpmalloc |
| channel 4 pairs (Mops/s) | **33.83** | 30.84 | 32.3 | 32.56 | 23.09 | 32.13 | 20.16 | 1.04 jemalloc |
| shared table 8 threads, cold (Mops/s) | **47.34** | 62.57 | 41.95 | 63.55 | 25.35 | 40.94 | 7.614 | 0.74 jemalloc |
| shared table 8 threads (Mops/s) | **50.53** | 68.17 | 43.07 | 64.9 | 26.06 | 42.34 | 7.803 | 0.74 mailloc |
| thread lifecycle, cold (Mops/s) | **42.85** | 45.63 | 37.05 | 22.83 | 36.43 | 45 | 40.97 | 0.94 mailloc |
| thread lifecycle (Mops/s) | **54.48** | 49.74 | 40.64 | 22.69 | 44.48 | 45.02 | 41.28 | 1.10 mailloc |
| worker start, cold (Mops/s) | **6.212** | 4.335 | 28.01 | 1.389 | 2.869 | 2.228 | 1.232 | 0.22 mimalloc |
| worker start (Mops/s) | **30.73** | 18.46 | 40.27 | 1.984 | 12.51 | 6.197 | 2.227 | 0.76 mimalloc |
| cache scratch 8 threads, cold (Mops/s) | **12,218** | 12,476 | 12,473 | 12,558 | 12,201 | 12,670 | 7788 | 0.96 rpmalloc |
| cache scratch 8 threads (Mops/s) | **12,710** | 12,558 | 12,674 | 12,625 | 12,640 | 12,657 | 8673 | 1.00 mimalloc |
| cache thrash 8 threads, cold (Mops/s) | **12,231** | 12,459 | 12,423 | 12,621 | 12,182 | 12,658 | 12,577 | 0.97 rpmalloc |
| cache thrash 8 threads (Mops/s) | **12,670** | 12,684 | 12,676 | 12,537 | 12,513 | 12,558 | 10,209 | 1.00 mailloc |
| hash map, cold (Mops/s) | **6.797** | 7.155 | 5.359 | 4.777 | 4.348 | 4.148 | 2.896 | 0.95 mailloc |
| hash map (Mops/s) | **6.914** | 7.418 | 5.238 | 5.041 | 5.331 | 4.428 | 3.041 | 0.93 mailloc |
| btree map, cold (Mops/s) | **3.802** | 4.122 | 3.291 | 3.276 | 2.941 | 2.968 | 2.213 | 0.92 mailloc |
| btree map (Mops/s) | **3.976** | 4.157 | 3.473 | 3.389 | 3.311 | 3.162 | 2.389 | 0.96 mailloc |
| strings, cold (Mops/s) | **4.77** | 5.002 | 4.715 | 4.437 | 5.036 | 4.734 | 4.158 | 0.95 snmalloc |
| strings (Mops/s) | **4.904** | 5.043 | 4.801 | 4.423 | 5.236 | 4.811 | 4.505 | 0.94 snmalloc |
| linked list, cold (Mops/s) | **117.5** | 114.5 | 103.9 | 48.71 | 73.63 | 74.8 | 23.6 | 1.03 mailloc |
| linked list (Mops/s) | **139.6** | 124.3 | 112 | 54.64 | 93.89 | 85.46 | 23.48 | 1.12 mailloc |
| binary trees, cold (Mops/s) | **62.89** | 65.68 | 70.03 | 41.03 | 53.69 | 58.42 | 21.24 | 0.90 mimalloc |
| binary trees (Mops/s) | **72.85** | 76.58 | 79.51 | 42.53 | 64.23 | 59.36 | 21.55 | 0.92 mimalloc |
| tree rewrite, cold (Mops/s) | **97.72** | 86.3 | 82.3 | 42.6 | 76.73 | 66.65 | 27.75 | 1.13 mailloc |
| tree rewrite (Mops/s) | **104.1** | 87.1 | 81.92 | 42.65 | 77.87 | 66.76 | 27.37 | 1.19 mailloc |
| binary trees with work, cold (Mops/s) | **40.77** | 42.33 | 40.62 | 26.19 | 33.31 | 34.84 | 18.33 | 0.96 mailloc |
| binary trees with work (Mops/s) | **41.3** | 42.46 | 40.62 | 26.43 | 33.45 | 35.08 | 18.43 | 0.97 mailloc |
| vec growth, cold (Mops/s) | **1175** | 1097 | 928 | 216.4 | 494.9 | 155.6 | 1174 | 1.00 glibc |
| vec growth (Mops/s) | **1484** | 1235 | 1039 | 218 | 679.3 | 155.1 | 1507 | 0.99 glibc |
| string growth, cold (Mops/s) | **739.9** | 713.9 | 719.4 | 717.3 | 661.9 | 544.9 | 739.3 | 1.00 glibc |
| string growth (Mops/s) | **751** | 726.6 | 726.2 | 730.2 | 691.2 | 546.1 | 752.1 | 1.00 glibc |
| many vectors, cold (Mops/s) | **363** | 199.7 | 201.7 | 177.4 | 191.3 | 230.5 | 213.5 | 1.57 rpmalloc |
| many vectors (Mops/s) | **410.9** | 203 | 204.9 | 189.5 | 209.1 | 245.5 | 211.4 | 1.67 rpmalloc |
| realloc random, cold (Mops/s) | **7.103** | 7.889 | 6.508 | 4.147 | 5.947 | 4.865 | 3.747 | 0.90 mailloc |
| realloc random (Mops/s) | **7.205** | 8.218 | 6.458 | 4.148 | 5.904 | 4.907 | 3.723 | 0.88 mailloc |
| medium blocks, cold (Mops/s) | **0.708** | 0.9325 | 0.729 | 0.413 | 0.3835 | 0.7635 | 0.176 | 0.76 mailloc |
| medium blocks (Mops/s) | **0.7935** | 0.973 | 0.754 | 0.492 | 0.412 | 0.913 | 0.175 | 0.82 mailloc |
| large blocks, cold (Mops/s) | **0.0685** | 0.067 | 0.069 | 0.001 | 0.008 | 0 | 0.03 | 0.99 mimalloc |
| large blocks (Mops/s) | **0.0815** | 0.0805 | 0.08 | 0.001 | 0.009 | 0 | 0.078 | 1.01 mailloc |
| burst retention (MiB, lower is better) | **50.76** | 163.3 | 264.6 | 268.5 | 263 | 224.2 | 0.203 | 0.00 glibc |
| half freed (MiB, lower is better) | **153.7** | 158 | 156.6 | 156.8 | 155.1 | 153.1 | 183.2 | 1.00 rpmalloc |
| phase churn (MiB, lower is better) | **164.8** | 184.8 | 183 | 154.4 | 151.5 | 197.5 | 138.1 | 0.84 glibc |
| latency churn 1 thread, p50 (ns, lower is better) | **4.375** | 6.266 | 9.703 | 5.789 | 6.805 | 7.359 | 9.242 | 1.32 jemalloc |
| latency churn 1 thread, p99 (ns, lower is better) | **7.985** | 9.156 | 13.15 | 22.31 | 11.67 | 9.391 | 16.83 | 1.15 mailloc |
| latency churn 1 thread, p999 (ns, lower is better) | **18.79** | 24.03 | 59.95 | 32.71 | 28.34 | 29.19 | 75.22 | 1.28 mailloc |
| latency churn 8 threads, p50 (ns, lower is better) | **7.203** | 8.297 | 11.98 | 9.703 | 11.42 | 12.84 | 16.59 | 1.15 mailloc |
| latency churn 8 threads, p99 (ns, lower is better) | **12.98** | 12.91 | 16.99 | 37.88 | 17.92 | 16.68 | 28.49 | 0.99 mailloc |
| latency churn 8 threads, p999 (ns, lower is better) | **31.07** | 35.69 | 204.7 | 81.17 | 60.19 | 63.01 | 222.8 | 1.15 mailloc |
| latency remote frees, p50 (ns, lower is better) | **6.281** | 6.735 | 13.77 | 20.67 | 7.219 | 15.97 | 29.09 | 1.07 mailloc |
| latency remote frees, p99 (ns, lower is better) | **100.3** | 430.8 | 132 | 60.42 | 524.2 | 26.62 | 222.8 | 0.27 rpmalloc |
| latency remote frees, p999 (ns, lower is better) | **259.7** | 508.8 | 296.6 | 167.3 | 640.2 | 108.3 | 460.7 | 0.42 rpmalloc |

### Peak memory in MiB

|  | optimalloc | mailloc | mimalloc | jemalloc | snmalloc | rpmalloc | glibc | against the best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| pair 16 B | **3** | 3 | 5.1 | 2.8 | 5.8 | 3.15 | 2.2 | 0.73 glibc |
| pair 64 B | **3** | 3 | 5.1 | 2.8 | 5.85 | 3.15 | 2.2 | 0.73 glibc |
| pair 256 B | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.15 | 2.3 | 0.77 glibc |
| pair 1 KiB | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.1 | 2.2 | 0.73 glibc |
| pair 4 KiB | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.15 | 2.25 | 0.75 glibc |
| pair 16 KiB | **2.5** | 3 | 5.1 | 2.8 | 5.9 | 3.1 | 2.2 | 0.88 glibc |
| pair 64 KiB | **3** | 3 | 5.1 | 2.8 | 5.9 | 3.1 | 2.25 | 0.75 glibc |
| pair 256 KiB | **2.5** | 3 | 5.1 | 2.8 | 5.85 | 3.15 | 2.3 | 0.92 glibc |
| pair 1 MiB | **2.45** | 2.4 | 5.1 | 2.8 | 4.1 | 3.1 | 2.3 | 0.94 glibc |
| bulk 32 B in order | **50.3** | 51.5 | 67.15 | 49.8 | 59.1 | 50.15 | 63.3 | 0.99 jemalloc |
| bulk 32 B shuffled | **50.9** | 51.5 | 67.1 | 49.8 | 59.1 | 50.1 | 63.3 | 0.98 jemalloc |
| bulk 512 B shuffled | **269.2** | 269.6 | 271.2 | 275.5 | 276.1 | 269.2 | 274.2 | 1.00 rpmalloc |
| churn small | **3.5** | 3.5 | 7.1 | 3.2 | 6.25 | 3.5 | 2.6 | 0.74 glibc |
| churn medium | **6.45** | 8.5 | 11.1 | 6.15 | 9.75 | 6.8 | 5.4 | 0.84 glibc |
| churn mixed | **5.9** | 6.4 | 9.1 | 5.5 | 8.7 | 6 | 5 | 0.85 glibc |
| churn skewed | **4.8** | 5 | 15.1 | 5.2 | 7.5 | 6.3 | 4 | 0.83 glibc |
| churn mixed 4 threads | **14.4** | 18.85 | 29.2 | 13.9 | 17.5 | 19.45 | 12.9 | 0.90 glibc |
| churn mixed 8 threads | **25.7** | 27.8 | 70.2 | 25.1 | 29.55 | 35.75 | 23.25 | 0.90 glibc |
| churn mixed 16 threads | **54.05** | 50.1 | 120.3 | 49 | 52.6 | 70.4 | 44 | 0.81 glibc |
| churn skewed 8 threads | **17.5** | 20.85 | 115.2 | 20.95 | 24.65 | 31.95 | 15.55 | 0.89 glibc |
| churn mixed oversubscribed | **51.9** | 52.1 | 116.3 | 48.4 | 53.7 | 71.4 | 44.35 | 0.85 glibc |
| churn large set | **2104** | 2112 | 2203 | 2486 | 2182 | 2101 | 2103 | 1.00 rpmalloc |
| churn with work | **5.85** | 6.4 | 9.1 | 5.4 | 8.5 | 6 | 4.9 | 0.84 glibc |
| larson 8 threads | **21.25** | 20.2 | 19.2 | 12.3 | 21.7 | 19.75 | 14.9 | 0.58 jemalloc |
| ring 4 threads | **5.35** | 10.85 | 11.1 | 6.55 | 8.45 | 11.6 | 4.5 | 0.84 glibc |
| ring 8 threads | **8** | 22 | 15.2 | 15.8 | 11 | 20.35 | 9.45 | 1.18 glibc |
| channel 1 pair | **3.8** | 3.8 | 7.1 | 3.85 | 6.75 | 6.05 | 2.7 | 0.71 glibc |
| channel 4 pairs | **6.6** | 6.4 | 11.2 | 7.5 | 8.25 | 15 | 4.05 | 0.61 glibc |
| shared table 8 threads | **48** | 54.15 | 67.2 | 41.2 | 139.5 | 80.8 | 28.65 | 0.60 glibc |
| thread lifecycle | **5.75** | 6.65 | 13.05 | 4.6 | 9.45 | 6.2 | 3.6 | 0.63 glibc |
| worker start | **26.45** | 34.6 | 22.75 | 25.45 | 35.15 | 50.95 | 22.25 | 0.84 glibc |
| cache scratch 8 threads | **3.1** | 3.1 | 5.1 | 3.9 | 5.95 | 3.3 | 2.5 | 0.81 glibc |
| cache thrash 8 threads | **3.15** | 3.1 | 5.1 | 3.9 | 6 | 3.3 | 2.5 | 0.79 glibc |
| hash map | **161.2** | 198.9 | 231.2 | 170.6 | 217.7 | 169.5 | 197.3 | 1.05 rpmalloc |
| btree map | **37.3** | 38.6 | 39.15 | 37.2 | 42.35 | 38.8 | 45.1 | 1.00 jemalloc |
| strings | **15.6** | 17.2 | 19.15 | 17 | 21.1 | 17.25 | 16.3 | 1.04 glibc |
| linked list | **26.8** | 28.4 | 35.15 | 34.4 | 47.8 | 34.8 | 32.75 | 1.06 mailloc |
| binary trees | **5.5** | 6.1 | 7.1 | 4.9 | 8.8 | 5.15 | 6.2 | 0.89 jemalloc |
| tree rewrite | **5.1** | 6.1 | 7.1 | 4.9 | 8 | 5.2 | 6.2 | 0.96 jemalloc |
| binary trees with work | **6.1** | 8.2 | 9.1 | 6.9 | 11.8 | 7.1 | 6.3 | 1.03 glibc |
| vec growth | **11.3** | 13.2 | 29.1 | 17.7 | 26.25 | 15.85 | 10.1 | 0.89 glibc |
| string growth | **7.3** | 11.2 | 21.1 | 9.7 | 14.2 | 11.5 | 6.2 | 0.85 glibc |
| many vectors | **22.8** | 22.4 | 23.1 | 27.5 | 29.1 | 22.4 | 18.4 | 0.81 glibc |
| realloc random | **19.1** | 24.8 | 19.1 | 16.9 | 19.35 | 19.6 | 16.6 | 0.87 glibc |
| medium blocks | **56.8** | 67.5 | 123.1 | 57.75 | 69.65 | 98.2 | 53.2 | 0.94 glibc |
| large blocks | **19.9** | 23.9 | 23.1 | 24.3 | 27.2 | 20.4 | 18.2 | 0.91 glibc |
| burst retention | **265.2** | 265.6 | 269.1 | 271.4 | 267.3 | 267.2 | 266.3 | 1.00 mailloc |
| half freed | **156.6** | 160.3 | 161.1 | 159.7 | 159.3 | 156.2 | 185.5 | 1.00 rpmalloc |
| phase churn | **220.1** | 284.8 | 263.1 | 230.4 | 202.9 | 308.2 | 179.5 | 0.82 glibc |
| latency churn 1 thread | **11.9** | 12.6 | 15.1 | 11.5 | 14.65 | 11.8 | 10.7 | 0.90 glibc |
| latency churn 8 threads | **74** | 81.9 | 103.3 | 62 | 86.6 | 82.55 | 60.7 | 0.82 glibc |
| latency remote frees | **47.2** | 77.5 | 55.3 | 46.15 | 51 | 59.9 | 40.1 | 0.85 glibc |

## An 8 MiB frame

Measured on: AMD EPYC 7763 64-Core Processor, 4 threads, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure, glibc 2.43, rustc 1.100.1.

Milliseconds to allocate, fill and free 8 MiB, over 60 iterations.

|  | median | slowest | median, no huge pages | slowest, no huge pages |
| --- | ---: | ---: | ---: | ---: |
| optimalloc | 0.13 | 0.64 | 0.13 | 3.77 |
| mailloc | 0.12 | 0.78 | 0.15 | 3.80 |
| mimalloc | 0.16 | 0.70 | 0.15 | 4.07 |
| jemalloc | 3.61 | 4.18 | 3.62 | 4.26 |
| snmalloc | 0.38 | 5.00 | 0.38 | 5.04 |
| rpmalloc | 0.15 | 3.76 | 0.15 | 3.93 |
| glibc | 0.13 | 3.99 | 0.12 | 3.86 |
