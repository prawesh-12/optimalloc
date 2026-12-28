# Code from other projects

Two files are based on mailloc:

- `c/src/lib.rs`
- `c/src/cxx.rs`

They come from [the C interface of mailloc](https://github.com/commonwarexyz/monorepo/tree/main/allocator/mailloc/cabi) at commit
`aaee07826d3e2c1666e26316a62c01c3f4fb64b7`. You can use them under the MIT license or the Apache-2.0 license. Both texts are in this
repository:

- `c/LICENSE-MIT`
- `c/LICENSE-APACHE`

The file `bench/patches/suites.patch` changes a few lines of the same project.

The benchmark programs are not in this repository. `bench/setup.sh` downloads them from their own websites. Each program has its own
license.
