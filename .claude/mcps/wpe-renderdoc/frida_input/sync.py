"""给 Kabegame 的「与 WPE 同步起跑」当信号源：报出 WPE 新场景的构造时刻与第一帧时刻。

挂两个钩子，都是本目录里已经验证过的做法：
  - 渲染器构造：wallpaper64.exe+0x17D6BC 的 `mov [rdi+0x1cd4], edx`（见 seed.py），命中即「开始建一个新场景」。
    只读不写：这里只要构造时刻，换种子是 seed.py 与 wpe-renderdoc MCP 的事（P4j 步骤 4a 的逐颗对照）。
  - 每帧：WPE 的渲染线程每帧调一次 user32!GetCursorPos（见 driver.py）。构造命中后，**那条线程**的下一次调用
    就是新场景的第一帧。

实测（2026-11-24，`3465215190`，测试窗口、WPE 刚重启的冷加载）：构造 → 第一帧 206 ms，新场景跑在新线程上。

协议：stdout 一行一个 JSON，调用方读到 `firstframe` 就可以让自己这边同时开跑。
  {"event": "armed", "ms": …}                        钩子挂好了，可以发 -control openWallpaper
  {"event": "renderer", "tid": …, "ms": …}           新场景开始构造
  {"event": "firstframe", "tid": …, "ms": …, "after_renderer_ms": …}
  {"event": "error", "message": …}
退出码：0 = 报过 firstframe，1 = 其它（含超时）。

用法：uv --directory frida_input run python -X utf8 sync.py --pid <WPE pid> [--timeout 60]
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import threading
import time

import frida

MODULE = "wallpaper64.exe"
RVA = 0x17D6BC
EXPECT = [0x89, 0x97, 0xD4, 0x1C, 0x00, 0x00]  # mov dword ptr [rdi + 0x1cd4], edx

JS = r"""
const m = Process.getModuleByName('%MODULE%');
const at = m.base.add(%RVA%);
const expect = %EXPECT%;
const got = Array.from(new Uint8Array(at.readByteArray(expect.length)));
if (got.some((b, i) => b !== expect[i])) {
  send({ error: 'bytes', got });
} else {
  const user32 = Process.getModuleByName('user32.dll');
  let waiting = -1;            // 等第一帧的线程；-1 = 还没开始建场景
  let done = false;
  Interceptor.attach(at, {
    onEnter() {
      if (waiting >= 0 || done) return;   // 只认第一个新场景
      waiting = this.threadId;
      send({ renderer: { tid: this.threadId, ms: Date.now() } });
    }
  });
  Interceptor.attach(user32.getExportByName('GetCursorPos'), {
    onLeave(ret) {
      if (done || waiting < 0 || this.threadId !== waiting || ret.toInt32() === 0) return;
      done = true;
      send({ firstframe: { tid: this.threadId, ms: Date.now() } });
    }
  });
  send({ armed: { ms: Date.now(), at: at.toString() } });
}
"""


def emit(obj) -> None:
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--pid", type=int, required=True)
    ap.add_argument("--timeout", type=float, default=60.0)
    args = ap.parse_args()

    try:
        session = frida.attach(args.pid)
    except frida.ProcessNotFoundError:
        emit({"event": "error", "message": f"WPE 进程 {args.pid} 不在"})
        return 1

    renderer_ms: list[int] = []
    finished = threading.Event()
    failed: list[str] = []

    def on_message(message, _data) -> None:
        payload = message.get("payload") if isinstance(message, dict) else None
        if not payload:
            if isinstance(message, dict) and message.get("type") == "error":
                failed.append(str(message.get("description")))
                finished.set()
            return
        if payload.get("error"):
            failed.append(f"挂钩处的字节对不上（WPE 版本变了？）：{payload}")
            finished.set()
        elif payload.get("armed"):
            emit({"event": "armed", **payload["armed"]})
        elif payload.get("renderer"):
            renderer_ms.append(payload["renderer"]["ms"])
            emit({"event": "renderer", **payload["renderer"]})
        elif payload.get("firstframe"):
            frame = payload["firstframe"]
            after = frame["ms"] - renderer_ms[0] if renderer_ms else None
            emit({"event": "firstframe", **frame, "after_renderer_ms": after})
            finished.set()

    script = session.create_script(
        JS.replace("%MODULE%", MODULE)
        .replace("%RVA%", hex(RVA))
        .replace("%EXPECT%", json.dumps(EXPECT))
    )
    script.on("message", on_message)
    script.load()

    ok = finished.wait(args.timeout)
    if failed:
        emit({"event": "error", "message": failed[0]})
        os._exit(1)
    if not ok:
        emit({"event": "error", "message": f"{args.timeout:g}s 内没等到新场景的第一帧"})
        os._exit(1)
    # 命中后直接退出：seed.py 记过在 unload / detach 上卡住过，Frida 随进程退出会卸掉钩子
    time.sleep(0.05)
    os._exit(0)


if __name__ == "__main__":
    sys.exit(main())
