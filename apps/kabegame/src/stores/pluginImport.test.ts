import { beforeEach, describe, expect, it, vi } from "vitest";
import { createPinia, setActivePinia } from "pinia";
import { reactive } from "vue";
import type { Plugin } from "@/stores/plugins";
import { isPluginImportSelectable, usePluginImportStore } from "./pluginImport";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirm: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
}));

vi.mock("@/api/rpc", () => ({ invoke: mocks.invoke }));
vi.mock("@/components/ui/messageBox", () => ({ messageBox: { confirm: mocks.confirm } }));
vi.mock("@/utils/kameMessage", () => ({
  kameMessage: { info: mocks.info, success: mocks.success, error: vi.fn() },
}));
vi.mock("@/utils/logger", () => ({ logger: { warn: vi.fn(), error: vi.fn() } }));
vi.mock("@kabegame/i18n", () => {
  const t = (key: string, params?: Record<string, unknown>) => (params ? `${key}:${JSON.stringify(params)}` : key);
  return { i18n: { global: { t } } };
});

const installed = reactive<{ plugins: Plugin[] }>({ plugins: [] });
vi.mock("@/stores/plugins", () => ({
  usePluginStore: () => installed,
  resolvePluginRecordDisplayName: (plugin: Plugin) => plugin.id,
}));

const pkg = (id: string, version: string, extra: Partial<Plugin> = {}): Plugin => ({
  id,
  version,
  name: { default: id },
  description: {},
  baseUrl: "",
  sizeBytes: 1024,
  config: {},
  ...extra,
});

/** 路径 → 预览结果；值是 Error 时解析失败 */
let previews: Record<string, Plugin | Error> = {};
/** 导入会失败的路径 */
let failingImports = new Set<string>();

beforeEach(() => {
  setActivePinia(createPinia());
  vi.clearAllMocks();
  installed.plugins = [];
  previews = {};
  failingImports = new Set();
  mocks.confirm.mockResolvedValue("confirm");
  mocks.invoke.mockImplementation(async (cmd: string, args: { zipPath: string }) => {
    if (cmd === "preview_import_plugin") {
      const result = previews[args.zipPath];
      if (!result || result instanceof Error) throw result?.message ?? "missing";
      return result;
    }
    if (cmd === "import_plugin_from_zip") {
      if (failingImports.has(args.zipPath)) throw "boom";
      return undefined;
    }
    throw new Error(`unexpected ${cmd}`);
  });
});

describe("pluginImport request", () => {
  it("skipImported 跳过同 id 同版本的已安装包，其余照常列出并提示跳过数", async () => {
    installed.plugins = [pkg("a", "1.0"), pkg("b", "1.0")];
    previews = { "/a.kgpg": pkg("a", "1.0"), "/b.kgpg": pkg("b", "2.0"), "/c.kgpg": pkg("c", "1.0") };
    const store = usePluginImportStore();

    await store.request(["/a.kgpg", "/b.kgpg", "/c.kgpg"], { skipImported: true });

    expect(store.open).toBe(true);
    expect(store.entries.map((e) => e.path)).toEqual(["/b.kgpg", "/c.kgpg"]);
    expect(mocks.info).toHaveBeenCalledWith('import.skippedImportedPlugins:{"count":1}');
  });

  it("全部已导入时只提示、不开弹窗", async () => {
    installed.plugins = [pkg("a", "1.0")];
    previews = { "/a.kgpg": pkg("a", "1.0") };
    const store = usePluginImportStore();

    await store.request(["/a.kgpg"], { skipImported: true });

    expect(store.open).toBe(false);
    expect(store.entries).toEqual([]);
    expect(mocks.info).toHaveBeenCalledWith("import.allPluginsImported");
  });

  it("不带 skipImported（显式打开）不过滤已导入的包", async () => {
    installed.plugins = [pkg("a", "1.0")];
    previews = { "/a.kgpg": pkg("a", "1.0") };
    const store = usePluginImportStore();

    await store.request(["/a.kgpg"]);

    expect(store.open).toBe(true);
    expect(store.entries.map((e) => e.path)).toEqual(["/a.kgpg"]);
    expect(mocks.info).not.toHaveBeenCalled();
  });

  it("弹窗开着时追加并按路径去重，已有条目的勾选状态不动", async () => {
    previews = { "/a.kgpg": pkg("a", "1.0"), "/b.kgpg": pkg("b", "1.0") };
    const store = usePluginImportStore();
    await store.request(["/a.kgpg"]);
    store.entries[0]!.selected = false;

    await store.request(["/a.kgpg", "/b.kgpg"]);

    expect(store.entries.map((e) => e.path)).toEqual(["/a.kgpg", "/b.kgpg"]);
    expect(store.entries[0]!.selected).toBe(false);
  });

  it("解析失败与不兼容的条目不可勾选，默认不选", async () => {
    previews = {
      "/ok.kgpg": pkg("ok", "1.0"),
      "/bad.kgpg": new Error("坏包"),
      "/old.kgpg": pkg("old", "1.0", { minAppIncompatible: true }),
    };
    const store = usePluginImportStore();

    await store.request(["/ok.kgpg", "/bad.kgpg", "/old.kgpg"]);

    const [ok, bad, old] = store.entries;
    expect(ok).toMatchObject({ selected: true, error: null });
    expect(isPluginImportSelectable(ok!)).toBe(true);
    expect(bad).toMatchObject({ plugin: null, error: "坏包", selected: false });
    expect(isPluginImportSelectable(bad!)).toBe(false);
    expect(old!.selected).toBe(false);
    expect(isPluginImportSelectable(old!)).toBe(false);
  });

  it("并发的两次 request 按调用顺序落地：前一批打开弹窗，后一批追加", async () => {
    let releaseSlow!: () => void;
    const slowGate = new Promise<void>((resolve) => (releaseSlow = resolve));
    previews = { "/slow.kgpg": pkg("slow", "1.0"), "/fast.kgpg": pkg("fast", "1.0") };
    const base = mocks.invoke.getMockImplementation()!;
    mocks.invoke.mockImplementation(async (cmd: string, args: { zipPath: string }) => {
      if (args.zipPath === "/slow.kgpg") await slowGate;
      return base(cmd, args);
    });
    const store = usePluginImportStore();

    const first = store.request(["/slow.kgpg"]);
    const second = store.request(["/fast.kgpg"]);
    // 快的那批早已解析完，仍要排在慢的后面落地
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(store.open).toBe(false);
    releaseSlow();
    await Promise.all([first, second]);

    expect(store.open).toBe(true);
    expect(store.entries.map((e) => e.path)).toEqual(["/slow.kgpg", "/fast.kgpg"]);
  });
});

describe("pluginImport installSelected", () => {
  it("部分失败：成功的移出列表，失败的留下并写 error，弹窗不关", async () => {
    previews = { "/a.kgpg": pkg("a", "1.0"), "/b.kgpg": pkg("b", "1.0"), "/c.kgpg": pkg("c", "1.0") };
    failingImports = new Set(["/b.kgpg"]);
    const store = usePluginImportStore();
    await store.request(["/a.kgpg", "/b.kgpg", "/c.kgpg"]);

    await store.installSelected();

    expect(mocks.confirm).toHaveBeenCalledTimes(1);
    expect(mocks.confirm.mock.calls[0]![0]).toBe('plugins.installLocalConfirmMany:{"count":3}');
    expect(store.open).toBe(true);
    expect(store.installing).toBe(false);
    expect(store.entries.map((e) => e.path)).toEqual(["/b.kgpg"]);
    expect(store.entries[0]).toMatchObject({ error: "boom", selected: true });
    expect(mocks.success).toHaveBeenCalledWith('import.importedPluginsCount:{"count":2}');
  });

  it("只导入勾选的；全部成功后关闭并清空", async () => {
    previews = { "/a.kgpg": pkg("a", "1.0"), "/b.kgpg": pkg("b", "1.0") };
    const store = usePluginImportStore();
    await store.request(["/a.kgpg", "/b.kgpg"]);
    store.entries[1]!.selected = false;

    await store.installSelected();

    expect(mocks.confirm.mock.calls[0]![0]).toBe('plugins.installLocalConfirm:{"name":"a"}');
    const imported = mocks.invoke.mock.calls.filter(([cmd]) => cmd === "import_plugin_from_zip").map(([, a]) => a);
    expect(imported).toEqual([{ zipPath: "/a.kgpg" }]);
    expect(store.open).toBe(false);
    expect(store.entries).toEqual([]);
  });

  it("导入期间又追加进来的条目不会被收尾的关闭清掉", async () => {
    previews = { "/a.kgpg": pkg("a", "1.0"), "/b.kgpg": pkg("b", "1.0") };
    let releaseImport!: () => void;
    const importGate = new Promise<void>((resolve) => (releaseImport = resolve));
    const base = mocks.invoke.getMockImplementation()!;
    mocks.invoke.mockImplementation(async (cmd: string, args: { zipPath: string }) => {
      if (cmd === "import_plugin_from_zip") await importGate;
      return base(cmd, args);
    });
    const store = usePluginImportStore();
    await store.request(["/a.kgpg"]);

    const installing = store.installSelected();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(store.installing).toBe(true);
    await store.request(["/b.kgpg"]);
    releaseImport();
    await installing;

    expect(store.open).toBe(true);
    expect(store.entries.map((e) => e.path)).toEqual(["/b.kgpg"]);
  });

  it("确认框取消时什么都不装", async () => {
    previews = { "/a.kgpg": pkg("a", "1.0") };
    mocks.confirm.mockRejectedValue("cancel");
    const store = usePluginImportStore();
    await store.request(["/a.kgpg"]);

    await store.installSelected();

    expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === "import_plugin_from_zip")).toBe(false);
    expect(store.open).toBe(true);
    expect(store.entries).toHaveLength(1);
  });
});
