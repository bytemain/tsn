export {};

// A value inherited by the first array can become an own element of the
// second. Checking only the second array's prototype would miss this case.
class Point {
    x = 1;
    dx = 2;
}

const src = [new Point()];
(src as any).__proto__ = { 7: { dx: 9, x: 8 } };
const dst: Point[] = [];
for (let i = 0; i < 2; i++) dst.push(src["7"]);

function step(i: number) {
    const p = dst[i];
    return p.x * 100 + p.dx;
}
console.log(step(1));
