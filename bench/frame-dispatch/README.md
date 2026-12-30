# Stereo frame dispatch

This CPU workload exercises receiver and call-target feedback in split builds.
A shared traversal calls the current render pass for each of 4,096 objects per
eye. It visits depth and color every frame and runs a center-ray pick every 15
frames. The color pass reads bounds, culls, projects and calls `draw` on each
visible object. Each pass contributes to the ordered checksum. There is no GPU,
Three.js dependency or Rust host.

| Argument | Frames | Objects |
| --- | --- | --- |
| `train` | 0–59 | Mesh |
| `holdout` (default) | 60–659 | Mesh |
| `mixed` | 60–659 | 25% Mesh, 75% Sprite with a different layout and `draw` method |

Build `bench/frame-dispatch/main.ts` using the [split build instructions](../../docs/guide/cli.md#split-builds-tsn_v2_split).
Train only with `./prog train`. Use the same profile for both evaluation
scenes. A pose depends only on the frame index, so the later frames can be
run directly.

From the repository root, compare completed native builds with Node 24.

```bash
bench/frame-dispatch/check.sh ./plain/prog ./optimized/prog
```

The check compares mode, frame count, draw count and checksum. Keep training
binaries out of this check to avoid adding evaluation frames to the profile.
Measure whole-process elapsed time for `holdout` and `mixed` separately,
alternating build order. Report the executable's `.text` size alongside
timing. These results cover the synthetic traversal only.

## Controls without training

Use the `emit_split` and `build_split` functions in
[Training a split build](../../docs/guide/cli.md#training-a-split-build).
Start with the plain build. Skip both training steps. On Linux, you can use
the same compiler (GCC or Clang) for all builds.

### Loop callback selection

The plain build can specialize a small traversal called inside a loop when
the traversal calls an unchanged callback parameter in its own loop. For
this example, `TSN_V2_STATS=inline` reports `traverse into replay (3 loop callbacks)`.
The generated code reads the callback table once per pass and checks the
selected function before entering the traversal. An unexpected value takes
the original path, which only calls the callback if there is an item to visit.
No profile or type assertion is required.

To isolate loop specialization, disable it in a separate build. This control
keeps other optimizations, including the choice of double arithmetic after
a numeric field check.

```bash
TSN_V2_LOOP_CALLBACKS=0 emit_split build/no-loop-copies
build_split build/no-loop-copies
bench/frame-dispatch/check.sh ./build/plain/prog ./build/no-loop-copies/prog
```

The compiler limits the number and size of copies. It skips captured
callbacks, reassigned callback parameters and sites with more than four
candidate targets. For selection tests, run
`python3 tools/fv/check_loop_callbacks.py "$(command -v tsn)"`.

### Numeric reductions and field reads

The C backend can keep a numeric accumulator in a local variable while it
traverses an array. This requires a simple update that ends in a signed
32-bit conversion, with no intervening calls or other stores. When an item
fails a check, the generated code writes back completed updates and resumes
the ordinary loop at that item. If no update ran, the original field stays
untouched, including its sign for zero.

The backend can also share an object layout check across several numeric
reads. It checks each value when the original control flow reaches the read.
An accessor or a change to a nonnumeric value falls back to ordinary reads.

Both optimizations run by default without a training pass. For comparison,
use the split build functions above in a fresh directory.

```bash
TSN_V2_GROUP_FIELDS=0 TSN_V2_REDUCE=0 emit_split build/no-field-opts
build_split build/no-field-opts
bench/frame-dispatch/check.sh ./build/plain/prog ./build/no-field-opts/prog
```

Set just `TSN_V2_GROUP_FIELDS=0` to disable grouped reads, or just
`TSN_V2_REDUCE=0` to disable local accumulation. `TSN_V2_REDUCE=double`
keeps the accumulator local but uses double arithmetic followed by the
original conversion on each update. The default integer version requires
exact arithmetic before the conversion and checks the operands at runtime.

### Additional tuning controls

One control supplies [AGO hints](../../docs/ago-v2.md) for the callbacks
visible in the pass list. The hint file lives outside the benchmark package
so the plain build never discovers it automatically. Check that the compiler
reports three hot functions and zero ignored hints.

```bash
mkdir -p build/hints
cat > build/hints/frame-dispatch@1.0.0.tsn-hints <<'HINTS'
// tsn-hints v2
declare module "main.ts" {
  /** @hot */ function depthPass(item, view): void;
  /** @hot */ function submit(item, view): void;
  /** @hot */ function pick(item, view): void;
}
HINTS
TSN_V2_HINTS="$PWD/build/hints" TSN_V2_STATS=1 emit_split build/marked
build_split build/marked
```

The other control uses the experimental `TSN_V2_HOT` switch. It raises the
maximum number of callback targets followed from a loop from two to four.
It can inline more property reads across the whole program. Check code size
and timing on your own workload before adopting it.

```bash
TSN_V2_HOT=2,2,4,2 emit_split build/wider
build_split build/wider
bench/frame-dispatch/check.sh ./build/plain/prog ./build/marked/prog ./build/wider/prog
```
