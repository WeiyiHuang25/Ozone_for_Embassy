// Run against the nested example. Optional QEMU RAM captures begin at __sbss.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const { execFileSync } = require("node:child_process");
const [script, elf, ...captures] = process.argv.slice(2);
if (!script || !elf || ![0, 4].includes(captures.length))
  throw Error("Usage: node tests/check-smartview.cjs SMARTVIEW.js nested [ONE.bin TWO.bin THREE.bin FOUR.bin]");

const syms = new Map(), names = new Map();
for (const line of execFileSync("nm", ["-an", elf], {encoding: "utf8"}).split("\n")) {
  const m = /^([0-9a-f]+) \w (.+)$/i.exec(line);
  if (m) { syms.set(m[2], parseInt(m[1], 16)); names.set(parseInt(m[1], 16), m[2]); }
}
const base = syms.get("__sbss");
const poll = [...names].find(([, s]) => ["TaskStorage","worker","4poll"].every(part => s.includes(part)))[0];
let pc = 0, ram, pool, reads = [];
const warnings = [];
const ctx = vm.createContext({
  Debug: {evaluate: e => syms.get(e.replace(/^&/, "")), getSymbol: a => names.get(a) || ""},
  TargetInterface: {getRegister: () => pc, message: s => warnings.push(s),
    peekBytes(address, n) {
      assert.ok(pc && address >= pool.address && address + n <= pool.address + pool.stride);
      reads.push(address);
      return ram.subarray(address - base, address - base + n);
    }}
});
vm.runInContext(fs.readFileSync(script, "utf8"), ctx);
ctx.init();
assert.equal(ctx.smartViewMode(), true);
const page = "nested::worker";
assert.ok(ctx.getPages().includes(page));
const cat = ctx.imageCatalog();
pool = cat.pools.find(p => p.name === page);
function detail() {
  const rows = [];
  for (let r = ctx.getFirstRow(page); r; r = ctx.getNextRow(page)) rows.push(Array.from(r));
  return rows;
}
assert.match(detail()[0][1], /Connect and halt/);
assert.equal(ctx.getColHeaders(page)[2], "Signal address");
assert.equal(reads.length, 0);
pc = poll;
ram = Buffer.alloc(syms.get("__ebss") - base);
assert.match(detail()[0][1], /not spawned/);
const map = pool.awaitMap, offset = pool.address - base;
function set(field, value) { ram.writeUIntLE(value, offset + field.offset, field.width); }
const source = fs.readFileSync(__dirname + "/../examples/two-awaits/src/bin/nested.rs", "utf8").split("\n");
const file = Object.values(map.sites).find(s => s.includes("nested.rs:")).split(/:(?=\d+$)/)[0];
assert.equal(file, "nested.rs");
const site = needle => file + ":" + (source.findIndex(s => s.trim() === needle) + 1);
const left = site("LEFT.wait().await;"), right = site("RIGHT.wait().await;");
const symbolAddress = suffix => {
  const entry = [...syms].find(([name]) => name.endsWith(suffix));
  assert.ok(entry, "Missing ELF symbol " + suffix);
  return entry[1];
};
const leftAddress = symbolAddress("6nested4LEFT"), rightAddress = symbolAddress("6nested5RIGHT");
const expected = [
  [site("receive().await;"), site("left().await;"), left],
  [site("select(left(), right()).await;"), left, right],
  [site("join(left(), right()).await;"), left, right],
  [site("join(left(), right()).await;"), right]
];
for (const [i, sites] of expected.entries()) {
  const tag = Number(Object.keys(map.sites).find(k => map.sites[k] === sites[0]));
  const child = map.children[tag][0];
  if (captures.length) ram = fs.readFileSync(captures[i]);
  else {
    ram.fill(0);
    ram[offset + cat.layout.spawn] = 1;
    ram.writeUInt32LE(base + 0x100, offset + cat.layout.executor);
    ram.writeUInt32LE(poll, offset + cat.layout.poll);
    set(map, tag);
    if (i === 0) {
      const leaf = child.map.children[3][0].map;
      set(child.map, 3); set(leaf, 3);
      set(leaf.children[3][0].signal, leftAddress);
    } else {
      for (const [n, b] of child.branches.entries()) {
        if (b.guard) set(b.guard, i === 3 && n === 0 ? b.guard.inactive[0] : b.guard.future);
        set(b.map, 3);
        set(b.map.children[3][0].signal, n === 0 ? leftAddress : rightAddress);
      }
    }
  }
  reads = [];
  ctx.onTargetChanged();
  const rows = detail();
  assert.deepEqual(rows.map(r => r[1]), sites);
  assert.deepEqual(rows.map(r => r[3]), i === 0 ? ["", sites[0], sites[1]] : ["", ...sites.slice(1).map(() => sites[0])]);
  for (const [, source, address] of rows) {
    const target = source === left ? leftAddress : source === right ? rightAddress : null;
    assert.equal(address, target === null ? "" : "0x" + target.toString(16));
  }
  if (i === 3) {
    const done = child.branches[0].map;
    assert.ok(!reads.includes(pool.address + done.offset));
    assert.ok(!reads.includes(pool.address + done.children[3][0].signal.offset));
  }
}
assert.deepEqual(warnings, []);
const lastTag = Number(Object.keys(map.sites).find(k => map.sites[k] === expected[3][0]));
const receiver = map.children[lastTag][0].branches[1].map.children[3][0].signal;
set(receiver, 0);
assert.deepEqual(detail().at(-1).slice(1), [right, "Unavailable", expected[3][0]]);
assert.equal(warnings.length, 1);
ctx.init();
warnings.length = 0;
set(map, 250);
detail(); detail();
assert.equal(warnings.length, 1);
console.log("Passed nested waits, Signal receiver addresses, inactive join branches and unavailable state.");
