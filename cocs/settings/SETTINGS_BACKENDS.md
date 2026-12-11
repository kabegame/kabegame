# 前端设置后端抽象

## 主题

`apps/kabegame/src/stores/settings.ts` 统一管理前端设置状态。每个设置 key 的后端由
`settingsDescriptors.ts` 描述，调用方只通过 `useSettingKeyState(key)` 读写。

## 后端类型

- `tauri`：通过 `get_settings` 批量读取，通过 descriptor 中的 setter IPC 写入。getter-only key 允许没有 setter；调用方用 `settingsStore.refresh(key)` 走 descriptor 的 getter 做单键刷新。当前唯一的 getter-only key 是 `wallpaperTargets`：它由带 `target` 的专用命令写入（经 `useWallpaperTarget`，不走 `save`），值随后端的 `setting-change` 落地，保存中状态由各设置项自己持有，见 [多显示器壁纸](../wallpaper/MULTI_SCREEN.md)。
- `localStorage`：前端本地偏好，使用 `kabegame-setting-${key}` 持久化。
- `query`：URL query 镜像。settings 层只同步参数值，不判断 routeName 或激活态。四个 path-route 的路径里，`gallery-path`、`task-detail-path`、`surf-images-path` 全平台都走 query，参数名同为 `path`，所以只能在自己的页面上写，跨页要显式 `router.push` 到目标页。`album-detail-path` 只在 web 走 query，桌面 / Android 用 localStorage。画廊因此不再在重启后恢复上次浏览路径，见 [收藏视图](../gallery/SAVED_VIEWS.md)。
- `readonly`：web 下桌面能力占位，写入由 `useSettingKeyState` 拦截并提示桌面版。

## 状态机

`save(key, value, opts?)` 不乐观写 tauri/localStorage 的 `values[key]`，也不做手动回滚。保存态退出由真实观察源确认：

- tauri：后端 `setting-change` 事件进入 `applyChanges`。
- localStorage：`useLocalStorage` ref watcher。
- query：`setSettingsQueryAdapter.write` 完成后按当前 query 解码同步并清掉保存态；adapter 的 query watcher 仍负责浏览器前进/后退、手输 URL 等外部变化。

## 使用示例

```ts
const { settingValue, set } = useSettingKeyState("autoConfigTab");
await set("recommended", { history: "replace", source: "auto_config_tabs" });
```

```ts
const settings = useSettingsStore();
await settings.refresh("wallpaperTargets");
```

```ts
setSettingsQueryAdapter({
  query: computed(() => route.query as Record<string, unknown>),
  async write(param, value, history) {
    const query = { ...route.query };
    if (value === "") delete query[param];
    else query[param] = value;
    await router[history]({ path: route.path, query });
  },
});
```

## 从别处打开设置并定位

设置有两种形态：桌面是弹窗（`SettingsDialog`，开关是 `App.vue` 的本地 ref），Android 与紧凑的 Web 是路由页 `/settings`。两种都靠
`Settings.vue` 的同一个参数 `focus`（锚点名）定位：弹窗直接传，路由页由 `router/index.ts` 把 `/settings?focus=<锚点>` 映射过来，
定位完从地址里去掉。

- **打开**：任何组件调 `openSettings({ focus })`（`composables/settings/useSettingsEntry.ts`，模块级请求，`App.vue` 是唯一的宿主）。它不引路由与
  store，所以壁纸窗口也用得到的组件（`ImageContent`）可以放心引。
- **加一个锚点**：在 `composables/settings/settingAnchors.ts` 登记「锚点 → 分区」，给那一行 `SettingRow` 加 `anchor`。分区要写在表里，
  不能从页面结构推：紧凑布局停在一级列表时，各分区的内容还没渲染。
- **定位**（`composables/settings/useSettingFocus.ts`）：切到分区 → 隔两帧（显示器布局图量到宽度后才撑开高度，会把下面的行往下推）→ 等弹窗的
  弹出动画播完（带 0.96 起的缩放，期间量到的位置是缩过的，滚动会停早）→ 滚到面板中间（系统开了减少动态效果时直接跳过去）→
  同时整行高亮 3 秒、最后 1.2 秒淡出（从顶滚到底要 1 秒左右）。高亮用 Web Animations，不加类：各分区是 `v-show`，
  靠 CSS 动画的话切走再切回会重播。
- 桌面弹窗会顺带把「上次的分区」记成定位到的那个，同用户自己点过去。

目前的锚点只有 `wpeEngineDir`（场景壁纸找不到 WPE 安装目录时的「打开设置」）。这一行不跟着「打开壁纸」置灰：预览里的场景同样要它。

## 涉及文件

- `apps/kabegame/src/stores/settings.ts`
- `apps/kabegame/src/stores/settingsDescriptors.ts`
- `apps/kabegame/src/stores/localSettingsMigrations.ts`
- `apps/kabegame/src/composables/settings/useSettingKeyState.ts`
- `apps/kabegame/src/stores/pathRoute.ts`
- `apps/kabegame/src/composables/settings/useSettingsEntry.ts`
- `apps/kabegame/src/composables/settings/useSettingFocus.ts`
- `apps/kabegame/src/composables/settings/settingAnchors.ts`
