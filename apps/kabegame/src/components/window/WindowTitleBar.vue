<template>
  <!-- 整行是拖动区；窗口按钮、视图路径、复制按钮声明 no-drag（app-region 会继承，要能点的必须显式写）。
       标题栏在应用之外：层级高于所有浮层，浮层也都从它的下沿开始（inset-app），模态期间不变暗。
       pointer-events-auto：Reka 的模态层打开时给 <body> 设 pointer-events: none，层外的元素要自己写 auto 才点得到。
       data-kb-persistent：点它不算「点了层外面」（layer.ts 的 keepOpenOnToast），点窗口按钮、复制按钮时不关对话框 -->
  <!-- 三栏：左右两栏等宽（1fr），中间一栏相对整个窗口居中；左栏至少放得下 logo、右栏至少放得下窗口按钮。
       container-type：中间一栏的宽度上限按标题栏自身的宽度算（cqw） -->
  <header
    data-kb-persistent
    class="window-titlebar app-drag pointer-events-auto relative z-[2000000000] box-border grid grid-cols-[minmax(64px,1fr)_auto_minmax(138px,1fr)] flex-none select-none items-center border-0 border-b border-solid border-kb-line bg-kb-bg-titlebar text-[12.5px] text-kb-fg [container-type:inline-size]"
    :style="{ height: `${TITLEBAR_HEIGHT}px` }"
  >
    <!-- 左：logo 占一个与侧栏同宽（64px）的格子并居中；预览打开时右边是图片名，放不下截尾 -->
    <div class="h-full min-w-0 flex items-center transition-opacity duration-150" :class="dim">
      <span class="grid w-16 flex-none place-items-center">
        <img :src="appLogoUrl" alt="" class="block size-[22px] object-contain" draggable="false" />
      </span>
      <span v-if="imageName" class="min-w-0 flex items-center gap-1.5 pr-3 text-[var(--kb-fg-regular)]">
        <ImageIcon :size="14" :stroke-width="1.6" class="flex-none text-kb-fg-subtle" />
        <span class="truncate">{{ imageName }}</span>
      </span>
    </div>
    <!-- 中：页面名 + 视图路径 + 复制，连成一个胶囊；没有视图路径时只有页面名、没有外框 -->
    <div
      class="box-border h-6 min-w-0 max-w-[min(58cqw,720px)] flex items-stretch overflow-hidden border rounded-[7px] border-solid transition-opacity duration-150"
      :class="[dim, viewPath ? 'border-kb-line bg-kb-surface' : 'border-transparent']"
    >
      <span
        class="flex flex-none items-center whitespace-nowrap font-600"
        :class="viewPath ? 'bg-kb-primary-soft px-2.5' : 'px-3'"
      >
        {{ pageName }}
      </span>
      <template v-if="viewPath">
        <!-- 路径从头显示，放不下时横向滚动（滚轮、拖滚动条）；要能滚、能选字，所以不是拖动区。
             滚动条是 3px 的例外：先把全局的 scrollbar-width / scrollbar-color 设回 auto，::-webkit-scrollbar 才生效 -->
        <div
          ref="pathEl"
          class="app-no-drag box-border min-w-0 flex-auto cursor-text select-text overflow-x-auto overflow-y-hidden whitespace-nowrap border-0 border-l border-solid border-kb-line px-2.5 pt-px text-[11.5px] text-[var(--kb-fg-regular)] leading-[19px] font-mono [scrollbar-color:auto] [scrollbar-width:auto] [&::-webkit-scrollbar-thumb:hover]:bg-kb-primary [&::-webkit-scrollbar-thumb]:rounded-[3px] [&::-webkit-scrollbar-thumb]:bg-[var(--kb-scrollbar-thumb)] [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar]:h-[3px]"
          :class="pathMore ? '[mask-image:linear-gradient(90deg,#000_calc(100%_-_22px),transparent)]' : ''"
          @wheel="scrollPathByWheel"
          @scroll="syncPathMore"
        >
          <span
            v-for="(token, index) in pathTokens"
            :key="index"
            :class="[token.dim ? 'text-kb-fg-subtle' : '', token.slash ? 'mx-px' : '']"
          >
            {{ token.text }}
          </span>
        </div>
        <button
          type="button"
          tabindex="-1"
          class="app-no-drag grid w-[26px] flex-none cursor-pointer place-items-center border-0 border-l border-kb-line border-solid bg-transparent p-0 outline-none transition-colors duration-100 hover:bg-kb-hover"
          :class="copied ? 'text-kb-success' : 'text-kb-fg-muted hover:text-kb-fg'"
          :title="t(copied ? 'window.viewPathCopied' : 'window.copyViewPath')"
          :aria-label="t('window.copyViewPath')"
          @mousedown.prevent
          @click="copyViewPath"
        >
          <Check v-if="copied" :size="13" :stroke-width="2" />
          <Copy v-else :size="13" :stroke-width="1.6" />
        </button>
      </template>
    </div>
    <!-- 右：窗口按钮，贴右边 -->
    <div class="app-no-drag h-full flex flex-none justify-self-end transition-opacity duration-150" :class="dim">
      <button
        type="button"
        tabindex="-1"
        :class="CONTROL"
        class="hover:bg-[rgba(0,0,0,0.1)]"
        :title="t('window.minimize')"
        :aria-label="t('window.minimize')"
        @mousedown.prevent
        @click="win.minimize()"
      >
        <Minus :size="16" :stroke-width="1.5" />
      </button>
      <button
        type="button"
        tabindex="-1"
        :class="CONTROL"
        class="hover:bg-[rgba(0,0,0,0.1)]"
        :title="t(frame.maximized ? 'window.restore' : 'window.maximize')"
        :aria-label="t(frame.maximized ? 'window.restore' : 'window.maximize')"
        @mousedown.prevent
        @click="win.toggleMaximize()"
      >
        <Copy v-if="frame.maximized" :size="14" :stroke-width="1.5" class="-scale-x-100" />
        <Square v-else :size="14" :stroke-width="1.5" />
      </button>
      <!-- 关闭走 CloseRequested，与系统关闭按钮同一条路（主界面是隐藏到托盘） -->
      <button
        type="button"
        tabindex="-1"
        :class="CONTROL"
        class="hover:bg-[rgba(232,17,35,0.9)] hover:text-white"
        :title="t('window.close')"
        :aria-label="t('window.close')"
        @mousedown.prevent
        @click="win.close()"
      >
        <X :size="16" :stroke-width="1.5" />
      </button>
    </div>
  </header>
  <!-- 无边框窗口没有系统边框，也没有阴影：未最大化时沿窗口四边画 1px 线（盖在内容之上，不占布局、不收鼠标）。
       全屏时标题栏整个不渲染，边线随之没有。挂到 body：放在 header 里会继承拖动区，整个窗口都变成可拖 -->
  <Teleport to="body">
    <div
      v-if="!frame.maximized"
      aria-hidden="true"
      class="window-border pointer-events-none fixed inset-0 z-[2000000000] box-border border border-solid border-kb-line"
    />
  </Teleport>
</template>

<script setup lang="ts">
/**
 * 主窗口自绘标题栏（无边框窗口，见 cocs/ui/COMPONENT_LIBRARY.md「窗口标题栏」）：一行拖动区。
 * 左上角 logo + 正在预览的图片名，中间页面名 + PathQL 视图路径 + 复制，右侧最小化 / 最大化 / 关闭。
 * 移动、双击最大化、右键窗口菜单由系统按拖动区处理，这里不模拟；按钮调 Tauri 的窗口 API。
 *
 * 内容读 `useWindowTitle.ts` 的三个只读值，这里不按页面分支算路径。只依赖 Tauri 窗口 API 与全局 i18n 实例，
 * 不用 pinia，也不要求宿主 app 安装了 vue-i18n：启动页（Init app）与主界面都挂它，启动页上三个值都是空的，中间只有应用名。
 */
import { computed, nextTick, onUnmounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useResizeObserver } from "@vueuse/core";
import { Check, Copy, ImageIcon, Minus, Square, X } from "@lucide/vue";
import { i18n } from "@kabegame/i18n";
import appLogoUrl from "@/assets/icon-small.png";
import { useWindowFrameState } from "@/composables/useWindowFrameState";
import { APP_NAME, windowPageName, windowPreviewName, windowViewBody } from "@/composables/useWindowTitle";
import { writeClipboardText } from "@/utils/imageLabels";
import { logger } from "@/utils/logger";
import { viewRotationPath } from "@/utils/wallpaperRotationPath";
import { TITLEBAR_HEIGHT } from "@/utils/windowFrame";
import { viewPathTokens } from "./viewPathTokens";

const win = getCurrentWindow();
const frame = useWindowFrameState();
// 启动页不安装 i18n，直接用全局 composer；locale 是响应式的
const t = (key: string) => i18n.global.t(key);

// 窗口失去焦点时内容降到 60%
const dim = computed(() => (frame.focused ? "" : "opacity-60"));

const imageName = windowPreviewName;
const pageName = computed(() => windowPageName.value || APP_NAME);
// 与「用当前视图轮播」存的是同一个函数的结果；显示与复制都是它
const viewPath = computed(() => (windowViewBody.value ? viewRotationPath(windowViewBody.value) : ""));
const pathTokens = computed(() => viewPathTokens(viewPath.value));

const pathEl = ref<HTMLElement | null>(null);
// 右端渐隐：后面还有内容时提示可以滚，滚到底后消失
const pathMore = ref(false);
function syncPathMore(): void {
  const el = pathEl.value;
  pathMore.value = !!el && el.scrollWidth - el.clientWidth - el.scrollLeft > 1;
}
// 竖向滚轮换成横向；放得下时不拦滚轮
function scrollPathByWheel(event: WheelEvent): void {
  const el = pathEl.value;
  if (!el || el.scrollWidth <= el.clientWidth) return;
  event.preventDefault();
  el.scrollLeft += Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
}
useResizeObserver(pathEl, syncPathMore);
// 路径变了从头显示
watch(viewPath, async () => {
  await nextTick();
  if (pathEl.value) pathEl.value.scrollLeft = 0;
  syncPathMore();
});

// 复制完整路径（与滚动位置无关），图标变对勾一小会儿
const COPIED_MS = 1200;
const copied = ref(false);
let copiedTimer: ReturnType<typeof setTimeout> | undefined;
async function copyViewPath(): Promise<void> {
  try {
    await writeClipboardText(viewPath.value);
  } catch (error) {
    logger.warn("复制视图路径失败", error);
    return;
  }
  copied.value = true;
  clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => {
    copied.value = false;
  }, COPIED_MS);
}
onUnmounted(() => clearTimeout(copiedTimer));

// 窗口按钮：46px 宽、占满标题栏高度（取值同 VSCode 的自绘窗口按钮）。不进 Tab 序，按下时不抢焦点（@mousedown.prevent）
const CONTROL =
  "grid h-full w-[46px] flex-none cursor-default place-items-center border-0 bg-transparent p-0 text-kb-fg outline-none " +
  "transition-colors duration-100";
</script>
