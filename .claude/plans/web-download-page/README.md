# Web 版「下载本页」：经 `kabegame://` 链接在本机 Kabegame 里打开收集弹窗 —— 总纲

> 状态：计划，未开始（2026-12-05）。
> 范围：Web 版前端（发起方）、桌面三平台主程序（接收方）、打包配置（协议注册）。`kabegame-server` 插件的代码不改。
> 分期：P0 实测 → P1 Linux / Windows + Web 入口 → P2 macOS → P3 Android → P4 文档与回归。P1 单独可发版。

## 总体设计思路

Web 版的图片网格多一个动作「下载本页」：把用户正在看的这一页（当前视图的过滤 + 排序 + 页码）交给他本机的
Kabegame，由本机的「Kabegame 服务器」插件（`kabegame-server`）从这台 Web 服务器把这些图连同元数据、标签复制下来。
浏览器和本机应用之间只有一条通道：自定义协议链接 `kabegame://…`。Web 页面生成链接，系统把它交给已安装的
Kabegame，Kabegame 把链接里的参数填进「收集 → 网络 → 插件」弹窗并打开，用户确认后点「开始」。

**链接只负责「填表并打开」，不启动任务。** 任何网页都能构造 `kabegame://` 链接，所以链接的能力被限制为：选中一个
已安装的插件、给它声明过的变量填值（路径类除外）、打开收集弹窗。任务设置（输出目录、请求头、输出画册）、路径类变量不能
经链接设置；弹窗里标明「参数来自外部链接」。这一点对 `kabegame-server` 尤其要紧：它会执行源服务器给的详情模板，
服务器地址必须由用户看过再确认。

**链接格式是通用的「收集」动作，不是给服务器插件开的专线。**

```
kabegame://collect/<pluginId>?<变量名>=<值>&…
```

「下载本页」只是它的第一个使用者，生成的链接形如：

```
kabegame://collect/kabegame-server?mode=filter&server_url=https%3A%2F%2Fdemo.kabegame.com
  &pathql=images%3A%2F%2Fgallery%2Fhide%2Fplugin%2Fpixiv%2Fsort%2Fby-time%2F_kb_desc%2F_kb_x100x%2F11
  &page_size=100&start_page=11&end_page=15
```

格式的构造与解析放在前端的同一个模块（`utils/appLink.ts`），Web 端用构造、桌面端用解析，一份测试覆盖往返。
Rust 侧不解析参数，只做三件事：认出 `kabegame://` 开头的启动参数、把它送到正在运行的主程序、放进一个待取的
收件箱并通知主窗口。这样链接格式以后加动作（打开某张图、导入某个商店插件）只改前端。

**数据流（桌面）。** 链接到达主程序有四条路，前三条照搬现有的 `.kgpg` 导入：
1. 冷启动：链接在 `argv` 里；
2. 已有实例：后启动的进程经 app IPC 发 `AppOpenLink { url }` 后退出；
3. 并发双开：CEF ProcessSingleton 把后到者的 `argv` 转交先到者（`set_already_running_app_relaunch_handler`）；
4. macOS：系统不走 `argv`，经 `application:openURLs:` 送达（P2，runtime 现在不转这个回调）。

四条路都汇到 `app_link::accept(url)`：校验 → 进收件箱 → 显示主窗口 → 发一个不带内容的 `app-open-link` 信号。
主窗口挂载时先 `listen`、再取一次收件箱，之后每收到信号再取。收件箱解决了「链接比前端先到」（冷启动、macOS
冷启动时 URL 晚于进程启动到达），不用像 `.kgpg` 那样等 `app-ready`。

**页码换算。** Web 版每页 100 / 500 / 1000 张，插件每页最多 100 张、一次最多 10 页。统一按插件每页 100 张换算：
Web 的第 `p` 页（每页 `N` 张）= 插件的第 `(p−1)·N/100 + 1` 到 `p·N/100` 页。`N = 1000` 时正好 10 页，落在上限内，
所以**插件不用改**。链接里的 `pathql` 总是带分页尾（`…/_kb_x100x/<起始页>`）：插件的 `normalizeFilterPath` 会把
末尾的纯数字段当页码剥掉，带上分页尾才不会误剥视图路径自己的数字段（如画册 id）。随机排序的视图路径本来就带
种子（`sort/random-<种子>`），本机拿到的是同一个排列。

**Web 端的失败是无声的。** 浏览器没有接口能判断协议有没有被接住。所以点「下载本页」不直接跳转，先开一个小对话框：
写明要下载什么（服务器、第几页、第几到第几张），主按钮是一个 `href="kabegame://…"` 的链接（用户手势触发最可靠），
下面是「没有反应？」的说明：需要的 Kabegame 版本、下载地址、要先装「Kabegame 服务器」插件，以及手动做法（复制
路径，粘贴到插件的「过滤」模式）。

关键决策与理由：
- **填表不启动。** 链接来源不可信；弹窗本来就是提交前的确认界面，复用它不增加概念。
- **通用 `collect` 动作。** 变量白名单来自插件自己的 `kbConfig`，不需要为每个插件写一段对接代码；其它站点（如
  插件文档、推荐配置分享）以后可以直接用。
- **Rust 不解析链接。** 格式只在前端一处定义，往返可测；Rust 侧的校验只有前缀与长度。
- **不引入 `tauri-plugin-deep-link`。** 它在桌面上做的事就是读 `argv` 与 macOS 的 `Opened`，而本应用的单实例是
  自己的 app IPC，接进去反而要绕。只借用 tauri-cli 读 `plugins.deep-link.desktop` 做安装时的协议注册（bundler
  自带，见现状 e）。
- **不改插件。** 页码换算在 Web 端做完，插件的「过滤」模式已经接受带分页尾的路径。
- **链接长度上限 2000 字符。** Windows 上经浏览器拉起协议处理程序的 URL 有 2083 字符左右的限制（P0 实测）。
  超长时（很长的高级查询）不给主按钮，只留手动做法。

## 现状锚点

**a. 启动参数里的 `.kgpg`：冷启动**（`src-tauri/kabegame/src/lib.rs:325`）

```rust
// 首次启动：处理打开kgpg文件启动参数（仅local）
#[cfg(all(not(target_os = "android"), not(feature = "web")))]
if let Some(path) = startup::extract_kgpg_file_from_args() {
    let app_handle_clone = app_handle.clone();
    // 等待前端准备好
    app_handle.once("app-ready", move |_| {      // 现状：靠前端发 app-ready 再补发事件
        let _ = app_handle_clone.emit(
            "app-import-plugin",
            serde_json::json!({ "kgpgPath": path }),
        );
    });
}
```

**b. 已有实例时转发后退出**（`src-tauri/kabegame/src/startup.rs:558`）

```rust
pub fn try_forward_to_existing_instance_and_exit() {
    // …
    let another = rt.block_on(kabegame_core::ipc::server::check_existing_app_instance());
    if !another {
        return;
    }
    let _ = rt.block_on(request(IpcRequest::AppShowWindow));
    if let Some(path) = extract_kgpg_file_from_args() {          // 现状：只认 .kgpg
        let _ = rt.block_on(request(IpcRequest::AppImportPlugin { kgpg_path: path }));
    }
    std::process::exit(0);
}
```

IPC 请求定义（`src-tauri/kabegame-core/src/ipc/ipc.rs:17`），分发在 `src-tauri/kabegame/src/ipc/handlers/mod.rs:39`：

```rust
pub const IPC_PROTOCOL_VERSION: u32 = 5;
// …
    /// 导入插件请求（从 .kgpg 文件）
    AppImportPlugin {
        kgpg_path: String,
    },
    /// 显示应用窗口（如果隐藏）
    AppShowWindow,
```

**c. 并发双开：ProcessSingleton 转交的 `argv`**（`src-tauri/kabegame/src/lib.rs:237`）

```rust
tauri_runtime_kbcef::set_already_running_app_relaunch_handler(move |argv| {
    let app_handle = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        if !argv.iter().any(|arg| arg == "--minimized") {
            if let Err(e) = startup::ensure_main_window(app_handle.clone()) { /* … */ }
        }
        if let Some(path) = argv.iter().skip(1).find(|arg| arg.ends_with(".kgpg")) {   // 现状：只认 .kgpg
            let _ = app_handle
                .emit("app-import-plugin", serde_json::json!({ "kgpgPath": path }));
        }
    });
});
```

**d. macOS：应用只处理文件 URL，runtime 不转 `openURLs`**

应用侧（`src-tauri/kabegame/src/lib.rs:499`）：

```rust
tauri::RunEvent::Opened { urls } => {
    for url in urls {
        if let Ok(path) = url.to_file_path() {
            if path.extension() == Some(OsStr::new("kgpg")) {
                let _ = app_handle.emit("app-import-plugin", /* … */);
            }
        } else {
            tracing::warn!("[macOS] 无法从 URL 提取文件路径: {url}");   // 现状：非文件 URL 只告警
        }
    }
}
```

runtime 侧（`src-tauri/tauri-runtime-kbcef/src/app_mac.rs:97`）的代理 delegate 只拦了 Dock 点击；`tauri-runtime-kbcef`
里搜不到 `Opened`，按该文件的注释（tao delegate 收到的事件「烂在它自己的队列里」），`RunEvent::Opened` 现在
发不出来：

```rust
unsafe impl NSApplicationDelegate for KabegameCefAppDelegate {
    #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
    fn applicationShouldHandleReopen_hasVisibleWindows(/* … */) -> bool {
        REOPEN_HAS_VISIBLE_WINDOWS.store(has_visible_windows, Ordering::Release);
        PENDING_REOPEN.store(true, Ordering::Release);
        true
    }
    // 现状：没有 application:openURLs:
}
```

**e. 协议注册：仓库里没有，bundler 已经会做**

全仓库没有 `kabegame://` 的注册或处理（唯一的提及是 v4.0.0 changelog 里已拆分的 MCP URI scheme）。fork 的
tauri-cli 读 `plugins.deep-link.desktop`（`third/tauri/crates/tauri-cli/src/interface/rust.rs:926`）：

```rust
if let Some(plugin_config) = config.plugins.0.get("deep-link").and_then(|c| c.get("desktop").cloned()) {
    let protocols: DesktopDeepLinks = serde_json::from_value(plugin_config)?;
    settings.deep_link_protocols = Some(/* … */);
}
```

bundler 据此在三个平台注册：NSIS 写注册表（`…/windows/nsis/installer.nsi:687`，卸载时删）、macOS 写
`CFBundleURLTypes`（`…/macos/app.rs:297`）、Linux 往 desktop 模板的 `mime_type` 里加 `x-scheme-handler/<scheme>`
（`…/linux/freedesktop/mod.rs:147`）：

```nsis
WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "URL Protocol" ""
WriteRegStr SHCTX "Software\Classes\\{{protocol}}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
```

Linux 用的是自带的 desktop 模板（`src-tauri/kabegame/deb/kabegame.desktop`），没有 `MimeType`，`Exec` 不接参数：

```ini
[Desktop Entry]
Name={{name}}
Exec={{exec}}            # 现状：没有 %U，系统无法把链接传进来
Icon={{icon}}
StartupWMClass={{exec}}
# 现状：没有 MimeType 行
```

`deb/postinst.sh` 已经在跑 `update-desktop-database`。

**f. 前端：收集弹窗的回填通路**（`apps/kabegame/src/composables/useTaskRerun.ts:48`、`composables/taskConfig.ts:129`）

```ts
// 通路 1：先把任务参数写进全局 taskConfig，再打开「网络 → 插件」
await writeTaskConfig(taskConfigFromTask(task));
collectDialogs.openNetwork("plugin");
```

```ts
export async function writeTaskConfig(input: TaskConfigInput | null): Promise<void> {
  // …插件列表为空时先 loadPlugins()
  const defs =
    (pluginStore.plugins.find((p) => p.id === input.pluginId)?.config?.vars as PluginVarDef[] | undefined) ?? [];
  const userDefault = await fetchPluginUserDefault(input.pluginId);
  crawlerStore.setTaskConfig(resolveTaskConfig(input, userDefault, defs));   // 现状：插件没装时 defs 为空，变量全被丢弃
}
```

`resolveTaskConfig` 经 `validSubset` 只保留「有定义且通过 `validateVarValue`」的变量；`int` 要求 `typeof === "number"`，
所以链接里的字符串值要先按定义转类型。

**g. 前端：`.kgpg` 导入事件**（`apps/kabegame/src/App.vue:624`）

```ts
await listen<{ kgpgPath: string }>("app-import-plugin", async (event) => {
  const win = getCurrentWindow();
  try {
    if (!(await win.isVisible())) await win.show();
    await win.setFocus();
  } catch (error) { /* … */ }
  importKgpgPath.value = event.payload.kgpgPath;
  importDialogOpen.value = true;
});
```

**h. Web 端：视图上下文与视图菜单**

ImageGrid 给插槽内的查询行注入的上下文没有页码（`apps/kabegame/src/components/imageGrid/gridViewPath.ts:8`）：

```ts
export interface GridViewContext {
  /** 当前视图路径（过滤 + 排序，不含分页尾，即 `paged.viewBody`） */
  path: Readonly<Ref<string>>;
  source: GridAdapterId;
  pathFor: (patch: GalleryQueryPatch) => string;
  // 现状：没有当前页与每页条数
}
```

查询行末尾的 ⋯ 视图菜单（`apps/kabegame/src/components/gallery/GalleryQueryBar.vue:164`），Web 上第一项「用当前视图
轮播」不显示，菜单里只有收藏视图：

```vue
<KbFilterDropdown v-if="showRotationAction || gridView" … chip-display="icon">
  <template #panel>
    <div class="view-menu">
      <button v-if="showRotationAction" type="button" class="view-menu__action" …>…</button>
      <SavedViewsSection v-if="gridView" … />
    </div>
  </template>
</KbFilterDropdown>
```

```ts
const showRotationAction = computed(() => !IS_WEB && !!rotationPath.value);
```

分页尾与路径补全的现成函数（`utils/galleryPath.ts:195`、`utils/wallpaperRotationPath.ts:11`）：

```ts
export function withPaged(viewBody: string, pageSize: number, page: number): string {
  const p = Math.max(1, Math.floor(page) || 1);
  return `${viewBody.replace(/\/+$/, "")}/_kb_x${pageSize}x/${p}`;
}
export function viewRotationPath(computedPath: string): string {
  const body = withGalleryPrefix(computedPath);
  return body.includes("://") ? body : `images://${body}`;
}
```

Web 的服务根（`apps/kabegame/src/api/web.ts:13`）：`const API_ROOT = import.meta.env.VITE_API_ROOT ?? "/"`，RPC 在
`${API_ROOT}rpc/<方法>`。静态资源在 CDN，但页面与 RPC 同源。

**i. 插件：「过滤」模式与分页上限**（`src-crawler-plugins/plugins/kabegame-plugin-kabegame-server/src/index.ts`）

```ts
const MAX_PAGE_SIZE = 100;
const MAX_PAGES_PER_RUN = 10;
// …
function normalizeFilterPath(raw: unknown): string {
  // …
  const segs = s.slice("images://".length).split("/").filter(Boolean);
  if (segs.length > 1 && /^[1-9][0-9]*$/.test(segs[segs.length - 1])) {
    segs.pop();                                      // 末尾纯数字段一律当页码剥掉
    if (segs.length > 1 && /^(_kb_)?x[1-9][0-9]*x$/.test(segs[segs.length - 1])) segs.pop();
  }
  // …
}
```

变量（`package.json` 的 `kbConfig`）：`mode`（`site` / `filter`）、`server_url`、`pathql`（`mode=filter` 时必填）、
`page_size`（1–100）、`start_page`、`end_page`。

## 实施方案

### 点 1 — 链接格式：构造与解析（新文件 `apps/kabegame/src/utils/appLink.ts` + 测试）

- **新增**
  - `buildCollectLink(pluginId, vars)`：Web 端用。值一律转成字符串；超过 `APP_LINK_MAX_LENGTH` 返回 `null`。
  - `parseAppLink(raw)`：桌面端用。不认识的 scheme / 动作、空插件 id、超长都返回 `null`。
  - `coerceLinkVars(vars, defs)`：按插件变量定义把字符串转成表单值。
    > 说明：链接里每个值（百分号解码之后）就是该变量的「文本形式」，口径与 CLI 的 `--var` 相同，以文档
    > `apps/docs/src/content/docs/reference/plugin-schema.mdx`「文本形式」一节为准（2026-12-06 已写入，对着
    > `kabegame_core::commands::task::parse_plugin_args_to_user_config` 核对过）：`int` / `float` 转数字，`boolean`
    > 认 `true/1/yes/y/on` 与 `false/0/no/n/off`，`string` / `date` 原样，`options` 认 `variable` 或显示名，
    > `list` / `checkbox` 用逗号分隔（`checkbox` 转成表单用的勾选项数组）。与 CLI 只有两处不同：路径类变量与
    > 没有定义的键一律丢弃（CLI 接受路径、未知键报错），写错的值丢弃并记日志、不报错（弹窗里用户还能改）。
    > 转完再交给 `resolveTaskConfig` 的 `validSubset` 校验范围与选项，这里不重复。实现时给这个函数与 Rust 的
    > `parse_one` 配一组共用用例（同一张「文本 → 值」表两边各跑一遍），避免两份实现走样。
  - `appLink.test.ts`：往返、特殊字符（`%`、`&`、`#`、空格、中日文搜索词）、超长、未知动作、类型转换。

```ts
// 新增：apps/kabegame/src/utils/appLink.ts
export const APP_LINK_SCHEME = "kabegame";
/** Windows 经浏览器拉起协议处理程序的 URL 上限约 2083 字符，留余量 */
export const APP_LINK_MAX_LENGTH = 2000;

export type AppLink = { action: "collect"; pluginId: string; vars: Record<string, string> };

export function buildCollectLink(pluginId: string, vars: Record<string, string | number | boolean>): string | null {
  const qs = new URLSearchParams();
  for (const [key, value] of Object.entries(vars)) qs.set(key, String(value));
  const link = `${APP_LINK_SCHEME}://collect/${encodeURIComponent(pluginId)}?${qs}`;
  return link.length <= APP_LINK_MAX_LENGTH ? link : null;
}

export function parseAppLink(raw: string): AppLink | null {
  if (raw.length > APP_LINK_MAX_LENGTH) return null;
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.protocol !== `${APP_LINK_SCHEME}:` || url.hostname !== "collect") return null;
  const pluginId = decodeURIComponent(url.pathname.replace(/^\/+|\/+$/g, ""));
  if (!pluginId || pluginId.includes("/")) return null;
  return { action: "collect", pluginId, vars: Object.fromEntries(url.searchParams) };
}
```

### 点 2 — Web：「本页」对应的插件参数（新文件 `apps/kabegame/src/utils/serverDownloadLink.ts` + 测试）

- **新增**
  - `serverPageRange(pageSize, page)`：Web 的一页 → 插件的页大小与页码范围；换算不了返回 `null`。
  - `serverDownloadVars({ viewBody, pageSize, page })`：拼出交给 `kabegame-server` 的变量。
    > 说明：`server_url` 取 `new URL(API_ROOT, location.href)` 去掉末尾斜杠（反向代理挂在子路径下时带路径前缀，
    > 插件的 `normalizeServer` 支持）；`pathql` 用 `withPaged(viewRotationPath(viewBody), 100, 起始页)`，总是带分页尾。

```ts
// 新增：apps/kabegame/src/utils/serverDownloadLink.ts
const PLUGIN_ID = "kabegame-server";
const PLUGIN_MAX_PAGE_SIZE = 100;   // 与插件的 MAX_PAGE_SIZE 一致
const PLUGIN_MAX_PAGES = 10;        // 与插件的 MAX_PAGES_PER_RUN 一致

export function serverPageRange(pageSize: number, page: number) {
  if (pageSize <= PLUGIN_MAX_PAGE_SIZE) return { pageSize, startPage: page, endPage: page };
  const ratio = pageSize / PLUGIN_MAX_PAGE_SIZE;
  if (!Number.isInteger(ratio) || ratio > PLUGIN_MAX_PAGES) return null;
  return { pageSize: PLUGIN_MAX_PAGE_SIZE, startPage: (page - 1) * ratio + 1, endPage: page * ratio };
}
```

| Web 每页 | Web 页码 | `page_size` | `start_page` – `end_page` |
|---|---|---|---|
| 100 | 3 | 100 | 3 – 3 |
| 500 | 3 | 100 | 11 – 15 |
| 1000 | 2 | 100 | 11 – 20 |

### 点 3 — Web：入口与对话框（`GalleryQueryBar.vue`、`gridViewPath.ts`、`ImageGrid.vue`、新文件 `DownloadPageDialog.vue`）

- **修改**
  - `GridViewContext` 增加 `page`、`pageSize`，`ImageGrid.vue` 的 `provide(gridViewKey, …)` 补上。
  - `GalleryQueryBar.vue` 的 ⋯ 视图菜单第一项：`IS_WEB && gridView` 时显示「下载本页」，点了收起菜单、打开对话框。
    本页没有图（总数为 0）时置灰：查询行现在不读总数，要补一句 `inject(gridTotalKey, null)`（ImageGrid 已提供，
    `GalleryToolbar.vue` 是现有的使用方）。
    > 说明：桌面版这个位置是「用当前视图轮播」，Web 上它不显示，两者不会同时出现。四种网格（画廊 / 画册 /
    > 任务 / 畅游）都经同一个查询行，都有这个入口。
- **新增**
  - `components/gallery/DownloadPageDialog.vue`：`components/ui` 的 `Dialog`，接 `useModalBack`。内容：
    - 要下载的范围：服务器地址、第 `p` 页、第 `a`–`b` 张（共 `total` 张）；
    - 主按钮「在 Kabegame 中打开」：`<a :href="link">`，不用 `window.location` 跳转；
    - 次要按钮「复制链接」；
    - 「没有反应？」：需要桌面版 Kabegame（实现时填版本号）与「Kabegame 服务器」插件，附下载地址；
    - 手动做法：`PathqlPathBar` 显示带分页尾的路径，说明粘贴到插件的「过滤」模式；
    - `link` 为 `null`（超长或页大小换算不了）时不显示主按钮与「复制链接」，只留手动做法。
  - i18n：`packages/kabegame-i18n/src/locales/{zh,zhtw,en,ja,ko}/gallery.json` 加 `downloadPage*` 一组键。
  - 埋点：点主按钮时 `trackEvent("gallery_download_page", { url, pageSize, source })`（只在 Web 上报，同现有画廊埋点）。

```ts
// 修改：apps/kabegame/src/components/imageGrid/gridViewPath.ts
export interface GridViewContext {
  path: Readonly<Ref<string>>;
  source: GridAdapterId;
  pathFor: (patch: GalleryQueryPatch) => string;
  page: Readonly<Ref<number>>;       // 新增：当前页（1 起）
  pageSize: Readonly<Ref<number>>;   // 新增：每页条数
}
```

```vue
<!-- 修改：GalleryQueryBar.vue 视图菜单，加在「用当前视图轮播」同一位置 -->
<button
  v-if="showDownloadPage"
  type="button"
  class="view-menu__action"
  :disabled="!gridTotal?.total.value"
  @click="downloadPageOpen = true"
>
  <span class="view-menu__icon"><Download /></span>
  <span>{{ t("gallery.downloadPage") }}</span>
</button>
```

### 点 4 — 主程序：链接收件箱与四条到达路径（新文件 `src-tauri/kabegame/src/app_link.rs`、`lib.rs`、`startup.rs`、`ipc/handlers/mod.rs`）

- **新增**
  - `app_link.rs`：`from_args`（取第一个 `kabegame://` 开头的参数，前缀不分大小写）、`stash`（只进收件箱，冷启动用）、
    `accept`（进收件箱 + 显示主窗口 + 发信号）、命令 `take_app_links`（取走全部）。
    > 说明：收件箱最多留 8 条、每条最多 4096 字节，超出丢弃并 `warn!`。日志只记动作与插件 id（`kabegame://collect/<id>`
    > 之后的查询串不进日志，里面可能有用户的搜索词）。`take_app_links` 只给主窗口用，主窗口免 ACL，注册进
    > `generate_handler!` 即可。
  - `IpcRequest::AppOpenLink { url }`（`kabegame-core/src/ipc/ipc.rs`）与处理函数。
    > 说明：不升 `IPC_PROTOCOL_VERSION`，理由同 `AppLogs`：旧主程序会回「Unknown request」，不是静默丢字段
    > （`cocs/cli/CLI_IPC.md`）。
- **修改**
  - 冷启动（`lib.rs`，现状 a 旁边）：`argv` 里有链接就 `stash`，不等 `app-ready`。
  - `try_forward_to_existing_instance_and_exit`（现状 b）：有链接就发 `AppOpenLink`。
  - ProcessSingleton 回调（现状 c）：有链接就 `accept`。
  - 三处都排除 `feature = "web"` 与 Android（同 `.kgpg` 的 cfg）。

```rust
// 新增：src-tauri/kabegame/src/app_link.rs
const PREFIX: &str = "kabegame://";
const MAX_LEN: usize = 4096;
const MAX_PENDING: usize = 8;

static PENDING: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn from_args<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> Option<String> {
    args.into_iter()
        .map(|a| a.as_ref().to_owned())
        .find(|a| a.len() >= PREFIX.len() && a[..PREFIX.len()].eq_ignore_ascii_case(PREFIX))
}

/// 只进收件箱：冷启动时主窗口还没建，由前端挂载后来取。
pub fn stash(url: String) -> bool { /* 校验长度与条数，push_back */ }

/// 运行中收到链接：进收件箱、显示主窗口、通知前端来取。
pub fn accept<R: Runtime>(app: &AppHandle<R>, url: String) {
    if !stash(url) {
        return;
    }
    if let Err(e) = crate::startup::ensure_main_window(app.clone()) {
        tracing::warn!("显示主窗口失败: {e}");
    }
    let _ = app.emit("app-open-link", ());
}

#[tauri::command]
pub fn take_app_links() -> Vec<String> {
    PENDING.lock().unwrap().drain(..).collect()
}
```

```rust
// 修改：startup.rs try_forward_to_existing_instance_and_exit
let _ = rt.block_on(request(IpcRequest::AppShowWindow));
if let Some(path) = extract_kgpg_file_from_args() {
    let _ = rt.block_on(request(IpcRequest::AppImportPlugin { kgpg_path: path }));
}
if let Some(url) = crate::app_link::from_args(std::env::args().skip(1)) {      // 新增
    let _ = rt.block_on(request(IpcRequest::AppOpenLink { url }));
}
std::process::exit(0);
```

### 点 5 — 前端（桌面）：取收件箱、填表、打开弹窗（新文件 `apps/kabegame/src/services/appLinks.ts`、`stores/collectDialogs.ts`、`CrawlerTaskForm.vue`、`App.vue`）

- **新增**
  - `services/appLinks.ts`：`startAppLinks()` 在 `App.vue` 里与 `app-import-plugin` 的监听一起启动（先 `listen` 再取一次）；
    `openAppLink(url)` 处理一条链接。
    > 说明：`openAppLink` 的步骤：`parseAppLink` → 失败则 `toast` 提示「不认识的链接，可能需要更新 Kabegame」；
    > 确保插件列表已加载 → 插件没装则 `messageBox.confirm`「需要先安装『<id>』插件」，确定后跳到插件页的商店 tab，
    > 不保留这条链接（装好后用户回网页再点一次）；装了则 `coerceLinkVars` → `writeTaskConfig({ pluginId, userConfig })`
    > → `collectDialogs.openPluginFromLink()`。
  - `collectDialogs` store：`linkOrigin`（本次打开是否来自链接）与 `openPluginFromLink()`；`openNetwork` / `openLocal`
    普通打开时清掉，写法同 `webpageInitial`。
- **修改**
  - `CrawlerTaskForm.vue`：`collectDialogs.linkOrigin` 为真时在表单顶部显示一条提示（`kb` 警告色的细条，不是弹窗）：
    「参数来自外部链接，开始前请确认。只从你信任的服务器下载。」用户换了插件就清掉。
  - i18n：提示、未安装、不认识的链接三条文案，放进 `CrawlerTaskForm.vue` 现用的命名空间（`packages/kabegame-i18n`
    没有单独的收集命名空间），五种语言都补。

```ts
// 新增：apps/kabegame/src/services/appLinks.ts
export async function startAppLinks(): Promise<void> {
  if (IS_WEB || IS_ANDROID) return;
  await listen("app-open-link", () => void drain());
  void drain();   // 冷启动：链接比前端先到
}

async function drain(): Promise<void> {
  const urls = await invoke<string[]>("take_app_links");
  for (const url of urls) await openAppLink(url);
}
```

```ts
// 修改：apps/kabegame/src/stores/collectDialogs.ts
const linkOrigin = ref(false);                       // 新增

function openNetwork(source?: NetworkSource, initial?: WebpageCollectInitialConfig) {
  linkOrigin.value = false;                          // 新增：普通打开清掉
  // …原样
}

/** 新增：链接填好 taskConfig 之后打开「网络 → 插件」，并标明来源 */
function openPluginFromLink() {
  openNetwork("plugin");
  linkOrigin.value = true;
}
```

### 点 6 — 打包：注册 `kabegame://`（`tauri.conf.json.handlebars`、`deb/kabegame.desktop`）

- **修改**
  - `tauri.conf.json.handlebars`：桌面（`{{#unless isAndroid}}`）加 `plugins.deep-link.desktop.schemes = ["kabegame"]`。
    Windows 的注册表项与 macOS 的 `CFBundleURLTypes` 由 bundler 生成，卸载时 NSIS 会删。
    > 说明：只借 tauri-cli 读这段配置，不加 `tauri-plugin-deep-link` 依赖。运行时遇到没有对应插件的 `plugins` 键
    > 是否有副作用，P0 实测；有的话改成手写（NSIS hook 里 `WriteRegStr`、`Info.plist` 里写 `CFBundleURLTypes`）。
  - `deb/kabegame.desktop`：`Exec` 接 `%U`，加 `MimeType`。
- **不改**：dev 构建不注册协议（dev 与已安装版可以同时运行，系统里的 `kabegame://` 应当只指向已安装版）。
  dev 下直接带参数启动来测：`target/debug/kabegame 'kabegame://collect/…'`，走的是同一条 `argv` → IPC 路径。

```ini
# 修改：src-tauri/kabegame/deb/kabegame.desktop
Exec={{exec}} %U
{{#if mime_type}}
MimeType={{mime_type}};
{{/if}}
```

### 点 7 — macOS（P2）：runtime 转 `application:openURLs:`（`tauri-runtime-kbcef/src/app_mac.rs`、`runtime.rs`，应用 `lib.rs`）

- **修改**
  - `KabegameCefAppDelegate` 实现 `application:openURLs:`，把 URL 放进待处理队列；windowed 消息循环里与
    `take_pending_reopen` 并排取出，发 `RunEvent::Opened { urls }`。
    > 说明：macOS 上协议链接与双击文件都经这个回调，不在 `argv` 里，冷启动也是进程起来之后才送达，所以应用侧
    > 走收件箱正好。这一步同时决定 `.kgpg` 双击在 macOS 上能不能用，P2 开始前先实测现状。
  - 应用的 `handle_macos_run_event`（现状 d）：`kabegame` scheme 的 URL 交给 `app_link::accept`，文件 URL 照旧。
  - dev 的裸可执行文件没有 bundle 的 `Info.plist`，系统不会把链接派给它；P2 用打好的 `.app` 验证。

```rust
// 修改：lib.rs handle_macos_run_event
tauri::RunEvent::Opened { urls } => {
    for url in urls {
        if url.scheme() == "kabegame" {                 // 新增
            crate::app_link::accept(app_handle, url.to_string());
            continue;
        }
        if let Ok(path) = url.to_file_path() { /* …原样 */ }
    }
}
```

### 点 8 — Android（P3）：intent 进同一个入口（`AndroidManifest.xml`、`MainActivity.kt`、`services/appLinks.ts`）

思路，细化时再补现状锚点：
- `MainActivity` 加一个 `VIEW` + `BROWSABLE` 的 intent-filter，`<data android:scheme="kabegame" android:host="collect" />`。
- `handleIntent` 里 `data.scheme == "kabegame"` 时把完整 URI 交给页面（写法照 `triggerImportPlugin` →
  `window.onKabegameImportPlugin`，从最近任务恢复时重放的 intent 要忽略，同畅游快捷方式）。
- 前端在 Android 上不调 `take_app_links`，由原生回调直接进 `openAppLink(url)`；填表与弹窗是同一套。
- dev 与 prod 的 applicationId 不同（`app.kabegame.dev` / `app.kabegame`），两个都装时系统会让用户选。

### 点 9 — 文档与回归（P4，各期合入时同步）

- **新增** `cocs/tauri/APP_LINK.md`：链接格式、四条到达路径、收件箱、安全边界、各平台注册位置与 dev 下的测法；
  `cocs/README.md` 加索引条目。
- **修改**
  - `AGENTS.md` 进程表「启动时若检测到同数据目录已有实例」一句补上「打开 `kabegame://` 链接」。
  - `cocs/cli/CLI_IPC.md`：记 `AppOpenLink`，不升协议版本。
  - `cocs/crawler/TASK_CONFIG.md`：收集弹窗多一条回填通路（链接）与来源提示。
  - `versions/latest/regression.md`、`versions/latest/changelog.md`。
  - 插件 `README.md` / `README.en.md` 可加一句「Web 版的『下载本页』会自动填好这些选项」；改了就在
    `src-crawler-plugins/CHANGELOG.md` 记一行，不动插件代码与版本号以外的东西。

## 分期与验证

### P0 实测（动手前）

| 项 | 做法 | 影响 |
|---|---|---|
| `plugins.deep-link` 配置无对应插件 | 加配置后 `deno task dev` 与一次 `deno task b`，看启动与打包 | 不行则点 6 改手写注册 |
| CEF 主进程带 URL 位置参数 | `target/debug/kabegame 'kabegame://collect/x?a=1'` 冷启动，看 Chromium 是否把它当成要打开的地址 | 有副作用则在交给 CEF 之前从命令行里摘掉 |
| Windows 链接长度 | Chrome / Edge / Firefox 各点一次 1900 与 2500 字符的链接 | 定 `APP_LINK_MAX_LENGTH` |
| Linux 自带 desktop 模板 | 打 deb 看生成的 `.desktop` 里 `MimeType` 与 `Exec`；`xdg-open 'kabegame://…'` | 模板写法 |
| 浏览器的确认框 | 三个浏览器各点一次，记下提示文字与「始终允许」的行为 | 对话框里的说明文字 |

### P1 Linux / Windows + Web 入口

点 1–6。回归用例（写进 `versions/latest/regression.md`）：
- 冷启动、已有实例（主窗口显示 / 隐藏在托盘 / 最小化）、启动页阶段到达，三种情况下弹窗都打开且参数正确；
- Web 每页 100 / 500 / 1000，第 1 页、中间页、最后一页（不满），下载到的图与网页上这一页一致（数量与首尾 id）；
- 随机排序、带搜索词（中文、含 `/` `&` `#`）、画册页、任务页的视图；
- 插件没装；链接里带未声明的变量、路径类变量、越界的 `page_size`；不认识的动作；超长链接；
- 弹窗已经开着另一个来源时收到链接；连点两次；
- 来源提示出现，换插件后消失；普通打开弹窗不出现；
- 没装 Kabegame 的机器上点主按钮：页面不跳走、不报错，对话框说明还在；
- Web 上「下载本页」在空结果时置灰；桌面版菜单里没有这一项。

### P2 macOS

点 7。打好的 `.app`：冷启动、已运行、隐藏到 Dock 三种情况；`.kgpg` 双击不受影响（或一并修好）。

### P3 Android

点 8。手机浏览器打开 Web 版点「下载本页」；dev 与 prod 包同时安装时的选择框。

## 待定事项

1. **入口位置**：放 ⋯ 视图菜单（本计划的写法，四种网格都有、不占工具栏），还是在 Web 的工具栏上单放一个按钮（更显眼）。
2. **手机浏览器上的入口**：P3 之前在紧凑档 / 触屏上是照常显示（对话框里说明要桌面版），还是先隐藏。
3. **插件没装**：只提示并跳到商店（本计划），还是记住这条链接、装完自动继续。
4. **多页**：只做「本页」；「下载全部结果」受插件一次 10 页的上限约束，要么分多次、要么改插件，另开计划。
5. **官网落地页**：没装 Kabegame 的用户点了没反应。是否在官网做一个 `https://kabegame.com/open?…` 中转页
   （检测不到应用时给下载按钮），链接分享到别处时也更友好。

## 不做

- 链接直接启动任务、设置输出目录 / 请求头 / 输出画册、设置路径类变量。
- 桌面端应用 Web 服务器的页面入口：它不提供浏览器前端（见 `cocs/mcp/MCP_SERVER.md` 的浏览器拒绝边界）。
- dev 构建注册协议。
- `kabegame-cli` 的对应子命令。

## 已否决的方案

- **`tauri-plugin-deep-link`**：桌面上它只是读 `argv` 与 `Opened`，单实例要配 `tauri-plugin-single-instance`，
  与现有的 app IPC 单实例重复；macOS 上它依赖的 `RunEvent::Opened` 在本 runtime 里同样要先补。
- **网页直接请求本机的应用 Web 服务器**（`http://127.0.0.1:7490`）：服务器默认不开、端口可改、没有鉴权，
  HTTPS 页面请求本机 HTTP 还受浏览器的私有网络限制；而且等于让任意网页不经确认就能驱动本机应用。
- **Rust 解析链接、发结构化事件**：格式要在 Rust 与 TS 各写一份，Web 端的构造与桌面端的解析没法用一份测试保证一致。
- **服务器插件专用的链接**（`kabegame://server-download?…`）：下一个想要「从网页填表」的插件又得加一种链接与一段对接代码。
- **改插件接受任意页大小**：换算在 Web 端就能做完，改插件还要求用户升级插件才能用。
