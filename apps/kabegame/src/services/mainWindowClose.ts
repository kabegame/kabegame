//! 没有托盘时关闭主窗口：问用户要不要退出。
//!
//! 有托盘的桌面（Windows、macOS、KDE 等）关闭主窗口只隐藏，应用留在托盘里，不会走到这里。没有托盘的桌面（Linux 原版 GNOME 等）
//! 隐藏了就再也找不到退出的地方，所以后端（`tray::main_window_close_action`）不隐藏，而是给主窗口发
//! `main-window-close-requested`，由这里弹对话框：「退出」退出应用；「在后台运行」照有托盘时那样隐藏，壁纸照常工作，
//! 从应用列表再打开 Kabegame 就回到窗口；关掉对话框（Esc / ×）什么都不做，窗口留着。
//! 还在启动页时后端直接退出（启动页没有对话框），也不会走到这里。

import { invoke, listen, type UnlistenFn } from "@/api/rpc";
import { i18n } from "@kabegame/i18n";
import { messageBox } from "@/components/ui/messageBox";
import { IS_ANDROID, IS_WEB } from "@/env";
import { logger } from "@/utils/logger";

/** 与后端 `tray::MAIN_WINDOW_CLOSE_REQUESTED_EVENT` 一致 */
export const MAIN_WINDOW_CLOSE_REQUESTED_EVENT = "main-window-close-requested";

let unlisten: UnlistenFn | null = null;
/** 对话框开着时再点关闭，不再弹第二个 */
let asking = false;

/** 问要不要退出，按用户的选择退出、隐藏到后台，或者什么都不做 */
export async function askToQuit(): Promise<void> {
  if (asking) return;
  asking = true;
  const t = i18n.global.t;
  let choice: "quit" | "background" | "stay";
  try {
    await messageBox.confirm(t("window.noTrayCloseMessage"), t("window.noTrayCloseTitle"), {
      confirmButtonText: t("window.noTrayQuit"),
      cancelButtonText: t("window.noTrayBackground"),
      distinguishCancelAndClose: true,
      type: "warning",
    });
    choice = "quit";
  } catch (action) {
    choice = action === "cancel" ? "background" : "stay";
  } finally {
    asking = false;
  }
  if (choice === "quit") {
    await invoke("exit_app").catch((error) => logger.warn(`退出应用失败: ${error}`));
  } else if (choice === "background") {
    await invoke("hide_main_window_to_background").catch((error) => logger.warn(`隐藏主窗口失败: ${error}`));
  }
}

export async function init(): Promise<void> {
  if (IS_ANDROID || IS_WEB || unlisten) return;
  try {
    unlisten = await listen(MAIN_WINDOW_CLOSE_REQUESTED_EVENT, () => void askToQuit());
  } catch (error) {
    logger.warn(`监听主窗口关闭请求失败: ${error}`);
  }
}

export function dispose(): void {
  unlisten?.();
  unlisten = null;
}
