#!/usr/bin/env bash
# Clang IR PGO for split C (#48). Use CC=clang LLVM_PROFDATA=llvm-profdata
# on Linux, or set ANDROID_NDK_BIN and QEMU_AARCH64 as in test-split-elf.sh.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tsn=${TSN:-"$root/target/release/tsn"}
cc=${CC:-clang}
profdata=${LLVM_PROFDATA:-llvm-profdata}
runner=()
if [[ -n ${ANDROID_NDK_BIN:-} ]]; then
    cc="$ANDROID_NDK_BIN/aarch64-linux-android29-clang"
    profdata="$ANDROID_NDK_BIN/llvm-profdata"
    runner=("${QEMU_AARCH64:-qemu-aarch64}")
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export LC_ALL=C TSN_NO_TELEMETRY=1 TSN_HOME="$root" TSN_LIB="$root/lib" TSN_CACHE_DIR="$work/cache"
cat > "$work/frame.ts" <<'TS'
class Eye {
    x = 1;
    draw(delta: number) { this.x += delta; }
}
const eye = new Eye();
for (let i = 0; i < 600; i++) eye.draw(i % 3);
console.log(eye.x);
TS
TSN_V2_CACHE="$work/units" TSN_V2_PIE=1 TSN_V2_SPLIT="$work/split" TSN_OUT="$work/split/main.c" \
    "$tsn" build "$work/frame.ts"
cd "$work/split"

build() {
    make -j4 RT="$root/rt" CC="$cc" PIE= PIELD= PACK= FRAMES= ORDERLD= ALIGN= DEBUGSPLIT=: \
        CFLAGS="-O1 -fPIC -ffp-contract=off -fno-strict-aliasing -ffunction-sections -fdata-sections" \
        LDFLAGS="-pie -Wl,--gc-sections" "$@"
}
replay() {
    local exe=./prog
    if [[ -n ${ANDROID_NDK_BIN:-} ]]; then
        # The PIE links against the Android loader. Exercise the same objects
        # with static Bionic and the separate host-link interface under QEMU.
        "$cc" -static -Wl,--gc-sections "$@" @objects.rsp -lm -o static
        exe=./static
    fi
    "${runner[@]}" "$exe" > actual
    grep -qx 601 actual
}
reject() {
    if build "$@" > rejected.log 2>&1; then
        echo "Unexpected success: $*" >&2
        exit 1
    fi
}

use="LLVMPROF=$PWD/train.profdata"
reject LLVMGEN=1 "$use" main.o
grep -q 'Set only one' rejected.log
reject LLVMGEN=1 RTGEN=1 main.o
grep -q 'Do not mix' rejected.log
build -s LLVMGEN=1 prog objects
for obj in main.o frame_*.o rt.o; do
    grep -aq __llvm_prf_cnts "$obj"
    grep -Fxq "$obj" objects.rsp
done
LLVM_PROFILE_FILE="$PWD/train.profraw" replay -fprofile-generate
"$profdata" merge -o train.profdata train.profraw
"$profdata" show train.profdata
build -s "$use" prog objects
for obj in main.o frame_*.o rt.o; do
    if grep -aq __llvm_prf_cnts "$obj"; then echo "stale instrumentation in $obj"; exit 1; fi
done
LLVM_PROFILE_FILE="$PWD/unexpected.profraw" replay
test ! -e unexpected.profraw

# A repeated build must reuse all objects. Replacing the merged profile with
# an older invalid one must reach Clang even with newer objects in place.
build "$use" prog > repeat.log
if grep -q -- '-fprofile-use=' repeat.log; then cat repeat.log; exit 1; fi
echo 'invalid profile' > train.profdata
touch -t 200001010000 train.profdata
reject "$use" main.o
grep -qi 'profile' rejected.log
build main.o > plain.log
grep -q -- '-c main.c' plain.log
echo "PASS split LLVM PGO, app and runtime, training and optimized replay, mode switches"
