export {};

type Visit = (value: number) => void;
function traverse(xs: { value: number }[], visit: Visit) {
  for (let i = 0; i < xs.length; i++) visit(xs[i].value);
}

function first(this: void, value: number) {
  console.log("first", value, this === undefined);
}
function second(value: number) {
  if (value === -1) throw stop;
  console.log("second", value);
}
const stop = {};
const passes = [first, second];
// A getter that runs inside the first traversal replaces the callback for
// the next traversal and re-enters with the new one. The outer call keeps first.
const values = [
  { value: 1 },
  { get value() {
    passes[0] = second;
    traverse([{ value: 9 }], passes[0]);
    return 8;
  } },
  { value: 3 },
];
for (let i = 0; i < 2; i++) traverse(values, passes[0]);

// The selected callback throws into the caller's handler. No later item runs.
for (let i = 0; i < 2; i++) {
  try { traverse([{ value: -1 }, { value: 7 }], passes[i]); }
  catch (e) { console.log("stopped", e === stop); }
}
// A miss on a non-callable value must leave empty traversals alone.
for (let i = 0; i < 2; i++) {
  try {
    traverse(i === 0 ? [] : [{ value: 1 }], passes[99]);
    console.log("empty");
  } catch (e) { console.log("invalid", e instanceof TypeError); }
}

function apply(xs: number[], visit: Visit) {
  for (let i = 0; i < xs.length; i++) visit(xs[i]);
}
// Same code, different environments. The exception must stop this pass.
function make(label: string): Visit {
  return (value) => {
    console.log(label, value);
    if (value === 2) throw stop;
  };
}
const closures = [make("a"), make("b")];
for (const visit of closures) {
  try { apply([1, 2, 3], visit); }
  catch (e) { console.log("caught", e === stop); }
}
