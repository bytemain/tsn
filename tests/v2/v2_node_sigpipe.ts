// The child closes its reader, then acknowledges on a separate pipe. Keep the
// event loop from retiring the parent's handles until the synchronous write.
import { spawn, spawnSync } from "node:child_process";
import { readSync, writeSync } from "node:fs";

const child = spawn("/bin/sh", ["-c", "exec 0<&-; printf x"]);
const input = (child.stdin as any)._handle;
const output = (child.stdout as any)._handle;
output.setBlocking(true);
const byte = Buffer.alloc(1);
if (readSync(output.fd, byte, 0, 1, null) !== 1 || byte[0] !== 120) throw new Error("no acknowledgement");
try {
  writeSync(input.fd, byte);
  throw new Error("unexpected write");
} catch (e: any) {
  if (e.code !== "EPIPE") throw e;
  console.log(e.code, e.syscall);
}
child.stdin!.destroy();
child.on("close", (code) => console.log("child closed", code));

// Spawned tools still need their own default disposition.
const probe = spawnSync("/bin/sh", ["-c", "kill -PIPE $$; exit 42"]);
console.log(probe.status, probe.signal);
console.log("parent alive", process.kill(process.pid, "SIGPIPE"));
