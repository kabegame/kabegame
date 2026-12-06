import v, json, time, sys
def state(extra="null"):
    return v.js('''const w = window.__TAURI_INTERNALS__; const inv = (c) => w.invoke("plugin:window|" + c, { label: "main" });
    return JSON.stringify({ maximized: await inv("is_maximized"), minimized: await inv("is_minimized"), visible: await inv("is_visible"), fullscreen: await inv("is_fullscreen"), inner: [innerWidth, innerHeight],
      dialogs: QA("[role=dialog],[role=alertdialog]").length, menus: QA("[role=menu],[role=listbox]").length, maxBtn: Q(".window-titlebar button:nth-of-type(2)")?.title, border: !!Q(".window-border"), bar: !!Q(".window-titlebar"), extra: ''' + extra + ''' });''')
def click(n):
    return v.post("/click", {"target": "main", "selector": f".window-titlebar button:nth-of-type({n})"})
if __name__ == "__main__":
    for a in sys.argv[1:]:
        if a == "state": print(state())
        elif a.startswith("click"): print("click", a[5:], click(int(a[5:])))
        elif a.startswith("sleep"): time.sleep(float(a[5:]))
        elif a == "show": print("show", json.dumps(v.post("/app/show-window", {}), ensure_ascii=False)[:300])
