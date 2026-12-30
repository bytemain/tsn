#!/usr/bin/env bash
# Split dispatch feedback regression (#48). Use Node 24 for the reference.
# Set ANDROID_NDK_BIN to the NDK LLVM bin directory for static Bionic under
# QEMU_AARCH64 (default qemu-aarch64). Otherwise run a native Linux PIE.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tsn=${TSN:-"$root/target/release/tsn"}
cc=${CC:-cc}
link=-pie
runner=()
if [[ -n ${ANDROID_NDK_BIN:-} ]]; then
    cc="$ANDROID_NDK_BIN/aarch64-linux-android29-clang"
    link="-static -Wl,--gc-sections,-z,nostart-stop-gc"
    runner=("${QEMU_AARCH64:-qemu-aarch64}")
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export LC_ALL=C TSN_NO_TELEMETRY=1 TSN_HOME="$root" TSN_LIB="$root/lib"
export TSN_CACHE_DIR="$work/cache" TSN_V2_CACHE="$work/units" TSN_V2_PIE=1
unset TSN_V2_DISPATCH TSN_V2_DISPATCH_OUT

# Train and perturb the very same sites. The first changed argument installs
# a closure with the same code and a different environment, after [[Get]].
cat > "$work/main.ts" <<'TS'
class Mesh {
    x = 7;
    draw(n: number) { return this.x + n; }
}
class Sprite {
    padding = 12;
    x = 19;
    draw(n: number) { return this.x - n; }
}
function make(bias: number) {
    return function(this: any, n: number) { return this.x + n + bias; };
}
const train = 4096;
let args = 0;
function argument(o: any) {
    if (++args === train + 1) o.draw = make(11);
    return 2;
}
function read(o: any) { return o.x; }
function call(o: any) { return o.draw(1); }
function effect(o: any) { return o.draw(argument(o)); }
// Include an overflow slot and a warm prototype lookup. Change both after
// training, without changing the receiver's own layout for the prototype.
function extra(o: any) { return o.extra; }
function inherited(o: any) { return o.inherited; }
const passes = [read, call, effect, extra, inherited];
(Mesh.prototype as any).inherited = 8;
const mesh: any = new Mesh();
const items = [mesh, new Sprite()];
mesh.draw = make(3);
for (let i = 0; i < 16; ++i) mesh["padding" + i] = i;
mesh.extra = 5;
let total = 0;
for (let i = 0; i < train + 8; i++) {
    const step = i - train;
    if (step === 1) {
        mesh.extra = 8;
        Object.defineProperty(Mesh.prototype, "inherited", {
            configurable: true, get() { throw 43; }
        });
    }
    if (step === 2) delete mesh.draw;
    if (step === 3) Mesh.prototype.draw = Sprite.prototype.draw;
    if (step === 5) Object.defineProperty(mesh, "draw", {
        configurable: true, get() { throw 41; }
    });
    if (step === 6) Object.defineProperty(mesh, "draw", { value: null });
    if (step === 7) Object.defineProperty(mesh, "x", { get() { throw 42; } });
    if (step === 6) Object.defineProperty(mesh, "extra", { get() { throw 44; } });
    const item = items[step === 4 ? 1 : 0];
    for (let p = 0; p < passes.length; p++) {
        try {
            const value = passes[p](item);
            if (value !== undefined) total += value;
            if (step >= 0) console.log(step, p, value, args);
        } catch (e) {
            console.log(step, p, e instanceof TypeError ? "TypeError" : e, args);
        }
    }
}
console.log(total, args);
TS
node "$work/main.ts" > "$work/reference"

build() {
    local dir="$work/$1"
    TSN_V2_SPLIT="$dir" TSN_OUT="$dir/main.c" "$tsn" build "$work/main.ts"
    make -s -C "$dir" -j4 RT="$root/rt" CC="$cc" PIE= PIELD= PACK= FRAMES= ORDERLD= ALIGN= DEBUGSPLIT=: \
        CFLAGS="-O1 -ffp-contract=off -fPIE -fdata-sections -fno-strict-aliasing" LDFLAGS="${LDFLAGS:-} $link"
}
check() {
    "${runner[@]}" "$work/$1/prog" > "$work/$1.out"
    diff -u "$work/reference" "$work/$1.out"
}

# Deliberately reuse the unit cache across modes, but link fresh objects.
build plain
check plain
TSN_V2_DISPATCH=generate build train
TSN_V2_DISPATCH_OUT="$work/profile" check train
grep -qx 'tsn-dispatch-v1' "$work/profile"
printf 'tsn-dispatch-v1\nnot-a-site\n' > "$work/invalid"
if TSN_V2_DISPATCH="$work/invalid" TSN_V2_SPLIT="$work/bad" TSN_OUT="$work/bad/main.c" \
    "$tsn" build "$work/main.ts" > "$work/error" 2>&1; then
    echo 'accepted malformed profile' >&2
    exit 1
fi
grep -qF 'invalid dispatch profile row 2' "$work/error"
TSN_V2_DISPATCH="$work/profile" build use
grep -qF '? v_ : tsn2p_getm' "$work/use"/main_*.c
grep -qF '&& tsn2p_isfnc(v_' "$work/use"/main_*.c
grep -qF '!tsn2_pend && tsn2p_isfnc(v_' "$work/use"/main_*.c
grep -Eq 'tsn2_dp_read\([^)]*, 2, &v_\)' "$work/use"/main_*.c
grep -Eq 'tsn2_dp_read\([^)]*, 3, &v_\)' "$work/use"/main_*.c
grep -qF 'TSN2_RAISED_AT(&pic' "$work/use"/main_*.c
if grep -qF 'tsn2_dp_observe(' "$work/use"/*.c; then exit 1; fi
check use
TSN2_GC=1 TSN2_GC_STRESS=3 check use
echo "PASS split dispatch feedback, method changes, argument order and exceptions"
