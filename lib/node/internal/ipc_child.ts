// The child side of Node's IPC bootstrap. Linked on demand before user modules (src/nodelib.rs).
// An ordinary process has no send, channel, connected or disconnect properties.
import process from "../process.ts";
import { __setupChannel } from "../child_process.ts";
import { invalidArgValue } from "./errors.ts";
import { uvError } from "./fdstream.ts";

declare function __tsn2_ipc_open(fd: number): number;

function openChannel(raw: string): void {
  const mode = process.env.NODE_CHANNEL_SERIALIZATION_MODE;
  // Delete from both the JS proxy and the native environment before spawning any grandchildren.
  delete process.env.NODE_CHANNEL_FD;
  delete process.env.NODE_CHANNEL_SERIALIZATION_MODE;
  const fd = Number(raw);
  if (!/^[0-9]+$/.test(raw) || fd !== (fd | 0)) throw invalidArgValue("NODE_CHANNEL_FD", raw);
  if (mode !== undefined && mode !== "json" && mode !== "advanced") throw invalidArgValue("NODE_CHANNEL_SERIALIZATION_MODE", mode);
  const r = __tsn2_ipc_open(fd);
  if (r < 0) throw uvError(-r, "open");
  const socket = __setupChannel(process, fd, mode === "advanced", true);
  socket.__setRef(false);
  const control = (process as any).channel;
  // Node's _forkChild: the channel alone doesn't keep a child alive. Control also counts queued writes
  // and lets an explicit channel.ref()/unref() take precedence over the implicit listener count.
  process.on("newListener", (name: string) => {
    if (name === "message" || name === "disconnect") control.refCounted();
  });
  process.on("removeListener", (name: string) => {
    if (name === "message" || name === "disconnect") control.unrefCounted();
  });
}

const inherited = process.env.NODE_CHANNEL_FD;
if (inherited !== undefined) openChannel(inherited);
