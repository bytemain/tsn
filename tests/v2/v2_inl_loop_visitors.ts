export {};

// Each traversal keeps its own callback, selected by the outer loop.
class Summary {
  count = 0;
  sum = 0;
  order = 17;
}

function add(x: number, s: Summary) {
  s.count++;
  s.sum += x;
  s.order = (s.order * 31 + x) | 0;
}
function subtract(x: number, s: Summary) {
  s.count++;
  s.sum -= x;
  s.order = (s.order * 31 - x) | 0;
}
function square(x: number, s: Summary) {
  s.count++;
  s.sum += x * x;
  s.order = (s.order * 31 + x * x) | 0;
}

function traverse(xs: number[], s: Summary, visit: (x: number, s: Summary) => void) {
  for (let i = 0; i < xs.length; i++) visit(xs[i], s);
}

function run(xs: number[]) {
  const passes = [add, subtract, square];
  const s = new Summary();
  for (let round = 0; round < 4; round++) {
    for (let p = 0; p < passes.length; p++) {
      traverse(xs, s, passes[(p + round) % passes.length]);
    }
    if (s.count !== (round + 1) * passes.length * xs.length) throw new Error("visit count");
    console.log(s.count, s.sum, s.order);
  }
}
run([]);
run([7, -5, 0, 3, 12]);
