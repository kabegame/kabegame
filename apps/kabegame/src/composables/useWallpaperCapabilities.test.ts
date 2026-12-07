import { describe, expect, it, vi } from "vitest";
import { hasRenderedWallpaperMode, type WallpaperOption } from "./useWallpaperCapabilities";

// 模块加载时不读能力表：这里只测纯函数
vi.mock("@/api/rpc", () => ({ invoke: vi.fn(async () => ({ modes: [], displayModes: {} })) }));

const option = (value: string): WallpaperOption => ({ value, label: {}, desc: {} });

describe("hasRenderedWallpaperMode", () => {
  it("Windows / macOS：窗口模式可选", () => {
    expect(hasRenderedWallpaperMode([option("native"), option("window")], "window")).toBe(true);
  });

  it("Plasma 6 / GNOME：插件模式可选", () => {
    expect(hasRenderedWallpaperMode([option("native"), option("plasma-plugin")], "plasma-plugin")).toBe(true);
  });

  it("layer-shell 桌面：自渲染的就是原生模式", () => {
    expect(hasRenderedWallpaperMode([option("native")], "native")).toBe(true);
  });

  it("Plasma 5、XFCE 等：后端仍报 plasma-plugin，但没有插件模式可选", () => {
    expect(hasRenderedWallpaperMode([option("native")], "plasma-plugin")).toBe(false);
  });

  it("能力表还没读到", () => {
    expect(hasRenderedWallpaperMode([], null)).toBe(false);
  });
});
