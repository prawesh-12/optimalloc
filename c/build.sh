#!/bin/sh
# Builds target/release/liboptimalloc.so.
# A preloaded library may use the faster way to thread-local data, which Rust only offers behind a -Z flag so far.
cd "$(dirname "$0")/.." || exit 1
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z tls-model=initial-exec -C panic=abort -C llvm-args=-align-all-functions=6" \
    cargo build --release -p optimalloc-c && ls -l target/release/liboptimalloc.so
