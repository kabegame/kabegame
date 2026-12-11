import { nextTick, onBeforeUnmount, onMounted, watch, type Ref } from "vue";
import { isSettingAnchor, SETTING_ANCHORS, type SettingAnchor } from "./settingAnchors";

/** 高亮的总时长。和滚动同时开始，从顶滚到底要 1 秒左右，所以前 {@link HIGHLIGHT_HOLD} 保持不变、停稳之后还看得到，再淡出。 */
const HIGHLIGHT_MS = 3000;
const HIGHLIGHT_HOLD = 0.6;

const nextFrame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

/** 等包着 `element` 的层播完正在播的动画（设置弹窗弹出时带缩放，期间量到的位置是缩过的，滚动会停早）。 */
async function ancestorsSettled(element: HTMLElement) {
  const animations = (document.getAnimations?.() ?? []).filter((animation) =>
    (animation.effect as KeyframeEffect | null)?.target?.contains(element),
  );
  await Promise.allSettled(animations.map((animation) => animation.finished));
}

/**
 * 设置页按 `focus` 参数定位：切到那一项所在的分区，滚到面板中间，整行高亮一下再淡出。
 * 两种形态共用：桌面弹窗由 `SettingsDialog` 传参，路由页由 `/settings?focus=…` 映射成同一个参数。
 */
export function useSettingFocus(options: {
  /** 要定位的锚点；不认识的不理 */
  focus: () => string | undefined;
  /** 设置页的根元素，只在里面找 */
  root: Ref<HTMLElement | null>;
  /** 切到分区 */
  reveal: (tab: (typeof SETTING_ANCHORS)[SettingAnchor]) => void;
  /** 定位完（含没找到那一行），路由页据此去掉地址里的参数 */
  done?: () => void;
}): void {
  /** 又来一次定位，或已卸载：旧的那次放弃 */
  let generation = 0;

  async function run(anchor: string | undefined) {
    if (!isSettingAnchor(anchor)) return;
    const id = ++generation;
    options.reveal(SETTING_ANCHORS[anchor]);
    await nextTick();
    // 分区刚显示出来时，显示器布局图要等量到宽度才撑开高度（ResizeObserver，在这一帧的布局之后），会把下面的行往下推：
    // 隔一帧再算滚动位置
    await nextFrame();
    await nextFrame();
    if (options.root.value) await ancestorsSettled(options.root.value);
    if (id !== generation) return;
    const row = options.root.value?.querySelector<HTMLElement>(`[data-setting-anchor="${anchor}"]`);
    if (row) {
      const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      row.scrollIntoView({ block: "center", behavior: reduced ? "auto" : "smooth" });
      highlight(row);
    }
    options.done?.();
  }

  onMounted(() => void run(options.focus()));
  watch(options.focus, (anchor) => void run(anchor));
  onBeforeUnmount(() => {
    generation++;
  });
}

/** 用 Web Animations 而不是加类：播完不留状态，分区切走再切回（`v-show`）也不会重播。 */
function highlight(row: HTMLElement) {
  const lit = {
    backgroundColor: "var(--kb-primary-soft)",
    // 行本身左右没有内边距，用同色的扩散阴影把底色撑开一圈
    boxShadow: "0 0 0 8px var(--kb-primary-soft)",
    borderRadius: "var(--kb-radius-sm)",
  };
  row.animate(
    [
      { ...lit, offset: 0 },
      { ...lit, offset: HIGHLIGHT_HOLD },
      { ...lit, backgroundColor: "transparent", boxShadow: "0 0 0 8px transparent", offset: 1 },
    ],
    { duration: HIGHLIGHT_MS },
  );
}
