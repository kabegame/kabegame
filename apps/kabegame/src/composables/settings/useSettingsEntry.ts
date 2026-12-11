import { shallowRef, watch } from "vue";

/**
 * 打开设置的全局入口（写法同 `useWallpaperTargetPicker`）：模块级的请求 + `App.vue` 里唯一的宿主，任何组件都能调，
 * 不用逐层 emit。设置是弹窗还是路由页由宿主决定。
 *
 * 不引路由与 store：`ImageContent` 会用到它，而 `ImageContent` 也跑在壁纸窗口里（那里没有宿主，请求没人接）。
 */
export interface SettingsRequest {
  /** 打开后定位到的设置项（`settingAnchors.ts` 的锚点）；不给就停在上次的分区 */
  focus?: string;
}

const request = shallowRef<SettingsRequest | null>(null);

export function openSettings(options: SettingsRequest = {}): void {
  // 每次都是新对象：连着两次同样的请求也要各触发一次
  request.value = { ...options };
}

/** `App.vue` 用：接住打开设置的请求。 */
export function useSettingsRequests(handler: (request: SettingsRequest) => void): void {
  watch(request, (value) => {
    if (value) handler(value);
  });
}
