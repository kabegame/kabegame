const out = [];
for (const w of workspace.windowList()) {
  if (!w.normalWindow) continue;
  out.push({ cls: String(w.resourceClass), cap: String(w.caption).slice(0, 40), active: w === workspace.activeWindow, min: w.minimized, frame: [w.frameGeometry.x, w.frameGeometry.y, w.frameGeometry.width, w.frameGeometry.height], client: [w.clientGeometry.x, w.clientGeometry.y, w.clientGeometry.width, w.clientGeometry.height], pid: w.pid });
}
print("P1KWIN " + JSON.stringify(out));
