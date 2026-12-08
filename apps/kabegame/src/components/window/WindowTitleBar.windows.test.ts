// @vitest-environment happy-dom

import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import WindowTitleBar from "./WindowTitleBar.vue";

// Windows：CEF 的无边框框架视图（`CaptionlessFrameView`）没有窗口按钮，也不报 Window Controls Overlay，
// 所以三个按钮由页面自己画；阴影与圆角由 DWM 给，页面不画窗口边线。
vi.mock("@/env", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/env")>()),
  IS_LINUX: false,
  IS_MACOS: false,
  IS_WINDOWS: true,
}));
const minimize = vi.hoisted(() => vi.fn());
const toggleMaximize = vi.hoisted(() => vi.fn());
const close = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize,
    toggleMaximize,
    close,
    isMaximized: async () => false,
    isFullscreen: async () => false,
    isFocused: async () => true,
    innerSize: async () => ({ width: 1200, height: 800 }),
    outerSize: async () => ({ width: 1200, height: 800 }),
    onResized: async () => () => {},
    onFocusChanged: async () => () => {},
  }),
}));

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  vi.clearAllMocks();
});

describe("WindowTitleBar（Windows）", () => {
  it("页面自己画三个窗口按钮，左端不留位、logo 在标题栏里", async () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    await flushPromises();
    const header = wrapper.get("header");
    const [left, , right] = header.element.children as unknown as HTMLElement[];
    // 没有原生按钮：左端不让位，logo 留在标题栏
    expect(left.style.paddingLeft).toBe("0px");
    expect(left.querySelector("img")).not.toBeNull();
    // 右栏是 GitHub，后面跟着页面画的最小化 / 最大化 / 关闭；右端不留位
    expect(right.style.paddingRight).toBe("0px");
    expect(right.firstElementChild?.classList.contains("github-link")).toBe(true);
    expect(right.lastElementChild?.querySelectorAll("button")).toHaveLength(3);
    // 右栏至少放得下 GitHub（36px）与三个 46px 的按钮；左栏至少放得下 64px 的 logo 格
    expect((header.element as HTMLElement).style.gridTemplateColumns.replace(/\s/g, "")).toBe(
      "minmax(64px,1fr)autominmax(174px,1fr)",
    );
  });

  it("三个按钮分别调对应的窗口 API，且都不是拖动区", async () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    await flushPromises();
    const [, , right] = wrapper.get("header").element.children as unknown as HTMLElement[];
    expect(right.lastElementChild?.className).toContain("app-no-drag");
    const buttons = wrapper.get("header").findAll("button");
    const [min, max, closeBtn] = buttons.slice(-3);
    await min.trigger("click");
    expect(minimize).toHaveBeenCalledTimes(1);
    await max.trigger("click");
    expect(toggleMaximize).toHaveBeenCalledTimes(1);
    await closeBtn.trigger("click");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("不画窗口边线（阴影与圆角由 DWM 给）", async () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    await flushPromises();
    expect(document.body.querySelector(".window-border")).toBeNull();
  });
});
