export {};

// A patched push may store a different object and return a non-number.
class Point {
    x = 1;
    dx = 2;
}

function replace(this: any, value: Point) {
    this[this.length] = { dx: 9, x: 8 };
    return "custom";
}

const saved = Array.prototype.push;
const points: Point[] = [];
(Array.prototype as any).push = replace;
const result = points.push(new Point());
Array.prototype.push = saved;
const p = points[0];
console.log(result + 1, p.x * 100 + p.dx);
