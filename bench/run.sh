#!/bin/sh
# run.sh [small-tests | rust-programs | c-programs | frame]...
# Runs the benchmarks, all of them without a name, and writes each measurement to bench/results. The Rust
# parts go on where they were stopped, and the C programs begin anew. ROUNDS=10 is what we publish and takes about 2.5 hours. Leave the machine alone
# meanwhile. ROUNDS=2 gives a first look in half an hour. FRESH=1 begins anew, and OUT=folder keeps the results that are there.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
export WORK="${WORK:-$HOME/.cache/optimalloc-bench}"
ROUNDS=${ROUNDS:-10}
OUT=${OUT:-$HERE/results}
mkdir -p "$OUT"
machine() {
    echo "$(sed -n 's/^model name[^:]*: //p' /proc/cpuinfo | head -1), $(nproc) threads, $(awk '/MemTotal/ { printf "%.0f", $2 / 1048576 }' /proc/meminfo) GB," \
        "$(. /etc/os-release && echo "$PRETTY_NAME"), Linux $(uname -r), $(ldd --version | head -1 | sed 's/.* /glibc /'), $(rustc --version | cut -d' ' -f1-2)"
}
[ $# -gt 0 ] || set -- rust-programs small-tests c-programs frame
for part in "$@"; do
    [ -e "$WORK/log/$part.ready" ] || { echo "Run bench/setup.sh $part first"; exit 1; }
    [ -z "${FRESH:-}" ] || rm -f "$OUT/$part.tsv"
    echo "$(date +%H:%M) $part, $ROUNDS rounds"
    if [ -s "$OUT/$part.tsv" ] && [ "$(cat "$OUT/$part.machine" 2> /dev/null)" != "$(machine)" ]; then
        echo "$OUT/$part.tsv is from another machine. Set FRESH=1 to begin anew, or OUT to another folder."
        exit 1
    fi
    machine > "$OUT/$part.machine"
    case "$part" in
        small-tests) python3 "$HERE/rust.py" "$WORK/bin/bench" "$ROUNDS" "$OUT/$part.tsv" ;;
        rust-programs) python3 "$HERE/rust.py" "$WORK/bin/bench-apps" "$ROUNDS" "$OUT/$part.tsv" ;;
        c-programs)
            rm -f "$OUT/$part.tsv"
            set --
            for name in optimalloc mailloc mimalloc jemalloc snmalloc rpmalloc; do
                set -- "$@" --alloc "$name=$WORK/lib/lib$name.so"
            done
            # Left out: rocksdb, lean and the Linux kernel, which take very long to build.
            python3 "$WORK/suites/allocator/mailloc/scripts/mbrun.py" --dir "$WORK/programs" "$@" --alloc sys --runs "$ROUNDS" \
                --out "$OUT/$part.tsv" --tests all --skip rocksdb,leanN,linux --baseline optimalloc > "$WORK/log/$part.txt" 2>&1 \
                || { tail -5 "$WORK/log/$part.txt"; exit 1; } ;;
        frame)
            : > "$OUT/$part.tsv"
            for round in $(seq "$ROUNDS"); do for huge in 1 0; do
                for name in optimalloc mailloc mimalloc jemalloc snmalloc rpmalloc; do
                    printf '%s\t%s\t%s\t%s\n' "$name" "$huge" "$round" "$(LD_PRELOAD=$WORK/lib/lib$name.so "$WORK/bin/frame" "$huge")" >> "$OUT/$part.tsv"
                done
                printf 'glibc\t%s\t%s\t%s\n' "$huge" "$round" "$("$WORK/bin/frame" "$huge")" >> "$OUT/$part.tsv"
            done; done ;;
        *) echo "There is no $part"; exit 1 ;;
    esac
done
echo "$(date +%H:%M) done. Now run: python3 bench/tables.py"
