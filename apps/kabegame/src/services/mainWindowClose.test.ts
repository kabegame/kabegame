import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as string[],
  /** messageBox.confirm 的结果：resolve 表示点了「退出」，其余是 reject 的原因 */
  answer: "confirm" as "confirm" | "cancel" | "close",
  /** 不为空时 confirm 挂起，直到测试调用它 */
  pending: null as null | (() => void),
  listeners: new Map<string, () => void>(),
}));

vi.mock("@/env", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/env")>()),
  IS_ANDROID: false,
  IS_WEB: false,
}));
vi.mock("@kabegame/i18n", () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock("@/api/rpc", () => ({
  invoke: vi.fn(async (command: string) => {
    backend.calls.push(command);
  }),
  listen: vi.fn(async (name: string, handler: () => void) => {
    backend.listeners.set(name, handler);
    return () => backend.listeners.delete(name);
  }),
}));
vi.mock("@/components/ui/messageBox", () => ({
  messageBox: {
    confirm: vi.fn(
      () =>
        new Promise((resolve, reject) => {
          const settle = () => (backend.answer === "confirm" ? resolve("confirm") : reject(backend.answer));
          if (backend.pending === null) settle();
          else backend.pending = settle;
        }),
    ),
  },
}));

import { messageBox } from "@/components/ui/messageBox";
import { askToQuit, dispose, init, MAIN_WINDOW_CLOSE_REQUESTED_EVENT } from "./mainWindowClose";

beforeEach(() => {
  backend.calls.length = 0;
  backend.answer = "confirm";
  backend.pending = null;
  vi.mocked(messageBox.confirm).mockClear();
  dispose();
});

describe("没有托盘时关闭主窗口", () => {
  it("点「退出」：退出应用", async () => {
    await askToQuit();
    expect(backend.calls).toEqual(["exit_app"]);
  });

  it("点「在后台运行」：只隐藏主窗口", async () => {
    backend.answer = "cancel";
    await askToQuit();
    expect(backend.calls).toEqual(["hide_main_window_to_background"]);
  });

  it("关掉对话框（Esc / ×）：什么都不做，窗口留着", async () => {
    backend.answer = "close";
    await askToQuit();
    expect(backend.calls).toEqual([]);
  });

  it("对话框开着时再点关闭，不弹第二个；关掉之后能再问", async () => {
    backend.answer = "close";
    backend.pending = () => {};
    const first = askToQuit();
    await askToQuit();
    expect(messageBox.confirm).toHaveBeenCalledTimes(1);
    backend.pending();
    await first;
    backend.pending = null;
    await askToQuit();
    expect(messageBox.confirm).toHaveBeenCalledTimes(2);
  });

  it("后端的关闭请求触发询问", async () => {
    await init();
    backend.listeners.get(MAIN_WINDOW_CLOSE_REQUESTED_EVENT)?.();
    await vi.waitFor(() => expect(backend.calls).toEqual(["exit_app"]));
  });
});
