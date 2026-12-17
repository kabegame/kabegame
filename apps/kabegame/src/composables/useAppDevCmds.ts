import { onScopeDispose } from "vue";
import { invoke, listenDevCmd } from "@/api/rpc";
import { mountSceneHost, unmountSceneHost } from "@/services/devSceneHost";
import { readSettings, writeSettings } from "@/services/devSettings";

/** 主窗口的 dev 命令（`App.vue` 用；图片预览那几条在 `ImageGrid.vue`）。机制见 `api/devCmd.ts`。 */
export function useAppDevCmds(): void {
  const stops = [
    listenDevCmd("app.invoke", ({ command, args }) => invoke(command, args)),
    listenDevCmd("app.state", () => ({
      url: location.href,
      route: location.pathname + location.search,
      loadedAt: performance.timeOrigin,
      readyState: document.readyState,
      visibilityState: document.visibilityState,
      hasFocus: document.hasFocus(),
    })),
    listenDevCmd("settings.get", ({ keys }) => readSettings(keys)),
    listenDevCmd("settings.set", ({ values }) => writeSettings(values)),
    listenDevCmd("sceneHost.mount", mountSceneHost),
    listenDevCmd("sceneHost.unmount", unmountSceneHost),
  ];
  onScopeDispose(() => stops.forEach((stop) => stop()));
}
