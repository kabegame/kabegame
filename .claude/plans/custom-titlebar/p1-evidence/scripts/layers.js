const layers = () => {
  const out = [];
  for (const e of QA("body > *, body > [data-reka-popper-content-wrapper] > *")) {
    if (e.id === "app" || e.tagName === "SCRIPT" || e.tagName === "STYLE") continue;
    const cs = getComputedStyle(e); const r = R(e);
    if (cs.display === "none" || (r[2] - r[0] === 0 && r[3] - r[1] === 0)) continue;
    out.push({ tag: e.tagName.toLowerCase(), role: e.getAttribute("role") || undefined, cls: (e.className?.toString() || "").split(" ").slice(0, 4).join(" "), rect: r, z: cs.zIndex, pos: cs.position });
  }
  return out;
};
