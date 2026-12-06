import json, time, urllib.request, sys
BASE = "http://localhost:1420/__kabegame_dev"
EV = "/home/cm/code/kabegame/.claude/plans/custom-titlebar/p1-evidence"
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
def post(path, body, raw=False, timeout=5):
    req = urllib.request.Request(BASE + path, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with opener.open(req, timeout=timeout) as r: data = r.read()
    return data if raw else json.loads(data)
old_pid = int(sys.argv[1]); t0 = time.time(); got = 0; last = None
EXPR = '''JSON.stringify({ t: Date.now(), init: !document.querySelector(".app-container") && !!document.querySelector(".window-titlebar"), app: !!document.querySelector(".app-container"), bar: (() => { const b = document.querySelector(".window-titlebar"); if (!b) return null; const r = b.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom, b.children[1].textContent.trim()]; })(), label: document.querySelector("main .truncate")?.textContent?.trim() ?? null, h: getComputedStyle(document.documentElement).getPropertyValue("--kb-titlebar-h") })'''
while time.time() - t0 < 420:
    try:
        with opener.open(BASE + "/health", timeout=3) as r: h = json.loads(r.read())
        pid = (h.get("cdp") or {}).get("pid")
        if pid and pid != old_pid:
            v = post("/eval", {"target": "main", "expression": EXPR, "timeoutMs": 3000}).get("value")
            if v != last: print(f"+{time.time()-t0:.1f}s pid={pid}", v, flush=True); last = v
            d = json.loads(v)
            if d["init"] and got < 2:
                open(f"{EV}/20-coldstart-initscreen-{got}.png", "wb").write(post("/screenshot", {"target": "main"}, raw=True, timeout=10)); got += 1; print("  shot", got, flush=True)
            if d["app"]:
                print("main app mounted", flush=True); break
    except Exception as e:
        s = str(e)[:80]
        if s != last: print(f"+{time.time()-t0:.1f}s", s, flush=True); last = s
    time.sleep(0.15)
