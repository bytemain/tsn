export {};

let calls = 0;
function count(n: number): number {
  calls++;
  if (n < 3) return n;
  return count(n - 2) - count(n - 3);
}
console.log(count(14), calls);

let bias = 1;
function read(n: number): number {
  if (n < 3) return n;
  return read(n - 2) + read(n - 3) + bias;
}
console.log(read(11));
bias = -2;
console.log(read(11));

function risky(n: number): number {
  if (n === 4) throw n;
  if (n < 2) return n;
  return risky(n - 1) + risky(n - 2);
}
try {
  console.log(risky(9));
} catch (e) {
  console.log(e === 4);
}
