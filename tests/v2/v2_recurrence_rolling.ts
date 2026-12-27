export {};

// Shift by five even though the next subexpression uses the most recent result.
// Each mask delivers a Number once its operand has been evaluated.
function lag(n: number): number {
  if (n < 5) return n;
  return lag(n - 5) - (lag(n - 1) - lag(n - 3));
}
function paths(n: number): number {
  if (n > 5) return paths(n - 3) + paths(n - 2);
  return n;
}
let reads = 0;
function input(n: number): number {
  reads++;
  return n;
}
let s = 0;
for (let i = 0; i < 32; ++i) {
  const x = input(i) & 15;
  s += lag(x) + paths(x + 2);
  console.log(x, lag(x), paths(x + 2));
}
console.log(s, reads, paths(20), lag(19), lag(24));
