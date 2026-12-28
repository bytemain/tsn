// The parent is compiled by tsn. A real Node child reads and writes advanced IPC frames.
import { spawn } from "node:child_process";
import { Buffer } from "node:buffer";

const child = spawn("node", ["-e", `
  process.on("message", m => {
    process.send(m, err => {
      if (err) throw err;
      if (m === "done") process.disconnect();
    });
  });
`], { stdio: ["ignore", "ignore", "inherit", "ipc"], serialization: "advanced" });

try {
  child.send({ bad: () => 1 });
  console.log("did not throw");
} catch (e: any) {
  console.log("rejected", e.name);
}

const text = "é🌏漢\0\ud853";
const item = { text, bytes: Buffer.from([255, 0, 1, 128]).subarray(1, 4) };
const graph: any = {
  first: item, again: item,
  map: new Map(), set: new Set(),
  values: [undefined, -0, NaN, Infinity, -2147483648, 1.25, -9007199254740993n],
  words: new Int16Array([0, -1234, 3210, 0]).subarray(1, 3),
  date: new Date(12345), pattern: /ab/gi,
  sparse: [, undefined, , "last"],
};
graph.self = graph;
graph.map.set(item, graph.set);
graph.set.add(graph);
const big = Buffer.alloc(1024 * 1024, 0xab);
big[65535] = 3;
let callbacks = 0;
child.on("message", (m: any) => {
  if (m === "done") console.log("done");
  else if (Buffer.isBuffer(m)) console.log("large", m.length, m.equals(big));
  else {
    console.log("graph", m.first === m.again, m.self === m,
      m.map.get(m.first) === m.set, m.set.has(m));
    console.log("views", m.first.text === text, Buffer.isBuffer(m.first.bytes),
      m.first.bytes.toString("hex"), m.words instanceof Int16Array, m.words.join(","));
    const v = m.values;
    console.log("values", v[0] === undefined, Object.is(v[1], -0), Number.isNaN(v[2]),
      v[3] === Infinity, v[4], v[5], v[6] === -9007199254740993n);
    console.log("other", m.date.getTime(), m.pattern.source, m.pattern.flags,
      0 in m.sparse, 1 in m.sparse, m.sparse[3]);
  }
});
child.on("close", code => console.log("close", code, child.connected, callbacks));
child.send(graph, () => { callbacks++; });
// Larger than one socket read, immediately followed by another frame.
child.send(big, () => { callbacks++; });
child.send("done", () => { callbacks++; });
