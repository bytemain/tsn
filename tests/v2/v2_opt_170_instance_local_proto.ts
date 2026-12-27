export {};

// The prototype of just one array can supply an out-of-range element,
// even in a program that never modifies a built-in prototype.
class Point {
    x = 1;
    dx = 2;
}

const points = [new Point()];
(points as any).__proto__ = { 7: { dx: 9, x: 8 } };
const p = points["7"];
console.log(p.x * 100 + p.dx);
