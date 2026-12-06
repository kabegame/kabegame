import { reactive, readonly } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { HAS_CUSTOM_TITLEBAR } from "@/utils/windowFrame";
import { logger } from "@/utils/logger";

export interface WindowFrameState {
  maximized: boolean;
  fullscreen: boolean;
  /** 窗口是否激活（有焦点） */
  focused: boolean;
}

const state = reactive<WindowFrameState>({ maximized: false, fullscreen: false, focused: true });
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
        const [maximized, fullscreen] = await Promise.all([win.isMaximized(), win.isFullscreen()]);
        state.maximized = maximized;
        state.fullscreen = fullscreen;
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
  void refresh();
  void win
    .isFocused()
    .then((focused) => {
      state.focused = focused;
    })
    .catch(() => {});
}

/**
 * 主窗口的最大化 / 全屏 / 激活态，供自绘标题栏与窗口边线用。全窗口一份，第一次调用时开始监听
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
