import { reactive, readonly } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { IS_MACOS } from "@/env";
import { HAS_CUSTOM_TITLEBAR, MAC_TRAFFIC_LIGHTS_WIDTH, windowControlInsets } from "@/utils/windowFrame";
import { logger } from "@/utils/logger";

export interface WindowFrameState {
  maximized: boolean;
  fullscreen: boolean;
  /** 窗口是否激活（有焦点） */
  focused: boolean;
  /**
   * 窗口此刻有没有圆角（和阴影）。Linux 上圆角由 CEF 的窗口框架裁出来（CEF 补丁 15），页面只需要让自己画的
   * 窗口边线跟着弯。最大化、全屏、平铺（贴边半屏）以及没有混成器时没有圆角。macOS 的圆角是系统的，恒为假。
   */
  rounded: boolean;
  /**
   * 窗口按钮（最小化 / 最大化 / 关闭）是不是系统画的。Linux 上 CEF 的窗口框架把自己的按钮叠在标题栏上面（CEF 补丁 15），
   * 并把按钮没占的那一段经 Window Controls Overlay 接口告诉页面；见到过一次就一直为真，页面不再画自己的按钮。
   * 没有这套的运行环境（旧的 libcef）保持假，页面照旧自己画。macOS 恒为真：系统的红绿灯在左端。
   */
  nativeControls: boolean;
  /** 原生窗口按钮此刻在标题栏左端、右端各占掉的宽度（px）；没有原生按钮、全屏时都是 0。 */
  controlsLeft: number;
  controlsRight: number;
}

const state = reactive<WindowFrameState>({
  maximized: false,
  fullscreen: false,
  focused: true,
  rounded: false,
  nativeControls: false,
  controlsLeft: 0,
  controlsRight: 0,
});

/** Window Controls Overlay：Chromium 给「按钮叠在页面标题栏上」的窗口用的标准接口，类型库里还没有。 */
interface WindowControlsOverlay extends EventTarget {
  readonly visible: boolean;
  getTitlebarAreaRect(): DOMRect;
}

function readNativeControls(): void {
  if (IS_MACOS) {
    // 红绿灯：系统画、在左端，不经 Window Controls Overlay 报位置；全屏时系统把它收进顶部滑出的那条里
    state.nativeControls = true;
    state.controlsLeft = state.fullscreen ? 0 : MAC_TRAFFIC_LIGHTS_WIDTH;
    state.controlsRight = 0;
    return;
  }
  const overlay = (navigator as Navigator & { windowControlsOverlay?: WindowControlsOverlay }).windowControlsOverlay;
  const visible = !!overlay?.visible;
  const insets = windowControlInsets(visible ? overlay.getTitlebarAreaRect() : null, window.innerWidth);
  if (visible) state.nativeControls = true;
  state.controlsLeft = insets.left;
  state.controlsRight = insets.right;
}
let started = false;

function start(): void {
  const win = getCurrentWindow();
  let reading = false;
  let stale = false;
  // 拖边缩放时 Resized 很密：同一时刻只有一个读取在途，期间来的事件合并成结束后的一次重读。
  const refresh = async () => {
    if (reading) {
      stale = true;
      return;
    }
    reading = true;
    try {
      do {
        stale = false;
        const [maximized, fullscreen, inner, outer] = await Promise.all([
          win.isMaximized(),
          win.isFullscreen(),
          win.innerSize(),
          win.outerSize(),
        ]);
        state.maximized = maximized;
        state.fullscreen = fullscreen;
        // 有圆角时窗口外面带一圈阴影边距，算在 outerSize 里；没有圆角时两者相等。平铺只能这样认。
        state.rounded = outer.width > inner.width && outer.height > inner.height;
        readNativeControls();
      } while (stale);
    } catch (error) {
      logger.warn("读取窗口状态失败", error);
    } finally {
      reading = false;
    }
  };
  void win.onResized(() => void refresh()).catch((error) => logger.warn("监听窗口尺寸失败", error));
  void win
    .onFocusChanged(({ payload }) => {
      state.focused = payload;
    })
    .catch((error) => logger.warn("监听窗口焦点失败", error));
  // 按钮的位置或数量变了（桌面改了按钮布局、进出全屏）会发这个事件
  (navigator as Navigator & { windowControlsOverlay?: WindowControlsOverlay }).windowControlsOverlay?.addEventListener(
    "geometrychange",
    readNativeControls,
  );
  readNativeControls();
  void refresh();
  void win
    .isFocused()
    .then((focused) => {
      state.focused = focused;
    })
    .catch(() => {});
}

/**
 * 主窗口的最大化 / 全屏 / 激活态 / 有没有圆角 / 原生窗口按钮的占位，供自绘标题栏与窗口边线用。全窗口一份，第一次调用时开始监听
 * （窗口的 Resized / Focused 事件），之后一直跟随；启动页与主界面先后挂载，读到的是同一份。
 * 没有自绘标题栏的平台与窗口不监听，保持初值。
 */
export function useWindowFrameState(): Readonly<WindowFrameState> {
  if (HAS_CUSTOM_TITLEBAR && !started) {
    started = true;
    start();
  }
  return readonly(state);
}
