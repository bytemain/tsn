// These source declarations disappear at runtime. There is no import to
// initialize the Node modules that provide the three globals.
export {};
declare const process: { argv: string[] };
declare function btoa(text: string): string;
declare class URL { constructor(text: string); pathname: string; }

console.log(typeof process, Array.isArray(process.argv), btoa("abc"));
console.log(new URL("https://example.test/one").pathname);

function local(process: string, URL: number) {
  return process + URL;
}
const Buffer = { from: () => "module" };
console.log(local("parameter", 8), Buffer.from());
