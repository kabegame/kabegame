//! dev 命令 `sceneHost.mount` / `sceneHost.unmount`：开发工具在主窗口挂一个屏外的场景宿主 iframe（`host_open`），
//! 用来渲染场景帧、算画面哈希，不碰用户正在看的预览。

import type { SceneHostMount } from "@kabegame/dev-mcp-bridge";
import { invoke } from "@/api/rpc";
import { WEB_SANDBOX } from "@/components/wallpaper/webSandbox";
import { isWpeSceneStyleRequest, WPE_SCENE_SETTINGS } from "@/components/wallpaper/wpeSceneStyle";
import { fullStateMessage, type WpeWebState } from "@/components/wallpaper/wpeWebState";
import { useSettingsStore } from "@/stores/settings";

export async function mountSceneHost({ elementId, scene, instance }: SceneHostMount): Promise<void> {
  const url = new URL(await invoke<string>("get_wpe_scene_host_url"));
  url.searchParams.set("kbScene", scene);
  url.searchParams.set("kbInstance", instance);
  const frame = document.createElement("iframe");
  frame.id = elementId;
  frame.setAttribute("sandbox", WEB_SANDBOX);
  frame.style.cssText = "position:fixed;left:-20000px;top:0;width:1920px;height:1080px;border:0;pointer-events:none";
  frame.src = url.href;

  const settings = useSettingsStore();
  let statePushed = false;
  // 这个 iframe 没有 WpeSceneView 替它回话，照桌面那样回：
  // - 属性：宿主等到第一包才加载。启动时发来的这条请求说明文档已就绪，推一次整份；之后不跟库里的变化，要新值就重开
  // - 场景设置：取全局「壁纸设置」，`follow` 原样交给宿主解析
  const onMessage = (event: MessageEvent) => {
    if (!frame.isConnected) return window.removeEventListener("message", onMessage);
    if (event.source !== frame.contentWindow || !isWpeSceneStyleRequest(event.data)) return;
    if (!statePushed) {
      statePushed = true;
      void invoke<WpeWebState | null>("wpe_web_get_state", { imageId: scene })
        .then((state) => state && frame.contentWindow?.postMessage(fullStateMessage(state), "*"))
        .catch(() => {});
    }
    const { wpeScenePostprocess, wpeSceneReflection, wpeSceneShadows, wpeSceneVolumetrics } = settings.values;
    frame.contentWindow?.postMessage(
      {
        type: WPE_SCENE_SETTINGS,
        postprocess: wpeScenePostprocess ?? "follow",
        reflection: wpeSceneReflection ?? "follow",
        shadows: wpeSceneShadows ?? "follow",
        volumetrics: wpeSceneVolumetrics ?? "follow",
      },
      "*",
    );
  };
  window.addEventListener("message", onMessage);
  document.body.append(frame);
}

export function unmountSceneHost({ elementId }: Pick<SceneHostMount, "elementId">): void {
  document.getElementById(elementId)?.remove();
}
