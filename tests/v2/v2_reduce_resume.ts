// Exits from a guarded loop must expose every completed update, resume at
// the right item and preserve the order of reads and coercions.
export {};

class Report {
  digest = 17;
  limit = 2;
}
type Row = { grams: number };
function scan(xs: Row[], report: Report) {
  for (let i = 0; i < xs.length; i++) {
    const d = xs[i].grams - report.limit;
    if (d > 0) report.digest = (report.digest * 31 + d) | 0;
  }
}
const state = new Report();
const batch: Row[] = [];
function run(name: string, xs: Row[], start: number) {
  state.digest = start;
  state.limit = 2;
  batch.length = 0;
  for (let i = 0; i < xs.length; i++) {
    if (i in xs) batch.push(xs[i]);
    else batch.length++;
  }
  scan(batch, state);
  console.log(name, state.digest === 0 ? 0 : state.digest, Object.is(state.digest, -0), state.limit);
}
function fails(name: string, xs: Row[]) {
  try {
    run(name, xs, 1);
  } catch (e) {
    console.log(name, e instanceof TypeError ? "TypeError" : String(e), state.digest);
  }
}
run("empty", [], -0);
run("skip", [{grams: 2}, {grams: -0}, {grams: NaN}], -0);
run("tiny", [{grams: 2.25}], -0);
run("fraction", [{grams: 2.75}, {grams: 4.5}], -0.5);
run("wrap", [{grams: 4}, {grams: 5}, {grams: 2.75}], 2147483647);
run("wide", [{grams: 5}, {grams: 9007199254740991}], -2147483648);
// Multiplication rounds before addition. A fused multiply-add would give 1.
run("rounded", [{grams: 17451448556060706}], -562949953421313);
run("infinite", [{grams: 7}, {grams: Infinity}, {grams: 5}], 19);
run("mixed", [{grams: 3}, {grams: "8"}, {}, {grams: null}, {grams: 5}] as any, 3);

const rows: Row[] = [{grams: 7}, {grams: 4}, {
  get grams() {
    console.log("enter", state.digest);
    scan([{grams: 11}], state);
    state.limit = 9;
    batch.push({grams: 10});
    return 8;
  }
}, {grams: 20}];
run("reenter", rows, 17);

// Subtraction reads limit before converting the left operand.
const weight = { valueOf() {
  console.log("convert", state.digest);
  state.limit = 12;
  state.digest = 7;
  return 6;
} };
run("convert-end", [{grams: 4}, {grams: weight}, {grams: 9}] as any, 1);
fails("throw", [{grams: 3}, {grams: 6}, {
  get grams(): number { throw "stop"; }
}, {grams: 8}]);
const sparse = [{grams: 3}, {grams: 4}, {grams: 9}, {grams: 6}];
delete sparse[2];
fails("hole", sparse);

// The second item aliases the destination of the preceding write.
function alias(xs: {digest: number}[], report: Report) {
  for (let i = 0; i < xs.length; i++) {
    const d = xs[i].digest - report.limit;
    if (d > 0) report.digest = (report.digest * 31 + d) | 0;
  }
}
state.digest = 1;
alias([{digest: 3}, state, {digest: 7}], state);
console.log("alias", state.digest);

function audit(xs: {grams: number, zone: number, pieces: number}[]) {
  let total = 0;
  for (let i = 0; i < xs.length; i++) {
    const s = xs[i];
    if (s.grams > 0) total += s.zone * 10 + s.pieces;
  }
  return total;
}
const seen: string[] = [];
const entry = {
  get grams() { seen.push("g"); return seen.length === 1 ? 0 : 1; },
  get zone() { seen.push("z"); return 3; },
  get pieces() { seen.push("p"); return seen.length; }
};
console.log("fields", audit([{grams: 1, zone: 2, pieces: 4}, entry, entry]), seen.join(""));
