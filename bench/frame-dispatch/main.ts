import { argv } from "node:process";

// A stereo render queue. Hash the draw commands in submission order instead of
// handing them to a GPU. All poses are functions of the absolute frame index.
class Mesh {
  x: number;
  y: number;
  z: number;
  radius: number;
  geometry: number;

  constructor(i: number) {
    this.x = (i * 73 % 251) - 128;
    this.y = (i * 43 % 253) - 128;
    this.z = (i * 17 & 127) + 32;
    this.radius = 3 + (i & 7);
    this.geometry = i;
  }

  draw(depth: number): number {
    const lod = depth > 16 * this.radius ? 2 : depth > 8 * this.radius ? 1 : 0;
    return this.geometry * 4 + lod;
  }
}

// A different layout and a different method on the same traversal path.
class Sprite {
  texture: number;
  radius = 4;
  z: number;
  x: number;
  y: number;

  constructor(i: number) {
    this.texture = i & 31;
    this.z = (i * 7 & 127) + 16;
    this.x = (i * 37 % 251) - 128;
    this.y = (i * 53 % 253) - 128;
  }

  draw(depth: number): number {
    return 32768 + this.texture * 8 + (depth >> 5);
  }
}

type Drawable = Mesh | Sprite;

class View {
  x = 0;
  y = 0;
  z = 0;
  draws = 0;
  hash = 5381;
}

// The visitor sees the scene's heterogeneous list, as in a plugin renderer.
function submit(item: Drawable, view: View): void {
  const depth = item.z - view.z;
  if (depth <= 0) return;
  const extent = depth + item.radius;
  const x = item.x - view.x;
  const y = item.y - view.y;
  if (Math.abs(x) > extent || Math.abs(y) > extent) return;

  const px = (640 * x / depth) | 0;
  const py = (640 * y / depth) | 0;
  const command = item.draw(depth);
  view.draws++;
  view.hash = (view.hash * 33 + command + px * 4096 + py) | 0;
}

// The depth prepass shares traversal with the color pass.
function depthPass(item: Drawable, view: View): void {
  const depth = item.z - view.z;
  if (depth > 0) view.hash = (view.hash * 33 + depth) | 0;
}

// Periodic center-ray picks.
function pick(item: Drawable, view: View): void {
  const x = item.x - view.x;
  const y = item.y - view.y;
  if (item.z > view.z && x * x + y * y <= item.radius * item.radius) view.hash = (view.hash * 33 + item.z) | 0;
}

function traverse(items: Drawable[], view: View, visit: (item: Drawable, view: View) => void): void {
  for (let i = 0; i < items.length; i++) visit(items[i], view);
}

function replay(mode: string): void {
  const items: Drawable[] = [];
  for (let i = 0; i < 4096; i++) {
    items.push(mode === "mixed" && (i & 3) !== 0 ? new Sprite(i) : new Mesh(i));
  }
  const view = new View();
  const passes = [depthPass, submit, pick];
  const start = mode === "train" ? 0 : 60;
  const end = mode === "train" ? 60 : 660;
  for (let frame = start; frame < end; frame++) {
    const head = Math.abs((frame % 160) - 80) - 40;
    view.y = Math.abs((frame % 96) - 48) - 24;
    view.z = frame % 27;
    for (let eye = -1; eye <= 1; eye += 2) {
      view.x = head + eye;
      const n = frame % 15 === 0 ? 3 : 2;
      for (let p = 0; p < n; p++) traverse(items, view, passes[p]);
    }
  }
  console.log(mode, end - start, view.draws, view.hash);
}

const mode = argv[2] ?? "holdout";
if (mode !== "train" && mode !== "holdout" && mode !== "mixed") {
  throw new Error("expected train, holdout or mixed");
}
replay(mode);
