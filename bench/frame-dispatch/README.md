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
`cc=gcc` for all three builds or keep Clang for all three.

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
