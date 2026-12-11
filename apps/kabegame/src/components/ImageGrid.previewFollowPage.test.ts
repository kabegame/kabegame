// @vitest-environment happy-dom
import { flushPromises, shallowMount } from "@vue/test-utils";
import { computed, nextTick, reactive, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ImageGrid from "./ImageGrid.vue";
import type { GridAdapter } from "@/components/imageGrid/types";
import type { EventTrigger, PathqlRows as RowsSnapshot } from "@/services/kbEvents";
import { withPaged } from "@/utils/galleryPath";

const locateImageRowIndex = vi.hoisted(() => vi.fn<(view: string, id: string) => Promise<number | null>>());
const jumpToPage = vi.hoisted(() => vi.fn<(page: number) => Promise<void>>());
const refetch = vi.hoisted(() => vi.fn<() => Promise<void>>());
const totalRefetch = vi.hoisted(() => vi.fn<() => Promise<void>>());
const pathqlAllMock = vi.hoisted(() => vi.fn());
const handlePreviewPageBoundary = vi.hoisted(() => vi.fn());
const previewImageId = ref("");
const queryLoading = ref(false);
const pendingPreviewBoundary = ref<{ targetPage: number; direction: "next" | "prev" } | null>(null);
const currentPage = ref(1);
const routeStore = reactive({
  computedPath: "hide/sort/by-time/_kb_desc",
  computePath: vi.fn(() => "hide/sort/by-time/_kb_desc"),
  navigate: vi.fn(async () => {}),
  syncFromUrl: vi.fn(),
});
const requestedRowPaths: string[] = [];
let rowTriggers: readonly EventTrigger[] = [];
let countTriggers: readonly EventTrigger[] = [];
let applySnapshot: ((snapshot: RowsSnapshot) => Promise<void>) | null = null;
const settings = reactive({
  values: {
    galleryPageSize: 2,
    previewFollowPage: true,
    previewSwitchDirection: "auto",
  },
});

vi.mock("@/services/imageLocate", () => ({
  locateImageRowIndex,
  pageOfRowIndex: (rowIndex: number, pageSize: number) => Math.floor((rowIndex - 1) / pageSize) + 1,
}));
vi.mock("@/services/pathql", () => ({
  pathqlAll: pathqlAllMock,
  pathqlEntry: vi.fn(),
  pathqlList: vi.fn(),
  pathqlFetch: vi.fn(),
}));
vi.mock("@/services/kbEvents", async () => {
  const { NEVER } = await import("rxjs");
  const { deletedTrigger } = await vi.importActual<typeof import("@/services/kbEvents/imageViewRelevance")>(
    "@/services/kbEvents/imageViewRelevance",
  );
  return {
    deletedTrigger,
    GRID_REFRESH_WAIT_MS: 500,
    triggers$: () => NEVER,
    imagePatches$: () => NEVER,
    on: (event: string, relevant: (payload: unknown) => boolean = () => true) => ({ event, relevant }),
    batchWindow: () => (source: unknown) => source,
    usePathqlLooker: (opts: {
      kind: "rows" | "all";
      refreshOn: readonly EventTrigger[];
      onResult: (snapshot: RowsSnapshot) => Promise<void> | void;
    }) => {
      const isRows = opts.kind === "rows";
      if (isRows) rowTriggers = opts.refreshOn;
      if (isRows) applySnapshot = async (snapshot) => void (await opts.onResult(snapshot));
      return { loading: isRows ? queryLoading : ref(false) };
    },
    usePathqlLookAll: (opts: { queries: () => readonly unknown[] | null; refreshOn: readonly EventTrigger[] }) => {
      countTriggers = opts.refreshOn;
      return {
        loading: ref(false),
        error: ref(null),
        key: () => {
          const queries = opts.queries();
          return queries?.length ? JSON.stringify(queries) : null;
        },
      };
    },
    pathqlRequest$: {
      next: ([kind, key]: readonly ["rows" | "all", string]) => {
        if (kind === "rows") requestedRowPaths.push(key);
        void (kind === "rows" ? refetch() : totalRefetch());
      },
    },
  };
});
vi.mock("@/composables/usePagedGallery", () => ({
  usePagedGallery: () => {
    const viewBody = computed(() => routeStore.computedPath);
    const pageSize = computed(() => settings.values.galleryPageSize);
    const rowsPath = computed(() => withPaged(viewBody.value, pageSize.value, currentPage.value));
    return {
      viewBody,
      rowsPath,
      currentPage,
      pageSize,
      pendingPreviewBoundary,
      handleJumpToPage: jumpToPage,
      handlePreviewPageBoundary,
      ensureValidPageAfterMassRemoval: vi.fn(async () => {}),
    };
  },
}));
vi.mock("@/composables/settings/useSettingKeyState", () => ({
  useSettingKeyState: () => ({ settingValue: previewImageId, set: vi.fn(async () => {}) }),
}));
vi.mock("@/composables/useImageMetadataCache", () => ({
  useProvideImageMetadataCache: () => ({ clearCache: vi.fn() }),
}));
vi.mock("@/composables/useImageOperations", () => ({ useImageOperations: () => ({}) }));
// 网格只用它在删除确认框里提示「其中有当前壁纸」；这里没有壁纸目标。
vi.mock("@/composables/useWallpaperTarget", () => ({
  useActiveWallpaperImageIds: () => computed(() => new Set<string>()),
}));
vi.mock("@/stores/galleryRoute", () => ({ useGalleryRouteStore: () => routeStore }));
vi.mock("@/stores/settings", () => ({
  useSettingsStore: () => settings,
}));
vi.mock("@/stores/plugins", () => ({ usePluginStore: () => ({ plugins: [] }) }));
vi.mock("@/stores/ui", () => ({ useUiStore: () => ({ isCompact: false }) }));
// 预览弹窗会用它把 kamechan 在预览期间隐藏；不 mock 会在没有 Pinia 的测试里触发 useStore。
vi.mock("@/stores/kameMessage", () => ({
  useKameMessageStore: () => ({ setKamechanHidden: vi.fn() }),
}));
vi.mock("vue-router", () => ({
  useRoute: () => reactive({ path: "/gallery", query: {} }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}));
vi.mock("@kabegame/i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("@/composables/useModal", () => ({
  useModal: () => ({ isOpen: ref(false), zIndex: ref(1), open: vi.fn(), close: vi.fn() }),
}));
vi.mock("@/utils/kameMessage", () => ({
  kameMessage: { info: vi.fn(), success: vi.fn(), warning: vi.fn(), error: vi.fn() },
}));

const wrappers: ReturnType<typeof shallowMount>[] = [];

function snapshot(ids: string[], seq: number): RowsSnapshot {
  return {
    rows: ids.map((id) => ({ id, local_path: `/test/${id}.jpg`, display_name: id })),
    seq,
  };
}

function mountGrid(overrides: Partial<GridAdapter> = {}) {
  const adapter: GridAdapter = {
    id: "gallery",
    routeStore,
    viewState: () => ({ query: [], sort: { field: "by-time", desc: false }, hide: true }),
    isActive: () => true,
    computeCountPath: () => "hide",
    refreshOn: [],
    remove: { dialogText: () => ({ title: "remove", message: "remove" }) },
    ...overrides,
  };
  const wrapper = shallowMount(ImageGrid, { props: { adapter } });
  wrappers.push(wrapper);
  return wrapper;
}

async function render() {
  const wrapper = mountGrid();
  await applySnapshot!(snapshot(["target", "older"], 1));
  await nextTick();
  wrapper.getComponent({ name: "ImageGridCore" }).vm.$emit("preview-open", {
    image: { id: "target" },
  });
  await nextTick();
  expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "target" });
  return wrapper;
}

beforeEach(() => {
  previewImageId.value = "";
  queryLoading.value = false;
  settings.values.previewFollowPage = true;
  settings.values.previewSwitchDirection = "auto";
  settings.values.galleryPageSize = 2;
  currentPage.value = 1;
  routeStore.computedPath = "hide/sort/by-time/_kb_desc";
  applySnapshot = null;
  requestedRowPaths.length = 0;
  pendingPreviewBoundary.value = null;
  refetch.mockReset();
  totalRefetch.mockReset();
  handlePreviewPageBoundary.mockReset();
  refetch.mockResolvedValue(undefined);
  totalRefetch.mockResolvedValue(undefined);
  locateImageRowIndex.mockReset();
  jumpToPage.mockReset();
  jumpToPage.mockImplementation(async (page) => {
    currentPage.value = page;
  });
});
afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount());
});

describe("预览跟随后台新增图片", () => {
  it("行请求走 lookup，翻页只改变窄路由内层页码", async () => {
    await render();
    expect(requestedRowPaths).toEqual(["filter/hide/sort/by-time/_kb_desc/_kb_x2x/1/~~/rank/~~p/lookup/gallery"]);
    const countCalls = totalRefetch.mock.calls.length;
    currentPage.value = 2;
    await nextTick();
    expect(requestedRowPaths.at(-1)).toBe("filter/hide/sort/by-time/_kb_desc/_kb_x2x/2/~~/rank/~~p/lookup/gallery");
    expect(totalRefetch.mock.calls.length).toBe(countCalls);
  });

  it("挂载后只写不读 URL：外部改 pvwimgid 不改变预览目标", async () => {
    const wrapper = await render();
    previewImageId.value = "other";
    await nextTick();
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "target" });
  });

  it("同一路径刷新仍在途时，即使旧快照已加载也要等真实读取完成", async () => {
    const wrapper = await render();
    queryLoading.value = true;
    wrapper.getComponent({ name: "ImageGridCore" }).vm.$emit("preview-request", { id: "new-target" });
    locateImageRowIndex.mockImplementation(() => new Promise(() => {}));
    await nextTick();
    await applySnapshot!(snapshot(["first", "second"], 2));
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toBeNull();
    queryLoading.value = false;
    await nextTick();
    expect(locateImageRowIndex).toHaveBeenCalledWith("hide/sort/by-time/_kb_desc", "new-target");
  });

  it("URL 只记录目标 id：先等当前页，再定位，目标页确认前不交给弹窗单图取数", async () => {
    previewImageId.value = "target";
    let resolveRank!: (rank: number) => void;
    locateImageRowIndex.mockImplementation(() => new Promise((resolve) => (resolveRank = resolve)));
    const wrapper = mountGrid();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await nextTick();
    expect(core.props("previewImage")).toBeNull();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    await applySnapshot!(snapshot(["first", "second"], 1));
    await nextTick();
    expect(locateImageRowIndex).toHaveBeenCalledTimes(1);
    expect(core.props("previewImage")).toBeNull();
    resolveRank(3);
    await flushPromises();
    expect(jumpToPage).toHaveBeenCalledWith(2);
    expect(core.props("previewImage")).toBeNull();
    await applySnapshot!(snapshot(["target", "older"], 2));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
  });

  it("URL 目标就在当前页：等快照确认后显示，不查 rank", async () => {
    previewImageId.value = "target";
    const wrapper = mountGrid();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await nextTick();
    expect(core.props("previewImage")).toBeNull();
    await applySnapshot!(snapshot(["target", "older"], 1));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });

  it("翻页加载期间换了目标 id：不丢掉新目标，也不拿旧页列表定位", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    currentPage.value = 2;
    core.vm.$emit("preview-request", { id: "new-target" });
    await nextTick();
    expect(core.props("previewImage")).toBeNull();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    // 真实弹窗因 null prop 收起旧预览时会回报 close，不得清掉等待中的 URL 目标。
    core.vm.$emit("preview-close", { image: null });
    await applySnapshot!(snapshot(["new-target", "older"], 2));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "new-target" });
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });

  it("手动翻页后仍以预览 id 为准：先等新页快照，再跟回图片所在页", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    locateImageRowIndex.mockResolvedValue(1);
    currentPage.value = 2;
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    expect(core.props("previewImage")).toBe(originalImage);
    await applySnapshot!(snapshot(["second-page", "other"], 2));
    await flushPromises();
    expect(jumpToPage).toHaveBeenCalledWith(1);
    expect(core.props("previewImage")).toBe(originalImage);
  });

  it("切换过滤视图后等对应快照，并按新的过滤条件定位", async () => {
    const wrapper = await render();
    const originalImage = wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage");
    locateImageRowIndex.mockImplementation(() => new Promise(() => {}));
    routeStore.computedPath = "hide/plugin/test/sort/by-time/_kb_desc";
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    await applySnapshot!(snapshot(["filtered", "other"], 2));
    await nextTick();
    expect(locateImageRowIndex).toHaveBeenCalledWith("hide/plugin/test/sort/by-time/_kb_desc", "target");
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toBe(originalImage);
  });

  it("重新开启跟页设置时，当前页已就绪则立即重新协调", async () => {
    const wrapper = await render();
    settings.values.previewFollowPage = false;
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "target" });
    locateImageRowIndex.mockResolvedValue(3);
    settings.values.previewFollowPage = true;
    await flushPromises();
    expect(jumpToPage).toHaveBeenCalledWith(2);
    // 目标页快照到达前继续给同一个对象，弹窗不收起。
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "target" });
  });

  it("定位错误不等于不存在：保留旧图，下一个快照到达时允许重试", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    try {
      locateImageRowIndex.mockRejectedValueOnce(new Error("temporarily unavailable")).mockResolvedValueOnce(3);
      await applySnapshot!(snapshot(["new-2", "new-1"], 2));
      await flushPromises();
      expect(core.props("previewImage")).toBe(originalImage);
      expect(jumpToPage).not.toHaveBeenCalled();
      await applySnapshot!(snapshot(["new-3", "new-2"], 3));
      await flushPromises();
      expect(jumpToPage).toHaveBeenCalledWith(2);
    } finally {
      warn.mockRestore();
    }
  });

  it("同一页同一 seq 的重复定位只防循环，不能当作不存在或重置预览", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    refetch.mockClear(); // 挂载时按路径发出的请求不计
    locateImageRowIndex.mockResolvedValue(1);
    refetch.mockImplementation(async () => applySnapshot!(snapshot(["new-2", "new-1"], 2)));
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await flushPromises();
    expect(locateImageRowIndex).toHaveBeenCalledTimes(1);
    expect(refetch).toHaveBeenCalledTimes(1);
    expect(core.props("previewImage")).toBe(originalImage);
  });

  it("预览下一张跨页时让分页器确认新目标，不跟回切换前的旧图", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    pendingPreviewBoundary.value = { targetPage: 2, direction: "next" };
    currentPage.value = 2;
    await applySnapshot!(snapshot(["next-image", "other"], 2));
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    core.vm.$emit("preview-request", { id: "next-image" });
    pendingPreviewBoundary.value = null;
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "next-image" });
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });

  it("当前图被新图片挤出本页后，按当前排序定位并翻到它所在页", async () => {
    await render();
    locateImageRowIndex.mockResolvedValue(3);

    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();

    expect(locateImageRowIndex).toHaveBeenCalledWith("hide/sort/by-time/_kb_desc", "target");
    expect(jumpToPage).toHaveBeenCalledWith(2);
  });

  it("同一 id 跨页定位期间持续把图片对象交给预览，避免 Panzoom 卸载并重置缩放", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    let resolveRank!: (rank: number) => void;
    locateImageRowIndex.mockImplementation(() => new Promise((resolve) => (resolveRank = resolve)));

    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();

    expect(core.props("previewImage")).toBe(originalImage);
    expect(jumpToPage).not.toHaveBeenCalled();
    resolveRank(3);
    await flushPromises();
    // 导航 promise 已结束，但目标快照尚未到达：仍传入原对象。
    expect(jumpToPage).toHaveBeenCalledWith(2);
    expect(core.props("previewImage")).toBe(originalImage);
    const targetSnapshot = snapshot(["target", "older"], 3);
    targetSnapshot.rows[0]!.display_name = "最新名称";
    await applySnapshot!(targetSnapshot);
    await nextTick();
    expect(core.props("previewImage")).not.toBe(originalImage);
    expect(core.props("previewImage")).toMatchObject({ id: "target", displayName: "最新名称" });
  });

  it("继续下载使同一张图再次跨页时，允许重新定位", async () => {
    await render();
    locateImageRowIndex.mockResolvedValueOnce(3).mockResolvedValueOnce(5);

    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();
    await applySnapshot!(snapshot(["target", "older"], 3));
    await nextTick();
    await applySnapshot!(snapshot(["new-4", "new-3"], 4));
    await nextTick();

    expect(locateImageRowIndex).toHaveBeenCalledTimes(2);
    expect(jumpToPage).toHaveBeenNthCalledWith(1, 2);
    expect(jumpToPage).toHaveBeenNthCalledWith(2, 3);
  });

  it("rank 在途时继续到达下载快照，合并定位请求且保持原图片对象", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    locateImageRowIndex.mockImplementation(() => new Promise(() => {}));
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await applySnapshot!(snapshot(["new-3", "new-2"], 3));
    await nextTick();
    expect(locateImageRowIndex).toHaveBeenCalledTimes(1);
    expect(core.props("previewImage")).toBe(originalImage);
  });

  it("目标页加载期间又被挤出，保持对象并根据新快照再次定位", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const originalImage = core.props("previewImage");
    locateImageRowIndex.mockResolvedValueOnce(3).mockResolvedValueOnce(5);
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await flushPromises();
    await applySnapshot!(snapshot(["new-4", "new-3"], 3));
    await flushPromises();
    expect(jumpToPage).toHaveBeenNthCalledWith(2, 3);
    expect(core.props("previewImage")).toBe(originalImage);
    await applySnapshot!(snapshot(["target", "older"], 4));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
  });

  it("当前图确实不在视图中时，定位完成后保留原对象继续显示", async () => {
    const wrapper = await render();
    const shown = wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage");
    locateImageRowIndex.mockResolvedValue(null);
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await flushPromises();
    expect(jumpToPage).not.toHaveBeenCalled();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    // 同一个对象：弹窗不按裸 id 重取，Panzoom 不卸载；视图外没有邻居，两侧箭头都收起。
    expect(core.props("previewImage")).toBe(shown);
    expect(core.props("previewCanPrev")).toBe(false);
    expect(core.props("previewCanNext")).toBe(false);
  });

  it("已确认视图外的单图遇到新快照重查，不先收起现有预览", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    locateImageRowIndex.mockResolvedValueOnce(null);
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await flushPromises();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
    locateImageRowIndex.mockImplementation(() => new Promise(() => {}));
    await applySnapshot!(snapshot(["new-3", "new-2"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
  });

  it("关掉跟页时不查询 rank、不自动翻页", async () => {
    const wrapper = await render();
    settings.values.previewFollowPage = false;
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    expect(jumpToPage).not.toHaveBeenCalled();
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "target" });
  });

  it("rank 返回前用户已切图，迟到结果不能触发翻页或覆盖新图", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    let resolveRank!: (rank: number) => void;
    locateImageRowIndex.mockImplementation(() => new Promise((resolve) => (resolveRank = resolve)));
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    core.vm.$emit("preview-request", { id: "new-1" });
    await nextTick();
    resolveRank(3);
    await flushPromises();
    expect(jumpToPage).not.toHaveBeenCalled();
    expect(core.props("previewImage")).toMatchObject({ id: "new-1" });
  });

  it("rank 返回前用户已手动翻页，迟到结果不能搬回原视图", async () => {
    await render();
    let resolveRank!: (rank: number) => void;
    locateImageRowIndex.mockImplementation(() => new Promise((resolve) => (resolveRank = resolve)));
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    currentPage.value = 3;
    resolveRank(3);
    await flushPromises();
    expect(jumpToPage).not.toHaveBeenCalled();
    expect(currentPage.value).toBe(3);
  });

  it("主动删除/隐藏的锚点先结算为同下标图片，不定位旧图", async () => {
    const wrapper = await render();
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["older", "oldest"], 2));
    await nextTick();
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    expect(wrapper.getComponent({ name: "ImageGridCore" }).props("previewImage")).toMatchObject({ id: "older" });
  });

  it("最近一次往前切图时，删除后接续上一张而不是同下标那张", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    core.vm.$emit("preview-switch", { direction: "next" });
    core.vm.$emit("preview-switch", { direction: "prev" });
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "first" });
    expect(handlePreviewPageBoundary).not.toHaveBeenCalled();
  });

  it("自动方向取最近手动切图的多数方向，幻灯片切图不计入", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    core.vm.$emit("preview-switch", { direction: "next", source: "manual" });
    core.vm.$emit("preview-switch", { direction: "prev", source: "slideshow" });
    core.vm.$emit("preview-switch", { direction: "next", source: "manual" });
    core.vm.$emit("preview-switch", { direction: "prev", source: "manual" });
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "older" });
  });

  it("自动方向只统计最近 5 次手动切图", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    // 全部 6 次是 3:3 平票（会取最近一次 prev），最近 5 次则是 next 3 : prev 2
    for (const direction of ["prev", "next", "prev", "next", "next", "prev"] as const) {
      core.vm.$emit("preview-switch", { direction, source: "manual" });
    }
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "target" });
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "older" });
  });

  it("往前切图且本页前面已无图片时，交给分页器翻到上一页末张，期间保留旧图", async () => {
    currentPage.value = 2;
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    core.vm.$emit("preview-switch", { direction: "next" });
    core.vm.$emit("preview-switch", { direction: "prev" });
    await nextTick();
    const shown = core.props("previewImage");
    expect(shown).toMatchObject({ id: "target" });
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    handlePreviewPageBoundary.mockImplementation((payload: { direction: "prev" | "next" }) => {
      pendingPreviewBoundary.value = { targetPage: 1, direction: payload.direction };
    });
    await applySnapshot!(snapshot(["older", "oldest"], 2));
    await nextTick();
    expect(handlePreviewPageBoundary).toHaveBeenCalledWith(expect.objectContaining({ direction: "prev" }));
    expect(core.props("previewImage")).toBe(shown);
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });

  it("关闭预览后方向复位：重新打开后删除默认接续同下标那张", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    core.vm.$emit("preview-switch", { direction: "next" });
    core.vm.$emit("preview-switch", { direction: "prev" });
    await nextTick();
    core.vm.$emit("preview-close", { image: null });
    await nextTick();
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    core.vm.$emit("preview-request", { id: "target" });
    await nextTick();
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "older" });
  });

  it("固定下一张时忽略最近一次往前切图", async () => {
    settings.values.previewSwitchDirection = "next";
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    core.vm.$emit("preview-switch", { direction: "next" });
    core.vm.$emit("preview-switch", { direction: "prev" });
    await nextTick();
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "older" });
  });

  it("固定上一张时无需先手动往前切图", async () => {
    settings.values.previewSwitchDirection = "prev";
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    await applySnapshot!(snapshot(["first", "target", "older"], 2));
    core.vm.$emit("preview-request", { id: "target" });
    await nextTick();
    const instance = wrapper.vm.$ as unknown as { setupState: { capturePreviewAnchor: () => void } };
    instance.setupState.capturePreviewAnchor();
    await applySnapshot!(snapshot(["first", "older"], 3));
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "first" });
  });
});

describe("列表读取在途时切图", () => {
  it("视图内下一张：邻居在当前快照里就直接交给弹窗，不经过 null", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    const seen: unknown[] = [];
    wrapper.vm.$watch(
      () => core.props("previewImage"),
      (value: unknown) => seen.push(value),
      { flush: "sync" },
    );
    queryLoading.value = true; // 被动刷新在途（弱网下可能持续数秒）
    core.vm.$emit("preview-switch", { direction: "next" });
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "older" });
    expect(seen).not.toContain(null);
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });

  it("切图后在途快照把目标移走：就绪前保留上一帧，就绪后再定位", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    queryLoading.value = true;
    core.vm.$emit("preview-switch", { direction: "next" });
    await nextTick();
    const switched = core.props("previewImage");
    expect(switched).toMatchObject({ id: "older" });
    locateImageRowIndex.mockImplementation(() => new Promise(() => {}));
    await applySnapshot!(snapshot(["new-2", "new-1"], 2));
    await nextTick();
    // 读取仍未结束：不能据此判定不在视图，也不能收起弹窗
    expect(locateImageRowIndex).not.toHaveBeenCalled();
    expect(core.props("previewImage")).toBe(switched);
    queryLoading.value = false;
    await nextTick();
    expect(locateImageRowIndex).toHaveBeenCalledWith("hide/sort/by-time/_kb_desc", "older");
    expect(core.props("previewImage")).toBe(switched);
  });

  it("跨页交接时读取计数尚未归零：新页首张在快照里即交给弹窗", async () => {
    const wrapper = await render();
    const core = wrapper.getComponent({ name: "ImageGridCore" });
    pendingPreviewBoundary.value = { targetPage: 2, direction: "next" };
    currentPage.value = 2;
    queryLoading.value = true;
    await applySnapshot!(snapshot(["next-image", "other"], 2));
    await nextTick();
    core.vm.$emit("preview-request", { id: "next-image" });
    pendingPreviewBoundary.value = null;
    await nextTick();
    expect(core.props("previewImage")).toMatchObject({ id: "next-image" });
    expect(locateImageRowIndex).not.toHaveBeenCalled();
  });
});

describe("ImageGrid 删除相关性", () => {
  it("成员删除可定位的画册总数不听 images-deleted，行仍保留持有 id 判断", async () => {
    const member: EventTrigger = {
      event: "album-images-deleted",
      relevant: (p) => (p as { albumId: string }).albumId === "self",
    };
    mountGrid({ deletesViaMembership: true, refreshOn: [member] });
    await applySnapshot!(snapshot(["a"], 1));
    expect(countTriggers.some((t) => t.event === "images-deleted")).toBe(false);
    expect(
      countTriggers.some(
        (t) => t.event === "album-images-deleted" && t.relevant({ albumId: "self", imagesDeleted: true }),
      ),
    ).toBe(true);
    expect(
      countTriggers.some(
        (t) => t.event === "album-images-deleted" && t.relevant({ albumId: "other", imagesDeleted: true }),
      ),
    ).toBe(false);
    expect(rowTriggers.find((t) => t.event === "images-deleted")!.relevant({ imageIds: ["a"] })).toBe(true);
  });
  it("总数任何删除都刷新，不看当前持有的行", async () => {
    mountGrid();
    await applySnapshot!(snapshot(["a", "b"], 1));
    const trigger = countTriggers.find((entry) => entry.event === "images-deleted")!;
    expect(trigger.relevant({ imageIds: ["off-page"] })).toBe(true);
    expect(trigger.relevant({ imageIds: ["b"] })).toBe(true);
  });
  it("行按包含判断，并读取最新持有的行", async () => {
    mountGrid();
    await applySnapshot!(snapshot(["a", "b"], 1));
    const trigger = rowTriggers.find((entry) => entry.event === "images-deleted")!;
    expect(trigger.relevant({ imageIds: ["off-page"] })).toBe(false);
    expect(trigger.relevant({ imageIds: [] })).toBe(false);
    expect(trigger.relevant({ imageIds: ["off-page", "b"] })).toBe(true);
    await applySnapshot!(snapshot(["c"], 2));
    expect(trigger.relevant({ imageIds: ["a"] })).toBe(false);
    expect(trigger.relevant({ imageIds: ["c"] })).toBe(true);
  });
});

describe("ImageGrid 分母相关性", () => {
  it("有分母时总数对任何新增刷新，行不受影响；无分母时不追加", async () => {
    let unfiltered: string | null = "hide";
    mountGrid({ computeUnfilteredCountPath: () => unfiltered });
    await applySnapshot!(snapshot(["a"], 1));
    const added = (triggers: readonly EventTrigger[]) =>
      triggers.some((entry) => entry.event === "images-added" && entry.relevant({ images: [{ id: "new" }] }));
    expect(added(countTriggers)).toBe(true);
    expect(added(rowTriggers)).toBe(false);
    unfiltered = null;
    expect(added(countTriggers)).toBe(false);
  });
});
