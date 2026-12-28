// The same program receives the inherited channel. Run with Node and as a native executable.
import { spawn } from "node:child_process";

if (process.argv.includes("--echo")) {
  if (process.env.NODE_CHANNEL_FD !== undefined || process.env.NODE_CHANNEL_SERIALIZATION_MODE !== undefined)
    throw new Error("IPC environment visible to application");
  process.once("message", function (this: unknown, x: any) {
    const reply = { x, receiver: this === process, n: process.listenerCount("message"), fd: (process.channel as any).fd };
    process.send!(reply, (err: Error | null) => {
      if (err) throw err;
      process.disconnect!();
    });
  });
} else {
  const args = [...process.execArgv, ...process.argv.slice(1), "--echo"];
  function exercise(serialization: "advanced" | "json"): void {
    const p = spawn(process.execPath, args, { stdio: ["ignore", "ignore", "inherit", "ignore", "ipc"], serialization });
    let count = 0;
    p.on("message", (m: any) => {
      count++;
      console.log(serialization, m.receiver, m.n, m.fd, m.x.data.length, m.x.data.endsWith("漢"), m.x.tag === 12n);
    });
    p.on("close", (code) => {
      console.log("close", code, count, p.connected);
      if (serialization === "json") exercise("advanced");
    });
    p.send({ data: "漢".repeat(150000), tag: serialization === "json" ? 12 : 12n });
  }
  exercise("json");
}
