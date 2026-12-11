<template>
  <!-- 主窗口 -->
  <div
    class="app-container"
    :class="{
      'app-container-compact': uiStore.isCompact,
      'has-app-background': bgVisible,
    }"
  >
    <div
      v-if="bgVisible && bgImage"
      class="app-background-layer fixed inset-0 z-0 pointer-events-none overflow-hidden"
      aria-hidden="true"
    >
      <ImageContent
        ref="bgContentRef"
        :native-drag="false"
        :key="`bg-${bgImageToken}`"
        :image="bgImage"
        prefer="original"
        fit="cover"
        class="app-background-media w-full h-full scale-[1.04] transition-[opacity,filter] duration-250"
        :style="bgImageStyle"
        :video-playing="false"
        :playback="bgPlayback"
        video-muted
        video-loop
        reset-video-on-pause
        @ready="handleBgMediaReady"
        @error="handleBgMediaError"
      />
    </div>
    <!-- 全局文件拖拽提示层（仅非安卓平台，按热区定位，不遮挡交互） -->
    <FileDropOverlay ref="fileDropOverlayRef" />
    <!-- 自绘标题栏（无边框的主窗口）：单独一行、横跨整个窗口；全屏时不画 -->
    <WindowTitleBar v-if="showTitleBar" />
    <div class="app-body">
      <!-- 非紧凑布局：侧边栏 + 主内容 -->
      <aside v-if="!uiStore.isCompact" class="app-sidebar">
        <!-- 画了标题栏时 logo 在标题栏左上角，这里不重复；没有标题栏的平台与窗口、窗口全屏时仍在侧栏顶部。
             窗口按钮在左边的桌面上，标题栏左上角是按钮，logo 也放回这里 -->
        <div v-if="showSidebarLogo" class="flex h-16 flex-none items-center justify-center">
          <img :src="appLogoUrl" alt="Logo" class="size-9 object-contain" title="Kabegame" draggable="false" />
        </div>
        <nav class="sidebar-nav flex min-h-0 flex-1 flex-col items-center gap-1 overflow-y-auto py-1">
          <Tooltip v-for="item in sideNavItems" :key="item.index" :content="item.label" side="right">
            <router-link
              :to="item.index"
              :class="[SIDEBAR_ITEM, activeRoute === item.index ? SIDEBAR_ITEM_ACTIVE : '']"
              :aria-label="item.label"
              :aria-current="activeRoute === item.index ? 'page' : undefined"
            >
              <component :is="item.icon" />
              <CountBadge :count="item.badge ?? 0" />
            </router-link>
          </Tooltip>
        </nav>
        <!-- kamechan 开着时它就是工具箱入口（方案 2a），底部只留空白给立绘；隐藏后才回落到这里 -->
        <template v-if="!kamechanEnabled">
          <UpdateButton />
          <div
            class="flex flex-none flex-col items-center gap-1 border-t border-solid border-kb-line px-3 pb-3.5 pt-2.5 border-x-0 border-b-0"
          >
            <SidebarActivityBar v-if="busyEntryVisible" />
            <Tooltip :content="$t('route.settings')" side="right">
              <button
                type="button"
                :class="[SIDEBAR_ITEM, settingsActive ? SIDEBAR_ITEM_ACTIVE : '']"
                :aria-label="$t('route.settings')"
                @click="openSettingsEntry()"
              >
                <Settings />
              </button>
            </Tooltip>
            <GlobalToolsPopover variant="sidebar" @open-settings="openSettingsEntry()" />
          </div>
        </template>
        <div v-else class="h-[210px] flex-none pointer-events-none" aria-hidden="true" />
        <UpdateButton v-if="kamechanEnabled" corner />
      </aside>
      <main class="app-main">
        <router-view v-slot="{ Component }" :key="routerViewKey">
          <!-- <keep-alive> -->
          <component :is="Component" />
          <!-- </keep-alive> -->
        </router-view>
      </main>
    </div>
    <!-- 紧凑布局：底部 Tab 栏（长按操作由 ActionRenderer 统一处理） -->
    <nav
      v-if="uiStore.isCompact"
      class="app-bottom-tabs relative flex w-full flex-none flex-row border-x-0 border-b-0 border-t border-solid border-kb-line bg-kb-surface-raised pb-[var(--sab,env(safe-area-inset-bottom,0px))]"
      aria-label="主导航"
    >
      <router-link
        v-for="tab in bottomTabs"
        :key="tab.index"
        :to="tab.index"
        class="flex min-w-0 flex-1 flex-col items-center justify-center gap-1 px-1 py-2 no-underline text-kb-fg-muted transition-colors duration-150 [&.is-active]:text-kb-fg"
        :class="{ 'is-active': activeRoute === tab.index }"
      >
        <span class="relative flex [&_svg]:size-[22px]">
          <component :is="tab.icon" :stroke-width="activeRoute === tab.index ? 2.1 : undefined" />
          <CountBadge :count="tab.badge ?? 0" />
        </span>
        <span class="max-w-full truncate text-[11px] leading-[1.2]">
          {{ tab.label }}
        </span>
      </router-link>
      <!-- 同上：kamechan 开着时工具箱入口在它身上，底部 tab 不再重复一个 -->
      <div v-if="!kamechanEnabled" class="flex min-w-0 flex-1 flex-col items-center justify-center">
        <!-- 紧凑布局用全屏设置页（SettingsDialog 仅桌面 / web 非紧凑挂载），走路由而非弹窗 -->
        <GlobalToolsPopover variant="compact" @open-settings="openSettingsEntry()" />
      </div>
    </nav>
    <KamechanMascot @open-settings="openSettingsEntry()" />
  </div>

  <!-- 全局模态单例与页面布局同级，避免继承 app-container 的 flex、定位和裁剪规则 -->
  <PluginImportDialog />
  <!-- 桌面 / web 非紧凑用设置弹窗；Android（含平板宽屏、横屏手机）与紧凑布局用全屏设置页 -->
  <SettingsDialog v-if="!settingsUsesRoute" v-model:open="settingsOpen" :focus="settingsFocus" />
  <!-- 桌面端自动更新：更新日志弹窗 + 下载进度弹窗（全局唯一，常驻以便下载中刷新存活） -->
  <template v-if="!uiStore.isCompact && !IS_WEB">
    <UpdateDialog />
    <DownloadProgressDialog />
  </template>
  <TaskDrawer v-model="taskDrawerVisible" />
  <AutoConfigDialog />
  <OrganizeDialog v-model="organizeDialogOpen" @confirm="handleOrganizeConfirm" />
  <AppLogDialog />
  <!-- 收集入口（「本地」「网络」对话框、选择层、紧凑档媒体选择器），全局唯一，经 collectDialogs store 打开 -->
  <CollectEntryHost />
  <MissedRunsDialog
    :open="missedRunsModal.isOpen.value"
    :items="missedRunItems"
    :system-sleep="wasSystemSleep"
    @close="missedRunsModal.close()"
    @run-now="handleRunMissedNow"
    @dismiss="handleDismissMissed"
  />
  <SettingChoiceHost />
  <WallpaperTargetPickerHost />
  <FrameMonitor />
  <!-- 确认框（messageBox）与提示消息（toast / kameMessage 的降级）的渲染处 -->
  <MessageBoxHost />
  <Toaster />
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, provide, watch } from "vue";
import { AlarmClock, BookImage, Compass, Image, Puzzle, Settings } from "@lucide/vue";
import { CountBadge, MessageBoxHost, Toaster, Tooltip } from "@/components/ui";
import appLogoUrl from "@/assets/icon-small.png";
import { setSettingsQueryAdapter, useSettingsStore } from "@/stores/settings";
import { useUiStore } from "@/stores/ui";
import { useI18n, setLocale, tryResolveStoredLanguage, i18n } from "@kabegame/i18n";
import { registerHeaderFeatures } from "@/header/headerFeatures";
import GlobalToolsPopover from "@/header/comps/GlobalToolsPopover.vue";
import TaskDrawer from "./components/TaskDrawer.vue";
import { useTaskDrawerStore } from "./stores/taskDrawer";
import { storeToRefs } from "pinia";
import FileDropOverlay from "./components/FileDropOverlay.vue";
import PluginImportDialog from "./components/import/PluginImportDialog.vue";
import { usePluginImportStore } from "./stores/pluginImport";
import CollectEntryHost from "./components/collect/CollectEntryHost.vue";
import MissedRunsDialog from "./components/scheduler/MissedRunsDialog.vue";
import AutoConfigDialog from "./components/scheduler/AutoConfigDialog.vue";
import OrganizeDialog from "./components/OrganizeDialog.vue";
import AppLogDialog from "./components/logs/AppLogDialog.vue";
import FrameMonitor from "./components/common/FrameMonitor.vue";
import KamechanMascot from "./components/kamechan/KamechanMascot.vue";
import { useActiveRoute } from "./composables/useActiveRoute";
import { useWindowTitleSync } from "./composables/useWindowTitle";
import { useWindowFrameState } from "./composables/useWindowFrameState";
import WindowTitleBar from "./components/window/WindowTitleBar.vue";
import { applyTitlebarVars, HAS_CUSTOM_TITLEBAR } from "@/utils/windowFrame";
import { useFileDrop } from "./composables/useFileDrop";
import { useAppFileDrop } from "./composables/useAppFileDrop";
import { listen, emit, UnlistenFn } from "@/api/rpc";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@/api/rpc";
import { fetchImageById } from "@/utils/imageRow";
import { IS_MACOS, IS_ANDROID, IS_WEB } from "@/env";
import { initHttpServerBaseUrl } from "@/utils/fileUrl";
import type { ImageInfo } from "@/types/image";
import { isVideoPlaybackType, isWpeWallpaperContentType } from "@/utils/mediaMime";
import { usePluginStore } from "./stores/plugins";
import { usePluginMarketStore } from "./stores/pluginMarket";
import { useFailedImagesStore } from "./stores/failedImages";
import { useDownloadStateStore } from "./stores/downloadState";
import { useRoute, useRouter } from "vue-router";
import { useModalStackStore } from "@/stores/modalStack";
import { useSettingKeyState } from "@/composables/settings/useSettingKeyState";
import { applyColorTheme } from "@/theme/colorTheme";
import { useWallpaperTarget } from "@/composables/useWallpaperTarget";
import { useWpePreviewPlayback } from "@/composables/useWpePreviewPlayback";
import { kbFilterDropdownContextKey } from "@/components/ui/filterDropdown";
import { useThrottleFn } from "@vueuse/core";
import { useApp } from "@/stores/app";
import { useMissedRunsWatch } from "./composables/useMissedRunsWatch";
import * as updaterService from "@/services/updater";
import * as organizeService from "@/services/organize";
import * as hiddenCleanupService from "@/services/hiddenCleanup";
import * as userMessageService from "@/services/userMessages";
import * as mainWindowCloseService from "@/services/mainWindowClose";
import * as folderSyncService from "@/services/folderSync";
import * as metadataMigrationService from "@/services/metadataMigration";
import * as backfillService from "@/services/backfill";
import { busyPoller } from "@/services/busyTasks";
import UpdateButton from "./components/updater/UpdateButton.vue";
import UpdateDialog from "./components/updater/UpdateDialog.vue";
import DownloadProgressDialog from "./components/updater/DownloadProgressDialog.vue";
import ImageContent from "@/components/image/ImageContent.vue";
import SettingChoiceHost from "@/components/common/SettingChoiceHost.vue";
import WallpaperTargetPickerHost from "@/components/wallpaper/WallpaperTargetPickerHost.vue";
import SettingsDialog from "./components/settings/SettingsDialog.vue";
import { useGlobalShortcuts } from "./composables/useGlobalShortcuts";
import { useSettingsRequests } from "./composables/settings/useSettingsEntry";
import { useSceneUnsupportedNotice } from "./composables/useSceneUnsupportedNotice";
import { useAppDevCmds } from "./composables/useAppDevCmds";
import SidebarActivityBar from "./components/busy/SidebarActivityBar.vue";
import { useBusyTasks } from "./composables/useBusyTasks";
import { useOrganizeStore, type OrganizeOptions } from "./stores/organize";
import { messageBox } from "@/components/ui/messageBox";

// 路由高亮
const { activeRoute, galleryMenuRoute } = useActiveRoute();
const { locale, t } = useI18n();

function applyLanguageSetting(raw: string | null | undefined) {
  const locale = tryResolveStoredLanguage(raw) ?? "en";
  setLocale(locale);
  return locale;
}

function initializeLanguageSetting() {
  applyLanguageSetting(settingsStore.values.language);
}

// Android 底部 Tab 配置：画廊/画册/插件三个路由 tab + 第四格「工具箱」浮层（非路由，见模板）。
// 运行配置/设置/帮助已收进侧栏底部常驻区 / 工具箱，紧凑端不再单独占一个 tab。
// 依赖 locale 以便语言切换时标签立即更新
const market = usePluginMarketStore();
const bottomTabs = computed(() => {
  void locale.value;
  return [
    { index: galleryMenuRoute.value, icon: Image, label: i18n.global.t("route.gallery"), badge: 0 },
    { index: "/albums", icon: BookImage, label: i18n.global.t("route.albums"), badge: 0 },
    { index: "/surf", icon: Compass, label: i18n.global.t("route.surf"), badge: 0 },
    {
      index: "/plugins",
      icon: Puzzle,
      label: i18n.global.t("route.pluginBrowser"),
      badge: market.updatableCount,
    },
  ];
});

// 桌面 / 宽屏侧栏导航：画廊、画册、源、畅游（非 web）、运行配置
const sideNavItems = computed(() => {
  void locale.value;
  const items = [
    { index: galleryMenuRoute.value, icon: Image, label: i18n.global.t("route.gallery"), badge: 0 },
    { index: "/albums", icon: BookImage, label: i18n.global.t("route.albums"), badge: 0 },
    {
      index: "/plugins",
      icon: Puzzle,
      label: i18n.global.t("route.pluginBrowser"),
      badge: market.updatableCount,
    },
  ];
  if (!IS_WEB) items.push({ index: "/surf", icon: Compass, label: i18n.global.t("route.surf"), badge: 0 });
  items.push({ index: "/auto-configs", icon: AlarmClock, label: i18n.global.t("route.autoConfigs"), badge: 0 });
  return items;
});

// 侧栏图标项：40px 方块，悬停浅底，选中是主色 → 点缀色的浅渐变小卡片 + 强调色图标
const SIDEBAR_ITEM =
  "relative box-border grid size-10 flex-none cursor-pointer place-items-center rounded-kb-md border-0 bg-transparent p-0 " +
  "text-kb-fg-muted no-underline outline-none transition-[background-color,color,box-shadow] duration-150 " +
  "hover:bg-kb-hover hover:text-kb-fg focus-visible:ring-2 focus-visible:ring-kb-ring [&_svg]:size-5";
const SIDEBAR_ITEM_ACTIVE = "!bg-kb-surface-raised bg-kb-gradient-soft !text-kb-fg shadow-kb-md [&_svg]:text-kb-accent";

// 任务抽屉 store
const taskDrawerStore = useTaskDrawerStore();
const { visible: taskDrawerVisible } = storeToRefs(taskDrawerStore);

// kamechan 开着时它承载全局工具箱入口，侧栏底部 / 紧凑端 tab 的入口让位
const { settingValue: kamechanEnabled } = useSettingKeyState("kamechanEnabled");
const { count: busyCount, hasUnseenFailure: hasUnseenBusyFailure } = useBusyTasks();
const busyEntryVisible = computed(() => busyCount.value > 0 || hasUnseenBusyFailure.value);

// Android 一律走路由页：横屏手机等矮屏放不下弹窗，平板宽屏的路由页也有左侧分类导航。
const settingsUsesRoute = computed(() => IS_ANDROID || uiStore.isCompact);
const settingsActive = computed(() => (settingsUsesRoute.value ? route.path === "/settings" : settingsOpen.value));
const openSettingsEntry = (focus?: string) => {
  if (settingsUsesRoute.value) {
    void router.push({ path: "/settings", query: focus ? { focus } : {} });
    return;
  }
  settingsFocus.value = focus;
  settingsOpen.value = true;
};
// 深层组件（如预览里的「打开设置」）经全局入口打开
useSettingsRequests(({ focus }) => openSettingsEntry(focus));
// 全局快捷键：⌘,(设置) / ⇧⌘R(刷新页面)，全应用唯一一处注册
useGlobalShortcuts({ openSettings: () => openSettingsEntry() });
// 场景壁纸运行中的不支持项（桌面与预览的都送到主窗口），经看板娘提示
useSceneUnsupportedNotice();
// 开发工具调的命令，只有 dev 构建才挂
useAppDevCmds();

// 全局导入弹窗 store
const organizeStore = useOrganizeStore();
const { dialogOpen: organizeDialogOpen } = storeToRefs(organizeStore);

const handleOrganizeConfirm = (options: OrganizeOptions) => {
  organizeStore.closeDialog();
  void organizeService.start(options);
};

const pluginStore = usePluginStore();
const failedImagesStore = useFailedImagesStore();
const downloadStateStore = useDownloadStateStore();

const router = useRouter();
const route = useRoute();
useWindowTitleSync(() => (typeof route.meta.title === "string" ? t(route.meta.title) : ""));
// 自绘标题栏：全屏时不画，浮层与布局的让位（--kb-titlebar-h）跟着归零
const windowFrame = useWindowFrameState();
const showTitleBar = computed(() => HAS_CUSTOM_TITLEBAR && !windowFrame.fullscreen);
const showSidebarLogo = computed(() => !showTitleBar.value || windowFrame.controlsLeft > 0);
watch(
  () => windowFrame.fullscreen,
  (fullscreen) => applyTitlebarVars(fullscreen),
  { immediate: true },
);
// 桌面端设置是弹窗、不是路由目的地：打开时侧栏仍高亮当前页面，
// 「设置」自身的按下态由侧栏底部的设置按钮表达（settingsActive）。
// Dialog 自己接返回栈与层级（不再借 useModal）
const settingsOpen = ref(false);
/** 这次打开要定位到的设置项；普通打开时为空 */
const settingsFocus = ref<string>();
setSettingsQueryAdapter({
  query: computed(() => route.query as Record<string, unknown>),
  async write(param, value, history) {
    const query = { ...route.query } as Record<string, any>;
    if (value === "") delete query[param];
    else query[param] = value;
    await router[history]({ path: route.path, query });
  },
});
const modalStack = useModalStackStore();

// 文件拖拽提示层引用
const fileDropOverlayRef = ref<any>(null);

// 外部导入插件（双击 .kgpg、IPC、Android 回调）：显式打开，不过滤已导入的包，照常可以再次安装
const pluginImportStore = usePluginImportStore();

// 路由视图 key，用于强制刷新组件
const routerViewKey = ref(0);
const appStore = useApp();
if (IS_WEB) {
  watch(
    () => appStore.isSuper,
    () => {
      routerViewKey.value += 1;
    },
  );
}
// 漏跑任务检测（启动检查 + 休眠/恢复后自动重查），逻辑集中在 composable 内
const {
  missedRunItems,
  missedRunsModal,
  wasSystemSleep,
  handleRunMissedNow,
  handleDismissMissed,
  init: initMissedRunsWatch,
} = useMissedRunsWatch();

// 文件拖拽
const { init: initFileDrop } = useFileDrop(fileDropOverlayRef);
// 应用层根热区：内层热区都不接的拖入最后落到这里（本地导入弹窗 / 插件包导入弹窗）
useAppFileDrop();

// 紧凑布局信号（Android 恒紧凑；web mode 跟随视口；Tauri 桌面永不紧凑）
const uiStore = useUiStore();
// 紧凑模式（安卓 / 窄屏 web）下查询 chip 的面板改用对话框承载，并接入返回栈。
provide(kbFilterDropdownContextKey, {
  panelMode: computed(() => (uiStore.isCompact ? "dialog" : "popover")),
});
const settingsStore = useSettingsStore();
// 颜色主题：启动时 bootstrap 已按存储值应用过一次，这里跟随设置（含其它窗口改动经 storage 事件同步过来）
watch(
  () => settingsStore.values.colorTheme,
  (id) => applyColorTheme(id),
);
type BgMediaType = "image" | "video";

const bgImage = ref<ImageInfo | null>(null);
const bgMediaType = ref<BgMediaType>("image");
const bgVisible = ref(false);
const bgImageToken = ref(0);
const bgContentRef = ref<InstanceType<typeof ImageContent> | null>(null);
let bgResolveToken = 0;

const isVideoBackground = (image: ImageInfo | undefined) => isVideoPlaybackType(image?.type);

/**
 * 背景与预览走同一个 `ImageContent`（原图形态），不按类型分支：图片照常显示，网页与场景壁纸由 `ImageContent` 的
 * wallpaper 形态渲染（缩略图打底、实时画面不交互），场景设置取这张壁纸的「预览设置」（`bgPlayback`），只是强制渲染一律打开
 * （用户定：背景始终渲染、不退回封面，也没有「我就要看」）。背景强制暂停
 * （`video-playing` 恒为 false）：视频停在第一帧，网页由垫片冻结、场景停在加载时画的第一帧。`video-muted` 让音量为 0：
 * 视频静音，网页壁纸经垫片的音量协议静音（见 cocs/wpe/WPE_IMPORT.md「音量」）。
 */
const bgPlayback = useWpePreviewPlayback(
  computed(() => (bgImage.value && isWpeWallpaperContentType(bgImage.value.type) ? bgImage.value.id : null)),
  { forceRender: true },
);
const hasAppBackgroundSource = (image: ImageInfo | null | undefined) =>
  !!(image?.localPath || image?.thumbnailPath || image?.compatiblePath);

// 应用背景跟随默认壁纸目标的当前壁纸（不需要用户选目标）
const { currentImageId: bgWallpaperImageId } = useWallpaperTarget();

const shouldShowAppBackground = () =>
  !!settingsStore.values.appBackgroundEnabled && !!bgWallpaperImageId.value && hasAppBackgroundSource(bgImage.value);

const syncBgVisible = () => {
  bgVisible.value = shouldShowAppBackground();
};

/** 背景视频只保证静音；强制暂停，不播放、不设倍速 */
const muteBgVideo = () => {
  const video = bgContentRef.value?.videoEl;
  if (!video) return;
  video.muted = true;
  video.volume = 0;
};

const handleBgMediaReady = () => {
  if (bgMediaType.value === "video") {
    muteBgVideo();
  }
};

const handleBgMediaError = () => {
  bgVisible.value = false;
};

watch(
  bgWallpaperImageId,
  async (id) => {
    const token = ++bgResolveToken;
    const imageId = typeof id === "string" ? id.trim() : "";
    if (!imageId) {
      bgImage.value = null;
      bgVisible.value = false;
      return;
    }

    try {
      // 统一走 gallery/by_id：与画廊视图同一个 provider，带 is_favorite / is_hidden 等画册派生字段。
      // `images://id_<id>` 只给裸 image 行，缺这些字段，不能作为回退。
      const image = (await fetchImageById(imageId)) ?? undefined;

      const mediaType = isVideoBackground(image) ? "video" : "image";
      if (token !== bgResolveToken) return;
      bgImage.value = image ?? null;
      bgMediaType.value = mediaType;
      bgImageToken.value = token;
      syncBgVisible();
      if (mediaType === "video") {
        requestAnimationFrame(() => muteBgVideo());
      }
    } catch (error) {
      if (token !== bgResolveToken) return;
      bgImage.value = null;
      bgMediaType.value = "image";
      bgVisible.value = false;
    }
  },
  { immediate: true },
);

watch(
  () => [
    settingsStore.values.appBackgroundEnabled,
    bgWallpaperImageId.value,
    bgImage.value?.localPath,
    bgImage.value?.thumbnailPath,
    bgImage.value?.compatiblePath,
  ],
  syncBgVisible,
);
const bgOpacity = computed(() => settingsStore.values.appBackgroundOpacity ?? 0.25);
const bgBlurPx = computed(() => settingsStore.values.appBackgroundBlur ?? 2);
const bgImageStyle = computed(() => ({
  opacity: bgOpacity.value,
  filter: bgBlurPx.value > 0 ? `blur(${bgBlurPx.value}px)` : "none",
}));

// 设置变更事件监听器
let unlistenSettingChange: UnlistenFn | null = null;

// F11 全屏：仅在本窗口获得焦点时响应，不占用其他应用（如浏览器）的 F11
let removeF11Listener: (() => void) | null = null;

// CEF/Chromium 默认会把 Ctrl/Cmd+滚轮解释为页面缩放；仅取消默认行为，不阻止业务侧继续处理事件。
// 只管得到本文档：落在壁纸 iframe 上的滚轮只派发给子文档，那一路由 CEF 补丁 10 在浏览器侧忽略
// （`tauri_runtime_kbcef::disable_wheel_zoom`）。
let removeBrowserZoomWheelListener: (() => void) | null = null;
const browserZoomWheelOptions: AddEventListenerOptions = { capture: true, passive: false };
const preventBrowserZoomWheel = (event: WheelEvent) => {
  if (event.ctrlKey || event.metaKey) {
    event.preventDefault();
  }
};

onMounted(async () => {
  if (!IS_ANDROID && !IS_WEB) {
    window.addEventListener("wheel", preventBrowserZoomWheel, browserZoomWheelOptions);
    removeBrowserZoomWheelListener = () => {
      window.removeEventListener("wheel", preventBrowserZoomWheel, browserZoomWheelOptions);
    };
  }

  await initHttpServerBaseUrl();

  // Android Back Button Handling
  let confirmingExit = false;
  if (IS_ANDROID) {
    try {
      const { onBackButtonPress } = await import("@tauri-apps/api/app");
      const EXIT_COOLDOWN_MS = 400;
      await onBackButtonPress(
        useThrottleFn(async () => {
          if (confirmingExit) {
            messageBox.close();
            confirmingExit = false;
            return;
          }
          // 1. Modal Stack
          if (await modalStack.closeTop()) {
            return;
          }

          // 2. Router Back
          const currentPath = router.currentRoute.value.path;
          const rootPaths = bottomTabs.value.map((t) => t.index);
          // If not at root, go back
          if (!rootPaths.includes(currentPath) && currentPath !== "/") {
            router.back();
            return;
          }

          // 3. Exit Confirm
          try {
            confirmingExit = true;
            await messageBox.confirm(i18n.global.t("common.exitConfirm"), i18n.global.t("common.exitTitle"), {
              confirmButtonText: i18n.global.t("common.bye"),
              cancelButtonText: i18n.global.t("common.cancel"),
              type: "warning",
              center: true,
              customClass: "exit-confirm-dialog",
            });
            await invoke("exit_app");
          } catch {
            // Cancelled
          } finally {
            confirmingExit = false;
          }
        }, EXIT_COOLDOWN_MS),
      );
    } catch (e) {
      console.warn("Failed to register Android back button listener:", e);
    }
  }

  // 加载全部设置
  await settingsStore.loadAll();

  initializeLanguageSetting();
  registerHeaderFeatures();
  console.log("[App.vue] about to call pluginStore.loadPlugins()");
  try {
    await pluginStore.loadPlugins();
    console.log("[App.vue] pluginStore.loadPlugins() resolved");
  } catch (e) {
    console.error("加载已安装插件列表失败:", e);
  }
  void market.startRefreshPlugins();
  await failedImagesStore.initListeners();
  await downloadStateStore.init();
  await initMissedRunsWatch();

  // 初始化各个 composables
  // 安卓下不支持拖拽导入，跳过初始化
  if (!IS_ANDROID) {
    await initFileDrop();
  }

  // 桌面端（非 macOS）：在窗口内监听 F11 切换全屏，仅当本窗口有焦点时触发，不占用系统/浏览器的 F11
  if (!IS_ANDROID && !IS_MACOS) {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "F11") {
        e.preventDefault();
        invoke("toggle_fullscreen").catch((err) => console.warn("toggle_fullscreen failed:", err));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    removeF11Listener = () => window.removeEventListener("keydown", onKeyDown);
  }

  // Android：右滑手势已移除，避免与手机左右滑动导航冲突
  // 现在只能通过点击导入按钮打开 drawer

  // 监听设置变更事件（事件驱动更新设置）
  // 当后端设置变化时，自动更新本地设置 store
  unlistenSettingChange = await listen<{ changes?: Record<string, any> } & Record<string, unknown>>(
    "setting-change",
    async (event) => {
      const raw = event.payload as Record<string, unknown> | undefined;
      const changes =
        raw && typeof raw === "object" ? ((raw.changes as Record<string, unknown> | undefined) ?? raw) : undefined;
      if (changes && typeof changes === "object") {
        settingsStore.applyChanges(changes);
        if ("language" in changes) {
          applyLanguageSetting(settingsStore.values.language);
          registerHeaderFeatures();
        }
        console.log("[Settings] 收到设置变更事件，已更新:", Object.keys(changes));
      }
    },
  );

  // Web mode 无 setting-change 事件，改用 watch 响应语言切换
  if (IS_WEB) {
    watch(
      () => settingsStore.values.language,
      (raw) => {
        applyLanguageSetting(raw ?? undefined);
        registerHeaderFeatures();
      },
    );
  }

  // 监听显示窗口事件（IPC）
  await listen("app-show-window", async () => {
    const win = getCurrentWindow();
    await win.show();
    await win.setFocus();
  });

  // 监听插件导入事件（IPC）
  await listen<{ kgpgPath: string }>("app-import-plugin", async (event) => {
    console.log("Received app-import-plugin:", event.payload);
    const win = getCurrentWindow();

    // 尝试显示窗口并获取焦点（如果窗口被隐藏或最小化）
    // 使用 try-catch 包裹，避免权限错误或窗口状态异常
    try {
      const isVisible = await win.isVisible();
      if (!isVisible) {
        await win.show();
      }
      await win.setFocus();
    } catch (error) {
      console.warn("无法显示窗口或设置焦点:", error);
      // 即使失败也继续显示 dialog
    }

    void pluginImportStore.request([event.payload.kgpgPath]);
  });

  // Android 适配：供原生代码调用的全局方法
  if (IS_ANDROID) {
    (window as any).onKabegameImportPlugin = (path: string) => {
      console.log("[Android] Received import request:", path);
      // 触发相同的逻辑
      void pluginImportStore.request([path]);
    };
  }

  // 桌面端应用自动更新：hydrate 后端状态 + 订阅事件（调度在后端；web / android 内部 noop）
  void updaterService.init();
  await Promise.all([
    // 后端给用户的提示（`user-message`），经看板娘显示
    userMessageService.init(),
    // 没有托盘时关闭主窗口：问要不要退出（后端只在没有托盘时发）
    mainWindowCloseService.init(),
    organizeService.init(),
    hiddenCleanupService.init(),
    folderSyncService.init(),
    metadataMigrationService.init(),
    backfillService.init(),
  ]);
  await busyPoller.start();

  // 通知后端已准备好接收事件
  emit("app-ready");
});

onUnmounted(() => {
  // 清理设置变更事件监听器
  if (unlistenSettingChange) {
    unlistenSettingChange();
    unlistenSettingChange = null;
  }
  if (removeF11Listener) {
    removeF11Listener();
    removeF11Listener = null;
  }
  if (removeBrowserZoomWheelListener) {
    removeBrowserZoomWheelListener();
    removeBrowserZoomWheelListener = null;
  }
  // 注销更新事件订阅
  updaterService.dispose();
  organizeService.dispose();
  hiddenCleanupService.dispose();
  userMessageService.dispose();
  mainWindowCloseService.dispose();
  folderSyncService.dispose();
  metadataMigrationService.dispose();
  backfillService.dispose();
  busyPoller.dispose();
  downloadStateStore.dispose();
});
</script>

<style lang="scss">
html,
body,
#app {
  height: 100%;
  overscroll-behavior: none;
}

* {
  margin: 0;
  padding: 0;
  box-sizing: border-box;
}

.app-container {
  height: 100vh;
  // 纵向：自绘标题栏（有的话）→ 侧栏 + 主内容（.app-body）→ 紧凑布局的底部 tab
  display: flex;
  flex-direction: column;
  position: relative;
  overflow: hidden;
  // 让窗口透明层透出（DWM blur behind 只在透明像素处可见）
  background: transparent;

  // 应用背景（壁纸作底）开着时外框是毛玻璃：侧栏与底部 tab 稍实一点，内容区几乎全透
  &.has-app-background {
    // 标题栏与侧栏同一套毛玻璃，连成一片
    .window-titlebar {
      background: var(--kb-glass);
      backdrop-filter: blur(24px) saturate(1.4);
      border-bottom-color: rgba(255, 255, 255, 0.4);
    }

    .app-sidebar {
      background: var(--kb-glass);
      backdrop-filter: blur(24px) saturate(1.4);
      border-right-color: rgba(255, 255, 255, 0.4);
    }

    .app-main {
      background: rgba(255, 255, 255, 0.2);
    }

    .app-bottom-tabs {
      background: var(--kb-glass-strong);
      backdrop-filter: blur(24px) saturate(1.4);
    }
  }

  > :not(.app-background-layer):not(.file-drop-overlay) {
    position: relative;
  }
}

// 背景层/媒体的基础布局已迁移到模板 UnoCSS 工具类；此处仅保留对 ImageContent 内部元素的覆盖
.app-background-layer .app-background-media.image-content .ic-img {
  object-fit: cover !important;
}

.app-background-layer .app-background-media.image-content .ic-loading-overlay {
  display: none;
}

// 紧凑布局：主内容区顶部留出状态栏高度，避免与 Android 系统状态栏重叠（桌面浏览器 env() 为 0）
.app-container.app-container-compact .app-main {
  padding-top: var(--sat, env(safe-area-inset-top, 24px));
}

// 宽屏布局（Android 平板 / 横屏）：侧栏与主内容区各自让开状态栏、导航栏与刘海，
// 背景仍铺到系统栏下面。侧栏按左侧 inset 加宽，菜单宽度不变。桌面端这些值都是 0。
.app-container:not(.app-container-compact) {
  .app-sidebar {
    width: calc(64px + var(--sal, env(safe-area-inset-left, 0px))) !important;
    padding-top: var(--sat, env(safe-area-inset-top, 0px));
    padding-bottom: var(--sab, env(safe-area-inset-bottom, 0px));
    padding-left: var(--sal, env(safe-area-inset-left, 0px));
  }

  .app-main {
    padding-top: var(--sat, env(safe-area-inset-top, 0px));
    padding-bottom: var(--sab, env(safe-area-inset-bottom, 0px));
    padding-right: var(--sar, env(safe-area-inset-right, 0px));
  }
}

/* 公共页头（PageHeader）贴齐主内容区的顶边与两侧，桌面与紧凑布局同一套：各页面容器自己不留顶部与
   左右内边距（在各页面的样式里），水平留白（gutter）下移到正文，正文仍是 20px（详情页 16px）。
   页头在带 gutter 的滚动容器里时（ImageGrid 的 before-grid），容器经 --kb-page-header-bleed 报出留白宽度，
   页头用负外边距伸回去。安全区由 .app-main 的内边距让开（见上），页头贴的是它的内容区。 */
.app-container {
  --kb-page-gutter: 20px;
  --kb-detail-page-gutter: 16px;

  .gallery-page .image-grid-container,
  .albums-page.is-compact .image-grid-container,
  .surf-images-page .image-grid-container {
    --kb-page-header-bleed: var(--kb-page-gutter);
    padding-right: var(--kb-page-gutter);
    padding-left: var(--kb-page-gutter);
  }

  .task-detail .image-grid-container {
    --kb-page-header-bleed: var(--kb-detail-page-gutter);
    padding-right: var(--kb-detail-page-gutter);
    padding-left: var(--kb-detail-page-gutter);
  }

  .plugin-browser-content > :not(.page-header) {
    margin-right: var(--kb-page-gutter);
    margin-left: var(--kb-page-gutter);
  }

  .plugin-detail > .detail-body {
    margin-right: var(--kb-detail-page-gutter);
    margin-left: var(--kb-detail-page-gutter);
  }
}

// 紧凑布局：全局去除触摸时的浅蓝色高亮（与画廊图片等一致）
.app-container.app-container-compact,
.app-container.app-container-compact * {
  -webkit-tap-highlight-color: transparent;
  tap-highlight-color: transparent;
}

.app-body {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}

.app-sidebar {
  position: relative;
  display: flex;
  flex: none;
  flex-direction: column;
  width: 64px;
  height: calc(100dvh - var(--kb-titlebar-h, 0px));
  background: var(--kb-bg-sidebar);
  border-right: 1px solid var(--kb-line);
  // 菜单区域单独负责滚动，侧栏本体只负责裁剪溢出内容
  overflow: hidden;
}

.sidebar-nav {
  scrollbar-width: none;

  &::-webkit-scrollbar {
    display: none;
  }
}

.app-main {
  position: relative;
  padding: 0;
  overflow-y: auto;
  flex: 1;
  min-width: 0;
  // 主内容保持不透明，避免整窗“穿透桌面”
  background: var(--kb-bg);
  /* 隐藏滚动条 */
  scrollbar-width: none;
  /* Firefox */
  -ms-overflow-style: none;
  /* IE and Edge */

  &::-webkit-scrollbar {
    display: none;
    /* Chrome, Safari, Opera */
  }
}

// 后端加载态样式
@keyframes pulse {
  0%,
  100% {
    opacity: 1;
    transform: scale(1);
  }

  50% {
    opacity: 0.7;
    transform: scale(0.95);
  }
}

@keyframes spin {
  0% {
    transform: rotate(0deg);
  }

  100% {
    transform: rotate(360deg);
  }
}
</style>
