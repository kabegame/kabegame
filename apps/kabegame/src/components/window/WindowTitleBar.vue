<template>
  <!-- 整行是拖动区；按钮组声明 no-drag（app-region 会继承，按钮组必须显式写）。
       标题栏在应用之外：层级高于所有浮层，浮层也都从它的下沿开始（inset-app），模态期间不变暗。
       pointer-events-auto：Reka 的模态层打开时给 <body> 设 pointer-events: none，层外的元素要自己写 auto 才点得到。
       data-kb-persistent：点它不算「点了层外面」（layer.ts 的 keepOpenOnToast），点窗口按钮时不关对话框 -->
  <header
    data-kb-persistent
    class="window-titlebar app-drag pointer-events-auto relative z-[2000000000] box-border flex flex-none select-none items-center border-0 border-b border-solid border-kb-line bg-kb-bg-titlebar text-kb-fg"
    :style="{ height: `${TITLEBAR_HEIGHT}px` }"
  >
    <!-- 与右侧按钮组等宽：标题相对整个窗口居中 -->
    <div class="w-[138px] flex-none" aria-hidden="true" />
    <div
      class="min-w-0 flex-1 truncate px-3 text-center text-xs text-kb-fg-muted transition-opacity duration-150"
      :class="frame.focused ? '' : 'opacity-60'"
    >
      {{ title }}
    </div>
    <div
      class="app-no-drag flex h-full flex-none transition-opacity duration-150"
      :class="frame.focused ? '' : 'opacity-60'"
    >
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
 * 主窗口自绘标题栏（无边框窗口，见 cocs/ui/COMPONENT_LIBRARY.md「窗口标题栏」）：一行拖动区 + 右侧最小化 / 最大化 / 关闭。
 * 移动、双击最大化、右键窗口菜单由系统按拖动区处理，这里不模拟；按钮调 Tauri 的窗口 API。
 *
 * 只依赖 Tauri 窗口 API 与全局 i18n 实例，不用 pinia，也不要求宿主 app 安装了 vue-i18n：启动页（Init app）与主界面都挂它。
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "@lucide/vue";
import { i18n } from "@kabegame/i18n";
import { useWindowFrameState } from "@/composables/useWindowFrameState";
import { TITLEBAR_HEIGHT } from "@/utils/windowFrame";

defineProps<{ title: string }>();

const win = getCurrentWindow();
const frame = useWindowFrameState();
// 启动页不安装 i18n，直接用全局 composer；locale 是响应式的
const t = (key: string) => i18n.global.t(key);

// 窗口按钮：46px 宽、占满标题栏高度（取值同 VSCode 的自绘窗口按钮）。不进 Tab 序，按下时不抢焦点（@mousedown.prevent）
const CONTROL =
  "grid h-full w-[46px] flex-none cursor-default place-items-center border-0 bg-transparent p-0 text-kb-fg outline-none " +
  "transition-colors duration-100";
</script>
