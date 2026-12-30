// The only reference is a shorthand. The property's symbol is separate
// from the symbol of the value supplied by the Node provider.
export {};
declare var process: { pid: number };
const info = { process };
console.log(typeof info.process.pid);
