// Two extra descriptors share a child's live stdin. Closing one leaves the other and the parent writable.
import { spawn } from "node:child_process";
import { once } from "node:events";

async function main(): Promise<void> {
  const sink = spawn("/bin/cat");
  const closed = once(sink, "close");
  let text = "";
  sink.stdout.on("data", (chunk) => { text += chunk; });
  const writer = spawn("/bin/sh", ["-c", "printf first >&3; exec 3>&-; printf second >&4"], {
    stdio: ["ignore", "ignore", "inherit", sink.stdin, sink.stdin],
  });
  const [code] = await once(writer, "close");
  sink.stdin.end("parent");
  const [status] = await closed;
  console.log(writer.stdio[3], writer.stdio[4], code, status, text);
  try {
    spawn("/bin/true", [], { stdio: ["ignore", "ignore", "ignore", sink.stdin] });
    console.log("accepted closed stream");
  } catch (e: any) {
    console.log(e.code);
  }
}
main();
