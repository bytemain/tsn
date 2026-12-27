export {};

// A lookup through a hole can return an object with the same keys in the
// opposite order. The generic read of x succeeds, but proves no slot layout.
class Point {
    x = 1;
    dx = 2;
}

const points: Point[] = [];
for (let i = 0; i < 3; i++) {
    if (i === 1) points.length++;
    else points.push(new Point());
}

function update(i: number) {
    const p = points[i];
    p.x += p.dx;
    return p.x;
}

const other = { dx: 9, x: 8 };
(Array.prototype as any)[1] = other;
const first = update(0);
const inherited = update(1);
delete (Array.prototype as any)[1];
console.log(first, inherited, other.x, other.dx);
