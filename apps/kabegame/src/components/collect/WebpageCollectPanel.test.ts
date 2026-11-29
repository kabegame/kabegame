// @vitest-environment happy-dom
import { shallowMount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { defineComponent, nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import WebpageCollectPanel from "./WebpageCollectPanel.vue";

const env = vi.hoisted(() => ({ android: false }));
const enqueueTask = vi.hoisted(() => vi.fn(async (_params: Record<string, any>) => true));

vi.mock("@/env", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/env")>()),
  get IS_ANDROID() {
    return env.android;
  },
  IS_WEB: false,
}));
vi.mock("@/stores/ui", () => ({ useUiStore: () => ({ isCompact: false }) }));
vi.mock("@kabegame/i18n", () => ({
  useI18n: () => ({ t: (key: string) => key, locale: { value: "zh" } }),
  usePluginConfigI18n: () => ({
    varDisplayName: (def: { key: string }) => def.key,
    varDescripts: () => "",
    optionDisplayName: (opt: string | { variable: string }) => (typeof opt === "string" ? opt : opt.variable),
  }),
}));
vi.mock("@/utils/kameMessage", () => ({
  kameMessage: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));
vi.mock("@/track/umami", () => ({ trackEvent: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@/utils/desktopOnlyGuard", () => ({ guardDesktopOnly: vi.fn(async () => false) }));
vi.mock("@/composables/useCrawlTaskLauncher", () => ({ enqueueTask }));
vi.mock("@/services/albums", () => ({
  HIDDEN_ALBUM_ID: "hidden",
  createAlbum: vi.fn(),
}));

// 与 Rust builtin `webpage` 下发给前端的 config.vars 同形
const webpageVars = [
  { key: "url", type: "string", name: { default: "Full URL" } },
  {
    key: "backend",
    type: "options",
    default: "v8",
    name: { default: "Backend" },
    options: [
      { variable: "v8", name: { default: "V8" } },
      { variable: "webview", name: { default: "WebView" } },
    ],
  },
  { key: "injectSurfCookie", type: "boolean", default: true, when: { backend: ["v8"] }, name: { default: "Cookie" } },
  { key: "injectCefUserAgent", type: "boolean", default: true, when: { backend: ["v8"] }, name: { default: "UA" } },
];
vi.mock("@/stores/plugins", () => ({
  WEBPAGE_PLUGIN_ID: "webpage",
  usePluginStore: () => ({ plugins: [{ id: "webpage", scriptType: "builtin", config: { vars: webpageVars } }] }),
}));

type Exposed = {
  form: { url: string; vars: Record<string, any> };
  settings: { httpHeaders: Record<string, string> };
  urlError: string | null;
  visibleVarDefs: Array<{ key: string; options?: Array<{ variable: string }> }>;
  handleSubmit: () => Promise<void>;
};

/** 通用设置的桩：没选「新建画册」时 ensureOutputAlbum 直接放行（它自己的行为见 TaskCommonSettings.test.ts） */
const TaskCommonSettingsStub = defineComponent({
  name: "TaskCommonSettings",
  setup(_props, { expose }) {
    expose({ ensureOutputAlbum: async () => true });
    return () => null;
  },
});

const wrappers: ReturnType<typeof shallowMount>[] = [];
async function open(initialConfig?: {
  userConfig?: Record<string, any>;
  outputDir?: string;
  httpHeaders?: Record<string, string>;
  outputAlbumId?: string | null;
}): Promise<Exposed> {
  // 面板每次打开都重新挂载，挂载即「打开」
  const wrapper = shallowMount(WebpageCollectPanel, {
    props: { initialConfig },
    global: {
      plugins: [createPinia()],
      mocks: { $t: (key: string) => key },
      stubs: { TaskCommonSettings: TaskCommonSettingsStub },
    },
  });
  wrappers.push(wrapper);
  await nextTick();
  return wrapper.vm as unknown as Exposed;
}

beforeEach(() => {
  enqueueTask.mockClear();
  env.android = false;
});
afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount());
});

describe("WebpageCollectPanel", () => {
  it("fills url, vars, and headers from initialConfig when opened", async () => {
    const vm = await open({
      userConfig: {
        url: "https://example.com/rerun",
        backend: "v8",
        injectSurfCookie: false,
        injectCefUserAgent: true,
      },
      httpHeaders: {
        Referer: "https://example.com/",
        Authorization: "Bearer rerun",
      },
    });

    expect(vm.form.url).toBe("https://example.com/rerun");
    expect(vm.form.vars).toEqual({
      backend: "v8",
      injectSurfCookie: false,
      injectCefUserAgent: true,
    });
    expect(vm.settings.httpHeaders).toEqual({
      Referer: "https://example.com/",
      Authorization: "Bearer rerun",
    });
  });

  it("submits V8 tasks with headers and the injection switches on by default", async () => {
    const vm = await open();
    expect(vm.form.vars).toMatchObject({ backend: "v8", injectSurfCookie: true, injectCefUserAgent: true });
    vm.form.url = "  https://example.com/gallery?p=2 ";
    vm.settings.httpHeaders = { Referer: "https://example.com/" };
    await vm.handleSubmit();

    expect(enqueueTask).toHaveBeenCalledTimes(1);
    expect(enqueueTask).toHaveBeenCalledWith(
      expect.objectContaining({
        pluginId: "webpage",
        userConfig: {
          url: "https://example.com/gallery?p=2",
          backend: "v8",
          injectSurfCookie: true,
          injectCefUserAgent: true,
        },
        httpHeaders: { Referer: "https://example.com/" },
        triggerSource: "manual",
      }),
    );
    expect(wrappers.at(-1)!.emitted("done")).toHaveLength(1);
  });

  it("forces empty headers and drops V8-only switches for WebView tasks", async () => {
    const vm = await open();
    vm.form.url = "https://example.com/";
    vm.settings.httpHeaders = { Cookie: "draft-from-v8" };
    vm.form.vars.backend = "webview";
    await nextTick();
    expect(vm.visibleVarDefs.map((def) => def.key)).toEqual(["backend"]);
    await vm.handleSubmit();

    const params = enqueueTask.mock.calls[0]![0];
    expect(params.httpHeaders).toEqual({});
    expect(params.userConfig).toEqual({ url: "https://example.com/", backend: "webview" });
  });

  it("does not finish and shows the reason for an invalid URL", async () => {
    const vm = await open();
    vm.form.url = "https://user:pw@example.com/";
    await vm.handleSubmit();
    expect(enqueueTask).not.toHaveBeenCalled();
    expect(vm.urlError).toBe("credentials");
    expect(wrappers.at(-1)!.emitted("done")).toBeUndefined();
  });

  it("keeps the WebView backend and V8 switches on Android", async () => {
    env.android = true;
    const vm = await open();
    // v4.6.0 起 Android 恢复 WebView 后端与 Cookie / UA 注入开关，与桌面一致。
    expect(vm.visibleVarDefs.map((def) => def.key)).toEqual(["backend", "injectSurfCookie", "injectCefUserAgent"]);
    expect(vm.visibleVarDefs[0]!.options!.map((opt) => opt.variable)).toEqual(["v8", "webview"]);
  });
});
