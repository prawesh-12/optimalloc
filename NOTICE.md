# Code from others

`c/src/cxx.rs` and `c/src/lib.rs` are taken from the C interface of mailloc and changed to call Optimalloc:
<https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/cabi>, commit
`aaee07826d3e2c1666e26316a62c01c3f4fb64b7`. They are licensed under MIT or Apache-2.0, at your choice. The texts are in
`c/LICENSE-MIT` and `c/LICENSE-APACHE`.

`bench/patches/suites.patch` changes a few lines of the same project. The benchmark programs themselves are not in this
repository. `bench/setup.sh` fetches them from their own homes, where each has its own license.
