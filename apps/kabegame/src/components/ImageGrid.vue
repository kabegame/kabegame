<template>
  <ImageGridCore
    ref="coreRef"
    v-bind="coreGridBind"
    :on-context-command="handleContextCommand"
    @open-task="handleOpenTask"
    @image-dblclick="handleImageDblclick"
    @preview-open="handlePreviewOpen"
    @preview-request="handlePreviewRequest"
    @preview-switch="handlePreviewSwitch"
    @preview-resolve-failed="handlePreviewResolveFailed"
    @preview-detail-toggle="handlePreviewDetailToggle"
    @preview-close="handlePreviewClose"
    @open-gallery-filter="handleOpenGalleryFilter"
    @open-color-sort="handleOpenColorSort"
    @open-surf-record="handleOpenSurfRecord"
    :enable-virtual-scroll="!uiStore.isCompact"
  >
    <!-- header / aside 必须按需透传：无条件声明会让 core 误判 $slots.aside 存在而切换多栏布局 -->
    <template v-if="$slots.header" #header>
      <slot name="header" v-bind="beforeGridSlotProps" />
    </template>
    <template v-if="$slots.aside" #aside>
      <slot name="aside" />
    </template>
    <template v-if="$slots['aside-right']" #aside-right>
      <slot name="aside-right" />
    </template>
    <template #before-grid>
      <slot name="before-grid" v-bind="beforeGridSlotProps" />
    </template>
    <template #footer>
      <slot name="footer" />
    </template>
    <template #empty>
      <slot name="empty">
        <EmptyState />
      </slot>
    </template>
  </ImageGridCore>

  <!-- Android 详情弹窗：view 层 onContextCommand return 'detail' 或未拦截时由本层打开 -->
  <ImageDetailDialog
    v-if="IS_ANDROID"
    :open="imageDetailDialog.isOpen.value"
    :image="detailImage"
    :plugins="plugins"
    @close="imageDetailDialog.close()"
    @open-task="handleOpenTask"
    @open-gallery-filter="handleOpenGalleryFilter"
    @open-color-sort="handleOpenColorSort"
    @open-surf-record="handleOpenSurfRecord"
  />

  <!-- remove / deleteFile 确认框：文案与执行语义由 adapter 决定 -->
  <RemoveImagesConfirmDialog
    :open="removeDialog.isOpen.value"
    :message="removeDialogText?.message ?? ''"
    :title="removeDialogText?.title"
    :confirm-text="removeDialogText?.confirmText"
    @close="cancelRemoveImages"
    @confirm="confirmRemoveImages"
  />

  <!-- 加入画册（右键菜单 imageIds / header 一键加入 taskId） -->
  <AddToAlbumDialog
    :open="addToAlbumDialog.isOpen.value"
    :image-ids="addToAlbumImageIds"
    :task-id="addToAlbumTaskId"
    :exclude-album-ids="addToAlbumExcludeIds"
    :mutate="mutate"
    @close="addToAlbumDialog.close()"
    @added="handleAddedToAlbum"
  />
</template>

<script setup lang="ts">
import {
  computed,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  onMounted,
  provide,
  readonly,
  ref,
  shallowRef,
  useAttrs,
  watch,
} from "vue";
import type { PreviewState } from "@kabegame/dev-mcp-bridge";
import { listenDevCmd } from "@/api";
import { gridTotalKey } from "@/components/imageGrid/gridTotal";
import { gridViewKey } from "@/components/imageGrid/gridViewPath";
import type { Subscription } from "rxjs";
import { useModal } from "@/composables/useModal";
import { useWindowViewBody } from "@/composables/useWindowTitle";
import { useRoute, useRouter } from "vue-router";
import ImageGridCore from "@/components/image/ImageGridCore.vue";
import { labelKeysText, pickLabelAlbums, writeClipboardText } from "@/utils/imageLabels";
import type { ImageInfo as CoreImageInfo } from "@/types/image";
import ImageDetailDialog from "@/components/common/ImageDetailDialog.vue";
import RemoveImagesConfirmDialog from "@/components/common/RemoveImagesConfirmDialog.vue";
import AddToAlbumDialog from "@/components/AddToAlbumDialog.vue";
import type {
  ImageDetailGalleryFilterTarget,
  ImageDetailSurfRecordTarget,
} from "@/components/common/ImageBasicInfoPanel.vue";
import { usePluginStore } from "@/stores/plugins";
import { useGalleryRouteStore } from "@/stores/galleryRoute";
import {
  singleFilterToSet,
  queryFromFilterSet,
  toLookupRowsPath,
  type GalleryFilter,
  type GalleryQuery,
} from "@/utils/galleryPath";
import { normalizeGalleryPageSize } from "@/utils/galleryPageSize";
import { locateImageRowIndex, pageOfRowIndex } from "@/services/imageLocate";
import EmptyState from "@/components/common/EmptyState.vue";
import { useSettingKeyState } from "@/composables/settings/useSettingKeyState";
import { useActiveWallpaperImageIds } from "@/composables/useWallpaperTarget";
import { useSettingsStore } from "@/stores/settings";
import { kameMessage } from "@/utils/kameMessage";
import { rowToImageInfo } from "@/utils/imageRow";
import { withGalleryPrefix } from "@/utils/path";
import { diffById } from "@/utils/listDiff";
import { createImageActions } from "@/actions/imageActions";
import { useImageOperations } from "@/composables/useImageOperations";
import { usePagedGallery } from "@/composables/usePagedGallery";
import {
  GRID_REFRESH_WAIT_MS,
  deletedTrigger,
  on,
  imagePatches$,
  pathqlRequest$,
  usePathqlLooker,
  usePathqlLookAll,
  type PathqlRows,
} from "@/services/kbEvents";
import { useProvideImageMetadataCache } from "@/composables/useImageMetadataCache";
import { useLoadingDelay } from "@/composables/useLoadingDelay";
import { HIDDEN_ALBUM_ID, addImagesToAlbum, fetchImageAlbums, removeImagesFromAlbum } from "@/services/albums";
import { guardDesktopOnly } from "@/utils/desktopOnlyGuard";
import { IS_ANDROID } from "@/env";
import { useI18n } from "@kabegame/i18n";
import type { GridRefreshContext, GridRemoveDialogText, GridAdapter } from "@/components/imageGrid/types";

import type {
  ContextCommand as CoreContextCommand,
  ContextCommandPayload as CoreContextCommandPayload,
} from "@/components/image/ImageGridCore.vue";
import type { ActionItem } from "@/actions/types";
import { useUiStore } from "@/stores/ui";

// 扩展 ContextCommand 类型，添加 kabegame 特有的命令
export type ContextCommand =
  CoreContextCommand | "favorite" | "addToAlbum" | "addToHidden" | "share" | "deleteFile" | "copyLabels";
type ImageInfo = CoreImageInfo;

// 扩展 ContextCommandPayload 类型
// 对于扩展命令，payload 结构与 core 一致，只是 command 字段不同
export type ContextCommandPayload<T extends ContextCommand = ContextCommand> = T extends
  "favorite" | "addToAlbum" | "addToHidden" | "share" | "deleteFile"
  ? Omit<CoreContextCommandPayload, "command"> & { command: T }
  : CoreContextCommandPayload;

// 本组件是 fragment root（含多个弹窗），需要显式透传 attrs（class/style 等）到 CoreImageGrid
defineOptions({ inheritAttrs: false });

interface Props {
  /**
   * per-page 适配器：数据加载 / URL 同步 / 事件刷新 / 菜单命令默认实现均由本组件
   * 按 adapter 接管。在组件生命周期内不变（view setup 中创建后传入）。
   */
  adapter: GridAdapter;
  /** Actions for context menu (desktop) / action sheet (Android). 缺省由 adapter.actionsOptions 生成 */
  actions?: ActionItem<ImageInfo>[];
  /**
   * 可选覆盖钩子：返回命令字符串 = 交给内置默认实现；返回 null/undefined = 已处理/抑制。
   * 不传时所有命令直接走内置默认实现。
   */
  onContextCommand?: (
    payload: ContextCommandPayload,
  ) => ContextCommand | null | undefined | Promise<ContextCommand | null | undefined>;
  showEmptyState?: boolean;
  loading?: boolean; // 外部附加的加载状态（如手动刷新中）
  loadingOverlay?: boolean; // 外部附加的加载遮罩；不传则默认等同于 loading
  enableCtrlWheelAdjustColumns?: boolean;
  enableCtrlKeyAdjustColumns?: boolean;
  hideScrollbar?: boolean;
  scrollStableDelay?: number;
  enableScrollStableEmit?: boolean;
  enableVirtualScroll?: boolean;
  virtualOverscan?: number;
  scrollWholeContainer?: boolean;
}

const props = defineProps<Props>();
type PreviewNavigatePayload = {
  direction: "prev" | "next";
  /** 切换前的图片 id（刚打开时为 null）。预览不再按下标定位，所以 payload 也是 id 语义。 */
  fromId: string | null;
  image: ImageInfo;
};
type PreviewPageBoundaryPayload = {
  direction: "prev" | "next";
  image: ImageInfo;
};
const emit = defineEmits<{
  "image-dblclick": [payload: { image: ImageInfo }];
  "preview-navigate": [payload: PreviewNavigatePayload];
  "preview-page-boundary": [payload: PreviewPageBoundaryPayload];
  "preview-detail-toggle": [payload: { open: boolean; image: ImageInfo | null }];
  "preview-close": [payload: { image: ImageInfo | null }];
  /** 内置默认命令执行完成后触发（view 可做追加处理） */
  action: [payload: { command: ContextCommand; images: ImageInfo[] }];
  addedToAlbum: [];
}>();

const { t } = useI18n();
const route = useRoute();
const router = useRouter();
const galleryRouteStore = useGalleryRouteStore();
const settingsStore = useSettingsStore();
const uiStore = useUiStore();

const adapter = props.adapter;

function handleOpenTask(taskId: string) {
  void router.push({ name: "TaskDetail", params: { taskId: taskId } });
}

async function handleOpenSurfRecord(target: ImageDetailSurfRecordTarget) {
  const host = target.host.trim();
  if (!host) return;
  await router.push({ name: "SurfImages", params: { host } });
  imageDetailDialog.close();
  coreRef.value?.closePreview?.();
}

function galleryFilterTargetToQuery(target: ImageDetailGalleryFilterTarget): GalleryQuery | null {
  let filter: GalleryFilter;
  switch (target.type) {
    case "plugin":
      filter = { type: "plugin", pluginId: target.pluginId };
      break;
    case "media-type":
      filter = target.format
        ? { type: "media-type", kind: target.kind, format: target.format }
        : { type: "media-type", kind: target.kind };
      break;
    case "date":
      filter = { type: "date", segment: target.segment };
      break;
    case "size":
      filter = { type: "size", range: target.range };
      break;
    case "aspect":
      filter = { type: "aspect", range: target.range };
      break;
  }
  return queryFromFilterSet(singleFilterToSet(filter));
}

async function handleOpenGalleryFilter(target: ImageDetailGalleryFilterTarget) {
  const query = galleryFilterTargetToQuery(target);
  if (!query) return;
  // 先在 gallery 内部导航（push 一条 history），导航完成后再关闭预览/详情：
  // 这是 gallery 内部跳转，预览的当前图片可能已不在新 filter 结果中，需要关闭；
  // 等导航 await 完成后再关闭，可保证 previewedId→null 引发的 pvwimgid 写入只
  // 基于已落定的目标 URL，不会与 push 在同一 tick 竞争而把 filter 覆盖回去。
  if (adapter.id === "gallery") {
    await galleryRouteStore.navigate({ query }, { push: true });
  } else {
    // 不在画廊：gallery-path 走 URL query（参数名 path 与任务 / 畅游详情共用），
    // 直接写会落在当前页上、冲掉本页的 path，所以显式跳到画廊并带上算好的路径。
    await router.push({ path: "/gallery", query: { path: galleryRouteStore.computePath({ query }) } });
  }
  imageDetailDialog.close();
  coreRef.value?.closePreview?.();
}

// 点详情里代表色的一段：只换当前页面的排序（最接近的在前），过滤与上下文原样保留。
// 与过滤跳转不同，这里不跳画廊——四个网格页都有颜色排序，用户是想在眼前这批图里找相近的颜色。
// 色盘的颜色是聚合出来的平均色，几乎不会恰好是色桶，所以直接给现算段，网格不为此去读色桶表；
// 万一恰好是色桶，查询行的排序段校正会把它换成预计算段（两个段顺序相同）。
async function handleOpenColorSort(hex: string) {
  await adapter.routeStore.navigate({ sort: { field: "by-any-color", desc: false, color: hex } }, { push: true });
  // 与 handleOpenGalleryFilter 同理：导航落定后再关预览，避免 pvwimgid 的写入与 push 竞争
  imageDetailDialog.close();
  coreRef.value?.closePreview?.();
}

const attrs = useAttrs();
const pluginStore = usePluginStore();
const plugins = computed(() => pluginStore.plugins);

const coreRef = ref<any>(null);
const getContainerEl = (): HTMLElement | null => coreRef.value?.getContainerEl?.() ?? null;
const clearSelection = () => {
  coreRef.value?.clearSelection?.();
};

// keep-alive 守卫：本包装层在 Gallery/TaskDetail/Albums 等多个被 <keep-alive> 缓存的
// 视图里都有实例，停用后 watcher 仍会响应「全局」route 变化。pvwimgid / query.path 都是
// 全局 query，必须只有「当前激活视图」参与同步，否则后台缓存的视图会抢同一个 query
// （拿别的视图的 id 误开预览，或把 query 误写到当前其它路由）。非 keep-alive 场景下
// onActivated/onDeactivated 不触发，保持默认 true 即原行为。
const isRouteActive = ref(true);
/** 当前预览中的图片 id（未预览为 null），先于数据层初始化。 */
const previewedId = ref<string | null>(null);
/** 弹窗持有的行：定位与目标页加载期间保留旧对象，不能随 images 缺行退化成裸 id。 */
const previewImageInfo = shallowRef<CoreImageInfo | null>(null);
/** 只有关闭跟页或 rank 确认不在视图中后，才允许弹窗走裸 id 单图路线。 */
const previewSingleImage = ref(false);
type PreviewAnchor = {
  id: string;
  index: number;
  /** 删除前的行，往上一页交接时作为分页器的边界图片。 */
  image: CoreImageInfo;
  /** 删除前排在它前面的 id，多选删除时下标不可靠，按旧顺序找仍存活的上一张。 */
  beforeIds: string[];
};
const previewAnchor = ref<PreviewAnchor | null>(null);
/** 本次预览里用户最近几次手动切图方向（不含幻灯片自动播放）；删除当前图后沿多数方向接续，关闭预览时清空。 */
const PREVIEW_SWITCH_HISTORY_SIZE = 5;
const recentManualSwitchDirections: ("prev" | "next")[] = [];
/** 最近 5 次手动切图里出现最多的方向；平票取最近一次，没有记录默认往后。 */
const resolveAutoPreviewSwitchDirection = (): "prev" | "next" => {
  const history = recentManualSwitchDirections;
  const prevCount = history.filter((d) => d === "prev").length;
  const nextCount = history.length - prevCount;
  if (prevCount !== nextCount) return prevCount > nextCount ? "prev" : "next";
  return history[history.length - 1] ?? "next";
};
let latestSnapshotSeq = 0;
type PreviewLocateRequest = {
  id: string;
  viewBody: string;
  path: string;
  targetPage: number | null;
};
let pendingPreviewLocate: PreviewLocateRequest | null = null;
let lastLocateAttempt: string | null = null;

/* ---------------- 数据层 ----------------
 * 本组件持有 images / loadedKey，接管路径加载、usePagedGallery 分页、
 * route.query.path 同步与 图片增删、字段补丁 / 画册成员增删与排序事件刷新。
 */
const images = shallowRef<ImageInfo[]>([]);
const loadedKey = ref("");

// metadata per-page 缓存：本组件是详情/预览的公共祖先，在此 provide
const { clearCache: clearImageMetadataCache } = useProvideImageMetadataCache();

const { loading: internalLoading, showLoading: showInternalLoading, startLoading, finishLoading } = useLoadingDelay();

// 所有活跃壁纸目标的当前壁纸：只用来在删除确认框里提示「其中有当前壁纸」。
// 图片被删后由后端清目标并发 setting-change，这里不做本地清空。
const activeWallpaperImageIds = useActiveWallpaperImageIds();

const totalImagesCount = ref(0);
const unfilteredTotal = ref<number | null>(null);
let ensurePageAfterRemoval: () => Promise<void> = async () => {};
let refreshCtx!: GridRefreshContext;

const pageSize = computed(() => normalizeGalleryPageSize(settingsStore.values.galleryPageSize as number | undefined));

const paged = usePagedGallery({
  routeStore: adapter.routeStore,
  pageSize,
  totalImagesCount,
  images,
  loadedKey,
  viewRef: coreRef,
  rootPathFallback: adapter.rootPathFallback,
});

const rawViewPath = () => paged.rowsPath.value;

const currentRowsPath = (): string | null => {
  if (!isRouteActive.value || !adapter.isActive()) return null;
  const path = rawViewPath();
  if (!path || (adapter.validatePath && !adapter.validatePath(path))) return null;
  return toLookupRowsPath(withGalleryPrefix(path));
};

const currentCountPath = (): string | null => {
  if (!isRouteActive.value || !adapter.isActive()) return null;
  const rowsPath = rawViewPath();
  if (!rowsPath || (adapter.validatePath && !adapter.validatePath(rowsPath))) return null;
  const count = adapter.computeCountPath(rowsPath);
  if (!count) return null;
  return withGalleryPrefix(count);
};

const currentUnfilteredCountPath = (): string | null => {
  if (!isRouteActive.value || !adapter.isActive()) return null;
  const rowsPath = rawViewPath();
  if (!rowsPath || (adapter.validatePath && !adapter.validatePath(rowsPath))) return null;
  const count = adapter.computeUnfilteredCountPath?.();
  return count ? withGalleryPrefix(count) : null;
};

const countQueries = () => {
  const path = currentCountPath();
  if (!path) return null;
  const unfiltered = currentUnfilteredCountPath();
  return unfiltered
    ? ([
        { kind: "count", path },
        { kind: "count", path: unfiltered },
      ] as const)
    : ([{ kind: "count", path }] as const);
};

const applyRows = async (snapshot: PathqlRows) => {
  const raw = rawViewPath();
  const sameView = loadedKey.value === raw;
  const previous = sameView ? images.value.slice() : [];
  const container = sameView ? getContainerEl() : null;
  const previousScrollTop = container?.scrollTop ?? 0;

  clearImageMetadataCache();
  images.value = snapshot.rows.map(rowToImageInfo);
  loadedKey.value = raw;
  latestSnapshotSeq = snapshot.seq;
  // 先结算用户主动操作，再决定是否跟页；预览对象仍是上一帧的 ImageInfo。
  if (sameView) resolvePreviewAnchor();

  if (!sameView) return;
  if (container) container.scrollTop = previousScrollTop;
  const { removedIds } = diffById(previous, images.value);
  if (removedIds.length > 0) {
    const selected = coreRef.value?.getSelectedIds?.() as Set<string> | undefined;
    if (selected && removedIds.some((id) => selected.has(id))) clearSelection();
  }
  if (removedIds.length > 0 || images.value.length === 0) {
    await ensurePageAfterRemoval();
  }
  await adapter.onAfterRefresh?.(refreshCtx, { removedIds });
};

const handleCountError = async (error: unknown) => {
  unfilteredTotal.value = null;
  const fallback = await adapter.onCountError?.(error, refreshCtx);
  if (typeof fallback === "number") totalImagesCount.value = fallback;
};

// 后台删除：行按持有 id 判断；画册总数由成员删除定位，其余总数响应任何删除。用户写操作仍由 mutate 请求。
const rowsRefreshOn = [...adapter.refreshOn, deletedTrigger(() => images.value.map((image) => image.id))];
const countRefreshOn = [
  ...adapter.refreshOn,
  ...(adapter.deletesViaMembership ? [] : [deletedTrigger()]),
  // 分母与分子同批读取；分母不带过滤，任何新增都会改变它
  on("images-added", () => !!currentUnfilteredCountPath()),
];

// 行与总数各自作为观察方注册到 pathql 核心；adapter 的过滤器决定事件窗口内是否刷新。
// 观察方只看最后可得的数据与最新请求的状态，错误也只来自最新请求。
const rowsLooker = usePathqlLooker({
  kind: "rows",
  key: currentRowsPath,
  refreshOn: rowsRefreshOn,
  onResult: applyRows,
  onError: (error) => {
    void adapter.onLoadError?.(error, rawViewPath());
  },
});

const countLooker = usePathqlLookAll({
  queries: countQueries,
  refreshOn: countRefreshOn,
  onResult: ([total, unfiltered]) => {
    totalImagesCount.value = total;
    unfilteredTotal.value = unfiltered ?? null;
  },
  onError: handleCountError,
});

// 插槽内组件（如画廊工具栏）直接注入总数，不再单独订阅同一计数路径。
provide(gridTotalKey, {
  total: readonly(totalImagesCount),
  unfilteredTotal: readonly(unfilteredTotal),
});
// 插槽内的查询行注入当前视图上下文：路径（不含分页尾）用于「用当前视图轮播」，
// 来源与 pathFor 用于收藏视图。
provide(gridViewKey, {
  path: computed(() => paged.viewBody.value),
  source: adapter.id,
  pathFor: (patch) => adapter.routeStore.computePath(patch),
});
// 自绘标题栏在网格之外、注入不到 gridViewKey：同一个 viewBody 另经窗口标题的来源登记给它。
// 激活与有效的条件同 currentRowsPath，自己不是当前页或路径无效时是空串（标题栏只显示页面名）。
useWindowViewBody(() => {
  if (!isRouteActive.value || !adapter.isActive()) return "";
  const path = rawViewPath();
  if (!path || (adapter.validatePath && !adapter.validatePath(path))) return "";
  return paged.viewBody.value;
});

/** 用户操作：next 一个请求即返回，不防抖、不等待；结果与错误经观察方落地。 */
const requestRows = () => {
  const key = currentRowsPath();
  if (key) pathqlRequest$.next(["rows", key]);
};
const requestTotal = () => {
  const key = countLooker.key();
  if (key) pathqlRequest$.next(["all", key]);
};

// 路径变化（导航、翻页、换筛选、激活）是用户操作，key 一变即请求；翻页不改计数路径，不重读总数。
// 放在观察方之后：观察方先按 sync watch 换到新 key，请求返回时一定有人在看。
watch(
  currentRowsPath,
  (key) => {
    if (key) pathqlRequest$.next(["rows", key]);
  },
  { immediate: true },
);
watch(
  countLooker.key,
  (key) => {
    if (key) pathqlRequest$.next(["all", key]);
  },
  { immediate: true },
);

// 当前路径还没有数据、且最新请求在途时才显示加载遮罩；已有数据时的刷新不遮挡。
watch(
  () => rowsLooker.loading.value && loadedKey.value !== rawViewPath(),
  (waiting) => (waiting ? startLoading() : finishLoading()),
  { immediate: true },
);

const {
  currentPage: gridCurrentPage,
  pageSize: gridPageSize,
  rowsPath: gridCurrentPath,
  handleJumpToPage: jumpToPage,
  ensureValidPageAfterMassRemoval,
} = paged;
ensurePageAfterRemoval = paged.ensureValidPageAfterMassRemoval;

/**
 * 改变结果集的操作入口：操作完成即作为用户操作请求行与总数（不防抖、不等待），
 * 结果仍从数据源落地。
 */
const mutate: GridRefreshContext["mutate"] = async (op) => {
  const result = await op();
  requestRows();
  requestTotal();
  return result;
};

const patchMany = (patches: ReadonlyMap<string, Partial<CoreImageInfo>>) => {
  if (patches.size === 0) return;
  let changed = false;
  const next = images.value.map((image) => {
    const fields = patches.get(image.id);
    if (!fields) return image;
    changed = true;
    return { ...image, ...fields };
  });
  if (changed) images.value = next;
  const previewFields = previewImageInfo.value && patches.get(previewImageInfo.value.id);
  if (previewFields && previewImageInfo.value) {
    previewImageInfo.value = images.value.find((image) => image.id === previewedId.value) ?? {
      ...previewImageInfo.value,
      ...previewFields,
    };
  }
};

const patch: GridRefreshContext["patch"] = (ids, fields) => {
  patchMany(new Map(Array.from(ids, (id) => [id, fields])));
};

refreshCtx = {
  images,
  computedPath: gridCurrentPath,
  mutate,
  patch,
  ensureValidPageAfterMassRemoval,
  clearSelection,
};

// 字段补丁（image-changed / images-change、收藏与隐藏成员）只打到已在手的行与预览对象上，不发请求。
let imagePatchSubscription: Subscription | null = null;
/** 预览的 dev 命令：网格是预览的主人，换页时跟着网格挂上、摘下 */
let devCmdStops: Array<() => void> = [];
onMounted(() => {
  imagePatchSubscription = imagePatches$(GRID_REFRESH_WAIT_MS, {
    patchHidden: () => !adapter.viewState().hide,
  }).subscribe(patchMany);
  devCmdStops = [
    listenDevCmd("preview.state", devPreviewState),
    listenDevCmd("preview.open", ({ imageId }) => coreRef.value?.openPreviewById?.(imageId)),
    listenDevCmd("preview.close", () => coreRef.value?.closePreview?.()),
  ];
});
onBeforeUnmount(() => {
  imagePatchSubscription?.unsubscribe();
  devCmdStops.forEach((stop) => stop());
  pendingPreviewLocate = null;
});

// 图片操作通过 mutate / patch 接入主动更新通道。
const {
  handleOpenImagePath,
  handleDownloadImage,
  handleCopyImage,
  handleBatchDeleteImages,
  handleBatchHideImages,
  toggleFavoriteForImages,
  shareImage,
  openImageFolder,
  setWallpaper,
} = useImageOperations(images, coreRef, mutate, patch);

const readRouteQueryPath = (): string => {
  const rawPath = route.query.path;
  return Array.isArray(rawPath) ? String(rawPath[0] ?? "") : String(rawPath ?? "");
};

const syncActivePathFromUrl = () => {
  if (!isRouteActive.value || !adapter.isActive()) return;
  const qp = readRouteQueryPath().trim();
  if (!qp) {
    // URL 无 ?path=：gallery 语义是「回到默认画廊路径」。
    // 把当前默认 state 写回 URL（navigate 走 replace），让地址栏反映默认 path。
    // detail 路由无此语义（恒带 path），不 materialize。
    if (adapter.syncEmptyQueryPath) void adapter.routeStore.navigate({});
    return;
  }
  if (adapter.validatePath && !adapter.validatePath(qp)) return;
  if (qp !== paged.viewBody.value) {
    adapter.routeStore.syncFromUrl(qp);
  }
};

/** 手动刷新：请求当前页与总数即返回；结果、错误与进行中状态经观察方看到（暴露的 `loading`）。 */
const refresh = (opts?: { resetScroll?: boolean }) => {
  requestRows();
  requestTotal();
  if (opts?.resetScroll) {
    const el = getContainerEl();
    if (el) el.scrollTop = 0;
  }
};

// route.query.path → routeStore 同步
watch(
  () => route.query.path,
  () => {
    if (!isRouteActive.value || !adapter.isActive()) return;
    const qp = readRouteQueryPath();
    if (!qp.trim()) {
      // 见 syncActivePathFromUrl：gallery 空 path = 回默认，把默认 state
      // 写回 URL（replace）；其余 adapter 无 syncEmptyQueryPath，不处理。
      if (adapter.syncEmptyQueryPath) void adapter.routeStore.navigate({});
      return;
    }
    if (qp !== paged.viewBody.value) {
      adapter.routeStore.syncFromUrl(qp);
    }
  },
  { immediate: true },
);

// 传 core 时需将 actions 断言为 ActionItem<CoreImageInfo>[]，避免泛型不兼容
const effectiveActions = computed(() => {
  if (props.actions) return props.actions;
  if (adapter.actionsOptions) return createImageActions(adapter.actionsOptions());
  return undefined;
});

const coreGridBind = computed(() => {
  const {
    actions: _actions,
    adapter: _adapter,
    onContextCommand: _onContextCommand,
    loading: _loading,
    loadingOverlay: _loadingOverlay,
    ...rest
  } = props;
  return {
    ...attrs,
    ...rest,
    images: images.value,
    loading: (props.loading ?? false) || internalLoading.value,
    loadingOverlay: (props.loadingOverlay ?? props.loading ?? false) || showInternalLoading.value,
    actions: effectiveActions.value as ActionItem<CoreImageInfo>[] | undefined,
    plugins: plugins.value,
    previewImage: previewProp.value,
    previewCanPrev: previewCanPrev.value,
    previewCanNext: previewCanNext.value,
    previewPrev: previewPrevImage.value,
    previewNext: previewNextImage.value,
  };
});

const beforeGridSlotProps = computed(() => ({
  images: images.value,
  totalCount: totalImagesCount.value,
  currentPage: gridCurrentPage.value,
  pageSize: gridPageSize.value,
  currentPath: gridCurrentPath.value,
  jumpToPage,
  refresh,
}));

/* ---------------- 预览：id 真相 + 邻居 + 销毁性操作锚点 ----------------
 * 弹窗不持有列表。这里负责把 previewedId 解析成「弹窗能画的东西」，
 * 并提供方向可用性与紧凑模式的三项窗口素材。
 */

/** 当前预览图若在本页列表里，就是这一行（深链接到视图外时为 null）。 */
const previewImageInView = computed<CoreImageInfo | null>(() => {
  const id = previewedId.value;
  if (!id) return null;
  return images.value.find((img) => img.id === id) ?? null;
});

/**
 * 列表里有就给 ImageInfo（弹窗以 props 为准、不取数，首帧不闪白；保鲜由 patchMany 负责），
 * 首次打开在页面就绪且找到行之前传 null；只有确认在视图外或关闭跟页才传裸 id。
 * 跟页期间继续传入上一份 ImageInfo，目标快照包含该 id 时才替换为新行。
 */
const previewProp = computed<string | CoreImageInfo | null>(() => {
  const id = previewedId.value;
  if (!id) return null;
  if (previewImageInfo.value?.id === id) return previewImageInfo.value;
  return previewSingleImage.value ? id : null;
});

/** dev 命令 `preview.state`：预览弹窗与网格此刻的样子。 */
function devPreviewState(): PreviewState {
  const { open = false, shownId = null } = coreRef.value?.previewState?.() ?? {};
  const target = previewProp.value;
  const imageId = open ? ((typeof target === "string" ? target : target?.id) ?? null) : null;
  const inView = open && previewImageInView.value != null;
  const rows = images.value;
  return {
    preview: {
      open,
      imageId,
      resolved: imageId != null && shownId === imageId,
      mode: !open ? null : typeof target === "string" ? "single" : inView ? "in-view" : "locating",
      inView,
      page: open ? gridCurrentPage.value : null,
      pageSize: open ? gridPageSize.value : null,
    },
    grid: `${rows.length}:${rows[0]?.id ?? ""}..${rows.at(-1)?.id ?? ""}`,
  };
}

// 切图/关闭使旧定位失效；新 id 的 ImageInfo 由 reconcilePreview 在同一轮渲染前接上。
watch(
  previewedId,
  (id) => {
    if (!id) recentManualSwitchDirections.length = 0;
    pendingPreviewLocate = null;
    lastLocateAttempt = null;
    previewSingleImage.value = false;
    previewImageInfo.value = null;
  },
  { flush: "sync" },
);

const previewIdx = computed(() => {
  const id = previewedId.value;
  if (!id) return -1;
  return images.value.findIndex((img) => img.id === id);
});

const previewPrevImage = computed<CoreImageInfo | null>(() =>
  previewIdx.value > 0 ? (images.value[previewIdx.value - 1] ?? null) : null,
);
const previewNextImage = computed<CoreImageInfo | null>(() =>
  previewIdx.value >= 0 && previewIdx.value < images.value.length - 1
    ? (images.value[previewIdx.value + 1] ?? null)
    : null,
);

const previewTotalPages = computed(() =>
  Math.max(1, Math.ceil((totalImagesCount.value || 0) / Math.max(1, paged.pageSize.value))),
);
/** 箭头有无 = 上层意图：视图内有邻居，或到了视图边界但还有下一页。视图外则两边都没有。 */
const previewCanPrev = computed(
  () => !!previewPrevImage.value || (previewIdx.value === 0 && paged.currentPage.value > 1),
);
const previewCanNext = computed(
  () =>
    !!previewNextImage.value ||
    (previewIdx.value >= 0 &&
      previewIdx.value === images.value.length - 1 &&
      paged.currentPage.value < previewTotalPages.value),
);

/**
 * 销毁性操作前记录当前预览图的下标；操作后该 id 若已不在视图里，就用同一下标接管
 * ——下一张会自然滑进这个位置。
 *
 * 为什么不能按操作类型硬编码「隐藏 ⇒ 跳下一张」：`hide/` 是用户可切的可选前缀，
 * 关着的时候隐藏当前图，图还留在视图里，这时不该跳；HIDDEN 画册详情内 forceUnhide
 * 又把语义翻成「取消隐藏」。唯一可靠的判据是「变更后该 id 还在不在视图里」。
 */
/** remove / deleteFile 要过确认对话框，所以锚点必须跨对话框存活，不能只包同步调用。 */
const capturePreviewAnchor = () => {
  pendingPreviewLocate = null;
  lastLocateAttempt = null;
  const id = previewedId.value;
  if (!id) {
    previewAnchor.value = null;
    return;
  }
  const index = images.value.findIndex((img) => img.id === id);
  previewAnchor.value =
    index >= 0
      ? { id, index, image: images.value[index]!, beforeIds: images.value.slice(0, index).map((img) => img.id) }
      : null;
};
const clearPreviewAnchor = () => {
  previewAnchor.value = null;
};

/**
 * 在 applyRows 更新列表后调用——那里是 images.value 被替换的唯一漏斗。
 * 无锚点时保留当前 id，后台新增造成的跨页由快照协调负责。
 *
 * 接续方向由设置决定；自动模式跟随用户最近一次切图方向：
 * - next：同下标那张（本页末尾由下一页补位），没有就退到上一张；
 * - prev：旧顺序里最近一张仍在视图的上一张，本页前面没有了就交给分页器翻到上一页末张，
 *   已是第一页才退到同下标那张。
 */
const resolvePreviewAnchor = () => {
  const anchor = previewAnchor.value;
  if (!anchor) return;
  previewAnchor.value = null;
  if (previewedId.value !== anchor.id) return; // 期间已被别的来源改过
  const list = images.value;
  if (list.some((img) => img.id === anchor.id)) return; // 还在视图里：不跳
  const after = list[anchor.index] ?? null;
  const alive = new Map(list.map((img) => [img.id, img]));
  let before: CoreImageInfo | null = null;
  for (let i = anchor.beforeIds.length - 1; i >= 0 && !before; i--) {
    before = alive.get(anchor.beforeIds[i]!) ?? null;
  }
  // 本页已删空时只能往上一页走，与切图方向无关
  const configuredDirection = settingsStore.values.previewSwitchDirection ?? "auto";
  const resolvedDirection = configuredDirection === "auto" ? resolveAutoPreviewSwitchDirection() : configuredDirection;
  const preferPrev = resolvedDirection === "prev" || list.length === 0;
  if (preferPrev && !before && paged.currentPage.value > 1) {
    // 保持旧 id 与旧对象：pendingPreviewBoundary 期间 reconcilePreview 不定位，新页就绪后由分页器打开末张
    void paged.handlePreviewPageBoundary({ direction: "prev", image: anchor.image });
    return;
  }
  const next = preferPrev ? (before ?? after ?? list[0] ?? null) : (after ?? before ?? list[list.length - 1] ?? null);
  // 只有真的要关闭时才置 null——中途经过 null 会让 pvwimgid 被 replace 两次
  previewedId.value = next?.id ?? null;
};

/* ---------------- 预览图片 URL 参数 pvwimgid ----------------
 * previewedId 是唯一真源，URL 只是它的投影：挂载 / keep-alive 激活时读一次做深链接初始化，
 * 之后只写不读。写入是异步 replace，若再监听 URL，先发出的旧写入落地时会把已经前进的
 * previewedId 拉回去（连续切图时表现为来回跳）。
 * router 由本（外层）组件持有，core 层保持 router-agnostic：core 仅
 * emit preview-open/navigate/close 并暴露 openPreviewById/closePreview。
 */
const { settingValue: previewImageId, set: setPreviewImageId } = useSettingKeyState("previewImageId");

const readPreviewId = (): string | null => {
  const v = previewImageId.value;
  return v ? String(v) : null;
};

// state -> URL：用 replace（不污染 history），只更新 pvwimgid 这一项并合并进当前 query。
// 不需要延迟对账：会触发同步导航(push)的关闭路径（open-gallery-filter）已改为「导航
// 完成后再关闭预览」，故 previewedId 变化时 URL 已落定，这里的 replace 不会与 push 竞争。
watch(previewedId, (id) => {
  if (!isRouteActive.value) return; // 非激活视图不写 URL
  if ((id ?? null) === readPreviewId()) return; // 已一致，避免回环
  void setPreviewImageId(id ?? "", { history: "replace" });
});

/**
 * 当前路径快照已应用且该查询的真实读取全部结束才算就绪；导航 promise 和延迟遮罩不是信号。
 * URL 先记录目标 id，但没有确认行之前不传裸 id，让弹窗绕过跟页自行取图。
 */
const previewListReady = computed(
  () => !!loadedKey.value && loadedKey.value === rawViewPath() && !rowsLooker.loading.value,
);

/** 外观设置「预览自动跟随视图翻页」，默认开。 */
const previewFollowPage = computed(() => settingsStore.values.previewFollowPage !== false);

/**
 * 每次 images 变化（或切图）后检查目标 id 还在不在视图，判定不对称：
 * - 在当前快照里：直接采用，不等读取空闲——快照随时可能过时，等空闲也换不来更新的结论，
 *   下一个快照落地时这里会再查一遍；
 * - 不在：在途读取可能把它带回来，必须等列表就绪才定位 / 降级，期间保留上一帧。
 * 定位成功后的导航不算落地；目标页快照找到同一 id 才结束保留旧对象的阶段。
 */
function reconcilePreview() {
  const id = previewedId.value;
  if (!id || !isRouteActive.value || !adapter.isActive()) return;
  const image = images.value.find((row) => row.id === id);
  if (image) {
    previewSingleImage.value = false;
    previewImageInfo.value = image;
    // 定位请求只在就绪页确认后结束；未就绪时命中的是旧快照，交给下一轮
    if (previewListReady.value) {
      pendingPreviewLocate = null;
      lastLocateAttempt = null;
    }
    return;
  }
  // 上/下一张跨页时，分页器会在目标页就绪后选择首/末张；不能定位切换前的旧 id。
  if (paged.pendingPreviewBoundary.value) return;
  if (!previewListReady.value) return;

  const pending = pendingPreviewLocate;
  if (pending && pending.id === id && pending.viewBody === paged.viewBody.value) {
    if (pending.targetPage == null) return; // 序号请求仍在途，保留上一帧
    if (pending.targetPage !== paged.currentPage.value) return; // 仍在导航，等目标页快照
    // 下载可能在 rank 与目标页 fetch 之间再次改变位置，用目标快照重算。
    pendingPreviewLocate = null;
  }

  if (previewFollowPage.value) {
    void locatePreviewedImage(id);
    return;
  }
  pendingPreviewLocate = null;
  // 不跟页：交给弹窗的单图路线。已有这张图的对象（刚被移出视图）就继续给它，不收起重取。
  previewSingleImage.value = true;
}

// 唯一协调入口：切图或 images / 就绪态变化后都重查目标 id，而不是由 URL/下载来源分别发起定位。
watch(
  () => [
    previewedId.value,
    previewListReady.value,
    images.value,
    rawViewPath(),
    previewFollowPage.value,
    isRouteActive.value,
    paged.pendingPreviewBoundary.value,
  ],
  reconcilePreview,
  // 在渲染前完成同一轮协调：目标在当前快照里时，切图不会把中间的 null 传给已经打开的弹窗。
  { flush: "pre" },
);

/** URL 深链接和后台刷新共用定位；只防在途请求与同一快照的重复尝试。 */
async function locatePreviewedImage(id: string) {
  if (!previewListReady.value || !previewFollowPage.value || !isRouteActive.value || !adapter.isActive()) return;
  const image = images.value.find((row) => row.id === id);
  if (image) {
    previewImageInfo.value = image;
    return;
  }
  const path = rawViewPath();
  const viewBody = paged.viewBody.value;
  if (!viewBody) return;
  if (pendingPreviewLocate?.id === id && pendingPreviewLocate.path === path) return;
  const attempt = JSON.stringify([path, id, paged.pageSize.value, latestSnapshotSeq]);
  if (lastLocateAttempt === attempt) return; // 防循环不是“找不到”，继续保留预览
  lastLocateAttempt = attempt;
  // 已确认在视图外的单图预览重查时也不先收起，直到新的页面确认再交接对象。
  const request: PreviewLocateRequest = { id, viewBody, path, targetPage: null };
  pendingPreviewLocate = request;
  const isCurrent = () =>
    pendingPreviewLocate === request &&
    previewedId.value === id &&
    previewFollowPage.value &&
    isRouteActive.value &&
    adapter.isActive() &&
    rawViewPath() === path;
  try {
    const rowIndex = await locateImageRowIndex(viewBody, id);
    if (!isCurrent()) return;
    if (rowIndex == null) {
      // 不在视图里。已有这张图的对象（被动刷新刚移出）就继续显示它，弹窗不重取、缩放不丢；
      // 深链接首开没有对象，才由单图路线按裸 id 取图。
      pendingPreviewLocate = null;
      previewSingleImage.value = true;
      return;
    }
    const page = pageOfRowIndex(rowIndex, paged.pageSize.value);
    request.targetPage = page;
    if (page === paged.currentPage.value) {
      // rank 已读到更新的数据，而本页快照还没跟上，重取本页后再协调。
      requestRows();
    } else {
      await jumpToPage(page);
    }
    // 不在这里清 request / 替换 ImageInfo：navigate 完成不代表页面数据已加载。
  } catch (error) {
    if (pendingPreviewLocate !== request || previewedId.value !== id) return;
    pendingPreviewLocate = null;
    // 请求错误不等于图片不在视图中；保留旧预览，后续快照就绪可再次尝试。
    console.warn("[preview] 定位失败", id, error);
  }
}

// 用户手动换视图/页码、切走页面或关掉跟页时，取消旧请求，防止迟到结果搬回原视图。
watch(
  () => [paged.viewBody.value, paged.currentPage.value, isRouteActive.value, previewFollowPage.value] as const,
  ([viewBody, currentPage, active, follow]) => {
    const pending = pendingPreviewLocate;
    const atRequestedPage =
      pending?.targetPage != null && pending.targetPage === currentPage && pending.viewBody === viewBody;
    const stillRankingCurrentPage = pending != null && pending.targetPage == null && pending.path === rawViewPath();
    if (!pending || !active || !follow || (!atRequestedPage && !stillRankingCurrentPage)) {
      pendingPreviewLocate = null;
      lastLocateAttempt = null;
      previewSingleImage.value = false;
    }
  },
  { flush: "sync" },
);

// URL -> state：只在挂载 / 激活时调用
const applyPreviewFromUrl = () => {
  if (!isRouteActive.value) return;
  const id = readPreviewId();
  if (id) {
    if (id === previewedId.value) return;
    previewedId.value = id;
  } else if (previewedId.value != null) {
    previewedId.value = null;
  }
};
onMounted(applyPreviewFromUrl);
onActivated(() => {
  isRouteActive.value = true;
  console.log("grid reactivate");
  syncActivePathFromUrl();
  void applyPreviewFromUrl();
  // keep-alive 重新激活：isRouteActive 翻转让 key 从 null 变回路径，由路径 watch 请求。
});
onDeactivated(() => {
  isRouteActive.value = false;
  clearSelection();
});

function handlePreviewOpen(payload: { image: ImageInfo }) {
  previewedId.value = payload.image.id;
}

/** core 请求打开某个 id（grid 点击 / openPreviewById）。id 可以不在列表里。 */
function handlePreviewRequest(payload: { id: string }) {
  previewedId.value = payload.id;
}

/**
 * 弹窗要求切换：视图内直接挪 id；到了视图边界就交给分页器翻页，
 * 由 usePagedGallery 在新页就绪后设首/末张。
 */
function handlePreviewSwitch(payload: { direction: "prev" | "next"; source: "manual" | "slideshow" }) {
  if (payload.source !== "slideshow") {
    recentManualSwitchDirections.push(payload.direction);
    if (recentManualSwitchDirections.length > PREVIEW_SWITCH_HISTORY_SIZE) recentManualSwitchDirections.shift();
  }
  const neighbor = payload.direction === "prev" ? previewPrevImage.value : previewNextImage.value;
  if (neighbor) {
    const from = previewedId.value;
    previewedId.value = neighbor.id;
    const navPayload: PreviewNavigatePayload = { direction: payload.direction, fromId: from, image: neighbor };
    adapter.analytics?.trackPreviewNavigate(navPayload);
    emit("preview-navigate", navPayload);
    return;
  }
  const current = previewImageInView.value;
  if (!current) return; // 视图外：没有邻居也没有页可翻
  const boundary: PreviewPageBoundaryPayload = { direction: payload.direction, image: current };
  void paged.handlePreviewPageBoundary(boundary);
  emit("preview-page-boundary", boundary);
}

/**
 * 弹窗按 id 解析失败。提示 + 清 previewedId（连带清 URL）→ previewProp 变 null → 弹窗关闭。
 * 注意瞬时失败（daemon 重启中）也会清掉 URL 参数，这是「解析失败只有一处处理」的取舍。
 */
function handlePreviewResolveFailed(payload: { id: string; reason: "missing" | "error" }) {
  if (previewedId.value !== payload.id) return; // 过期回报
  kameMessage.warning(
    payload.reason === "missing" ? t("gallery.previewImageMissing") : t("gallery.previewImageLoadFailed"),
  );
  previewedId.value = null;
}
function handlePreviewClose(payload: { image: ImageInfo | null }) {
  // 换入尚未确认的 URL 目标时，null prop 会关闭旧弹窗；这是展示清理，不是取消新目标。
  if (previewedId.value && previewProp.value == null) return;
  previewedId.value = null;
  clearPreviewAnchor();
  adapter.analytics?.trackPreviewClose(payload);
  emit("preview-close", payload);
}
function handlePreviewDetailToggle(payload: { open: boolean; image: ImageInfo | null }) {
  adapter.analytics?.trackPreviewDetailToggle(payload);
  emit("preview-detail-toggle", payload);
}
function handleImageDblclick(payload: { image: ImageInfo }) {
  adapter.analytics?.trackDoubleOpen(payload);
  emit("image-dblclick", payload);
}
/* ---------------- 菜单命令默认实现与对话框 ---------------- */
const imageDetailDialog = useModal();
const detailImage = ref<CoreImageInfo | null>(null);

const removeDialog = useModal();
const removeDialogText = ref<GridRemoveDialogText | null>(null);
const pendingRemove = ref<{ mode: "remove" | "deleteFile"; images: ImageInfo[] } | null>(null);

const addToAlbumDialog = useModal();
const addToAlbumImageIds = ref<string[]>([]);
const addToAlbumTaskId = ref<string | undefined>(undefined);
const pendingAddToAlbumImages = ref<ImageInfo[]>([]);
const addToAlbumExcludeIds = computed(() => adapter.addToAlbumExcludeIds?.() ?? []);

/** header「一键加入画册」等场景由 view 通过 ref 调用 */
const openAddToAlbum = (opts: { imageIds?: string[]; taskId?: string }) => {
  addToAlbumImageIds.value = opts.imageIds ?? [];
  addToAlbumTaskId.value = opts.taskId;
  addToAlbumDialog.open();
};

const handleAddedToAlbum = async () => {
  if (pendingAddToAlbumImages.value.length > 0) {
    adapter.analytics?.trackAction("addToAlbum", pendingAddToAlbumImages.value);
  }
  pendingAddToAlbumImages.value = [];
  addToAlbumTaskId.value = undefined;
  clearSelection();
  emit("addedToAlbum");
};

/** 从当前列表解析命令目标：单选回退 payload.image（预览等场景图片可能不在列表中） */
const resolveCommandTargets = (payload: CoreContextCommandPayload) => {
  const list = images.value;
  const image: ImageInfo | undefined =
    list.find((i) => i.id === payload.image?.id) ?? (payload.image as ImageInfo | undefined);
  if (!image) {
    return { image: undefined, imagesToProcess: [] as ImageInfo[], isMultiSelect: false };
  }
  const selectedSet =
    "selectedImageIds" in payload && payload.selectedImageIds && payload.selectedImageIds.size > 0
      ? payload.selectedImageIds
      : new Set([image.id]);
  const isMultiSelect = selectedSet.size > 1;
  const imagesToProcess: ImageInfo[] = isMultiSelect ? list.filter((img) => selectedSet.has(img.id)) : [image];
  return { image, imagesToProcess, isMultiSelect };
};

const openRemoveDialog = (mode: "remove" | "deleteFile", images: ImageInfo[]) => {
  const cfg = mode === "remove" ? adapter.remove : adapter.deleteFile;
  if (!cfg) return;
  if (cfg.guard?.()) return;
  const includesCurrentWallpaper = images.some((img) => activeWallpaperImageIds.value.has(img.id));
  pendingRemove.value = { mode, images };
  removeDialogText.value = cfg.dialogText(images.length, { includesCurrentWallpaper });
  removeDialog.open();
};

/** 取消删除：锚点是在打开确认框前记的，这里必须撤掉，不然会被之后一次无关刷新误消费。 */
const cancelRemoveImages = () => {
  removeDialog.close();
  pendingRemove.value = null;
  clearPreviewAnchor();
};

const confirmRemoveImages = async () => {
  const pending = pendingRemove.value;
  removeDialog.close();
  if (!pending || pending.images.length === 0) return;
  pendingRemove.value = null;
  const cfg = pending.mode === "remove" ? adapter.remove : adapter.deleteFile;
  if (cfg?.confirm) {
    await cfg.confirm(pending.images, refreshCtx);
  } else {
    await handleBatchDeleteImages(pending.images);
  }
  adapter.analytics?.trackAction(pending.mode, pending.images);
};

/** 右键「复制标签」：标签 key 以 ", " 连接写入剪贴板，无标签时提示。 */
const copyImageLabels = async (image: ImageInfo) => {
  try {
    const albums = await fetchImageAlbums(image.id);
    const text = labelKeysText(
      pickLabelAlbums(
        albums.map((album) => album.id),
        albums,
      ),
    );
    if (!text) {
      kameMessage.info(t("albums.imageLabelsEmpty"));
      return;
    }
    await writeClipboardText(text);
    kameMessage.success(t("common.copySuccess"));
  } catch (error) {
    console.error("复制标签失败:", error);
    kameMessage.error(t("common.copyFailed"));
  }
};

const runDefaultCommand = async (command: ContextCommand, payload: CoreContextCommandPayload): Promise<void> => {
  if (command === "detail") {
    if (!IS_ANDROID) return;
    detailImage.value = payload.image;
    imageDetailDialog.open();
    if (payload.image) {
      adapter.analytics?.trackAction("detail", [payload.image as ImageInfo]);
    }
    return;
  }

  const { image, imagesToProcess, isMultiSelect } = resolveCommandTargets(payload);
  if (!image || imagesToProcess.length === 0) return;
  const track = (cmd: string, targets: ImageInfo[] = imagesToProcess, data?: Record<string, unknown>) =>
    adapter.analytics?.trackAction(cmd, targets, data);

  switch (command) {
    case "download":
      for (const img of imagesToProcess) {
        await handleDownloadImage(img);
      }
      track("download");
      break;
    case "copy":
      if (imagesToProcess[0]) {
        await handleCopyImage(imagesToProcess[0]);
        track("copy", imagesToProcess.slice(0, 1));
      }
      break;
    case "favorite": {
      if (await guardDesktopOnly("favoriteImage", { needSuper: true })) break;
      const result = await toggleFavoriteForImages(imagesToProcess);
      if (result) track("favorite", result.images, { value: result.favorite });
      break;
    }
    case "open":
      if (!isMultiSelect && imagesToProcess[0]?.localPath) {
        await handleOpenImagePath(imagesToProcess[0].localPath);
        track("open", imagesToProcess.slice(0, 1));
      }
      break;
    case "openFolder":
      if (await guardDesktopOnly("openLocal")) break;
      if (!isMultiSelect && imagesToProcess[0]) {
        await openImageFolder(imagesToProcess[0]);
        track("openFolder", imagesToProcess.slice(0, 1));
      }
      break;
    case "wallpaper":
      await setWallpaper(imagesToProcess);
      track("wallpaper");
      break;
    case "share":
      if (await guardDesktopOnly("share")) break;
      if (!isMultiSelect && imagesToProcess[0]) {
        await shareImage(imagesToProcess[0]);
        track("share", imagesToProcess.slice(0, 1));
      }
      break;
    case "copyLabels":
      if (!isMultiSelect && imagesToProcess[0]) {
        await copyImageLabels(imagesToProcess[0]);
        track("copyLabels", imagesToProcess.slice(0, 1));
      }
      break;
    case "addToAlbum":
      pendingAddToAlbumImages.value = imagesToProcess.slice();
      openAddToAlbum({ imageIds: imagesToProcess.map((img) => img.id) });
      break;
    case "addToHidden": {
      if (await guardDesktopOnly("hideImage", { needSuper: true })) break;
      const ids = imagesToProcess.map((img) => img.id);
      capturePreviewAnchor();
      const isUnhide = !!image.isHidden || (adapter.forceUnhide?.() ?? false);
      try {
        if (isUnhide) {
          await refreshCtx.mutate(() => removeImagesFromAlbum(HIDDEN_ALBUM_ID, ids));
          kameMessage.success(t("contextMenu.unhideSuccess"));
        } else {
          await refreshCtx.mutate(() => addImagesToAlbum(HIDDEN_ALBUM_ID, ids));
          kameMessage.success(
            ids.length > 1 ? t("contextMenu.hiddenCount", { count: ids.length }) : t("contextMenu.hiddenOne"),
          );
        }
        clearSelection();
        track(isUnhide ? "removeFromHidden" : "addToHidden");
      } catch (e) {
        clearPreviewAnchor();
        console.error(isUnhide ? "取消隐藏失败:" : "隐藏失败:", e);
        kameMessage.error(t(isUnhide ? "contextMenu.unhideFailed" : "contextMenu.hideFailed"));
      }
      break;
    }
    case "remove":
    case "deleteFile":
      // 锚点跨确认对话框存活，到真正执行删除后才由 applyRows 结算
      capturePreviewAnchor();
      openRemoveDialog(command, imagesToProcess);
      break;
    case "swipe-remove":
      capturePreviewAnchor();
      if (adapter.swipeRemove) {
        await adapter.swipeRemove(imagesToProcess, refreshCtx);
      } else {
        await handleBatchHideImages(imagesToProcess);
      }
      track("swipe-remove");
      break;
  }

  // 对话框类命令（remove/deleteFile/addToAlbum）在确认后才算完成，不在此上报
  if (command !== "remove" && command !== "deleteFile" && command !== "addToAlbum") {
    emit("action", { command, images: imagesToProcess });
  }
};

async function handleContextCommand(
  payload: CoreContextCommandPayload,
): Promise<CoreContextCommand | null | undefined> {
  // view 的覆盖钩子先执行：返回命令 = 委托内置默认实现；返回 null = 已处理/抑制
  const res = props.onContextCommand
    ? await props.onContextCommand(payload as ContextCommandPayload)
    : (payload.command as ContextCommand);
  if (res == null) return null;
  await runDefaultCommand(res as ContextCommand, payload);
  return null;
}

defineExpose({
  getContainerEl,
  getSelectedIds: () => coreRef.value?.getSelectedIds?.(),
  clearSelection,
  exitAndroidSelectionMode: () => coreRef.value?.exitAndroidSelectionMode?.(),
  openPreviewById: (id: string) => coreRef.value?.openPreviewById?.(id),
  closePreview: () => coreRef.value?.closePreview?.(),
  refresh,
  /** 当前行最新请求是否在途。 */
  loading: rowsLooker.loading,
  ensureValidPageAfterMassRemoval,
  jumpToPage,
  openAddToAlbum,
  totalImagesCount,
  currentPage: gridCurrentPage,
  pageSize: gridPageSize,
  currentPath: gridCurrentPath,
  images,
  loadedKey,
});
</script>
