#!/usr/bin/env python3
"""验证小工具：v.py js '<expr>'（自动带 helper）| shot name [clip] | clickxy x y | click selector"""
import json, sys, urllib.request, time
BASE = "http://localhost:1420/__kabegame_dev"
EV = "/home/cm/code/kabegame/.claude/plans/custom-titlebar/p1-evidence"
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
HELPER = r"""
const R = (el) => { if (!el) return null; const b = el.getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom].map((v) => +v.toFixed(1)); };
const Q = (s) => document.querySelector(s);
const QA = (s) => [...document.querySelectorAll(s)];
const byText = (sel, text) => QA(sel).find((e) => e.textContent.trim() === text) || QA(sel).find((e) => e.textContent.trim().startsWith(text));
const router = Q("#app").__vue_app__.config.globalProperties.$router;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const bar = () => { const e = Q(".window-titlebar"); if (!e) return null; const cs = getComputedStyle(e); return { rect: R(e), opacity: cs.opacity, filter: cs.filter, pe: cs.pointerEvents, z: cs.zIndex, bodyPe: getComputedStyle(document.body).pointerEvents, hit: [[300, 18], [1064, 18], [1110, 18], [1156, 18]].map(([x, y]) => { const t = document.elementFromPoint(x, y); return t ? (t.closest(".window-titlebar") ? (t.closest("button")?.title || "titlebar") : (t.className?.toString().slice(0, 40) || t.tagName)) : null; }) }; };
"""
def post(path, body, raw=False):
    req = urllib.request.Request(BASE + path, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    try:
        with opener.open(req, timeout=60) as r: data = r.read()
    except urllib.error.HTTPError as e:
        print("HTTP", e.code, e.read().decode(errors="replace")); sys.exit(1)
    return data if raw else json.loads(data)
def js(expr):
    out = post("/eval", {"target": "main", "expression": "(async () => {" + HELPER + "\n" + expr + "\n})()", "timeoutMs": 30000})
    return out.get("value")
if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "js":
        v = js(sys.argv[2]); print(v if isinstance(v, str) else json.dumps(v, ensure_ascii=False))
    elif cmd == "shot":
        body = {"target": "main"}
        if len(sys.argv) > 3: body["clip"] = json.loads(sys.argv[3])
        p = sys.argv[2] if "/" in sys.argv[2] else f"{EV}/{sys.argv[2]}"
        open(p, "wb").write(post("/screenshot", body, raw=True)); print("saved", p)
    elif cmd == "click":
        print(post("/click", {"target": "main", "selector": sys.argv[2]}))
