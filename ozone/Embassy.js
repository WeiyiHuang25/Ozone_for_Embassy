// SEGGER Ozone 3.40j RTOS awareness for embassy-executor.
// All discovery queries in init() operate on symbols and types, without reading RAM.
var embassy;

function imageCatalog() {
  return null; // ELF_CATALOG
}

function getOSName() { return "Embassy"; }
function getregs(handle) { return []; }

function hex(value) {
  return "0x" + value.toString(16);
}

function validAddress(value) {
  return typeof value == "number" && value > 0 && value < 4294967296;
}

function memberOffset(member) {
  // A nonzero base also distinguishes a legitimate offset of zero from lookup failure.
  var address = Debug.evaluate("&((TaskHeader*)4096)->" + member);
  if (typeof address != "number") return -1;
  return address - 4096;
}

function memberSize(member) {
  return Debug.evaluate("sizeof(((TaskHeader*)4096)->" + member + ")");
}

function layout010() {
  var size = Debug.evaluate("sizeof(embassy_executor::raw::TaskHeader)");
  if (typeof size != "number" || size <= 0 || size > 512 || size != Debug.evaluate("sizeof(TaskHeader)")) return null;
  var layout = { size: size, executor: memberOffset("executor"), poll: memberOffset("poll_fn") };
  if (memberSize("executor") != 4 || memberSize("poll_fn") != 4) return null;
  if (layout.executor < 0 || layout.executor + 4 > size || layout.poll < 0 ||
      layout.poll + 4 > size || layout.poll == layout.executor) return null;
  layout.spawn = memberOffset("state.spawned");
  layout.queue = memberOffset("state.run_queued");
  if (layout.spawn >= 0 && layout.queue >= 0 && layout.spawn != layout.queue &&
      memberSize("state.spawned") == 1 && memberSize("state.run_queued") == 1) {
    layout.bits = false;
  } else {
    layout.spawn = memberOffset("state.state");
    layout.queue = layout.spawn;
    layout.bits = true;
    var width = memberSize("state.state");
    if (width != 1 && width != 4) return null;
  }
  if (layout.spawn < 0 || layout.queue < 0 || layout.spawn >= size || layout.queue >= size) return null;
  layout.next = memberOffset("all_tasks_next");
  if (layout.next < 0 || layout.next + 4 > size || memberSize("all_tasks_next") != 4) layout.next = -1;
  return layout;
}

// Recognize ordinary rustc v0 nested value paths (and legacy mangling).
// Keep unsupported names out of the catalog rather than guessing their identity.
function poolName(symbol) {
  if (typeof symbol != "string" || symbol.length == 0) return "";
  if (symbol.slice(-6) == "::POOL") return symbol.slice(0, -6);
  var legacy = symbol.slice(0, 3) == "_ZN";
  var end = symbol.length;
  var pos;
  if (legacy) {
    pos = 3;
  } else {
    if (symbol.slice(0, 2) != "_R" || symbol.slice(-5) != "4POOL") return "";
    pos = 2;
    while (symbol.charAt(pos) == "N") pos += 2;
    if (symbol.charAt(pos) != "C") return "";
    pos++;
    if (symbol.charAt(pos) == "s") {
      pos = symbol.indexOf("_", pos) + 1;
      if (pos == 0) return "";
    }
  }
  var parts = [];
  while (pos < end) {
    var start = pos;
    while (symbol.charAt(pos) >= "0" && symbol.charAt(pos) <= "9" && pos < end) pos++;
    if (start == pos) return "";
    var length = parseInt(symbol.slice(start, pos), 10);
    if (!legacy && symbol.charAt(pos) == "_") pos++;
    if (length <= 0 || pos + length > end) return "";
    var name = symbol.slice(pos, pos + length);
    pos += length;
    if (name == "POOL" && parts.length > 0) {
      if ((!legacy && pos == end) || (legacy && symbol.slice(pos, pos + 3) == "17h")) return parts.join("::");
      return "";
    }
    parts.push(name);
  }
  return "";
}

function catalogRange(startName, endName, result) {
  var start = Debug.evaluate(startName), end = Debug.evaluate(endName);
  if (!validAddress(start) || !validAddress(end) || end < start) return false;
  result.ram.push([start, end]);
  // Probe the debugger's HOST symbol index. getSymbol() in 3.40j can return an
  // empty name one byte inside a static, so jumping by the name's extent is unsafe.
  if (end - start > 2 * 1024 * 1024) {
    result.notes.push("Symbol range exceeds the 2 MiB discovery limit: " + startName);
    return false;
  }
  for (var addr = Math.ceil(start / 4) * 4; addr < end; addr += 4) {
    var symbol = Debug.getSymbol(addr);
    if (typeof symbol != "string" || symbol.length == 0) continue;
    var name = poolName(symbol);
    if (name.length > 0 && Debug.evaluate("&" + symbol) == addr) {
      var found = false;
      for (var i = 0; i < result.pools.length; i++) {
        if (result.pools[i].address == addr) found = true;
      }
      if (found == false) result.pools.push({ address: addr, name: name, count: 1, stride: 0 });
    }
    if (symbol.indexOf("TASK_TRACKER") >= 0 && symbol.indexOf("embassy_executor") >= 0 &&
        Debug.evaluate("&" + symbol) == addr) result.tracker = addr;
  }
  return true;
}

function panelMode() { return false; } // PANEL_MODE

function smartViewMode() { return false; } // SMARTVIEW_MODE

function init() {
  var index = imageCatalog();
  embassy = { pools: [], tracker: 0, ram: [], notes: [], warned: false, names: {}, layout: index == null ? layout010() : index.layout };
  embassy.pages = {};
  embassy.pageNames = [];
  embassy.cursors = {};
  if (smartViewMode() == false) {
    if (panelMode()) {
      Threads.newqueue("Embassy wait details");
      Threads.setColumns("Task instance", "Level", "Future", "Active await", "Awaited from", "Signal");
    }
    Threads.newqueue("Embassy tasks");
    Threads.setColumns("Task", "Task header", "Executor", "Scheduler state", "Saved await site");
    Threads.newqueue("Embassy diagnostics");
    Threads.setColumns("Status");
  }
  if (index != null) {
    embassy.ram = index.ram;
    embassy.notes = index.notes;
    embassy.notes.push("Executor: " + index.version + ". Parser: " + index.parser + ".");
    for (var i = 0; i < index.pools.length; i++) {
      var p = index.pools[i];
      if (p.symbol.length > 0 && Debug.evaluate("&" + p.symbol) != p.address) {
        embassy.notes.push("ELF mismatch for " + p.name + ". Reload the project ELF.");
        embassy.layout = null;
        return;
      }
      embassy.pools.push(p);
      for (var n = 0; n < p.count; n++) {
        var page = slotName(p, n);
        if (embassy.pages[page] != undefined) page += " @ " + hex(p.address);
        embassy.pages[page] = {pool: p, address: p.address + n * p.stride};
        embassy.pageNames.push(page);
      }
    }
  }
  if (embassy.layout != null && (embassy.pools.length == 0 || embassy.layout.next >= 0)) {
    if (!catalogRange("__sbss", "__ebss", embassy)) embassy.notes.push("BSS task pool discovery is incomplete.");
    catalogRange("__sdata", "__edata", embassy);
  }
  if (embassy.layout == null) embassy.notes.push("Task header layout unavailable or unsupported.");
  if (embassy.pools.length == 0 && embassy.tracker == 0) embassy.notes.push("No Embassy task discovery root resolved.");
  if (index == null || index.pools.length == 0) {
    embassy.notes.push("Static discovery covers the first slot of each identified pool. Further instances may exist.");
    embassy.notes.push("Await source mapping unavailable. Enable the optional ELF analyzer to check source locations.");
  }
}

function runtimeWarning(reason) {
  if (embassy.warned == false) {
    TargetInterface.message("Embassy warning: " + reason);
    embassy.warned = true;
  }
}

function u32(bytes, index) {
  return bytes[index] + 256 * bytes[index + 1] + 65536 * bytes[index + 2] + 16777216 * bytes[index + 3];
}

function stateValue(address, pool, field) {
  if (field.offset < 0 || field.offset + field.width > pool.stride ||
      (field.width != 1 && field.width != 2 && field.width != 4)) return -1;
  var bytes = TargetInterface.peekBytes(address + field.offset, field.width);
  if (bytes == undefined || bytes.length != field.width) return -1;
  var value = 0;
  for (var i = field.width - 1; i >= 0; i--) value = value * 256 + bytes[i];
  return value;
}

function chainFailure(rows, depth, label, caller, reason) {
  runtimeWarning(reason);
  rows.push([depth, label, "Unavailable", "", caller]);
  return "Unavailable";
}

function walkBranch(address, pool, branch, depth, rows, parentRow) {
  var label = branch.label;
  if (label.length == 0) label = "Awaited future";
  var guard = branch.guard;
  if (guard != undefined) {
    var value = stateValue(address, pool, guard);
    if (value < 0) {
      chainFailure(rows, depth, label, parentRow[2], "Cannot read the join branch state of " + pool.name + ".");
      return;
    }
    for (var i = 0; i < guard.inactive.length; i++) {
      if (value == guard.inactive[i]) return;
    }
    if (guard.future != null && value != guard.future) {
      if (guard.default_inactive != true) chainFailure(rows, depth, label, parentRow[2], "Unknown join branch state in " + pool.name + ".");
      return;
    }
  }
  if (branch.incomplete == true) {
    chainFailure(rows, depth, label, parentRow[2], "The next await layer could not be resolved for " + pool.name + ".");
  } else if (branch.signal != undefined) {
    var receiver = stateValue(address, pool, branch.signal);
    var display = "Unavailable";
    if (validAddress(receiver) && receiver % branch.signal.alignment == 0) {
      display = hex(receiver);
    } else {
      runtimeWarning("Cannot read a valid Signal address for " + pool.name + ".");
    }
    if (branch.label.length > 0) rows.push([depth, label, "", display, parentRow[2]]);
    else parentRow[3] = display;
  } else if (branch.map != undefined) {
    label = branch.map["function"];
    if (branch.label.length > 0) label = branch.label + " / " + label;
    walkState(address, pool, branch.map, depth, label, rows, parentRow[2]);
  } else if (branch.branches != undefined) {
    if (branch.label.length > 0) { rows.push([depth, label, "", "", parentRow[2]]); depth++; }
    for (var j = 0; j < branch.branches.length; j++) walkBranch(address, pool, branch.branches[j], depth, rows, parentRow);
  } else if (branch.label.length > 0) {
    rows.push([depth, label, "No inner source site", "", parentRow[2]]);
  }
}

function walkState(address, pool, map, depth, label, rows, caller) {
  var tag = stateValue(address, pool, map);
  if (tag < 0) return chainFailure(rows, depth, label, caller, "Cannot read the Future state of " + pool.name + ".");
  var site = map.sites[tag];
  if (typeof site != "string") return chainFailure(rows, depth, label, caller, "No source mapping for " + pool.name + ", Future state " + tag + ".");
  var row = [depth, label, site, "", caller];
  rows.push(row);
  if (map.children != undefined && map.children[tag] != undefined) {
    var children = map.children[tag];
    for (var i = 0; i < children.length; i++) walkBranch(address, pool, children[i], depth + 1, rows, row);
  }
  return site;
}

function slotName(pool, slot) {
  if (pool.count > 1) return pool.name + "[" + slot + "]";
  return pool.name;
}

function slotState(bytes) {
  var layout = embassy.layout;
  var spawned = bytes[layout.spawn], queued = bytes[layout.queue];
  if (layout.bits) {
    if (spawned > 3) return null;
    queued = (spawned & 2) != 0;
    spawned = spawned & 1;
  } else if (spawned > 1 || queued > 1) {
    return null;
  }
  if (spawned == 0) return {spawned: false};
  var executor = u32(bytes, layout.executor), poll = u32(bytes, layout.poll);
  // A newly claimed slot can be observed before the spawner attaches its executor.
  if (executor == 0 || poll == 0) return null;
  if (executor % 4 != 0) return null;
  var symbol = Debug.getSymbol(poll);
  if (typeof symbol != "string" || symbol.length == 0) symbol = Debug.getSymbol(poll - poll % 2);
  if (typeof symbol != "string" || symbol.length == 0 || symbol.indexOf("embassy_executor") < 0 ||
      symbol.indexOf("TaskStorage") < 0 || symbol.indexOf("poll") < 0) return null;
  return {spawned: true, executor: executor, symbol: symbol, queued: queued};
}

function taskRow(address, pool, bytes) {
  var state = slotState(bytes);
  if (state == null) return false;
  if (state.spawned == false) return true;
  var label = state.symbol;
  if (pool != undefined) {
    label = pool.name;
    if (pool.count > 1) label = slotName(pool, (address - pool.address) / pool.stride);
  }
  embassy.names[address] = label;
  var site = "Unavailable";
  if (pool == undefined || pool.awaitMap == null) {
    runtimeWarning("The saved await site is unavailable for " + label + ".");
  } else {
    var tag = stateValue(address, pool, pool.awaitMap);
    if (typeof pool.awaitMap.sites[tag] == "string") site = pool.awaitMap.sites[tag];
    else runtimeWarning("No source mapping for " + pool.name + ", Future state " + tag + ".");
  }
  if (panelMode()) {
    var nodes = [];
    if (pool != undefined && pool.awaitMap != null) walkState(address, pool, pool.awaitMap, 0, label, nodes, "");
    if (nodes.length == 0) nodes.push([0, label, site, "", ""]);
    for (var n = 0; n < nodes.length; n++) {
      var node = nodes[n];
      Threads.add2("Embassy wait details", label, "" + node[0], node[1], node[2], node[4], node[3]);
    }
    Threads.newqueue("Embassy tasks");
  }
  Threads.add(label, hex(address), hex(state.executor), state.queued != 0 ? "Queued" : "Not queued", site, address);
  return true;
}

function trackedAddress(address, size) {
  if (validAddress(address) == false || address % 4 != 0) return false;
  for (var i = 0; i < embassy.ram.length; i++) {
    var range = embassy.ram[i];
    if (range[0] <= address && address + size <= range[1]) return true;
  }
  return false;
}

function update() {
  if (embassy == undefined) init();
  Threads.clear();
  Threads.newqueue("Embassy diagnostics");
  for (var i = 0; i < embassy.notes.length; i++) Threads.add2("Embassy diagnostics", embassy.notes[i]);
  Threads.newqueue("Embassy tasks");
  embassy.names = {};
  var layout = embassy.layout;
  if (validAddress(TargetInterface.getRegister("PC")) == false) {
    Threads.add2("Embassy diagnostics", "Live tasks require a connected, halted target.");
    return;
  }
  if (layout == null || (embassy.pools.length == 0 && embassy.tracker == 0)) {
    runtimeWarning("Task discovery is unavailable. See Embassy diagnostics.");
    return;
  }
  var visited = {}, known = {};
  for (var p = 0; p < embassy.pools.length; p++) {
    var entry = embassy.pools[p];
    for (var n = 0; n < entry.count; n++) known[entry.address + n * entry.stride] = entry;
  }
  if (embassy.tracker != 0 && layout.next >= 0) {
    var addr = TargetInterface.peekWord(embassy.tracker);
    var count = 0;
    while (addr != 0) {
      if (trackedAddress(addr, layout.size) == false || visited[addr] == true || count >= 1024) {
        runtimeWarning("The task tracker points outside known RAM, is cyclic or exceeds 1024 entries.");
        break;
      }
      var tracked = TargetInterface.peekBytes(addr, layout.size);
      if (tracked == undefined || tracked.length != layout.size) {
        runtimeWarning("Cannot read tracked task at " + hex(addr) + ".");
        break;
      }
      visited[addr] = true;
      if (!taskRow(addr, known[addr], tracked)) runtimeWarning("Cannot decode tracked task at " + hex(addr) + ".");
      addr = u32(tracked, layout.next);
      count++;
    }
  }
  for (var j = 0; j < embassy.pools.length; j++) {
    var pool = embassy.pools[j];
    for (var slot = 0; slot < pool.count; slot++) {
      var address = pool.address + slot * pool.stride;
      if (visited[address] == true) continue;
      var data = TargetInterface.peekBytes(address, layout.size);
      if (data == undefined || data.length != layout.size || !taskRow(address, pool, data)) {
        runtimeWarning("Cannot decode " + pool.name + " at " + hex(address) + ".");
      }
    }
  }
}

function getname(address) {
  return embassy != undefined && embassy.names[address] != undefined ? embassy.names[address] : "Embassy task";
}

// SmartView requests rows for a particular page. Only that slot's nested state is read.
function getName() { return "Embassy"; }
function getPages() {
  if (embassy == undefined) init();
  if (embassy.pageNames.length == 0) return ["Status"];
  return embassy.pageNames;
}
function getColHeaders(page) { return ["Future / Branch", "Active await", "Signal address", "Awaited from"]; }

function detailRows(page) {
  var entry = embassy.pages[page];
  if (entry == undefined || embassy.layout == null) return [["Status", "Task layout unavailable for this image.", "", ""]];
  if (validAddress(TargetInterface.getRegister("PC")) == false) return [["Status", "Connect and halt the target to inspect this task.", "", ""]];
  var pool = entry.pool;
  if (pool.symbol.length > 0 && Debug.evaluate("&" + pool.symbol) != pool.address) return [["Status", "ELF changed. Reload the project ELF.", "", ""]];
  var data = TargetInterface.peekBytes(entry.address, embassy.layout.size);
  if (data == undefined || data.length != embassy.layout.size) return [["Status", "Cannot read task header.", "", ""]];
  var state = slotState(data);
  if (state == null) return [["Status", "Task header unavailable.", "", ""]];
  if (state.spawned == false) return [["Status", "This task slot is not spawned.", "", ""]];
  if (pool.awaitMap == null) return [["Status", "Await mapping unavailable.", "", ""]];
  var nodes = [];
  walkState(entry.address, pool, pool.awaitMap, 0, page, nodes, "");
  var result = [];
  for (var i = 0; i < nodes.length; i++) {
    var indent = "";
    for (var d = 0; d < nodes[i][0]; d++) indent += "    ";
    result.push([indent + nodes[i][1], nodes[i][2], nodes[i][3] == undefined ? "" : nodes[i][3], nodes[i][4]]);
  }
  return result;
}

function getFirstRow(page) {
  if (embassy == undefined) init();
  embassy.cursors[page] = {rows: detailRows(page), next: 0};
  return getNextRow(page);
}
function getNextRow(page) {
  var cursor = embassy.cursors[page];
  if (cursor == undefined || cursor.next >= cursor.rows.length) return null;
  var position = cursor.next;
  cursor.next = position + 1;
  return cursor.rows[position];
}
function onTargetChanged() {
  if (embassy != undefined) embassy.cursors = {};
}
