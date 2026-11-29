// @vitest-environment happy-dom
import { shallowMount } from "@vue/test-utils";
import { nextTick, reactive } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import TaskCommonSettings from "./TaskCommonSettings.vue";
import Field from "@/components/ui/Field.vue";
import Input from "@/components/ui/Input.vue";
import { defaultTaskSettings, type TaskSettings } from "@/composables/taskConfig";

const env = vi.hoisted(() => ({ compact: false }));
const createAlbum = vi.hoisted(() => vi.fn(async (_name: string, _opts: Record<string, unknown>) => ({ id: "a-new" })));
const kameMessage = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn(), warning: vi.fn() }));

vi.mock("@/stores/ui", () => ({
  useUiStore: () => ({
    get isCompact() {
      return env.compact;
    },
  }),
}));
vi.mock("@kabegame/i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("@/utils/kameMessage", () => ({ kameMessage }));
vi.mock("@/services/albums", () => ({ HIDDEN_ALBUM_ID: "hidden", createAlbum }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

const wrappers: ReturnType<typeof shallowMount>[] = [];
function mountWith(settings: TaskSettings, props: Record<string, unknown> = {}) {
  const wrapper = shallowMount(TaskCommonSettings, {
    props: { settings, ...props },
    // 渲染 Field 桩的默认插槽，才能拿到里面的输入框
    global: { mocks: { $t: (key: string) => key }, renderStubDefaultSlot: true },
  });
  wrappers.push(wrapper);
  return wrapper;
}
const fieldLabels = (wrapper: ReturnType<typeof shallowMount>) =>
  wrapper.findAllComponents(Field).map((field) => field.props("label"));
type Exposed = { ensureOutputAlbum: () => Promise<boolean> };

beforeEach(() => {
  env.compact = false;
  createAlbum.mockClear();
  Object.values(kameMessage).forEach((fn) => fn.mockClear());
});
afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount());
});

describe("TaskCommonSettings", () => {
  it("shows every field by default and hides the ones asked to", async () => {
    const all = mountWith(reactive(defaultTaskSettings()));
    expect(fieldLabels(all)).toEqual([
      "plugins.outputDir",
      "albums.outputAlbum",
      "plugins.maxConcurrentDownloads",
      "plugins.dryRun",
      "plugins.retryOnFail",
      "plugins.httpHeaders",
    ]);

    const local = mountWith(reactive(defaultTaskSettings()), {
      hideOutputDir: true,
      hideMaxDownloads: true,
      hideRetry: true,
      hideHttpHeaders: true,
    });
    expect(fieldLabels(local)).toEqual(["albums.outputAlbum", "plugins.dryRun"]);
  });

  it("never shows the output directory in the compact layout", () => {
    env.compact = true;
    const wrapper = mountWith(reactive(defaultTaskSettings()));
    expect(fieldLabels(wrapper)).not.toContain("plugins.outputDir");
  });

  it("passes without creating anything when no new album is chosen", async () => {
    const settings = reactive(defaultTaskSettings({ outputAlbumId: "a-1" }));
    const wrapper = mountWith(settings);
    await expect((wrapper.vm as unknown as Exposed).ensureOutputAlbum()).resolves.toBe(true);
    expect(createAlbum).not.toHaveBeenCalled();
    expect(settings.outputAlbumId).toBe("a-1");
  });

  it("refuses to continue when the new album has no name", async () => {
    const settings = reactive(defaultTaskSettings());
    const wrapper = mountWith(settings);
    settings.outputAlbumId = "__create_new__";
    await nextTick();
    expect(fieldLabels(wrapper)).toContain("albums.placeholderName");

    await expect((wrapper.vm as unknown as Exposed).ensureOutputAlbum()).resolves.toBe(false);
    expect(createAlbum).not.toHaveBeenCalled();
    expect(kameMessage.warning).toHaveBeenCalledWith("albums.enterAlbumNameFirst");
    expect(settings.outputAlbumId).toBe("__create_new__");
  });

  it("creates the new album and writes its id back into settings", async () => {
    const settings = reactive(defaultTaskSettings());
    const wrapper = mountWith(settings);
    settings.outputAlbumId = "__create_new__";
    await nextTick();
    wrapper.findComponent(Input).vm.$emit("update:modelValue", "  新画册 ");
    await nextTick();

    await expect((wrapper.vm as unknown as Exposed).ensureOutputAlbum()).resolves.toBe(true);
    expect(createAlbum).toHaveBeenCalledWith("新画册", { parentId: null });
    expect(settings.outputAlbumId).toBe("a-new");
    // 提交路径不弹「画册已创建」，只有名字框里回车才弹
    expect(kameMessage.success).not.toHaveBeenCalled();
  });

  it("reports a failed album creation and keeps the selection", async () => {
    createAlbum.mockRejectedValueOnce(new Error("名称已存在"));
    const settings = reactive(defaultTaskSettings());
    const wrapper = mountWith(settings);
    settings.outputAlbumId = "__create_new__";
    await nextTick();
    wrapper.findComponent(Input).vm.$emit("update:modelValue", "重名");
    await nextTick();

    await expect((wrapper.vm as unknown as Exposed).ensureOutputAlbum()).resolves.toBe(false);
    expect(kameMessage.error).toHaveBeenCalledWith("名称已存在");
    expect(settings.outputAlbumId).toBe("__create_new__");
  });
});
