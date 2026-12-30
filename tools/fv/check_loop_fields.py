#!/usr/bin/env python3
"""Check grouped fields and numeric reductions in split C, without a profile.

Run python3 tools/fv/check_loop_fields.py /path/to/tsn from the repository root.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


SOURCE = """export {};
class Short { size = 8; width = 3; height = 5; }
class Long { width = 9; height = 7; size = 13; }
class Total { value = 2; base = 1; }

function run() {
    const rows = [new Short(), new Long()];
    const sum = new Total();
    for (let i = 0; i < rows.length; i++) {
        const row = rows[i];
        if (row.size <= 0) continue;
        const area = row.width * row.height;
        sum.value += area;
    }
    for (let i = 0; i < rows.length; i++) {
        const delta = rows[i].size - sum.base;
        if (delta > 0) sum.value = (sum.value * 17 + delta) | 0;
    }
    console.log(sum.value);
}
run();
"""


def cases():
    # Keep one cache across modes so a missing switch in the unit key fails.
    yield "default", SOURCE, {}, 1, 1
    yield "no grouping", SOURCE, dict(TSN_V2_GROUP_FIELDS="0"), 0, 1
    yield "no reduction", SOURCE, dict(TSN_V2_REDUCE="0"), 1, 0
    yield "both off", SOURCE, dict(TSN_V2_GROUP_FIELDS="0", TSN_V2_REDUCE="0"), 0, 0
    yield "double", SOURCE, dict(TSN_V2_REDUCE="double"), 1, 1
    yield "store between reads", SOURCE.replace("const area", "sum.base = i; const area"), {}, 0, 1
    yield "observable update", SOURCE.replace("if (delta", "console.log(sum.value); if (delta"), {}, 1, 0
    yield "multiplier over bound", SOURCE.replace("* 17", "* 4194303"), {}, 1, 0
    yield "no int conversion", SOURCE.replace(") | 0;", ");"), {}, 1, 0
    yield "different step", SOURCE.replace("i++) {\n        const delta", "i += 2) {\n        const delta"), {}, 1, 0


def main():
    compiler = Path(sys.argv[1]).resolve()
    root = Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        config = dict(strict=True, target="ESNext", module="ESNext", moduleResolution="bundler", types=[])
        (work / "tsconfig.json").write_text(json.dumps({"compilerOptions": config, "files": ["main.ts"]}))
        env = {k: v for k, v in os.environ.items() if not k.startswith("TSN_")}
        env.update(TSN_HOME=os.getenv("TSN_HOME", str(root)), TSN_LIB=os.getenv("TSN_LIB", str(root / "lib")),
                   TSN_NO_TELEMETRY="1", TSN_V2_PREDICT_CHECK="1", TSN_V2_CACHE=str(work / "cache"))
        for index, (case, source, flags, groups, reductions) in enumerate(cases()):
            (work / "main.ts").write_text(source)
            out = work / f"split-{index}"
            out.mkdir()
            opts = dict(env, TSN_OUT=str(out / "main.c"), TSN_V2_SPLIT=str(out), **flags)
            proc = subprocess.run([compiler, "build", "main.ts"], cwd=work, env=opts,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            if proc.returncode:
                raise RuntimeError(f"{case}\n{proc.stdout}")
            code = b"".join(p.read_bytes() for p in out.glob("main_*.c"))
            double = int(flags.get("TSN_V2_REDUCE") == "double")
            expected = (groups, groups * 3, reductions, reductions - double, double)
            actual = tuple(code.count(marker) for marker in (
                b"/* tsn2_group_fields */", b"obj_->s[row_->slot[", b"/* tsn2_reduce */",
                b"bits_ = bits_ * UINT32_C(", b"acc_ = (double)tsn2_toi32("))
            if not code or actual != expected:
                raise ValueError(f"{case} expected (groups, reads, reductions, int, double) {expected}, got {actual}")
            print("ok", case, actual)


if __name__ == "__main__":
    main()
