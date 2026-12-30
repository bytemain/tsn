export {};

type Row = { on: number, x: number, y: number, z: number };
const events: string[] = [];
const stop = {};
function read(rows: Row[]): number {
  let total = 0;
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    if (row.on <= 0) continue;
    total += row.x - row.y + row.z;
  }
  return total;
}
const pair = { on: 1, x: 7, y: 3, z: 1 };
const reverse = { z: 4, y: 5, x: 10, on: 1 };
const skip = { on: 0, get x(): number { throw stop; }, y: 2, z: 3 };
const changing = {
  on: 1,
  get x() {
    events.push("x");
    this.y++;
    return read([pair]);
  },
  y: 2,
  get z() { events.push("z"); return 3; }
};
console.log(read([pair, reverse, pair, skip, changing, changing]), events.join(""));
Object.defineProperty(pair, "y", { get() { events.push("throw"); throw stop; } });
try { read([reverse, pair, changing]); }
catch (e) { console.log(e === stop, events.join("")); }

// A store through an alias between reads must be visible.
function edited(rows: Row[], alias: Row) {
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    const before = row.x + row.y;
    alias.z += i + 1;
    console.log(before, row.x, row.y, row.z);
  }
}
const edit = { on: 1, x: 3, y: 4, z: 5 };
edited([edit, reverse, edit], edit);
