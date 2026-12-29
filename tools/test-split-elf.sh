#!/usr/bin/env bash
# Split ELF regression for #47. On Linux, run tools/test-split-elf.sh.
# Or set ANDROID_NDK_BIN to the NDK LLVM bin directory and QEMU_AARCH64
# to qemu-aarch64 for an Android arm64 cross-build and static Bionic run.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tsn=${TSN:-"$root/target/release/tsn"}
cc=${CC:-cc}
readelf=readelf
runner=()
target_flags=""
if [[ -n ${ANDROID_NDK_BIN:-} ]]; then
    cc="$ANDROID_NDK_BIN/aarch64-linux-android29-clang"
    readelf="$ANDROID_NDK_BIN/llvm-readelf"
    runner=("${QEMU_AARCH64:-qemu-aarch64}")
else
    # Exercise Android's ELF branch on Linux without the CRT symbol.
    target_flags="-D__ANDROID__ -D__data_start=missing_crt_start"
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export LC_ALL=C TSN_NO_TELEMETRY=1 TSN_HOME="$root" TSN_LIB="$root/lib" TSN_CACHE_DIR="$work/cache"

# /g forces a fresh RegExp object. Between calls only the literal site's
# static cache keeps its compiled code alive, outside the precise roots.
cat > "$work/main.ts" <<'TS'
const state = { matches: 0, last: "" };
function visit(text: string) {
    if (/^shader-\d*[02468]$/g.test(text)) {
        state.matches++;
        state.last = text;
    }
}
for (let i = 0; i < 256; i++) visit("shader-" + i);
console.log(state.matches, state.last, visit.toString().includes("state.matches"));
TS
TSN_V2_CACHE="$work/units" TSN_V2_PIE=1 TSN_V2_SPLIT="$work/split" TSN_OUT="$work/split/main.c" \
    "$tsn" build "$work/main.ts"
cd "$work/split"
grep -qF 'tsn2_regexp_lit(&rl' main_*.c

# Exercise the other target on the same emitted C. Only preprocess section
# attributes so this needs neither an Apple SDK nor a Darwin host.
mkdir stub
echo '#include "tsn2_linkage.h"' > stub/tsn2.h
touch stub/tsn2_node.h
"$cc" -E -P -D__APPLE__ -U__ELF__ -Istub -I"$root/rt" ./*.c | tr -d '"[:blank:]' > apple.i
for name in roots oroots ptab fns fnstr srcz; do
    grep -qF "section(__DATA,tsn2_$name)" apple.i || { echo "missing Mach-O tsn2_$name"; exit 1; }
done
if grep -qF 'section(.text.' apple.i; then echo 'ELF code section on Apple'; exit 1; fi

# With retain support, require records to survive even when the linker
# collects sections reached only via __start_/__stop_.
gc=nostart-stop-gc
if printf '#if __has_attribute(retain)\nyes\n#endif\n' | "$cc" -E -P -x c - | grep -qw yes; then
    gc=start-stop-gc
fi
make -s -j4 RT="$root/rt" CC="$cc" PIE= PIELD= PACK= FRAMES= ORDERLD= ALIGN= DEBUGSPLIT=: \
    CFLAGS="-O1 -ffp-contract=off -fPIE -ffunction-sections -fdata-sections $target_flags" \
    LDFLAGS="${LDFLAGS:-} -pie -Wl,--gc-sections,-z,$gc"
"$readelf" -sW rt.o > runtime.sym
grep -qE 'UND +__ehdr_start$' runtime.sym
"$readelf" -SW prog > sections
if grep -qF '__DATA,tsn2_' sections; then echo 'Mach-O data section on ELF'; exit 1; fi
grep -qF ' tsn2_srcz ' sections
"$readelf" -sW prog | awk '
    $7 != "UND" { addr[$8] = $2 }
    END {
        n = split("roots oroots ptab fns fnstr src", names)
        for (i = 1; i <= n; i++) {
            s = "tsn2_" names[i]
            lo = addr["__start_" s]
            hi = addr["__stop_" s]
            if (!lo || !hi || ("x" lo) >= ("x" hi)) { print "missing or empty bounds for " s; exit 1 }
        }
    }'
if [[ -n ${ANDROID_NDK_BIN:-} ]]; then
    # The PIE above needs an Android loader. Run the same objects with the
    # NDK's static libc under user-mode QEMU, including a partial link.
    "$ANDROID_NDK_BIN/ld.lld" -r ./*.o -o combined.o
    "$cc" -static "-Wl,--gc-sections,-z,$gc" combined.o -lm -o prog
fi
TSN2_GC=1 TSN2_GC_STRESS=3 TSN2_GC_STATS=1 "${runner[@]}" ./prog > actual 2> stats || { cat stats; exit 1; }
echo '128 shader-254 true' > expected
diff -u expected actual
grep -E '^gc: [1-9][0-9]* minor .* [1-9][0-9]* major ' stats
echo "PASS split ELF sections (-z $gc), static roots and RegExp cache"
