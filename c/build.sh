#!/bin/sh
# Builds target/release/liboptimalloc.so.
# RUSTC_BOOTSTRAP allows an unstable flag: the initial-exec TLS model, which is faster and works for a preloaded library.
cd "$(dirname "$0")/.." || exit 1
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z tls-model=initial-exec -C panic=abort -C llvm-args=-align-all-functions=6" \
    cargo build --release -p optimalloc-c && ls -l target/release/liboptimalloc.so
