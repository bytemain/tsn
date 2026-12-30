#!/usr/bin/env python3
"""Check loop callback selection and emitted guards, without a profile.

Run python3 tools/fv/check_loop_callbacks.py /path/to/tsn from the repository root.
See tests/v2/v2_inl_loop_* for the corresponding observable behavior.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


SOURCE = """export {};
function twice(n: number) { return n * 2; }
function increment(n: number) { return n + 1; }
function negate(n: number) { return -n; }
function square(n: number) { return n * n; }
function floorHalf(n: number) { return n >> 1; }

function scan(xs: number[], cb: (v: number) => number) {
    let y = 0;
    for (let i = 0; i < xs.length; i++) {
        y += cb(xs[i]);
    }
    return y;
}
function run(offset: number) {
    const table = [twice, increment];
    let sum = 0;
    for (let j = 0; j < table.length; j++) sum += scan([offset, j], table[j]);
    return sum;
}
console.log(run(11));
"""


def cases():
    yield "pair", SOURCE, 2
    table = "twice, increment"
    yield "four", SOURCE.replace(table, table + ", negate, square"), 4
    yield "over budget", SOURCE.replace(table, table + ", negate, square, floorHalf"), 0
    yield "capture", SOURCE.replace(table, "twice, (x: number) => x + offset"), 0
    yield "reassigned", SOURCE.replace("y += cb", "if (i === 1) cb = increment; y += cb"), 0
    yield "two calls", SOURCE.replace("y += cb(xs[i]);", "y += cb(xs[i]) + cb(i);"), 0
    yield "no inner loop", SOURCE.replace("for (let i = 0; i < xs.length; i++)", "const i = 0;"), 0
    yield "no outer loop", SOURCE.replace("for (let j = 0; j < table.length; j++)", "const j = offset & 1;"), 0
    yield "rest", SOURCE.replace("twice(n: number) { return n * 2;", "twice(...ns: number[]) { return ns[0] * 2;"), 0


def main():
    compiler = Path(sys.argv[1]).resolve()
    root = Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        config = dict(strict=True, target="ESNext", module="ESNext", moduleResolution="bundler", types=[])
        (work / "tsconfig.json").write_text(json.dumps({"compilerOptions": config, "files": ["main.ts"]}))
        env = {k: v for k, v in os.environ.items() if not k.startswith("TSN_")}
        env.update(TSN_HOME=str(root), TSN_LIB=str(root / "lib"), TSN_NO_TELEMETRY="1",
                   TSN_V2_STATS="inline", TSN_V2_PREDICT_CHECK="1", TSN_V2_CACHE=str(work / "cache"))
        for index, (case, source, expected) in enumerate(cases()):
            (work / "main.ts").write_text(source)
            for enabled in ([True, False] if expected else [True]):
                out = work / f"split-{index}-{int(enabled)}"
                out.mkdir()
                opts = dict(env, TSN_OUT=str(out / "main.c"), TSN_V2_SPLIT=str(out))
                if not enabled:
                    opts["TSN_V2_LOOP_CALLBACKS"] = "0"
                proc = subprocess.run([compiler, "build", "main.ts"], cwd=work, env=opts,
                                      stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
                if proc.returncode:
                    raise RuntimeError(f"{case}\n{proc.stdout}")
                selected = re.findall(r"^v2 inline: scan into run \((\d+) loop callbacks\)$", proc.stdout, re.M)
                guards = sum(p.read_bytes().count(b"tsn2p_isfnc(") for p in out.glob("main_*.c"))
                count = expected if enabled else 0
                if selected != ([str(count)] if count else []) or guards != count:
                    raise ValueError(f"{case} expected {count}, selected {selected}, emitted {guards}")
                print("ok", case, count)


if __name__ == "__main__":
    main()
