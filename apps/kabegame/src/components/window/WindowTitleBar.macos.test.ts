// @vitest-environment happy-dom

import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MAC_TRAFFIC_LIGHTS_WIDTH } from "@/utils/windowFrame";
import WindowTitleBar from "./WindowTitleBar.vue";

// macOS：窗口按钮是系统的红绿灯（左端），边框、阴影、圆角也是系统的
vi.mock("@/env", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/env")>()),
  IS_LINUX: false,
  IS_MACOS: true,
  IS_WINDOWS: false,
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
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
});

describe("WindowTitleBar（macOS）", () => {
  it("左端给红绿灯留位、logo 回侧栏，页面不画窗口按钮，右上角只有 GitHub", async () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    await flushPromises();
    const header = wrapper.get("header");
    const [left, center, right] = header.element.children as unknown as HTMLElement[];
    expect(left.style.paddingLeft).toBe(`${MAC_TRAFFIC_LIGHTS_WIDTH}px`);
    expect(left.querySelector("img")).toBeNull();
    expect(center.textContent?.trim()).toBe("Kabegame");
    const buttons = right.querySelectorAll("button");
    expect(buttons).toHaveLength(1);
    expect(buttons[0].classList.contains("github-link")).toBe(true);
    // 右栏只放 GitHub（36px）；左栏至少放得下红绿灯
    expect((header.element as HTMLElement).style.gridTemplateColumns.replace(/\s/g, "")).toBe(
      `minmax(${MAC_TRAFFIC_LIGHTS_WIDTH}px,1fr)autominmax(36px,1fr)`,
    );
  });

  it("不画窗口边线（系统画）", async () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    await flushPromises();
    expect(document.body.querySelector(".window-border")).toBeNull();
  });
});
