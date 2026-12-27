export {};

function delta(n: number): number {
  if (n > 7) return delta(n - 7) - delta(n - 8);
  return n;
}
console.log(Object.is(delta(-0), -0), Number.isNaN(delta(NaN)), delta(-3));
console.log(delta(7), delta(7.5), delta(8), delta(14.5), delta(24.25));
console.log(delta(95), delta(96), delta(97));
