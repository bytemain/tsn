// tools/test-sigpipe.py supplies an already closed peer or a loopback server.
import { readSync, writeSync } from "node:fs";
import * as net from "node:net";
import * as tls from "node:tls";

const [mode, arg] = process.argv.slice(2);
if (mode === "pipe" || mode === "unix") {
  try {
    writeSync(Number(arg), "x");
    throw new Error("write to closed peer succeeded");
  } catch (e: any) {
    if (e.code !== "EPIPE" || e.syscall !== "write") throw e;
    console.log(mode, e.code, "alive");
  }
} else {
  const options = { host: "127.0.0.1", port: Number(arg), allowHalfOpen: true };
  const s = mode === "tls" ? tls.connect({ ...options, servername: "localhost" }) : net.connect(options);
  let attempted = false;
  let code = "";
  s.once(mode === "tls" ? "secureConnect" : "connect", () => {
    setImmediate(() => {
      s.write("x");
      // Wait synchronously for peer closure before the event loop can retire the socket.
      const ack = Buffer.alloc(1);
      if (readSync(0, ack, 0, 1, null) !== 1 || ack[0] !== 33) throw new Error("no close acknowledgement");
      attempted = true;
      writeAgain(0);
    });
  });
  function writeAgain(i: number): void {
    // TCP can accept the first write past a FIN before the reset arrives.
    if (i === 8) throw new Error("no write failed");
    s.write("after close", (err) => { if (!err) writeAgain(i + 1); });
  }
  s.on("error", (e: NodeJS.ErrnoException) => {
    if (!attempted || e.syscall !== "write" || (e.code !== "EPIPE" && e.code !== "ECONNRESET")) throw e;
    code = e.code;
  });
  s.on("close", () => {
    if (!code) throw new Error("no write error");
    console.log(mode, code, "alive");
  });
}
