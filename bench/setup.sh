#!/bin/sh
# Usage: setup.sh [small-tests | rust-programs | c-programs | frame]...
# Downloads and builds the suites and allocators for the given parts of the benchmarks, or for all of them. All versions
# are fixed. This takes about 10 minutes and 2 GB, and installs nothing on your system.
#
# Everything goes to $WORK. Its path must not contain a space, because LD_PRELOAD and the build of jemalloc do not support it.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${WORK:-$HOME/.cache/optimalloc-bench}
JOBS=${JOBS:-4}
export CARGO_BUILD_JOBS="$JOBS"
case "$WORK" in *" "*) echo "WORK must not contain a space: $WORK"; exit 1 ;; esac

[ $# -gt 0 ] || set -- small-tests rust-programs c-programs frame
needs_rust="" needs_c="" needs_programs=""
for part in "$@"; do
    case "$part" in
        small-tests | rust-programs) needs_rust=yes ;;
        c-programs) needs_c=yes needs_programs=yes ;;
        frame) needs_c=yes ;;
        *) echo "There is no $part"; exit 1 ;;
    esac
done

tools="git cargo cc c++ clang++ cmake make python3 patch"
[ -z "$needs_c" ] || tools="$tools ninja autoconf"
[ -z "$needs_programs" ] || tools="$tools unzip wget gs sha256sum"
missing=""
for tool in $tools; do
    command -v "$tool" > /dev/null || missing="$missing $tool"
done
[ -z "$missing" ] || { echo "Please install first:$missing"; exit 1; }
mkdir -p "$WORK/lib" "$WORK/log" "$WORK/bin"
cd "$WORK"

# again COMMAND...: tries up to five times, because downloads can fail temporarily
again() {
    for wait in 5 15 30 60 0; do
        "$@" && return
        [ "$wait" = 0 ] || { echo "trying again in $wait seconds: $*"; sleep "$wait"; }
    done
    return 1
}
# fetch FOLDER ADDRESS COMMIT
fetch() {
    [ -d "$1/.git" ] || { git init -q "$1" && git -C "$1" remote add origin "$2"; }
    [ "$(git -C "$1" rev-parse -q --verify HEAD || true)" = "$3" ] && return
    again git -C "$1" fetch -q --depth 1 origin "$3" && git -C "$1" checkout -q -f FETCH_HEAD
}
# download FILE CHECKSUM ADDRESS
download() {
    echo "$2  $1" | sha256sum -c --status > /dev/null 2>&1 && return
    again wget -q --timeout=30 -O "$1" "$3"
    echo "$2  $1" | sha256sum -c --status || { echo "The checksum of $3 has changed"; exit 1; }
}
# step NAME COMMAND...: runs a build step once and writes its output to a log
step() {
    name=$1; shift
    [ -e "log/$name.done" ] && return
    echo "building $name"
    # In the background, because `set -e` has no effect in a command that is followed by `||`.
    (set -e; "$@") > "log/$name.txt" 2>&1 &
    wait $! || { tail -20 "log/$name.txt"; echo "$name failed, see $WORK/log/$name.txt"; exit 1; }
    touch "log/$name.done"
}

echo "fetching"
E=programs/extern
fetch suites https://github.com/commonwarexyz/monorepo aaee07826d3e2c1666e26316a62c01c3f4fb64b7
if [ -n "$needs_c" ]; then
    mkdir -p $E
    fetch $E/mi https://github.com/microsoft/mimalloc b6d7aea7fb5715860553ed358d8beccab6de7902
    fetch $E/je https://github.com/jemalloc/jemalloc 7a34f18502e7b222724097cdcd499b437d189acc
    fetch $E/sn https://github.com/microsoft/snmalloc f126f1c94d624976d57568d2c6c8a80bc66549bc
    fetch $E/rp https://github.com/mjansson/rpmalloc b4dce427dd5b25a156994bc2cb57ea04c34ff94f
fi
if [ -n "$needs_programs" ]; then
    fetch programs https://github.com/daanx/mimalloc-bench 79054440fe3de71e812dd53fbdae2d294cc96c67
    fetch $E/lua https://github.com/lua/lua febad3d2559631411aaa9916597617ed5a76a185
    download redis.tar.gz b7a79cc3b46d3c6eb52fa37dde34a4a60824079ebdfb3abfbbfa035947c55319 https://download.redis.io/releases/redis-6.2.7.tar.gz
    [ -d $E/redis-6.2.7 ] || tar xzf redis.tar.gz -C $E
    download $E/large.pdf 49541882e9e5c049cc47e4fd78aa625ba32c0ae53961291374a2130fdb6eed12 "https://raw.githubusercontent.com/geekaaron/Resources/master/resources/Writing_a_Simple_Operating_System--from_Scratch.pdf"
    download programs/bench/shbench/bench.zip 506354d66b9eebef105d757e055bc55e8d4aea1e7b51faab3da35b0466c923a1 http://www.microquill.com/smartheap/shbench/bench.zip
    download programs/bench/shbench/SH8BENCH.zip 12a8e75248c9dcbfee28245c12bc937a16ef56ec9cbfab88d0e348271667726f http://www.microquill.com/smartheap/SH8BENCH.zip
fi

# Two programs are downloaded as archives, and mimalloc-bench has patches for them.
shbench() (
    cd programs/bench/shbench
    unzip -qo bench.zip; unzip -qo SH8BENCH.zip
    sed -i 's/\r$//' sh6bench.patch sh6bench.c sh8bench.patch SH8BENCH.C
    patch -p1 -o sh6bench-new.c sh6bench.c sh6bench.patch
    patch -p1 -o sh8bench-new.c SH8BENCH.C sh8bench.patch
)
programs() { cmake -B programs/out/bench -S programs/bench && cmake --build programs/out/bench --parallel "$JOBS"; }
redis() ( cd $E/redis-6.2.7/src && USE_JEMALLOC=no MALLOC=libc BUILD_TLS=no make -j "$JOBS" )
mimalloc() ( cd $E/mi && cmake -B out/release -DMI_BUILD_TESTS=OFF && cmake --build out/release --parallel "$JOBS" && cp out/release/libmimalloc.so "$WORK/lib/" )
jemalloc() ( cd $E/je && ./autogen.sh && ./configure && make -j "$JOBS" build_lib_shared && cp lib/libjemalloc.so "$WORK/lib/" )
snmalloc() ( mkdir -p $E/sn/release && cd $E/sn/release && CXX=clang++ cmake -G Ninja .. -DCMAKE_BUILD_TYPE=Release -DSNMALLOC_BUILD_TESTING=OFF && ninja -j "$JOBS" snmallocshim && cp libsnmallocshim.so "$WORK/lib/libsnmalloc.so" )
rpmalloc() ( cd $E/rp && python3 configure.py && ninja -j "$JOBS" && cp bin/linux/release/x86-64/librpmalloc.so "$WORK/lib/" )
# These flags are from mailloc's own build instructions.
mailloc() ( cd suites && RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z tls-model=initial-exec -C panic=abort -C llvm-args=-align-all-functions=6 --cfg commonware_stability_ALPHA" \
    cargo build -p commonware-allocator-mailloc-cabi --profile mailloc --target-dir "$WORK/target/c" && cp "$WORK/target/c/mailloc/libmailloc_c.so" "$WORK/lib/libmailloc.so" )
patches() (
    cd suites && git checkout -q -f && git clean -qfd allocator && patch -p1 < "$HERE/patches/suites.patch"
    for allocator in optimalloc rpmalloc; do
        for suite in bench bench-apps; do cp "$HERE/patches/$allocator.rs" "allocator/mailloc/$suite/benches/"; done
    done
)
# suite NAME: builds one program per allocator
suite() (
    cd suites
    RUSTFLAGS="--cfg commonware_stability_ALPHA" cargo build --profile mailloc --benches --features jemalloc,snmalloc \
        -p "commonware-allocator-mailloc-$1" --target-dir "$WORK/target/rust" --message-format=json > "$WORK/log/$1.json"
    rm -rf "$WORK/bin/${1:?}" && mkdir -p "$WORK/bin/$1"
    python3 -c '
import json, shutil, sys
for line in open(sys.argv[1]):
    made = json.loads(line)
    if made.get("executable") and "bench" in made["target"]["kind"]:
        shutil.copy(made["executable"], sys.argv[2] + "/" + made["target"]["name"])' "$WORK/log/$1.json" "$WORK/bin/$1"
)
optimalloc() { RUSTC_BOOTSTRAP=1 "$HERE/../c/build.sh" && cp "$HERE/../target/release/liboptimalloc.so" lib/; }

if [ -n "$needs_programs" ]; then
    step shbench shbench
    step programs programs
    step redis redis
fi
if [ -n "$needs_c" ]; then
    step mimalloc mimalloc
    step jemalloc jemalloc
    step snmalloc snmalloc
    step rpmalloc rpmalloc
    step mailloc mailloc
    cc -O2 -fno-builtin -o bin/frame "$HERE/frame.c"
fi
# The Rust parts need the patches, and so does the script that runs the C programs.
step patches patches
ln -sfn "$(dirname "$HERE")" optimalloc

# optimalloc is always rebuilt, so that changes to it are measured.
rm -f log/small-tests.done log/rust-programs.done log/optimalloc.done
for part in "$@"; do
    rm -f "log/$part.ready"
    case "$part" in
        small-tests) step small-tests suite bench ;;
        rust-programs) step rust-programs suite bench-apps ;;
        *) step optimalloc optimalloc ;;
    esac
    touch "log/$part.ready"
done
echo "ready. Now run bench/run.sh"
