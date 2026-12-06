import { shallowRef, type ShallowRef } from "vue";
import { IS_LINUX } from "@/env";
import { WINDOW_KIND } from "@/windowKind";

/** 主窗口自绘标题栏的高度（px）。与 Rust `startup.rs` 的 `MAIN_TITLEBAR_HEIGHT` 一致。 */
export const TITLEBAR_HEIGHT = 36;

/**
 * 主窗口圆角的半径（px）。圆角本身由 CEF 的窗口框架裁出来，取 Chromium 自己的客户端装饰窗口的半径
 * （`LayoutProvider` 的 `Emphasis::kHigh`，见 CEF 补丁 15）；页面画的窗口边线按同一个值弯。
 */
export const WINDOW_CORNER_RADIUS = 8;

/**
 * 主窗口在这些平台上是无边框的、标题栏由应用页自己画（Rust 侧 `startup.rs` 是同一组 `cfg`）。
 * 其余平台与窗口仍是系统标题栏。
 */
export const HAS_CUSTOM_TITLEBAR = WINDOW_KIND === "main" && IS_LINUX;

const currentHeight = shallowRef(0);

/** 当前标题栏占掉的高度（px）：没有标题栏或全屏时为 0。脚本里按视口定位的东西（弹层的碰撞边距等）读它。 */
export const titlebarHeight: Readonly<ShallowRef<number>> = currentHeight;

/**
 * 样式读 `<html>` 上的 `--kb-titlebar-h`（UnoCSS 的 `top-app` / `inset-app`），没有标题栏时不写（取默认 0）。
 * 挂载启动页前调一次；主界面跟着全屏状态重设（全屏不画标题栏）。
 */
export function applyTitlebarVars(fullscreen = false): void {
  if (!HAS_CUSTOM_TITLEBAR) return;
  const height = fullscreen ? 0 : TITLEBAR_HEIGHT;
  currentHeight.value = height;
  document.documentElement.style.setProperty("--kb-titlebar-h", `${height}px`);
}

/** 系统画的窗口按钮在标题栏两端各占掉的宽度（px）。 */
export interface WindowControlInsets {
  left: number;
  right: number;
}

/**
 * 由标题栏可用区域算窗口按钮占掉的宽度。`titlebarArea` 是 `navigator.windowControlsOverlay.getTitlebarAreaRect()`
 * 的结果（视口坐标里按钮没占的那一段），`viewportWidth` 是视口宽度；区域是空的（没有原生按钮）时两边都是 0。
 * 按钮在哪一边由桌面的设置定（GNOME / KDE 的按钮布局），左边不为 0 就是按钮在左边。
 */
export function windowControlInsets(
  titlebarArea: { x: number; width: number } | null | undefined,
  viewportWidth: number,
): WindowControlInsets {
  if (!titlebarArea || !(titlebarArea.width > 0)) return { left: 0, right: 0 };
  return {
    left: Math.max(0, Math.round(titlebarArea.x)),
    right: Math.max(0, Math.round(viewportWidth - titlebarArea.x - titlebarArea.width)),
  };
}

/**
 * 把任意 CSS 颜色（计算样式给的可能是 `color(srgb …)`）换成 `#rrggbb`，透明度丢掉；画布不可用或颜色认不出时返回空串。
 * 给 `<meta name="theme-color">` 用：那里要一个各处都认的写法。
 */
export function cssColorToHex(color: string): string {
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return "";
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
    // 全透明：这个颜色没画上去（认不出，或本来就是 transparent）
    if (a === 0) return "";
    return `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
  } catch {
    return "";
  }
}
