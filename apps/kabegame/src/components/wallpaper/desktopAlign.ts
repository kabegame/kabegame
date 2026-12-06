/**
 * 开发期的「对齐到桌面」：把预览里的壁纸画布缩放 + 平移到和桌面壁纸完全重合的位置，
 * 窗口就成了一块取景框——透过它看到的 Kabegame 画面与背后 Wallpaper Engine 的桌面画面接得上，
 * 用来逐像素比对两边渲染是否一致。窗口自己的位置与大小不动。
 *
 * 做法：画布的显示矩形（含 Panzoom 变换）要等于目标显示器在页面视口坐标系里的矩形。
 * 等比 cover（取两轴较大的倍率）并居中，和 WPE 默认的铺满（fill）一致：画布比例与屏幕不同时溢出的部分被屏幕边缘裁掉。
 *
 * 单位说明（CEF 下混得厉害，这里统一用 CSS 像素）：
 * - `MouseEvent.screenX/clientX` 与 `window.screenX`、`outerWidth` 都是 CSS 像素；
 * - Tauri 的 `currentMonitor()` 来自 tao，`position` / `size` 是**物理**像素，除以 `scaleFactor` 才是 CSS 像素；
 * - CEF runtime 的 `innerPosition()` / `innerSize()` 虽然标着 Physical，实际给的是窗口**外框**的 DIP，
 *   既不是内容区也不是物理像素，所以这里不用它们定位视口。
 */

export interface AlignRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface AlignPoint {
  x: number;
  y: number;
}

/** `currentMonitor()` 的返回里本模块用到的部分。 */
export interface AlignMonitor {
  position: { x: number; y: number };
  size: { width: number; height: number };
  scaleFactor: number;
}

/** 推算视口原点要用到的窗口尺寸读数（都是 CSS 像素）。 */
export interface WindowMetrics {
  screenX: number;
  screenY: number;
  outerWidth: number;
  innerWidth: number;
  outerHeight: number;
  innerHeight: number;
}

/**
 * 视口（内容区）左上角在屏幕上的位置，由一次真实鼠标事件精确给出：
 * `screenX`（屏幕坐标）与 `clientX`（视口坐标）之差就是视口原点，不受标题栏、边框、DPI 影响。
 * 合成事件可能没填 screen 坐标（两者相等且都为 0），这时返回 null 让调用方退回 {@link viewportOriginFromMetrics}。
 */
export function viewportOriginFromEvent(event: MouseEvent | null | undefined): AlignPoint | null {
  if (!event) return null;
  const { screenX, screenY, clientX, clientY } = event;
  if (![screenX, screenY, clientX, clientY].every((value) => Number.isFinite(value))) return null;
  if (screenX === 0 && screenY === 0 && clientX === 0 && clientY === 0) return null;
  return { x: screenX - clientX, y: screenY - clientY };
}

/**
 * 没有鼠标事件时的退路：`window.screenX/screenY` 是窗口**外框**左上，按 outer 与 inner 的尺寸差补上边框与标题栏，
 * 左右下三边假定同宽。实测（Windows 11、DPR 1.5）与鼠标事件的结果差 0.5 px 以内。
 */
export function viewportOriginFromMetrics(metrics: WindowMetrics): AlignPoint {
  const border = Math.max(0, (metrics.outerWidth - metrics.innerWidth) / 2);
  const titleBar = Math.max(0, metrics.outerHeight - metrics.innerHeight - border);
  return { x: metrics.screenX + border, y: metrics.screenY + titleBar };
}

/** 显示器矩形换算到页面视口坐标系（CSS 像素）；窗口在屏幕内时 x / y 为负。 */
export function monitorRectInViewport(monitor: AlignMonitor, viewportOrigin: AlignPoint): AlignRect {
  const scale = monitor.scaleFactor > 0 ? monitor.scaleFactor : 1;
  return {
    x: monitor.position.x / scale - viewportOrigin.x,
    y: monitor.position.y / scale - viewportOrigin.y,
    width: monitor.size.width / scale,
    height: monitor.size.height / scale,
  };
}

/**
 * 让 `canvas` 盖住 `target` 所需的等比倍率（cover：两轴取大的）。画布量成 0 时返回 1。
 */
export function coverRatio(canvas: AlignRect, target: AlignRect): number {
  if (!(canvas.width > 0) || !(canvas.height > 0)) return 1;
  const ratio = Math.max(target.width / canvas.width, target.height / canvas.height);
  return Number.isFinite(ratio) && ratio > 0 ? ratio : 1;
}

/** 把 `canvas` 的中心移到 `target` 中心所需的位移（CSS 像素）。 */
export function centerOffset(canvas: AlignRect, target: AlignRect): AlignPoint {
  return {
    x: target.x + target.width / 2 - (canvas.x + canvas.width / 2),
    y: target.y + target.height / 2 - (canvas.y + canvas.height / 2),
  };
}

/**
 * 对齐后的残差（CSS 像素）：四条边里偏得最多的那条。一轮一轮迭代到它足够小为止。
 * cover 时溢出的那一轴本来就对不上边，所以只比中心与覆盖量：按中心差与尺寸差的一半取大。
 */
export function alignError(canvas: AlignRect, target: AlignRect): number {
  const offset = centerOffset(canvas, target);
  const shortfallX = Math.max(0, target.width - canvas.width);
  const shortfallY = Math.max(0, target.height - canvas.height);
  return Math.max(Math.abs(offset.x), Math.abs(offset.y), shortfallX / 2, shortfallY / 2);
}

/** 画布与屏幕的宽高比差（相对值）。超过一点就说明两边画面本来就不一样，对齐只能让中间那块接上。 */
export function aspectMismatch(canvas: AlignRect, target: AlignRect): number {
  if (!(canvas.width > 0) || !(canvas.height > 0) || !(target.width > 0) || !(target.height > 0)) return 0;
  const canvasAspect = canvas.width / canvas.height;
  const targetAspect = target.width / target.height;
  return Math.abs(canvasAspect - targetAspect) / targetAspect;
}
