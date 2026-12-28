#!/bin/sh
# Usage: check.sh [tests | seeds | threads]...
# Runs the given checks, or all of them, which takes about six minutes.
#   tests    lints, then the tests of the allocator and the C library in debug and release builds. Then it
#            runs a few programs with the library preloaded
#   seeds    the tests with 20 different random seeds, or as many as SEEDS says
#   threads  the tests under ThreadSanitizer. This needs a nightly toolchain:
#            rustup toolchain install nightly --component rust-src
set -eu
cd "$(dirname "$0")/.."
# A copy in /tmp, because LD_PRELOAD does not support a path with spaces.
preload() {
    ./c/build.sh > /dev/null
    folder=$(mktemp -d)
    cp target/release/liboptimalloc.so "$folder/"
    for program in 'python3 -c "import json; [json.dumps(list(range(n))) for n in range(2000)]"' \
        'seq 300000 | sort -R | sort -n | tail -1' 'git log --stat'; do
        LD_PRELOAD=$folder/liboptimalloc.so sh -ec "$program" > /dev/null || { echo "failed when preloaded: $program"; exit 1; }
    done
    rm -r "$folder"
}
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
            cargo test -q --release -p optimalloc-c
            preload ;;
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
