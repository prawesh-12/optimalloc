#!/bin/sh
# Fetches and builds everything the benchmarks need: the two benchmark suites and the other allocators, each at
# a fixed version. Nothing is installed on your system. It takes about 2 GB and, on a laptop, 10 minutes.
#
# All of it goes to $WORK. Its path must have no space, as the build of jemalloc and LD_PRELOAD can't handle one.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${WORK:-$HOME/.cache/optimalloc-bench}
JOBS=${JOBS:-4}
export CARGO_BUILD_JOBS="$JOBS"
case "$WORK" in *" "*) echo "WORK must not have a space: $WORK"; exit 1 ;; esac

missing=""
for tool in git cargo cc c++ clang++ cmake ninja make autoconf python3 patch unzip wget gs sha256sum; do
    command -v "$tool" > /dev/null || missing="$missing $tool"
done
[ -z "$missing" ] || { echo "Please install first:$missing"; exit 1; }
mkdir -p "$WORK/lib" "$WORK/log" "$WORK/bin"
cd "$WORK"

# fetch FOLDER ADDRESS COMMIT
fetch() {
    [ -d "$1/.git" ] || { git init -q "$1" && git -C "$1" remote add origin "$2"; }
    [ "$(git -C "$1" rev-parse -q --verify HEAD || true)" = "$3" ] && return
    git -C "$1" fetch -q --depth 1 origin "$3" && git -C "$1" checkout -q -f FETCH_HEAD
}
# step NAME COMMAND...: once, with its output in a log
step() {
    name=$1; shift
    [ -e "log/$name.done" ] && return
    echo "building $name"
    # On its own with `&`, as `sh` goes on after an error in a function that stands before `||`.
    (set -e; "$@") > "log/$name.txt" 2>&1 &
    wait $! || { tail -20 "log/$name.txt"; echo "$name failed, see $WORK/log/$name.txt"; exit 1; }
    touch "log/$name.done"
}

echo "fetching"
fetch suites https://github.com/commonwarexyz/monorepo aaee07826d3e2c1666e26316a62c01c3f4fb64b7
fetch programs https://github.com/daanx/mimalloc-bench 79054440fe3de71e812dd53fbdae2d294cc96c67
E=programs/extern
mkdir -p $E
fetch $E/mi https://github.com/microsoft/mimalloc b6d7aea7fb5715860553ed358d8beccab6de7902
fetch $E/je https://github.com/jemalloc/jemalloc 7a34f18502e7b222724097cdcd499b437d189acc
fetch $E/sn https://github.com/microsoft/snmalloc f126f1c94d624976d57568d2c6c8a80bc66549bc
fetch $E/rp https://github.com/mjansson/rpmalloc b4dce427dd5b25a156994bc2cb57ea04c34ff94f
fetch $E/lua https://github.com/lua/lua febad3d2559631411aaa9916597617ed5a76a185
[ -d $E/redis-6.2.7 ] || wget -qO- https://download.redis.io/releases/redis-6.2.7.tar.gz | tar xz -C $E
[ -s $E/large.pdf ] || wget -qO $E/large.pdf "https://raw.githubusercontent.com/geekaaron/Resources/master/resources/Writing_a_Simple_Operating_System--from_Scratch.pdf"

# Two of the programs come as archives with patches for them in mimalloc-bench.
shbench() (
    cd programs/bench/shbench
    [ -e bench.zip ] || wget -q http://www.microquill.com/smartheap/shbench/bench.zip
    [ -e SH8BENCH.zip ] || wget -q http://www.microquill.com/smartheap/SH8BENCH.zip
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
# With the flags of its own build recipe.
mailloc() ( cd suites && RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z tls-model=initial-exec -C panic=abort -C llvm-args=-align-all-functions=6 --cfg commonware_stability_ALPHA" \
    cargo build -p commonware-allocator-mailloc-cabi --profile mailloc --target-dir "$WORK/target/c" && cp "$WORK/target/c/mailloc/libmailloc_c.so" "$WORK/lib/libmailloc.so" )
patches() (
    cd suites && git checkout -q -f && git clean -qfd allocator && patch -p1 < "$HERE/patches/suites.patch"
    for allocator in optimalloc rpmalloc; do
        for suite in bench bench-apps; do cp "$HERE/patches/$allocator.rs" "allocator/mailloc/$suite/benches/"; done
    done
)
step shbench shbench
step programs programs
step redis redis
step mimalloc mimalloc
step jemalloc jemalloc
step snmalloc snmalloc
step rpmalloc rpmalloc
step mailloc mailloc
step patches patches
ln -sfn "$(dirname "$HERE")" optimalloc

# suite NAME: one program for each allocator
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
# Optimalloc itself is built every time, so a change to it is measured.
rm -f log/small-tests.done log/rust-programs.done log/optimalloc.done
step small-tests suite bench
step rust-programs suite bench-apps
optimalloc() { RUSTC_BOOTSTRAP=1 "$HERE/../c/build.sh" && cp "$HERE/../target/release/liboptimalloc.so" lib/; }
step optimalloc optimalloc
cc -O2 -fno-builtin -o bin/frame "$HERE/frame.c"
echo "ready. Now run bench/run.sh"
