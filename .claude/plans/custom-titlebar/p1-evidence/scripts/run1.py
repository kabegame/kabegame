import v, step, json, time
L = open('layers.js').read()
EV = v.EV
log = open(EV + "/overlays.txt", "a", encoding="utf-8")
def out(*a):
    s = " ".join(str(x) for x in a); print(s); log.write(s + "\n"); log.flush()
def measure(name, shot=None, clip=None):
    r = v.js(L + 'return JSON.stringify({layers: layers().filter(l => !/kamechan|window-border/.test(l.cls) && l.pos !== "static"), bar: bar()});')
    d = json.loads(r)
    out(f"## {name}")
    for l in d["layers"]: out("  layer", json.dumps(l, ensure_ascii=False))
    out("  titlebar", json.dumps(d["bar"], ensure_ascii=False))
    mintop = min([l["rect"][1] for l in d["layers"]] or [None])
    out(f"  最小 top = {mintop}（标题栏下沿 {d['bar']['rect'][3] if d['bar'] else None}）")
    if shot:
        body = {"target": "main"}
        if clip: body["clip"] = clip
        open(f"{EV}/{shot}", "wb").write(v.post("/screenshot", body, raw=True)); out("  截图", shot)
    return d
def toggle_max(name):
    s0 = json.loads(step.state()); step.click(2); time.sleep(2.5); s1 = json.loads(step.state())
    step.click(2); time.sleep(2.5); s2 = json.loads(step.state())
    f = lambda s: {k: s[k] for k in ("maximized", "inner", "dialogs", "menus", "maxBtn", "border")}
    out(f"  [{name}] CDP 点最大化：前 {f(s0)} → 后 {f(s1)} → 再点 {f(s2)}")
    return s0, s1, s2
def esc():
    v.js('document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", {key: "Escape", bubbles: true})); await sleep(400); return 1')
