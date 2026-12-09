import { defineStore } from "pinia";
import { ref } from "vue";
import { APP_VERSION, IS_ANDROID, IS_WEB } from "@/env";
import { invoke, listen } from "@/api/rpc";
import { useSuper } from "@/composables/useSuper";
import { logger } from "@/utils/logger";

/** 后端托盘可用性变化（`tray::TRAY_AVAILABLE_CHANGE_EVENT`）：托盘服务后来才出现、或托盘没建成 */
export const TRAY_AVAILABLE_CHANGE_EVENT = "tray-available-change";

/**
 * 主进程 / 壳层侧应用级状态（可在此扩展更多字段）。
 * `version`：Vite 编译期由 `apps/kabegame/.env` (`VITE_APP_VERSION`) 注入。
 * `isSuper` / `setSuper`：web 模式 super 权限，URL `?super=1` 为唯一真源；
 * 非 web 平台 isSuper 恒为 true、setSuper 为 no-op。
 * `trayAvailable`：这台桌面有没有地方显示托盘（后端 `get_tray_available`，随 `tray-available-change` 更新）。
 * Linux 原版 GNOME 等没有：后端不建托盘，关闭主窗口时由 `services/mainWindowClose.ts` 问要不要退出。
 */
export const useApp = defineStore("app", () => {
  const version = ref<string | null>(APP_VERSION);
  const { isSuper, setSuper } = useSuper();
  /** Android / Web 没有托盘；桌面读到之前按有托盘处理（Windows / macOS 与多数 Linux 桌面都有） */
  const trayAvailable = ref(!IS_ANDROID && !IS_WEB);

  if (!IS_ANDROID && !IS_WEB) {
    void (async () => {
      // 先监听再读：两者之间的变化不会丢；读到之前已经收到变化时，读到的可能是旧值，不用它
      let changed = false;
      try {
        await listen<{ available?: unknown }>(TRAY_AVAILABLE_CHANGE_EVENT, (event) => {
          if (typeof event.payload?.available !== "boolean") return;
          changed = true;
          trayAvailable.value = event.payload.available;
        });
        const available = await invoke<boolean>("get_tray_available");
        if (!changed && typeof available === "boolean") trayAvailable.value = available;
      } catch (error) {
        logger.warn(`读取托盘可用性失败: ${error}`);
      }
    })();
  }

  return { version, isSuper, setSuper, trayAvailable };
});
