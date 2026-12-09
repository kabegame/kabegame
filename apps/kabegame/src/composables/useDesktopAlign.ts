/**
 * 开发期的「对齐到桌面」（只在 dev 构建里有入口）：把预览里的壁纸画布缩放 + 平移到与桌面壁纸完全重合，
 * 窗口于是成了一块取景框——透过它看到的 Kabegame 画面和背后 Wallpaper Engine 的桌面画面接得上，可以直接比对两边渲染。
 * 窗口的位置与大小一概不动，只动 Panzoom。再点一次还原到对齐前的缩放与平移。
 *
 * 换算规则与单位（CEF 下窗口几何的单位很乱）见 `components/wallpaper/desktopAlign.ts` 的文件注释。
 */
import { ref } from "vue";
import type { PanzoomObject } from "@panzoom/panzoom";
import { currentMonitor } from "@tauri-apps/api/window";
import { toast } from "@/components/ui/toast";
import { logger } from "@/utils/logger";
import {
  alignError,
  aspectMismatch,
  centerOffset,
  coverRatio,
  monitorRectInViewport,
  viewportOriginFromEvent,
  viewportOriginFromMetrics,
} from "@/components/wallpaper/desktopAlign";

/** 对齐期间放宽的缩放上限：窗口越小、画布基准越小，盖住整块屏幕要的倍率越大，产品上限（10）不够用。 */
const ALIGN_MAX_SCALE = 200;
/** 迭代轮数：一轮里先按量到的矩形改倍率、再把中心移过去；两轮基本收敛，留第三轮兜底。 */
const ALIGN_PASSES = 3;
/** 残差到这个像素数以内就算对齐（CSS 像素）。 */
const ALIGN_TOLERANCE = 0.5;
/** 宽高比差超过这个相对值就提醒：画布与屏幕比例不同，两边画面本来就不一样，对不严。 */
const ASPECT_TOLERANCE = 0.01;

/**
 * Panzoom 把 transform 写进样式这一步排在 `requestAnimationFrame` 里（内部的 scale / pan 值倒是同步就更新了），
 * 所以每改一次都要等一帧，下一次量到的显示矩形才是新的——不等的话每轮量到同一个旧矩形，倍率会被连乘上去。
 */
function nextFrame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}

export interface UseDesktopAlignOptions {
  /** 壁纸画布元素（显示矩形在它身上量，含 Panzoom 变换）。 */
  getCanvas: () => HTMLElement | null;
  /** 预览用的 Panzoom 实例。 */
  getPanzoom: () => PanzoomObject | null;
}

export function useDesktopAlign(options: UseDesktopAlignOptions) {
  /** 当前是不是对齐状态（再点一次还原）。 */
  const aligned = ref(false);
  let saved: { scale: number; x: number; y: number; maxScale: number } | null = null;

  const align = async (event?: MouseEvent | null) => {
    const panzoom = options.getPanzoom();
    const canvas = options.getCanvas();
    if (!panzoom || !canvas) return;

    const monitor = await currentMonitor().catch((error) => {
      logger.warn("[desktopAlign] 读显示器失败:", error);
      return null;
    });
    if (!monitor) {
      toast.error("对齐到桌面：读不到显示器信息");
      return;
    }

    // 视口原点优先用点击事件算（精确到像素），没有事件时按窗口外框推算
    const origin = viewportOriginFromEvent(event) ?? viewportOriginFromMetrics(window);
    const target = monitorRectInViewport(monitor, origin);

    const current = panzoom.getPan();
    saved = {
      scale: panzoom.getScale(),
      x: current.x,
      y: current.y,
      maxScale: Number(panzoom.getOptions().maxScale ?? 10),
    };
    panzoom.setOptions({ maxScale: ALIGN_MAX_SCALE });

    for (let pass = 0; pass < ALIGN_PASSES; pass += 1) {
      const ratio = coverRatio(canvas.getBoundingClientRect(), target);
      if (Math.abs(ratio - 1) > 1e-4) {
        panzoom.zoom(panzoom.getScale() * ratio, { animate: false });
        await nextFrame();
      }
      // 缩放以元素中心为原点，画布会跟着挪，位移要在缩放之后重新量
      const offset = centerOffset(canvas.getBoundingClientRect(), target);
      const scale = panzoom.getScale();
      if (Math.hypot(offset.x, offset.y) > ALIGN_TOLERANCE / 2) {
        // pan 的单位是 scale 之内的 translate，屏幕位移要先除以倍率；force 跳过「没放大就不让平移」
        panzoom.pan(offset.x / scale, offset.y / scale, { animate: false, relative: true, force: true });
        await nextFrame();
      }
      if (alignError(canvas.getBoundingClientRect(), target) <= ALIGN_TOLERANCE) break;
    }

    aligned.value = true;

    const finalRect = canvas.getBoundingClientRect();
    const error = alignError(finalRect, target);
    const mismatch = aspectMismatch(finalRect, target);
    logger.info(
      `[desktopAlign] 对齐到 ${monitor.name ?? "显示器"}：倍率 ${panzoom.getScale().toFixed(3)}，` +
        `残差 ${error.toFixed(2)}px，宽高比差 ${(mismatch * 100).toFixed(2)}%`,
    );
    if (error > ALIGN_TOLERANCE) {
      // Panzoom 的 contain: "outside" 不让画布离开视口：窗口有一部分在屏幕外时就挪不到位
      toast.warning(`对齐差 ${error.toFixed(1)}px：把窗口整个放进这块屏幕里再试`);
    }
    if (mismatch > ASPECT_TOLERANCE) {
      toast.warning(`壁纸与屏幕的宽高比差 ${(mismatch * 100).toFixed(1)}%，只有中间一块能对上`);
    }
  };

  /** 还原到对齐前的缩放与平移；没对齐过就什么都不做。 */
  const restore = () => {
    const panzoom = options.getPanzoom();
    aligned.value = false;
    const state = saved;
    saved = null;
    if (!panzoom || !state) return;
    panzoom.setOptions({ maxScale: state.maxScale });
    panzoom.zoom(state.scale, { animate: false });
    panzoom.pan(state.x, state.y, { animate: false, force: true });
  };

  const toggle = async (event?: MouseEvent | null) => {
    if (aligned.value) restore();
    else await align(event);
  };

  /** 换图、关预览时清掉状态（画面已经被重置，没有可还原的了）。 */
  const clear = () => {
    aligned.value = false;
    saved = null;
  };

  return { aligned, toggle, clear };
}
