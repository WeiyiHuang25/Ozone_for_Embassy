// Integration test for the two-awaits fixture. Optional RAM dumps begin at __sbss.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const { execFileSync } = require("node:child_process");

const [script, elf, firstDump, secondDump] = process.argv.slice(2);
if (!script || !elf) throw new Error("Usage: node tests/check-runtime.cjs GENERATED.js ELF [FIRST.bin SECOND.bin]");
const symbols = new Map();
const addresses = new Map();
for (const line of execFileSync("nm", ["-an", elf], { encoding: "utf8" }).split("\n")) {
  const m = /^([0-9a-f]+) \w (.+)$/i.exec(line);
  if (m) {
    const address = parseInt(m[1], 16);
    symbols.set(address, m[2]);
    addresses.set(m[2], address);
  }
}
const base = addresses.get("__sbss");
let ram;
let pc = 0;
let table = "";
let rows = [];
const messages = [];
const ctx = vm.createContext({
  Debug: {
    evaluate: expr => expr[0] === "&" ? addresses.get(expr.slice(1)) : addresses.get(expr),
    getSymbol: addr => symbols.get(addr) || ""
  },
  Threads: {
    newqueue: name => { table = name; }, setColumns() {}, clear() { rows = []; }, add2() {},
    add(...values) { if (table === "Embassy tasks") rows.push(values); }
  },
  TargetInterface: {
    getRegister: () => pc, message: msg => messages.push(msg),
    peekBytes(addr, size) {
      assert.ok(pc, "No target reads during import");
      return ram.subarray(addr - base, addr - base + size);
    }
  }
});
vm.runInContext(fs.readFileSync(script, "utf8"), ctx);
ctx.init();
ctx.update();
assert.equal(messages.length, 0);
const catalog = ctx.imageCatalog();
const worker = catalog.pools.find(p => p.name.endsWith("::worker"));
assert.equal(worker.count, 2);
assert.equal(catalog.version, "0.10.0");
const poll = Array.from(symbols).find(([, s]) => s.includes("TaskStorage") && s.includes("worker") && s.includes("4poll"))[0];
const source = fs.readFileSync(__dirname + "/../examples/two-awaits/src/main.rs", "utf8").split("\n");
const expected = ["FIRST", "SECOND"].map(key => source.findIndex(s => s.includes(key + ".wait().await")) + 1);
pc = poll;

function fixture(slot, tag) {
  const data = Buffer.alloc(addresses.get("__ebss") - base);
  const offset = worker.address - base + slot * worker.stride;
  data[offset + catalog.layout.spawn] = 1;
  data.writeUInt32LE(base + 0x100, offset + catalog.layout.executor);
  data.writeUInt32LE(poll, offset + catalog.layout.poll);
  data.writeUIntLE(tag, offset + worker.awaitMap.offset, worker.awaitMap.width);
  return data;
}
for (const [i, dump] of [firstDump, secondDump].entries()) {
  const slot = dump ? 0 : i;
  const tag = Object.keys(worker.awaitMap.sites).find(k => worker.awaitMap.sites[k].endsWith(":" + expected[i]));
  assert.ok(tag, "No DWARF mapping for the expected await");
  ram = dump ? fs.readFileSync(dump) : fixture(slot, Number(tag));
  ctx.update();
  const row = rows.find(r => r[0].endsWith("::worker[" + slot + "]"));
  assert.ok(row, "Missing spawned worker");
  assert.equal(row[3], "Not queued");
  assert.ok(row[4].endsWith("main.rs:" + expected[i]));
  assert.equal(rows.filter(r => r[0].includes("worker")).length, 1);
}
assert.equal(messages.length, 0);
ram = fixture(1, 250);
ctx.update();
ctx.update();
assert.equal(messages.length, 1);
assert.match(messages[0], /Future state 250/);
ram.fill(0);
ctx.update();
assert.equal(rows.length, 0);
console.log("Passed: both suspension sites, inactive slots, clean refresh and warning deduplication.");
