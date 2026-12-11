import { beforeEach, describe, expect, it, vi } from "vitest";

const target = (over: object = {}) => ({
  rotationPath: null,
  rotationPosition: 3,
  style: { native: "fit", window: "fill" },
  transition: { window: "fade" },
  currentImageId: "1",
  ...over,
});

const { backend, store, invoke } = vi.hoisted(() => {
  const backend: Record<string, any> = {};
  const store = {
    values: {} as Record<string, unknown>,
    savingByKey: {} as Record<string, boolean>,
    isSaving: (key: string) => !!store.savingByKey[key],
    save: vi.fn<(key: string, value: unknown) => Promise<boolean>>(),
  };
  return { backend, store, invoke: vi.fn<(command: string, args: any) => Promise<unknown>>() };
});

vi.mock("@/api/rpc", () => ({ invoke }));
vi.mock("@/stores/settings", () => ({ useSettingsStore: () => store }));
vi.mock("@/stores/settingsDescriptors", () => ({
  buildSettingsDescriptors: () => ({
    wpeFps: { backend: "tauri", getter: "g", setter: "s" },
    wallpaperVolume: { backend: "tauri", getter: "g", setter: "s" },
    wallpaperMode: { backend: "tauri", getter: "g", setter: "s" },
    wallpaperDefaultScreen: { backend: "tauri", getter: "g", setter: "s" },
    wallpaperTargets: { backend: "tauri", getter: "g" },
    galleryGridColumns: { backend: "localStorage", defaultValue: 0 },
    "gallery-path": { backend: "query", param: "path" },
  }),
}));

import { readSettings, writeSettings } from "./devSettings";

describe("devSettings", () => {
  beforeEach(() => {
    for (const key of Object.keys(backend)) delete backend[key];
    Object.assign(backend, {
      wpeFps: 10,
      wallpaperVolume: 0.2,
      wallpaperMode: "window",
      wallpaperDefaultScreen: "A",
      wallpaperTargets: { multiple: target() },
    });
    store.values = { galleryGridColumns: 0 };
    store.savingByKey = {};
    store.save.mockReset().mockImplementation(async (key, value) => {
      if (key === "wpeFps" && typeof value !== "number") throw "无效的帧率";
      if (key === "galleryGridColumns") store.values[key] = value;
      else if (key === "wallpaperVolume") backend[key] = Math.min(1, value as number);
      else backend[key] = value === "" ? null : value;
      return true;
    });
    invoke.mockReset().mockImplementation(async (command, args) => {
      if (command === "get_settings") return Object.fromEntries(args.keys.map((key: string) => [key, backend[key]]));
      const config = (backend.wallpaperTargets = structuredClone(backend.wallpaperTargets))[args.target];
      if (!config) throw "目标不在活跃集合里";
      if (command === "set_wallpaper_style") config.style[backend.wallpaperMode] = args.style;
      if (command === "set_wallpaper_rotation_path") {
        config.rotationPath = args.path || null;
        config.currentImageId = "99"; // 换路径立刻换一张
      }
      if (command === "set_wallpaper_by_image_id") config.currentImageId = args.imageId;
      return null;
    });
  });

  it("读：后端与本地的都在，URL 状态不在；壁纸目标只给当前模式下能写的字段", async () => {
    expect(await readSettings()).toEqual({
      wpeFps: 10,
      wallpaperVolume: 0.2,
      wallpaperMode: "window",
      wallpaperDefaultScreen: "A",
      wallpaperTargets: { multiple: { style: "fill", transition: "fade", rotationPath: null, currentImageId: "1" } },
      galleryGridColumns: 0,
    });
    expect(await readSettings(["FPS", "columns"])).toEqual({ wpeFps: 10, galleryGridColumns: 0 });
    await expect(readSettings(["zzz"])).rejects.toThrow("zzz");
  });

  it("写：报旧值与落地的新值；没变的不写、不报；还原的次序相反", async () => {
    const result = await writeSettings({
      wpeFps: 60,
      wallpaperVolume: 5,
      wallpaperMode: "window",
      galleryGridColumns: 4,
    });
    expect(result.changed).toEqual({
      wpeFps: { from: 10, to: 60 },
      wallpaperVolume: { from: 0.2, to: 1 },
      galleryGridColumns: { from: 0, to: 4 },
    });
    expect(Object.entries(result.restore)).toEqual([
      ["galleryGridColumns", 0],
      ["wallpaperVolume", 0.2],
      ["wpeFps", 10],
    ]);
    expect(store.save.mock.calls.map(([key]) => key)).not.toContain("wallpaperMode");
    await writeSettings(result.restore);
    expect(backend.wpeFps).toBe(10);
  });

  it("清空默认显示器写成空串（命令收字符串）", async () => {
    const { changed } = await writeSettings({ wallpaperDefaultScreen: null });
    expect(store.save).toHaveBeenCalledWith("wallpaperDefaultScreen", "");
    expect(changed).toEqual({ wallpaperDefaultScreen: { from: "A", to: null } });
  });

  it("键名、类型、目标的写法有一个不对就一个都不写，把不对的全列出来", async () => {
    const bad = {
      wpeFps: 60,
      "gallery-path": "x",
      galleryGridColumns: "4",
      wallpaperTargets: { multiple: { rotationPosition: 1 } },
    };
    const error = await writeSettings(bad).catch((e: Error) => e.message);
    expect(error).toContain("没有这个设置：gallery-path");
    expect(error).toContain("galleryGridColumns 要的是 number，给的是 string");
    expect(error).toContain("rotationPosition");
    expect(store.save).not.toHaveBeenCalled();
    await expect(writeSettings({})).rejects.toThrow();
  });

  it("某个键被拒绝就停下：后面的不写，错误里带前面写成的与怎么还原", async () => {
    const error = await writeSettings({ galleryGridColumns: 4, wpeFps: "abc", wallpaperVolume: 1 }).catch(
      (e: Error) => e.message,
    );
    expect(error).toContain("wpeFps 没写成：无效的帧率");
    expect(error).toContain('"restore":{"galleryGridColumns":0}');
    expect(backend.wallpaperVolume).toBe(0.2);
  });

  it("后端不发 setting-change：等到上限后放开「保存中」，不锁住界面上这一项", async () => {
    vi.useFakeTimers();
    store.save.mockImplementation(async (key, value) => {
      backend[key] = value;
      store.savingByKey[key] = true;
      return true;
    });
    const pending = writeSettings({ wpeFps: 60 });
    await vi.advanceTimersByTimeAsync(4000);
    expect((await pending).changed).toEqual({ wpeFps: { from: 10, to: 60 } });
    expect(store.savingByKey.wpeFps).toBe(false);
    vi.useRealTimers();
  });

  it("壁纸目标按字段走命令；跟着变的字段也报、也能还原", async () => {
    const result = await writeSettings({
      wallpaperTargets: { multiple: { style: "fill", rotationPath: "images://x" } },
    });
    expect(invoke.mock.calls.map(([command]) => command)).not.toContain("set_wallpaper_style");
    expect(result.changed.wallpaperTargets).toEqual({
      from: { multiple: { rotationPath: null, currentImageId: "1" } },
      to: { multiple: { rotationPath: "images://x", currentImageId: "99" } },
    });
    await writeSettings(result.restore);
    expect(backend.wallpaperTargets.multiple).toMatchObject({ rotationPath: null, currentImageId: "1" });
    await expect(writeSettings({ wallpaperTargets: { gone: { style: "fit" } } })).rejects.toThrow("活跃集合");
  });
});
