// Node child_process advanced messages, V8 wire version 15 on little-endian hosts.
// The stream supplies the four-byte big-endian size separately. Unlike v8.serialize,
// IPC puts a host-object subtype before the view ID and copies only the view's bytes.
import { Buffer } from "../buffer.ts";
import { isArrayBuffer, isArrayBufferView, isDate, isMap, isSet, isRegExp, isNativeError,
  isProxy, isPromise, isGeneratorObject, isWeakMap, isWeakSet, isSharedArrayBuffer } from "../util/types.ts";

const viewTypes: any[] = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array,
  Int32Array, Uint32Array, Float32Array, Float64Array, DataView, Buffer, BigInt64Array, BigUint64Array];
const flagBits = "gimyus dv"; // bit 6 is reserved
const errors: ErrorConstructor[] = [EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError];
const errorTags = "ERFSTU";
const maxDepth = 256;

function invalid(): never {
  throw new Error("Unable to deserialize cloned data.");
}

class Writer {
  data = Buffer.allocUnsafe(256);
  pos = 0;
  ids = new Map<object, number>();

  reserve(n: number): void {
    if (this.pos + n <= this.data.length) return;
    if (this.pos + n > 0xffffffff) throw new RangeError("IPC message is too large");
    const a = Buffer.allocUnsafe(Math.max(this.data.length * 2, this.pos + n));
    this.data.copy(a, 0, 0, this.pos);
    this.data = a;
  }

  byte(b: number): void {
    this.reserve(1);
    this.data[this.pos++] = b;
  }

  tag(t: string): void { this.byte(t.charCodeAt(0)); }

  uint(n: number): void {
    while (n >= 128) {
      this.byte((n & 127) | 128);
      n >>>= 7;
    }
    this.byte(n);
  }

  double(n: number): void {
    this.reserve(8);
    this.data.writeDoubleLE(n, this.pos);
    this.pos += 8;
  }

  bytes(b: Buffer): void {
    this.uint(b.length);
    this.reserve(b.length);
    b.copy(this.data, this.pos);
    this.pos += b.length;
  }

  string(s: string): void {
    let n = s.length;
    let wide = false;
    for (let i = 0; i < n; i++) {
      if (s.charCodeAt(i) > 255) { wide = true; break; }
    }
    if (wide) {
      n *= 2;
      // V8 aligns two-byte strings, counting both the tag and varint length.
      let at = this.pos + 2;
      for (let k = n; k >= 128; k >>>= 7) at++;
      if (at & 1) this.byte(0);
    }
    this.tag(wide ? "c" : '"');
    this.uint(n);
    this.reserve(n);
    this.pos += this.data.write(s, this.pos, n, wide ? "utf16le" : "latin1");
  }

  bigint(n: bigint): void {
    const neg = n < 0n;
    const hex = (neg ? -n : n).toString(16);
    const count = n === 0n ? 0 : Math.ceil(hex.length / 16) * 8;
    this.uint(count * 2 + Number(neg));
    const b = Buffer.from(hex.padStart(count * 2, "0"), "hex");
    for (let i = count - 1; i >= 0; i--) this.byte(b[i]);
  }

  value(v: any, depth: number): void {
    if (depth > maxDepth) throw new RangeError("IPC message is too deeply nested");
    if (v === null) return this.tag("0");
    switch (typeof v) {
      case "undefined": return this.tag("_");
      case "boolean": return this.tag(v ? "T" : "F");
      case "string": return this.string(v);
      case "bigint": this.tag("Z"); return this.bigint(v);
      case "number":
        if (v === (v | 0) && !Object.is(v, -0)) {
          this.tag("I");
          return this.uint(((v << 1) ^ (v >> 31)) >>> 0);
        }
        this.tag("N");
        return this.double(v);
      case "object": break;
      default: throw new Error("Value could not be cloned.");
    }
    const id = this.ids.get(v);
    if (id !== undefined) { this.tag("^"); return this.uint(id); }
    this.ids.set(v, this.ids.size);
    if (isProxy(v) || isPromise(v) || isGeneratorObject(v) || isWeakMap(v) || isWeakSet(v) ||
        isSharedArrayBuffer(v) || v instanceof WeakRef) throw new Error("Object could not be cloned.");
    if (isArrayBufferView(v)) {
      let type = 10;
      if (!Buffer.isBuffer(v)) {
        type = 0;
        while (type < viewTypes.length && !(v instanceof viewTypes[type])) type++;
        if (type === viewTypes.length) throw new Error("Unsupported IPC view");
      }
      this.tag("\\"); this.byte(0); this.uint(type);
      return this.bytes(Buffer.from(v.buffer, v.byteOffset, v.byteLength));
    }
    if (isArrayBuffer(v)) {
      if (v.resizable) throw new Error("Unsupported resizable IPC ArrayBuffer");
      this.tag("B"); return this.bytes(Buffer.from(v));
    }
    if (isDate(v)) { this.tag("D"); return this.double(v.getTime()); }
    if (isRegExp(v)) {
      this.tag("R"); this.string(v.source);
      let flags = 0;
      for (const f of v.flags) {
        const bit = flagBits.indexOf(f);
        if (bit < 0) throw new Error("Unsupported RegExp flag");
        flags |= 1 << bit;
      }
      return this.uint(flags);
    }
    if (isNativeError(v)) {
      this.tag("r");
      for (let i = 0; i < errors.length; i++) if (v.name === errors[i].name) this.tag(errorTags[i]);
      const msg = Object.getOwnPropertyDescriptor(v, "message");
      if (msg && "value" in msg) { this.tag("m"); this.string(String(msg.value)); }
      const stack = v.stack;
      if (typeof stack === "string") { this.tag("s"); this.string(stack); }
      const cause = Object.getOwnPropertyDescriptor(v, "cause");
      if (cause && "value" in cause) { this.tag("c"); this.value(cause.value, depth + 1); }
      return this.tag(".");
    }
    if (isMap(v)) {
      this.tag(";");
      const entries = Array.from((v as Map<any, any>).entries());
      for (const [k, item] of entries) { this.value(k, depth + 1); this.value(item, depth + 1); }
      this.tag(":"); return this.uint(entries.length * 2);
    }
    if (isSet(v)) {
      this.tag("'");
      const entries = Array.from((v as Set<any>).values());
      for (const item of entries) this.value(item, depth + 1);
      this.tag(","); return this.uint(entries.length);
    }
    if (v instanceof Boolean) return this.tag(v.valueOf() ? "y" : "x");
    if (v instanceof Number) { this.tag("n"); return this.double(v.valueOf()); }
    if (v instanceof String) { this.tag("s"); return this.string(v.valueOf()); }
    if (v instanceof BigInt) { this.tag("z"); return this.bigint(v.valueOf()); }
    if (v instanceof Symbol) throw new Error("Symbol could not be cloned.");

    // Index keys come first in ascending order. Dense arrays omit their keys.
    const array = Array.isArray(v);
    const length = array ? v.length : 0;
    const keys = Object.keys(v);
    const dense = array && (length === 0 || keys[length - 1] === String(length - 1));
    this.tag(dense ? "A" : array ? "a" : "o");
    if (array) this.uint(length);
    if (dense) for (let i = 0; i < length; i++) {
      if (Object.hasOwn(v, i)) this.value(v[i], depth + 1);
      else this.tag("-"); // a getter deleted a later index
    }
    let count = 0;
    for (let i = dense ? length : 0; i < keys.length; i++) {
      const key = keys[i];
      if (!Object.hasOwn(v, key)) continue;
      const index = +key;
      if (index >= 0 && index < 0xffffffff && (index >>> 0) === index && String(index) === key)
        this.value(index, depth + 1);
      else this.string(key);
      this.value(v[key], depth + 1);
      count++;
    }
    this.tag(dense ? "$" : array ? "@" : "{");
    this.uint(count);
    if (array) this.uint(length);
  }
}

class Reader {
  data: Buffer;
  pos = 0;
  refs: any[] = [];
  // tsn arrays back holes with real storage. Bound expansion across the whole message.
  arrayBudget: number;
  constructor(data: Buffer) {
    this.data = data;
    this.arrayBudget = data.length + 1048576;
  }

  take(n: number): number {
    const at = this.pos;
    this.pos += n;
    if (this.pos > this.data.length) invalid();
    return at;
  }

  byte(): number { return this.data[this.take(1)]; }

  uint(): number {
    let n = 0;
    for (let i = 0; i <= 28; i += 7) {
      const b = this.byte();
      if (i === 28 && b > 15) invalid();
      n |= (b & 127) << i;
      if (b < 128) return n >>> 0;
    }
    return invalid();
  }

  double(): number { return this.data.readDoubleLE(this.take(8)); }

  peek(): string {
    while (this.pos < this.data.length && this.data[this.pos] === 0) this.pos++;
    if (this.pos === this.data.length) invalid();
    return String.fromCharCode(this.data[this.pos]);
  }

  string(tag: string): string {
    if (tag !== '"' && tag !== "c" && tag !== "S") invalid();
    const length = this.uint();
    if (tag === "c" && length % 2 !== 0) invalid();
    const at = this.take(length);
    return this.data.toString(tag === '"' ? "latin1" : tag === "c" ? "utf16le" : "utf8", at, at + length);
  }

  nextString(): string {
    const tag = this.peek();
    this.pos++;
    return this.string(tag);
  }

  bigint(): bigint {
    const bits = this.uint(), n = bits >>> 1;
    const at = this.take(n);
    if (n === 0) return 0n;
    const b = Buffer.allocUnsafe(n);
    for (let i = 0; i < n; i++) b[i] = this.data[at + n - i - 1];
    const x = BigInt("0x" + b.toString("hex"));
    return (bits & 1) ? -x : x;
  }

  ref(v: any): any {
    this.refs.push(v);
    return v;
  }

  view(): any {
    if (this.uint() !== 0) invalid();
    const type = this.uint(), n = this.uint();
    const at = this.take(n);
    if (type >= viewTypes.length) invalid();
    const C = viewTypes[type];
    if (type !== 9 && type !== 10 && n % C.BYTES_PER_ELEMENT !== 0) invalid();
    const ab = this.data.buffer.slice(this.data.byteOffset + at, this.data.byteOffset + at + n);
    return this.ref(type === 10 ? Buffer.from(ab) : new C(ab));
  }

  properties(v: any, end: string, depth: number): void {
    let count = 0;
    while (this.peek() !== end) {
      const key = this.value(depth + 1);
      if (typeof key !== "string" && typeof key !== "number") invalid();
      if (Object.hasOwn(v, key)) invalid();
      if (end !== "{") {
        const index = +key;
        if (index >= v.length && index < 0xffffffff && (index >>> 0) === index && String(index) === String(key)) invalid();
      }
      // Never invoke an inherited setter (including __proto__) for a wire key.
      Object.defineProperty(v, key, {
        value: this.value(depth + 1), enumerable: true, configurable: true, writable: true,
      });
      count++;
    }
    this.pos++;
    if (this.uint() !== count) invalid();
  }

  error(depth: number): Error {
    const which = errorTags.indexOf(this.peek());
    if (which >= 0) this.pos++;
    const C = which < 0 ? Error : errors[which];
    const msg = this.peek() === "m";
    if (msg) this.pos++;
    const e = this.ref(msg ? new C(this.nextString()) : new C());
    if (this.peek() === "s") {
      this.pos++;
      Object.defineProperty(e, "stack", { value: this.nextString(), writable: true, configurable: true });
    }
    if (this.peek() === "c") {
      this.pos++;
      Object.defineProperty(e, "cause", { value: this.value(depth + 1), writable: true, configurable: true });
    }
    if (this.peek() !== ".") invalid();
    this.pos++;
    return e;
  }

  value(depth: number): any {
    if (depth > maxDepth) invalid();
    const tag = this.peek();
    this.pos++;
    switch (tag) {
      case "_": return undefined;
      case "0": return null;
      case "T": return true;
      case "F": return false;
      case "I": { const n = this.uint(); return (n >>> 1) ^ -(n & 1); }
      case "U": return this.uint();
      case "N": return this.double();
      case "Z": return this.bigint();
      case "S": case '"': case "c": return this.string(tag);
      case "^": {
        const id = this.uint();
        if (id >= this.refs.length) invalid();
        return this.refs[id];
      }
      case "\\": return this.view();
      case "B": {
        const n = this.uint(), at = this.take(n) + this.data.byteOffset;
        return this.ref(this.data.buffer.slice(at, at + n));
      }
      case "D": return this.ref(new Date(this.double()));
      case "R": {
        const source = this.nextString(), bits = this.uint();
        if (bits & ~0x1bf) invalid();
        let flags = "";
        for (let i = 0; i < flagBits.length; i++) if (bits & (1 << i)) flags += flagBits[i];
        return this.ref(new RegExp(source, flags));
      }
      case "r": return this.error(depth);
      case "y": case "x": return this.ref(Object(tag === "y"));
      case "n": return this.ref(Object(this.double()));
      case "z": return this.ref(Object(this.bigint()));
      case "s": return this.ref(Object(this.nextString()));
      case ";": {
        const m = new Map<any, any>();
        this.ref(m);
        while (this.peek() !== ":") {
          const key = this.value(depth + 1);
          m.set(key, this.value(depth + 1));
        }
        this.pos++;
        if (this.uint() !== 2 * m.size) invalid();
        return m;
      }
      case "'": {
        const s = new Set<any>();
        this.ref(s);
        while (this.peek() !== ",") s.add(this.value(depth + 1));
        this.pos++;
        if (this.uint() !== s.size) invalid();
        return s;
      }
      case "o": {
        const o = this.ref({});
        this.properties(o, "{", depth);
        return o;
      }
      case "A": case "a": {
        const n = this.uint();
        this.arrayBudget -= n;
        if (this.arrayBudget < 0 || (tag === "A" && n > this.data.length - this.pos)) invalid();
        const a = new Array(n);
        this.ref(a);
        if (tag === "A") for (let i = 0; i < n; i++) {
          if (this.peek() === "-") this.pos++;
          else a[i] = this.value(depth + 1);
        }
        this.properties(a, tag === "A" ? "$" : "@", depth);
        if (this.uint() !== n) invalid();
        return a;
      }
      default: return invalid();
    }
  }
}

export function encodeAdvanced(value: any): Buffer {
  const w = new Writer();
  w.byte(0xff); w.uint(15);
  w.value(value, 0);
  return w.data.subarray(0, w.pos);
}

export function decodeAdvanced(bytes: Buffer): any {
  const r = new Reader(bytes);
  if (r.byte() !== 0xff || r.uint() !== 15) invalid();
  const v = r.value(0);
  if (r.pos !== bytes.length) invalid();
  return v;
}
