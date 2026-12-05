// Used when the next image has no Embassy evidence or awareness is disabled.
function getOSName() { return "Inactive"; }
function getName() { return "Embassy"; }
function init() {}
function update() {
  Threads.clear();
  Threads.newqueue("Tasks");
  Threads.setColumns("Task");
}
function getregs(handle) { return []; }
function getname(handle) { return ""; }
function getPages() { return ["Status"]; }
function getColHeaders(page) { return ["Status"]; }
function getFirstRow(page) { return ["Embassy task details are inactive."]; }
function getNextRow(page) { return null; }
function onTargetChanged() {}
