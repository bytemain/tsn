// Forgiving Base64 across block boundaries. Both encodings accept both alphabets.
const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const digit = new Uint8Array(256).fill(255);
for (let i = 0; i < 64; i++) digit[alphabet.charCodeAt(i)] = i;
digit[45] = 62;
digit[95] = 63;

// Independent reference. A byte comes from two adjacent sextets, even if
// garbage separates them. Node uses the low byte of each UTF-16 code unit.
function reference(s: string): number[] {
  const bytes: number[] = [];
  let prev = 0, pos = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i) & 255;
    if (c === 61) break;
    const d = digit[c];
    if (d === 255) continue;
    if (pos === 1) bytes.push((prev << 2) | (d >> 4));
    if (pos === 2) bytes.push(((prev & 15) << 4) | (d >> 2));
    if (pos === 3) bytes.push(((prev & 3) << 6) | d);
    prev = d;
    pos = (pos + 1) & 3;
  }
  return bytes;
}

const storage = Buffer.alloc(60);
const target = storage.subarray(3, 55);
let cases = 0, writes = 0, total = 0;
function check(s: string, enc: "base64" | "base64url", cap: number, off = cases % 4) {
  // Write before reading the string in JS, so concatenations and slices
  // reach the decoder intact. Check canaries even outside the target view.
  storage.fill(0xa5);
  const written = target.write(s, off, cap, enc);
  const b = Buffer.from(s, enc);
  const want = reference(s);
  if (b.length !== want.length) throw new Error("from length " + cases);
  for (let i = 0; i < b.length; i++) {
    if (b[i] !== want[i]) throw new Error("from bytes " + cases + "/" + i);
  }
  const n = Math.min(cap, target.length - off, want.length);
  if (written !== n) throw new Error("write length " + cases);
  for (let i = 0; i < storage.length; i++) {
    const j = i - 3 - off;
    const byte = j >= 0 && j < n ? want[j] : 0xa5;
    if (storage[i] !== byte) throw new Error("write bytes " + cases + "/" + i);
  }
  cases++;
  writes += written;
  total += b.length;
}

for (const enc of ["base64", "base64url"] as const) {
  for (const n of [0, 1, 2, 3, 4, 5, 15, 16, 17, 30, 31, 32, 33, 63, 64]) {
    check(alphabet.slice(0, n), enc, 52);
  }
  for (const cap of [0, 1, 2, 3, 4, 11, 12, 13, 23, 24, 25, 47, 48, 49]) {
    check(alphabet, enc, cap);
  }
  for (const i of [0, 1, 2, 3, 4, 14, 15, 16, 17, 30, 31, 32, 33]) {
    const head = alphabet.slice(0, i);
    const tail = alphabet.slice(i);
    check(head + "==" + tail, enc, 52);
    check(head + "!\0\t \r\n" + tail, enc, 25);
  }
  for (const s of [
    "TQ==", "TWE=", "TWFu", "+/-_".repeat(12), "-___/+++_-/+",
    "A!BCD+/-_0123456789abcdefghijklmnopqrstuvwxyz", "AéBC@D+/==",
    "T!W?F;u=AAAA", "0123456789ABCDEF\u00ff+/-_\u0141B", "abc\u013dDEFG",
    "YW" + String.fromCharCode(0xd841) + "j", "YW" + String.fromCharCode(0xdc2b) + "j",
    "abc😀DEFG", "0123456789ABCDEF\u012b\u012f\u012d\u015f0zzz",
  ]) check(s, enc, 52);
  check(("XYZ" + alphabet + "Z").substring(3, 67), enc, 52);
  check(("Z" + alphabet + "\u0141Z").slice(1, 66), enc, 52);
  // Resume a full vector after an initial vector and a partial quartet.
  const lines = alphabet.slice(0, 33) + "\r\n" + alphabet + "\n" + alphabet;
  check(lines, enc, 51, 1); // exactly 24 + 3 + 24 bytes fit
  check(("!" + alphabet + "\t").repeat(5), enc, 52);
  check(lines + "===" + alphabet, enc, 48);
  check(alphabet.repeat(2), enc, 52); // cap exceeds room at a nonzero offset
}
console.log("base64 blocks", cases, writes, total);
