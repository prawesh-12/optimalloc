#!/bin/sh
# check.sh [tests | seeds | threads]...   All of them without a name, in about six minutes.
#   tests    the lints, then the tests of the allocator and of the C library, in debug and in release
#   seeds    the tests with 20 other random seeds, in debug and in release (SEEDS=100 for more)
#   threads  the tests under ThreadSanitizer, with the standard library built for it too. Needs a nightly Rust
#            with rust-src: rustup toolchain install nightly --component rust-src
set -eu
cd "$(dirname "$0")/.."
[ $# -gt 0 ] || set -- tests seeds threads
for part in "$@"; do
    echo "== $part"
    case "$part" in
        tests)
            cargo fmt --all --check
            cargo clippy -q --workspace --all-targets -- -D warnings
            cargo test -q -p optimalloc
            cargo test -q --release -p optimalloc
            cargo test -q --release -p optimalloc --features c
            cargo test -q --release -p optimalloc-c ;;
        seeds)
            mkdir -p target
            for seed in $(seq "${SEEDS:-20}"); do
                for profile in dev release; do
                    SEED=$seed cargo test -q --profile $profile -p optimalloc --test heap > target/seed.txt 2>&1 \
                        || { cat target/seed.txt; echo "failed with SEED=$seed, profile $profile"; exit 1; }
                done
            done
            echo "${SEEDS:-20} seeds passed" ;;
        threads)
            RUSTFLAGS="-Zsanitizer=thread" cargo +"${NIGHTLY:-nightly}" test -q --release -Zbuild-std \
                --target x86_64-unknown-linux-gnu --target-dir target/threads -p optimalloc --lib --tests ;;
        *) echo "There is no $part"; exit 1 ;;
    esac
done
echo "all passed"
