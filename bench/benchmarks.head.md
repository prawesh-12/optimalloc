# Benchmarks

Made by `bench/tables.py` from the measurements in [bench/results](bench/results). [bench/README.md](bench/README.md) says
where the tests come from, how we measure and how to run them yourself.

**The machine:** each part says where it was measured. All allocators take turns on the same machine, so compare them with each
other, but not one part with another. GitHub's machines are shared, so differences of a few percent can be chance. We have no
numbers yet for large servers.

**How to read it:** the numbers are middle values. For speed, more is better, unless the row says otherwise. For memory,
less is better. The last column compares Optimalloc with the best other allocator in that row: 1.10 is 10% better than the
best, and 0.90 is worse. "Cold" is the first pass in a new process, "p99" is the time that 99 of 100 requests stay below.
