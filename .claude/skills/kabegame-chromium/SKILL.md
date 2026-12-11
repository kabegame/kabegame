---
name: kabegame-chromium
description: 连上跑起来的 kabegame dev app（桌面 CEF，或经 adb 连 Android dev 包的系统 WebView）做截图与 UI 自动化（CDP），以及调应用命令、读写设置、把主窗口带到前台、打开某张图的预览、操作场景宿主、渲染场景帧、按 WPE 抓帧回放粒子（渲染一帧、轨迹、四角）、画面哈希、导入 / 移除测试工程、读应用日志。当需要 screenshot / 看看界面长什么样 / 验证 UI 改动在真实 app 里的效果 / 点击元素 / 在页面里执行 JS / 检查前端运行时状态 / 调 Tauri 命令 / 查或改某个设置 / 让用户看到正在调试的那张图 / 渲染某张场景壁纸或比画面哈希时使用；安卓同一套工具，dev 用 --mode android 跑即可。工具经 kabegame-dev MCP（mcp__kabegame-dev__*）或 vite 上的 REST（/__kabegame_dev/*）调用。区别于 dev:frontend 纯前端预览——这里连的是带完整 Tauri IPC 与真实数据的 app。本 skill 不启动 dev，需用户自己先跑起来。
---

# kabegame-chromium

让 agent 真正「看到」并操作跑起来的 kabegame dev app。桌面端跑在自建 CEF runtime（`src-tauri/tauri-runtime-kbcef/`）上，
Android dev 包跑在系统 WebView 上，两者都是 Chromium，都支持 **CDP（Chrome DevTools Protocol）**。

**先调 `status`**（MCP 工具，或 `GET /__kabegame_dev/health`）。截图完记得真看一眼——空白帧等于没起来。

## 架构

```
deno task dev -c kabegame [--mode android]      用户自己跑（能看到编译进度），本 skill 不代起
        │
        ├── app（CEF，CDP 端口随机）── 起来后 POST /__kabegame_cdp/register ──┐
        │   安卓：WebView 的 @webview_devtools_remote_<pid> ── adb forward ──┤
        │                                                                    ▼
        └── vite :1420 ── kabegame-dev 插件（scripts/kabegame-dev/）
                          · 找端点（桌面读登记，安卓走 adb），持有唯一一条 CDP 连接
                          · 状态：宿主句柄、控制台流、长任务
                          · 对外 REST：/__kabegame_dev/*（JSON 进出，截图回 image/png）
                                 ▲                         ▲
            脚本：apps/kabegame-dev-mcp/src/client.ts    stdio MCP「kabegame-dev」（apps/kabegame-dev-mcp/，
                  或直接 fetch / curl                    Claude Code 按 .mcp.json 拉起）：探活、一对一工具、封装工具
```

- **vite 持有连接和状态**：它本来就是 dev 的集合点，和 app 同生共死。连接是浏览器级 WebSocket + flatten session，
  只 attach 用到的目标——进得去跨进程的场景宿主 iframe，也不会被别的窗口忙拖住握手。
- **MCP 只做组合**：不依赖 vite 活着，工具表是静态的。vite 不在时照常列出，调用回 `[vite]`；vite 重启后 REST 没有会话要恢复，
  下一次调用自然就通，同一个 Claude 会话里一直可用。`.mcp.json` 新加或改了这一项后，用户要在 Claude Code 里 `/mcp` 重连或重开会话。
- **MCP 工具只经 `client.ts` 调 vite**：`client.ts` 是 REST 唯一的 typed 入口，接口改了要同时改它和工具描述。
- **主窗口里的事走 dev 命令**（见「dev 命令」）：vite 往页面里发的永远是同一句 `window.__kabegameDevCmd(名字, 参数)`，
  做事的代码在前端。`eval` 只留给没有命令可用的情况。

**为什么不用 `deno task dev:frontend` + 无头浏览器**：那条路只有 Vite，没有 Tauri 后端，所有 `invoke` / `listen` 都是
`undefined`，看到的是空数据的空壳；而且 `__ANDROID__` / `__WEB__` 是编译期 define，浏览器里切不出安卓布局——要看安卓布局就用
`--mode android` 连真机。

## 前置

- 用户自己跑着 `deno task dev -c kabegame`（安卓是 `deno task dev -c kabegame --mode android`，另需 `adb` 与已授权的设备）。
- 场景宿主相关（`host_*`、`render_scene`、`hash_baseline`）：宿主产物要用 `--mode development` 构建（要有 dev 探针）。dev 只在启动时构建一次、不监听 `apps/wpe-scene`；改了宿主代码（含临时插桩）后用 `buildSceneHost.ts` 重建并换进去，不用重启 dev（见「重建场景宿主产物」）。
- 不需要 playwright，也不用装浏览器。

## MCP 工具（`mcp__kabegame-dev__*`）

失败时结果是 `isError`，文本第一行 `[层] 说明`：`[vite]` 第 1 层 vite 不在；`[cdp]` 第 2 层 CDP 不在；`[handle]` 句柄 / 任务 /
控制台流不存在（vite 重启过）；`[target]` 找不到目标；`[page]` 页面里出错；`[app]` 应用命令拒绝；`[host]` 场景宿主；`[guard]`
测试工程护栏；`[platform]` 平台不支持；`[job]` 任务没成功；`[timeline]` 粒子回放的时间线组不出来（WPE 日志 / 轨迹缺帧、读不了）；
`[local]` MCP 本地（参数 / 文件）。

目标写法：`main`（主窗口，缺省）/ `wallpaper`（壁纸窗口）/ `url:<URL 子串>`（page 优先，其次 iframe）/
`host:<宿主句柄或 kbInstance>`。参数里的相对路径一律按仓库根解析。

**多个壁纸窗口**：窗口模式下每块在线屏一个壁纸窗口（macOS），`wallpaper` 只会选中其中一个（不保证是哪个）。
各窗口的地址是 `index.html?window=wallpaper&slot=<n>`，`n` 是 label 在池里的序号（`wallpaper` 为 0、`wallpaper-1` 为 1 …），
要指定某一个就写 `url:slot=<n>`；哪个序号在哪块屏，在该页面里 eval `get_wallpaper_window_assignment`（返回 `{ targetId, audible }`）
或看 `screenX` / `screenY`。同一张网页 / 场景壁纸显示在几个窗口（以及主窗口的应用背景）里时 iframe 的地址相同，`url:` 只会命中第一个。

| 工具 | 做什么 | 要 vite | 平台 |
|---|---|---|---|
| `status` | 两层探活：vite 在不在；经 vite 问 CDP 在不在。不在时报可能原因和下一步 | 不要（探的就是它） | 都有 |
| `targets` | page 与 iframe 目标（URL、类型、父目标、角色 main / wallpaper / scene-host） | 要 | 都有 |
| `eval` | 目标页面里求值（表达式或语句块，Promise 会等） | 要 | 都有 |
| `screenshot` | 截图，`selector` / `clip`（CSS 像素矩形 `{x,y,width,height,scale?}`）/ `fullPage` 三选一；回 image（缺省长边缩到 1568，见下方「图片输出」），可 `save` 落盘原图 | 要 | 都有 |
| `click`、`text` | 取元素中心派发鼠标事件（强制，不等可操作性）；取 innerText | 要 | 都有 |
| `invoke` | 调 Tauri 命令（主窗口里的 `__TAURI_INTERNALS__.invoke`） | 要 | 都有 |
| `console` | `start` / `read`（`since`）/ `stop`：按目标收集控制台消息与未捕获异常 | 要 | 都有 |
| `app_state` | 默认壁纸目标的当前壁纸（`currentWallpaper`）、壁纸模式、暂停、启用、后处理、显示器模式（`displayMode`）、全部壁纸目标的配置（`targets`：目标 id → 轮播路径与位置、按壁纸模式存的样式 / 过渡、当前壁纸）、轮播开关、路由、现有宿主 | 要 | 都有 |
| `settings_get` | 读应用设置，回 `{ 键: 值 }`，后端设置与前端本地偏好都在；`keys` 按键名子串筛（`["wpe"]`）。见下方「读写设置」 | 要 | 都有 |
| `settings_set` | 改应用设置（`{ values: { 键: 值 } }`），立即生效、会保存；回改了什么（`changed`）与改回去要传的值（`restore`） | 要 | 都有 |
| `show_window` | 把主窗口带到前台：最小化时 unminimize、不可见时 show，再 set_focus；没到前台（Windows 前台限制）时临时置顶再取消。回走了哪条路径、前后的 `visibilityState` / `hasFocus` | 要 | 桌面 |
| `open_image_preview` | 主窗口打开某张图的预览，再 `show_window`。导航到 `/gallery`（保留 query，加 `pvwimgid`）并整页重载；图在当前视图里就跳到它所在的页，不在就降级成单图预览，不改筛选条件。回最终路由、预览开没开、是哪张、在不在视图里 | 要 | 桌面（安卓未验，不显示窗口） |
| `android_screen` | adb 整屏截图（含系统栏、原生对话框）；`save` / `size` 同 `screenshot` | 要 | 安卓 |
| `hosts`、`host_open`、`host_close`、`host_eval`、`host_render` | 列出 / 开（缺省屏外）/ 关场景宿主；宿主里求值；渲染一帧（`save` / `size` 同 `screenshot`，`replay`、`canvas`、`videoTime`、`trace`、`scripts`、`prewarmFragments` 同 `render_scene`） | 要 | 桌面 |
| `projects_remove` | 按清单移除测试工程（只 `batch_remove_images`） | 要 | 桌面 |
| `job` | 任务表：列出 / `get` / `cancel` / `wait` / `start` | 要 | 都有（`start` 只桌面） |
| `render_scene` | 给图片 id：自己开屏外宿主、渲染一帧、关掉，回图片与元数据（`save` / `size` 同 `screenshot`）。不给 `replay` 时是固定时刻的一帧、粒子是预热后的状态（见下方「屏外宿主」）；给 `replay` 时按 WPE 的 dt 序列确定性回放粒子再读回（见下方「粒子回放」），kbp 测试工程的 FR 帧号块缺省涂成读回那一帧的颜色（`replay.fr`，见下方「FR 帧号块」）。给 `scripts: true | { clock?, seed? }` 时探针照宿主跑场景脚本、外部值都来自请求（见下方「跑场景脚本」），FR 由脚本自己画、不再涂。不给 `canvas` 时读回场景目标（场景分辨率）；给 `canvas: [宽, 高]` 时按 `fill` 上屏到这么大的画布再读回（见下方「读回画布」）。有视频纹理的场景用 `videoTime`（秒，缺省 0；数字对全部视频纹理生效，`{ <纹理 path>: 秒 }` 分别给；超过时长按循环取模）定视频的时刻：屏外宿主不跑帧循环，这是确定性回放视频的唯一办法，每段实际取的时刻在结果的「视频纹理」行与 `meta.videos`。`videoTime` 也作用于用户纹理里的视频（对象的键可以是用户视频的值，即属性里的绝对路径）。用户纹理里的 GIF 用 `gifDts`（数组，每项一帧 g_Frametime 秒，探针读回前逐项推进 GIF；不给时停在第 0 帧，和 WPE 抓帧比时填抓帧的逐帧 dt），结果的「用户纹理」行与 `meta.userTextures` 给各 GIF 换过几帧、各视频的 currentTime。快捷方式（P11d）的图标本工具不转发（探针收 `shortcutIcons`），缺省的库内用户属性是面板原值，配过的快捷方式在探针里也当作没配；要带图标与后端形状时，在主窗口里调 `wpe_web_get_state`（只给应用页）取后端形状、开屏外宿主、在宿主里调 `wpe_scene_shortcut_icon`，再自己调 `renderFrame`（见 `cocs/wpe/scene/AUDIO_MEDIA.md`「快捷方式（P11d）」）。`meta.scripts.shortcuts` 按顺序列出经过门禁的 `openUserShortcut` 调用（帧、属性名、返回码）。系统媒体（P11c）用 `media: [{ frame, messages }]`：`frame` 从 1 起（回放的第几帧之前），`messages` 是 `WpeMediaHub` 发给场景宿主的消息（`status` / `properties` / `sceneThumbnail { png（不带前缀的 base64）, colors }` / `playback` / `timeline`）；同一项并成一次刷新，在那一帧的脚本阶段开头派发，要看回调同时给 `scripts: { consoleGrep }`，结果的 `meta.media` 给切出的事件与场景媒体状态。给 `trace: { save, readback?, maxVertices? }` 时把读回那一帧的逐 draw 轨迹（pass、draw、管线、绑定、uniform、顶点，可选读回 pass 的目标）写进 `save` 目录，和 WPE 的 RenderDoc 抓帧逐 draw 对照（见下方「逐 draw 轨迹」）。跑脚本的结果里另有「运行中建层」一行（`meta.liveCreate`、`meta.restructured`：建层、单对象重编译与结构重排的计数与不支持项）；给 `prewarmFragments: true`（要和 `scripts` 一起给）先空跑一遍把脚本建出的配置编进片段缓存，正式那一遍第一轮就命中、当帧画出（见下方「运行中建层与预跑」） | 要 | 桌面 |
| `particle_track` | 按 WPE 的一次抓帧回放粒子模拟器，在 `frames`（缺省为抓到的帧）输出和 `rd-*.json` 同格式的轨迹，写 `out`；回摘要（每帧每系统的粒子数、位置范围、时间线信息） | 要 | 桌面 |
| `particle_corners` | 读每个粒子四角的裁剪坐标与像素坐标（和 WPE 的 `gs_out` 比），写 `out`；回摘要（每层画不画、写进顶点的粒子数、前 3 个粒子的四个像素角）。`replay` 同 `render_scene`（没有 `fr`：不渲染） | 要 | 桌面 |
| `hash_baseline` | 起画面哈希任务并等完成（报 MCP 进度），基线写 `out`；`ids` 或 `from`（旧基线按目录对应） | 要 | 桌面 |
| `projects_import` | 导入 `ignore/` 下的测试工程（场景或网页壁纸）并等完成，清单写 `out` | 要 | 桌面 |
| `hash_compare` | 只读两份基线，按 `input.path` 对应，比哈希与 unsupported | 不要 | — |
| `app_log` | `mark` / `since`（跨日期）/ `tail`，直接读 `.kabegame/debug/data/logs/kabegame.<UTC 日期>.log` | 不要 | — |

资源：`kabegame-dev://health`（同 `status`）、`kabegame-dev://targets`、`kabegame-dev://jobs`、`kabegame-dev://jobs/{id}`、
`kabegame-dev://app-log/{date}`（某天最后 2000 行，不需要 vite）。

### 读写设置（`settings_get` / `settings_set`）

```text
settings_get { keys: ["wpe", "volume"] }             → { "wpeFps": 10, "wallpaperVolume": 0.2, … }
settings_set { values: { wpeFps: 60, colorTheme: "anime-pink" } }
  → { "changed": { "wpeFps": { "from": 10, "to": 60 } }, "restore": { "wpeFps": 10 } }
settings_set { values: <上一次的 restore> }           → 改回去
```

- **验收完照 `restore` 改回来**。它的次序和写入相反：样式存在当前壁纸模式名下，先切模式再改样式的要倒着还原。
- 键名、类型有一个不对就一个都不写；某个键被后端拒绝就停在那里，前面写成的不回滚，报错里带它们的 `changed` / `restore`。
- `to` 是写完再读一次的值，后端会钳制（音量给 5 落成 1）；没变的键不在 `changed` 里。
- 走设置页同一条写入路径，但界面上的确认框（切原生模式、强制渲染等）不弹。
- **壁纸目标**：`wallpaperTargets: { "<目标 id>": { style?, transition?, rotationPath?, currentImageId? } }`，只能写当前显示器模式下的
  活跃目标。样式 / 过渡读写的都是当前壁纸模式的那一份；`rotationPath` 会立刻换一张壁纸；`currentImageId` 就是设壁纸，`null` 清掉记录。
- 每张壁纸自己的预览设置与用户属性不是应用设置，用 `invoke` 调 `get_wpe_preview_settings` / `set_wpe_preview_settings` 这一类命令。

### dev 命令（前端的 `listenDevCmd`）

主窗口里的操作挂在前端，用法和 `listen` 一样，登记也写在各功能监听事件的地方；只有 dev 构建才挂（`IS_DEV`）。
机制在 `apps/kabegame/src/api/devCmd.ts`，vite 一侧是 `scripts/kabegame-dev/devCmd.ts`，REST 是 `POST /cmd`。
命令名、参数与返回值的类型在 `packages/kabegame-dev-mcp-bridge`（`@kabegame/dev-mcp-bridge`），前端与工具两边都从它推导：改了一边没改
另一边，`vue-tsc`（前端与 vite 插件）或 `deno check apps/kabegame-dev-mcp/src/main.ts`（MCP）会报错。

| 命令 | 做什么 | 登记在 | 谁在用 |
|---|---|---|---|
| `app.invoke` | 调应用命令 | `useAppDevCmds`（`App.vue`） | `invoke`，以及库查询、导入移除、哈希、显示窗口里的每次命令 |
| `app.state` | 路由、可见性、焦点、文档加载时刻 | 同上 | `app_state`、`show_window`、`open_image_preview`、`host_open` / `host_close` |
| `settings.get` / `settings.set` | 读写设置 | 同上 | `settings_get` / `settings_set` |
| `sceneHost.mount` / `sceneHost.unmount` | 挂 / 卸屏外场景宿主的 iframe | 同上 | `host_open` / `host_close`，以及自己开宿主的 `render_scene`、粒子、哈希 |
| `preview.state` / `preview.open` / `preview.close` | 预览弹窗与网格的状态、打开、关闭 | `ImageGrid.vue` | `open_image_preview`、`host_open { hidden: false }`、`host_close` |

- **要让工具在页面里做一件新的事，先加 dev 命令**，不要写一段 JS 塞进 `eval`：先在 `kabegame-dev-mcp-bridge` 的 `DevCmds` 写一条类型，再在对应功能的监听旁边 `listenDevCmd("名字", handler)`，
  前端热更新即可用，脚本里 `createClient().devCmd("名字", 参数)` 就能调；常用的再在 `tools.ts` 加一个具名工具（工具表改了要 MCP 重连）。
- 没挂上时报 `[page]`，写明挂着哪些：页面没加载完、前端出错没起来，或不在对应的页面（没有图片网格的页面没有 `preview.*`）。
  处理时出错报 `[app]`。
- **两处不走它**：`click` / `text` / 按选择器截图要能指向任意页面（畅游的外部网站、场景宿主），那里没有我们的前端；场景宿主里调的是它自己
  dev 构建挂的 `__kabegameSceneProbe`，本来就是同一个思路。

### 图片输出（`screenshot`、`render_scene`、`host_render`、`android_screen`）

- **`size: { scale?, maxWidth?, maxHeight? }`** 只管回到会话里的那份：等比、不放大，几项同时给时取最严。**不给时长边缩到 1568**，
  原图不超过就原样回；要原图传 `{ scale: 1 }`（原图可能有十几 MB，例如 4K 渲染）。
- **`save`** 落盘的**总是原尺寸**：给路径（相对路径按仓库根），或 `"temp"`——落到系统临时目录下的 `kabegame-dev/`，自动命名
  `<工具名>[-<图片 id>]-<本地时间>.png`，结果里给完整路径。`inline: false` 只落盘不回图。
- 结果第一段写「原尺寸 W×H」「回传 w×h（已缩小）/ 原尺寸」「原图已保存：路径」。
- 缩小在 MCP 进程里做（`scripts/kabegame-dev/png.ts`：`node:zlib` 解码、按面积平均缩小、再编码），只支持 8 位、不隔行的 RGB / RGBA
  （CEF 截图是 RGB，探针输出是 RGBA）。别的格式要缩小时报 `[local]` 并给出已保存的原图路径，不会回一张错图。

```text
screenshot {}                                  → 回 1568 宽的图
screenshot { size: { maxWidth: 400 } }          → 只看个大概
render_scene { imageId: 13515, save: "temp" }   → 回缩小的图，原图 1920×1080 落到 %TEMP%\kabegame-dev\render_scene-13515-….png
```

### 屏外宿主是计算沙箱，不跑帧循环

`host_open`（缺省 hidden）、`render_scene`、`hash_baseline` 开的宿主摆在视口外，**rAF 不触发**（推测 Chromium 对完全不可见的跨进程
iframe 停了渲染；`document.visibilityState` 仍是 `visible`）。2026-11-09 实测 600 ms：屏外宿主 0 帧，同时主窗口预览里的宿主与应用背景
的宿主各 87 帧。所以在屏外宿主里：场景时间停在第一帧，脚本 `update` 只跑一次，粒子不步进。

- 屏外宿主只用来调探针里**一次跑完、结果确定**的接口：`renderFrame` 给固定时刻、`renderFrame` 的 `particles: { dts, … }` 回放、
  `profile`、`scriptCorpus`、`particleTrack` / `particleCorners`。
- **看实时行为用可见宿主**：`open_image_preview` 打开那张的预览，再 `screenshot`，或在那个宿主里求值（`hosts` 里 `where: "main"`、
  没有句柄的那个，`eval target=host:<kbInstance>`）。
- **不给 `replay` 时 `render_scene` 画粒子场景是预热后的状态**：不步进，`starttime` 为 0 的系统是空的。要看某一帧的粒子，给
  `replay`（见下一节）。
- **屏外宿主的属性只在开的时候推一次**：属性由父页面推送（2026-11-21 起，宿主等到第一包属性才加载自己的场景）。屏外宿主没有
  `WpeSceneView`，由 dev 命令 `sceneHost.mount`（`services/devSceneHost.ts`）在宿主发来 `kabegame:wpe-scene-style-request` 时调 `wpe_web_get_state`、推整份
  （`kabegame:wpe-state`）；之后库里改属性它不跟，要新值就重开宿主。`render_scene` 等探针接口自己带 `userProperties`，不受影响。

### 粒子回放（`render_scene` / `host_render` 的 `replay`、`particle_track`、`particle_corners`）

P4 和 WPE 真机核对的三种用法，都是屏外宿主里一次跑完、结果确定的计算（种子固定，不依赖帧循环）：按 WPE 的 dt 序列回放后渲染一帧
（和抓帧逐像素比）、只步进模拟器出轨迹（和 RenderDoc 轨迹比）、读四角（和 `gs_out` 比）。**工具只出结果、不做比较**：比较自己跑
`ignore/p4` 下的脚本（例如 `cmp_track.py`、各步的 `real.mjs` / `replay.test.ts`）。

`replay` 两种写法，给了就不收 `time`（读回那一帧的 `g_Time` 取时间线或 `times` 的末项）：

```text
replay: { timeline: { log, track?, frame?, gap?, cursors?, cursor?, window? }, seed? | mt19937?, passes?, random?, fr? }   常用：从 WPE 的一次抓帧组时间线
replay: { particles: { dts, times?, seed? | mt19937?, passes?, random? }, fr? }                                  直接给探针（缺省 seed 1、passes 1）
```

`seed` 与 `mt19937`（P4j 步骤 4a）二选一，同给报 `[local]`（REST 回 400）：`seed` 是每个粒子层各一串 mulberry32（第 i 个用 `seed + i`）；`mt19937`
（0…2³²−1 的整数）是**全场所有粒子系统（含子系统与运行中新建的）共用一个标准 `std::mt19937(种子)`**，预热与每帧步进按对象表顺序从同一串里取，
同 WPE 一个场景一个随机引擎，用于和「WPE 侧换成同一种子」的抓帧（`wpe-renderdoc` 的 `seed`）逐值对照，流程见 kbp-tools SKILL.md「注入 WPE 的随机数」。
`render_scene` 的结果多一行「粒子随机源（探针回报）」（`meta.particleRandom`）；`particle_track` 的轨迹 JSON 多一个 `random` 字段（只在用了 `mt19937` 时）。
`renderFrames.ts` 对应 `--mt19937 N`（不和 `--seed` 同给）。会话里的 MCP 要重连才认这个字段；`renderFrames.ts` 在进程内用新代码，不用等。
`particle_track` 是纯 TS 模拟器、不接 `layerimage` 的候选表（表要 GPU 读回）：这类系统在轨迹里一颗不生、也不抽随机数，全场共用一串时排在它后面的
系统会和 WPE 错开，所以有 `layerimage` 的场景逐颗比要用 `render_scene` 的 `trace`（顶点按索引顺序列，每颗 6 个，`maxVertices` 上限 4096）。

`random`（`render_scene` / `host_render` / `particle_corners` 的两种写法与 `particle_track` 都收）：`{ "<objects 下标>": [R, …] }`，按出生顺序
顶替这个粒子系统抽到的 `R`，用完退回种子随机数；randomframe 的系统和 WPE 逐像素比时注入 WPE 的 `R`（表由 kbp-tools 的 `kbp cmp random`
出，流程见 kbp-tools SKILL.md「真实场景的回放」第 7 步）。
- 键是 `scene.json` `objects` 数组的**下标**、不是对象 id；不是粒子对象时探针报错并列出场景里的粒子对象（P11b2 走查后补，以前静默不起作用）；
- 值可以写成 JSON 数组文件的路径（相对路径按仓库根，`{ "0": "ignore/…/r.json" }`），表有几百项时不用贴进调用；读不了或不是 [0, 1) 的数报 `[local]`。
  这条是 MCP 工具层的，改动后要等 MCP 重连才生效；`renderFrames.ts` 进程内调同一份工具，即改即用。

`fr`（只有 `render_scene` / `host_render` 收，缺省 true）把 kbp 测试工程的 FR 帧号块涂成读回那一帧的颜色，见下方「FR 帧号块」。
回放时要让场景脚本自己跑（FR 等挂了脚本的字段由脚本自己算），另给 `scripts`，见下方「跑场景脚本」。

真实工坊场景没有 FR、抓帧没有 `[kbp]` 日志：不要手写 `dts`，先用 kbp-tools 的 `kbp content unpack <工坊 ID> --instrument` 解包一份
末尾加了日志图层的副本去抓帧，回放写 `timeline: { log, frame, cursors: "log" }`（不给 `track`），流程见 kbp-tools SKILL.md「真实场景的回放」。

**时间线**（`apps/kabegame-dev-mcp/src/timeline.ts`，脚本也能 import `buildTimeline`）：`log` 是 WPE 日志
`ignore/p4/out/<标签>-log.txt`（只读 `[kbp] 帧号,帧时间,累计时间`，`cursor=True` 生成的工程另带两列屏幕光标，见 kbp-tools 的协议），
`track` 是 RenderDoc 轨迹 `ignore/p4/tracks/rd-<标签>.json`，
`frame` 是回放到的帧（WPE 脚本帧号，即读回的那一帧，缺省为轨迹最后一帧）。规则照 P4 各步的回放脚本：

- 第 f 帧 dt = 日志累计时间第 f 项减第 f − 1 项（第 1 帧就是它自己），四舍五入到 6 位小数；不用 frametime 列（差分不累积舍入）。
  `g_Time` 取日志的累计时间。抓到的帧（轨迹里有的）dt 与 `g_Time` 换成轨迹的 float32 原值。
- **缺帧**：fps 低时日志每 50 帧才刷一次，尾巴会缺。日志和轨迹都没有的帧缺省报 `[timeline]` 并列出；`gap: "split"` 把缺的那一段按
  「后一个已知帧的 g_Time − 它的 dt」与前一帧 `g_Time` 之差平分（dt 同样 6 位小数，`g_Time` 累加），结果里写明平分了哪几帧。平分有误差：
  `p4b-fps10` 的第 151、152 帧平分是各 0.099432，按粒子反推的真实拆分是 0.099343 / 0.099521（`phase-4b-tier2.md` 步骤 3），
  出生在这两帧、对拆分敏感的粒子会偏。缺的那段后面没有已知帧时没法平分，照样报错。
- **`passes`**（operator 遍数）缺省按标签里的 `fps<N>` 推：N 在 1–20 两遍，否则一遍（同 `particlePasses`）；标签先看轨迹的 `tag`，推不出
  再看日志文件名。推不出就 1，结果里会写明——P4a 的 `s15` 这类标签不带 `fps`，要两遍得自己传 `passes: 2`。
- **光标**（P5a 收尾起三个工具都收逐帧光标）：单位是 `g_PointerPosition`（抓帧窗口归一化，原点左上、y 朝下、不钳制），**不要自己换算**：
  工具把它连同窗口尺寸交给探针，探针照渲染器按壁纸样式 `fill` 推出控制点的 cursor（`sceneCursor`，同 kbp replay），窗口和场景同尺寸时原样。
  - `cursors: "log"`：每帧取日志的屏幕光标 ÷ 窗口尺寸（float32），要 `cursor=True` 生成的工程（五列日志）。脚本第 f 帧记下的光标就是
    粒子第 f 帧用的，抓帧期间光标在动（跟随指针的粒子、视差）只有它能复现。日志缺的帧沿用相邻帧，结果里列出；抓到的帧上和轨迹 `pointer`
    逐帧核对，不为 0 时另起一行警告。日志带光标列、却没传 `cursors` 时结果里提示一句。
  - `cursors: "track"`：抓到的帧取轨迹的 `pointer`、其余帧取 `cursor`（缺省 `[0.5, 0.5]`）；WPE 只在抓到的帧记了 `pointer`，别的帧是猜的。
  - 也可以直接给整串（长度 = `frame`）；只给 `cursor` 时每帧都是它。
  - `window: [宽, 高]`：缺省从轨迹 tag、再从日志文件名末尾的 `-<宽>x<高>` 读；`"log"` 推不出就报 `[timeline]`；推不出时（非 `"log"`）
    探针按和场景同尺寸处理。`window` 要和光标一起给。
  - 探针怎么用：`render_scene` / `host_render` / `particle_corners` 把逐帧光标作 `pointers` 交给探针，第 i 帧步进粒子与视差点用第 i 项，
    预热用第 0 项，读回那一帧的 `g_PointerPositionLast` 是上一帧的；`particle_track` 交 `cursors`。`render_scene` 的固定 `pointer` 和时间线
    的逐帧光标不能同给（`[local]`）。
- **频谱**（P11a，`timeline.audio`，四个回放工具都收）：WPE 的频谱录制，`kbp rdc consts` 的输出（真实壁纸解包的工程加 `--no-clock`），或带
  `frames[].audio` 的 `kbp rdc track` 轨迹。录到的帧取这一帧读到的 `g_AudioSpectrum{16,32,64}{Left,Right}`（同一帧各绘制要相同，不同报错），
  没读到的段按 WPE 的取法往下推（32 段 = 64 段两两取大，16 段 = 32 段两两取大），推不出的写 0；没录到的帧为 null（探针沿用前一帧）；读回那一帧
  必须录到，否则 `[timeline]`。交给探针的是 `particles.audio`：粒子每帧读 16 段，读回那一帧的六个音频 uniform 取这一帧的值。结果的时间线一行
  写明录到的帧，以及读回帧 16 / 32 / 64 段各是录到、推出还是没有。REST 的 `particles.audio` 也可以直接给（每项 null 或
  `{ left, right, left32?, right32?, left64?, right64? }`）。

**结果**：`particle_track` 写 `out`（`{ source: "sim", project, tag, frames: [{ frame, dt, systems: { <系统名>: [粒子] } }], skipped }`，
和 `rd-*.json` 同格式、可直接交给比较脚本；帧表系统与拖尾的粒子另带 `thick` = `[vx, vy, vz, frame]`）；`particle_corners` 写 `out`（每层
`{ object, name, perspective, drawn, count, uv, corners, pixels, particles }`，`corners` 是每粒子四角的裁剪坐标 `[x, y, z, w]`，`pixels` 是
场景像素坐标、原点左上）。四角的两点（P4c 步骤 5）：`drawn` 为 false 表示这一层渲染时整次不画（`upright` 的轴平行于视线、朝向是 NaN），
四角照算，和 WPE 的 `gs_out` 一样是 NaN（结果经 JSON 传回、落盘，NaN / ±Infinity 在文件里是 `null`，摘要里显示 NaN）；`count`、`particles` 是**写进顶点的**粒子，拖尾系统去掉了退化的（速度为 0 或平行于视线），
所以拖尾层的 `count` 可以小于存活数（存活数看 `particle_track` 或渲染元数据）。`particle_track` 的场景用户属性取工程
缺省值（探针不收 `userProperties`）。结果超过 32 MB 报 `[host]` 413，减少 `frames` / 用 `limit` 收小。

```text
particle_track   { imageId: 14182, timeline: { log: "ignore/p4/out/p4c-cp-fps60-log.txt", track: "ignore/p4/tracks/rd-p4c-cp-fps60.json", frame: 927 },
                   out: "ignore/p4/xx/sim-p4c-cp.json" }
render_scene     { imageId: 14181, replay: { timeline: { log: "ignore/p4/out/p4b-refract-fps60-log.txt", track: "ignore/p4/tracks/rd-p4b-refract-fps60.json", frame: 907 } } }
particle_track   { imageId: 14180, timeline: { log: "ignore/p4/out/p4b-fps10-log.txt", track: "ignore/p4/tracks/rd-p4b-fps10.json", gap: "split" }, out: … }  → passes 2，平分 151–152
particle_corners { imageId: 14179, replay: { particles: { dts: [720 个 1/60], seed: 1, passes: 1 } }, limit: 64, out: … }
render_scene     { imageId: <id>, replay: { timeline: { log: "<数据目录>/out/<工程>-fps60-1920x1080-log.txt", track: "<数据目录>/tracks/rd-<同一标签>.json", cursors: "log" } } }
                   → 每一帧的光标取日志（工程用 cursor=True 生成），窗口 1920×1080 取自标签
```

2026-11-09 核对：`particle_track` 对 `p4c-cp`（927 帧）和 node 里同一时间线直调 `particles/track.ts` 逐字相同，和 WPE 轨迹的差与
`ignore/p4/c1/out/replay-cp.txt` 逐系统相同；`render_scene` 回放 `p4b-refract` 到 907 帧，RGBA 摘要等于 `b5v/out/real-summary.json`；
`particle_corners` 对 `p4a` 和 `step4/out/ours-p4a-corners.json` 逐位相同（记录见 `.claude/plans/tools/kabegame-chromium-lib.md` 第 4 批）。

### 读回画布（`render_scene` / `host_render` 的 `canvas`、`style`、`renderMode`）

不给 `canvas` 时读回的是场景目标（场景分辨率，比如 3840×2160），和加这一项之前逐字节相同。给 `canvas: [宽, 高]`（两个正整数，各不超过
16384、不超过设备的纹理上限）时，正交场景**按这个尺寸直接画**（2026-11-14，`.claude/plans/wpe-import/3-scene/phase-render-size.md`），
和 WPE 测试窗口同一种画法：
- 场景目标就是 `canvas`；壁纸样式照 WPE 的对齐方式做进正交投影的四个裁切边距（`render/layout.ts` 的 `alignEdges`，读码
  `rea-render-size.md` 第 1 节逐步 f32），没有上屏缩放，读回的就是场景目标本身。
- `style`：`fill`（缺省，= WPE 对齐方式 0 cover，测试窗口的缺省）、`fit`（= 1，WPE 叫「fill」）、`stretch`（= 2）、`center`（= 3，
  一个场景单位对一个窗口像素）；`tile` 报错（WPE 没有）。`fit` / `center` 时整个目标清成 `schemecolor`（场景区域的底色也是），
  越出场景边界的图层在留白里看得见，同 WPE（0b 实测）。
- `g_Screen`、`g_TexelSize`、`_rt_FullFrameBuffer`、泛光链、深度都按窗口尺寸；视差、`g_EyePosition`、`engine.canvasSize` 仍是场景单位；
  `g_PointerPosition` 是窗口归一化坐标（不随对齐方式变），跟随点与光标命中按裁切后的 VP 反投影；透视粒子的相机按读码第 5 节。
- 结果的 `meta.render` 写明画法：`{ mode: "target" | "scene" | "perspective", style, alignment, edges, clear }`；`meta.width` / `height` 是
  画布尺寸，`meta.sceneTarget` 等于它。
- `renderMode: "scene"`：旧的「场景分辨率画、读回时用产品上屏的同一份着色器按 `fill` 铺进画布」，和改动前逐字节相同（只在要和旧结果
  对照时用；它和 WPE 在场景 ≠ 窗口时有分辨率差异，产品的预览与桌面仍是这种画法）。
- 透视场景本来就按 `canvas` 画，不受 `style` / `renderMode` 影响；给了非 fill 的 `style` 报错。

- **和 WPE 抓帧比时传抓帧窗口的尺寸**，比较前不用再缩放；样式与 WPE 测试窗口的 `alignment` 属性对应（`apply_properties` 改的那个）。
  2026-11-14 验收：`ignore/prs` 的三个生成工程在 1920×1080、1280×720、1920×800、1440×1080 与 960×540 场景 × 四种对齐方式下 18 段，
  遮掉帧号 / 时钟两层后全部和 WPE 逐像素相同（`ignore/prs/cmp_target.py`）。
- **画布就是模拟的壁纸窗口，光标按它换算**：探针用 `window ?? canvas`。时间线交给探针的窗口（有逐帧光标时才交）和 `canvas` 不同时报
  `[local]`、不开宿主；REST 同时给 `window` 与 `canvas` 而不同回 400（`field: "canvas"`）。没给逐帧光标时窗口不交给探针，不比较。
- 没给 `canvas`、时间线推得出窗口（标签末尾的 `-<宽>x<高>`）而读回尺寸和它不同时，结果里提示该传的 `canvas`。`canvas` 不反过来喂给
  时间线，也不默认取时间线的窗口（老调用的读回尺寸不变）。
- 参数关系：`style` 要和 `canvas` 一起给；`renderMode: "target"` 要有 `canvas`；`renderMode: "scene"` 不收非 fill 的 `style`
  （REST 回 400，MCP 报 `[local]`，`renderFrames.ts` 的 `--style` / `--render-mode` 同规则）。
- 宿主产物不认识这些参数（改了探针没重建）时 vite 报 409 `[host]`，不会按旧画法交回。vite 插件与 MCP 是 dev / 会话启动时加载的，
  它们的新参数要等重启后才生效；在那之前可以经 `host_eval` 直接调 `__kabegameSceneProbe.renderFrame({ …, canvas, style })`。

```text
render_scene { imageId: <id>, replay: { timeline: { log: "ignore/p5/inst/out/3830255100-kbp-fps20-1920x1080-log.txt", frame: 173, cursors: "log" } },
               canvas: [1920, 1080] }   → 读回 1920×1080，直接和 WPE 第 173 帧比
```

2026-11-12 核对（`3830255100-kbp`，记录见 `.claude/plans/tools/kabegame-chromium-lib.md` 第 5 批）：不给 `canvas` 时摘要与改动前相同；回放到
173 帧给 `canvas: [1920, 1080]` 的输出和场景目标的 2×2 平均最大差 1；`[1080, 1080]` 和场景目标中间 2160×2160 裁出缩小的图最大差 1。

### FR 帧号块（`render_scene` / `host_render` 的 `replay.fr`）

kbp 测试工程的第一个对象 FR（`solidlayer`，场景 1780–1860 × 10–70）的颜色由字段脚本每帧写：第 N 帧（WPE 脚本帧号）是
`((N % 256) / 255, (⌊N / 256⌋ % 256) / 255, 1)`（kbp-tools 的 `FR_COLOR` / `FR_CURSOR`）。不给 `scripts` 时探针回放不跑场景脚本，FR 原来一直是
初值 `0 0 1`，比较时要屏蔽，抖动、缩放之下屏蔽框还得逐个现算。给了 `scripts` 时 FR 的颜色脚本自己跑（回放从加载后第 1 帧起，帧号自然和
WPE 对上），MCP 不再涂色，结果写「FR 由脚本自己画（scripts，回放到第 N 帧），没塞值」；`scripts` 与 `replay.fr: true` 同给报 `[local]`。

- **回放时缺省涂上**：`replay.fr` 不是 false 时，MCP 按读回帧号 N（= 回放的帧数，`dts.length`）算出颜色（`timeline.ts` 的 `frColor`，是 `gen.py`
  的第二份，改了要两边一起改），作一项 `scriptValues: [{ object: "FR", field: "color", value, optional: true }]` 交给探针。结果里写一行：
  「FR 涂成第 N 帧的颜色 (r, g, b) / 255（objects[i]）」「FR：场景里没有挂颜色脚本的 FR，没涂（原因）」或「FR：没涂（replay.fr: false）」。
  `timeline` 与 `particles` 两种写法都发；不给 `replay` 时不发。
- **不是 kbp 工程时跳过**：`optional` 的项找不到对象、或这个字段没挂字段脚本时探针跳过（`applied: false`），不影响别的场景。真实场景解包的
  `kbp-FR`（在画面外、名字不同）也不涂。
- **材质常量的脚本值**（P11a，只走 REST）：`{ object, constant: <材质键>, effect?: <effects 下标>, value: 1–4 个数或布尔, optional? }`，不给 `field`。
  探针找这个图层上挂在 `constantshadervalues.<键>` 的字段脚本，经它的 `constant` 绑定目标写（同宿主的脚本写回），同一图层几个 effect 都有这个键
  时必给 `effect`，否则报歧义；`meta.scriptValues` 另带 `constant` 与写进的 `pass`。值从 WPE 抓帧的材质常量读（`kbp rdc consts`，如 Miku 的
  `u_aberration`）。
- **探针的通用能力 `scriptValues`**（REST 渲染请求体也收）：`{ object: objects 下标或对象名, field: 图层字段, value: 1–4 个数或布尔, optional? }[]`，
  最多 64 项，是某个对象某个字段上的字段脚本在读回那一帧会返回的值。探针找到 bundle 里挂在这个字段上的字段脚本，建好场景之后、回放之前
  用它的绑定目标经 `SceneState.write` 写进状态（同宿主的脚本写回）；值不影响模拟，只有读回那一帧被画出来。按名字认对象时重名报错；不带
  `optional` 时找不到对象或没挂字段脚本报错（REST 回 422 `[host]`）。`meta.scriptValues` 逐项写明写没写（`applied`、跳过时的 `reason`）。
  宿主产物不认识这一项（改了探针没重建）时 vite 报 409 `[host]`。不和 `scripts` 同给（REST 400 `field: "scripts"`）：一个把脚本的结果塞进去，
  一个让脚本自己算，混用分不清是谁写的。
- **文本字段**（P6b 1e-3）：`field` 也可以是文本层的运行中字段（`text`、`pointsize`、`padding`、`spacing`、`maxwidth`、`maxrows`、
  `limitwidth`、`limitrows`、`limituseellipsis`、`blockalign`、`horizontalalign`、`verticalalign`，`scripts/kabegame-dev/replay.ts` 的
  `TEXT_FIELDS`），这时 `value` 还可以是字符串（最长 4096 个 UTF-16 单元），例如按 WPE 抓帧里时钟画的「12:34」、`p6b-script` 的「F183」
  渲染一帧和 WPE 比：`{ object: "S1", field: "text", value: "F183" }`。探针按宿主的脚本写回规整（`text` 收数时转字符串、`pointsize`
  收数或数字串、布尔位只收布尔），宿主不会写的值报错（422）；图层字段给字符串 400。写进去之后探针**结清**重排再回放：`sync` 一次，有字体
  在读就等读完、把那一层重新标脏再 `sync`，直到没有在读的字体（最多读 16 轮），所以缺回退字体时画的也是新文字；`meta.textSyncs` 是
  结清时 `sync` 的次数（1 是一次排成）。不给文本值时不结清、逐字节同以前。`font`、`opaquebackground` 不收（运行中改要整场重编译，
  用 `userProperties`）。MCP 的 `render_scene` / `host_render` 只发 FR，要按字符串渲染走 REST，或 `host_eval` 直接调探针。
  宿主里当前每个文本层的文字、字号、尺寸与运行中重排 / 重建的次数和用时，用 `host_eval` 看 `__kabegameSceneProbe.host.texts()`（P6b 1e）。

2026-11-12 核对（记录见 `.claude/plans/tools/kabegame-chromium-lib.md` 第 6 批）：已有 WPE 抓帧里能看到 FR 块的 61 张（含第 345–941 帧）
解出的颜色全部等于文件名帧号的公式值；P5a 的 5 组抖动、5 组缩放与 `p5a-shakepar2` 第 941 帧按时间线回放，和 WPE 上屏帧**整帧逐像素比、
不挖任何区域，11 组都是 0 差异**；`replay.fr: false` 时差异正好是 FR 块，经 REST 给 N − 1 帧的颜色时 FR 块差 1。

### 光标输入（`inputTimeline` / `buttons`，P6c）

`render_scene` / `host_render` / REST `render` / `renderFrames.ts` 收 `inputTimeline`（wpe-renderdoc `input_play` / `input_start` 的时间线 `[[x, y, down(, n)], …]`，展开后等于回放帧数，要同时给 `canvas`，指针按窗口像素量化得到和 WPE 日志逐位相同的世界坐标）或 `buttons`（和回放等长的布尔数组，配 `replay.timeline.cursors`），原样交给探针；二者互斥，都要 `scripts: true` 脚本才读得到 `input.cursorLeftDown`。`renderFrames.ts` 用 `--input-timeline` / `--buttons`（整段录制，第 f 帧只带前 f 帧）。探针每帧先进入这一帧的时钟（`engine.frametime` / `runtime` / `Date`）再派发光标回调，同宿主；`Date` 每帧只有一个。MCP 需重连、REST 需重启 dev 才生效。

### 跑场景脚本（`render_scene` / `host_render` 的 `scripts`）

不给 `scripts` 时探针不跑场景脚本，挂脚本的字段停在编译期的初值（只能用 `scriptValues` 逐字段塞值）。给 `scripts: true` 或
`{ clock?, seed? }` 时，探针在自己的 `SceneState` 上照宿主搭一套脚本环境（`apps/wpe-scene/src/dev/probeScripts.ts`：同一个
`createIframeRealm`、`ScriptApi`、`ScriptRuntime`，写回与读取同宿主，`script/stateWrite.ts`）：建好场景、视频就绪之后跑 `init`，再把整份用户
属性交一次 `applyUserProperties`（同宿主首帧之前）；回放的每一帧（含读回帧）在设好这一帧的相机、推进完关键帧动画之后跑一帧（计时器与各段
`update`），同渲染器 `beforeFrame` 里动画之后的位置。有回放时探针每一帧都画（P10a 走查的 `encodeFrame`），每一帧都是渲染器 `render` 的完整
顺序：`sync` → 频谱 → 步进粒子 → 相机 → 动画 → 脚本 → `setParallax` → `sync` → `update` → 编码；视差点按每帧开头（动画、脚本之前）的
general 推进，每一帧的 `g_Daytime` 都跟着脚本的时钟。不回放时只有读回那一帧（动画已按 `time` 定位写过）。profile 帧不跑脚本。读回之后结清文本重排（脚本改了文字、缺字体时等读完再排），再释放脚本环境（各段 `destroy`、隐藏 iframe）。

脚本看得到的外部值全部来自请求，**两次同样的请求得到同一张图**：

- `engine.runtime` / `frametime`：回放时间线的这一帧（不回放时是 `time` 与 0）；`init` 时都是 0。
- `engine.screenResolution`：`canvas ?? window ?? [1920, 1080]`（`window` 是时间线带逐帧光标时交给探针的窗口）。WPE 是窗口尺寸
  （`p5d-camo-s4k` 实测：场景 3840×2160、窗口 1920×1080 时是 1920×1080），**和 WPE 比时传 `canvas`**。`engine.canvasSize` 照旧是场景尺寸
  （同一次实测 WPE 是 3840×2160）。
- `Date`（无参构造、`Date()`、`Date.now()`）与 `engine.timeOfDay`：`clock`（起点，毫秒时间戳，缺省 2026-01-01T00:00:00Z）加当前回放时间；
  每一帧画出来的 `g_Daytime` 跟着同一个时钟（不给 `scripts` 时固定 0.5）。本地时间按本机时区换算，换一台时区不同的机器结果会不同。
- `Math.random`：按 `seed`（0–2³²−1，缺省 1）的确定序列。它本来就和 WPE 对不上，只保证我们两次相同。
- `localStorage`：只在内存，不碰持久存储；每次渲染从空开始。
- 音频缓冲全 0（不交频谱；粒子与音频 uniform 的频谱回放见「粒子回放」的 `timeline.audio`），媒体回调不调。
- 声音层、视频纹理（`getVideoTexture()` 的方法）、粒子层的脚本方法空操作（`isPlaying` 为假），被问到的次数记进结果。
- 没换的：`performance.now()`、`crypto.getRandomValues()` 等浏览器全局照常可用、不确定（WPE 脚本一般不用）。

要整场重编译的写入（`thisScene.hdr`、打开带不支持项的 effect、打开没有链的泛光）探针做不了：状态不变，按宿主同一条「值真的变了才算」
记进结果，**有这一行就说明读回的这一帧和宿主不同、不可信**。`scripts` 与 `scriptValues` 不能同给（REST 400）。给了 `scripts` 时 MCP 不再
给 FR 涂色（见「FR 帧号块」）。

**结果**：`meta.scripts` 是 `{ clock, clockDefault, seed, seedDefault, screenResolution, frames, diagnostics, recompile, unconnected,
audioResolutions, messages, console }`：`diagnostics` 同 `host.scripts()`（每段的状态、导出、停用的回调、错误、调用次数）；`recompile` 每项
`{ path, count, firstFrame（0 是 init）, value }`；`unconnected` 是声音 / 视频 / 粒子层方法被问到的次数；`messages` 是运行时告警（最多 100 条）；
`console` 是脚本 `console` 输出的条数与最后 50 条。MCP 结果里另写：段数与帧数、外部值（时钟起点与是否缺省、种子、screenResolution）、每段的
状态与第一条错误（最多 20 段）、重编译写入、没接的 API、音频缓冲、告警。宿主产物不认识 `scripts`（改了探针没重建）时 vite 报 409 `[host]`。

```text
render_scene { imageId: <id>, replay: { timeline: { log: "…-fps60-1920x1080-log.txt", track: "…", cursors: "log" } },
               canvas: [1920, 1080], scripts: true }          → FR 由它的颜色脚本自己画，整帧和 WPE 比
render_scene { imageId: <id>, time: 2, scripts: { clock: 1767268800000, seed: 7 } }   → 不回放：init 后跑一帧（帧时间 0），时钟 12:00Z
```

### 运行中建层与预跑（`render_scene` / `host_render` 的 `prewarmFragments`）

跑脚本的结果里有「运行中建层」一行（`meta.liveCreate` 与 `meta.restructured`，活的场景图 L5 / L6 / L7）：脚本 `createLayer` 建出的对象里
当帧装上几个、晚几帧的、读回时还没接上的（`pending`）、带不支持项不画的，以及单对象重编译（L6）与结构重排（L7）各几次；运行中出现的不支持项
与「宿主会整场重载、探针做不了的原因」另起一行（有这一行说明这一帧和宿主不同、不可信）。什么都没发生时不写这一行。

产品里第一次出现的配置要等片段编完，所以读回帧之前可能赶不上（记成 `pending`）。和 WPE 抓帧逐帧比时给 `prewarmFragments: true`（要和
`scripts` 一起给，否则 MCP 报 `[local]`、REST 400）：探针先按同样的请求空跑一遍（建场景、`init`、回放，不读回），收集脚本建出的配置、经编译
会话编进片段缓存，再正式跑一遍——第一轮就命中缓存、当帧装上。预跑那一遍建的层只建壳（不编、不画），所以靠读新层的值才决定建什么的脚本可能
收集不全，正式那一遍没命中的照产品晚几帧。宿主产物不认识这一项（改了探针没重建）时 vite 报 409 `[host]`。

```text
render_scene { imageId: <id>, scripts: true, replay: { particles: { dts: [...] } } }
  → 运行中建层：晚几帧装上 7                       （产品行为：init 里建的 7 根柱子等片段）
render_scene { imageId: <id>, scripts: true, prewarmFragments: true, replay: { … } }
  → 运行中建层：预跑编进缓存 1 份配置、当帧装上 7  （和 WPE 逐帧比时用）
```

### 逐 draw 轨迹（`render_scene` / `host_render` 的 `trace`）

给 `trace: { save: "<目录>", readback?: [...], maxVertices? }` 时，探针把这次渲染用的设备包一层记录用的代理
（`apps/wpe-scene/src/render/trace.ts`），记下读回那一帧（含读回画布的上屏 pass）的每个 render pass、每个 draw，用来和 WPE 的
RenderDoc 抓帧（`wpe-renderdoc` MCP）逐 draw 对照：哪一处像素差落在哪个 draw、哪个值上。代理只把调用原样转给真对象、返回真对象，
渲染路径、着色器、资源一个都不变；不给 `trace` 时设备不包，读回逐字节同以前。轨迹不进会话：MCP 把它写进 `save` 目录（相对路径按仓库根，
同名文件覆盖），结果里一行摘要（pass 数、draw 数、读回了哪些、选中了没读回的原因、记录器 / 校验错误条数、目录与文件）。

- **文件**：`trace.json`（紧凑 JSON，NaN 写成 null），读回图 `pass-<下标>.png`（8 位目标，RGBA 原值，alpha 不改、不预乘，bgra 换成 rgba）
  或 `pass-<下标>.f32`（`rgba16float` / `rgba32float` 目标，RGBA 单精度小端，同 `meta` 读回的浮点规则；单通道的 `r32float` 与只有深度附件的 `depth32float` 摊在 r，g、b 为 0、a 为 1）。
- **`trace.json` 的形状**（ID 在一次渲染里按创建顺序编号，前缀 `t` 纹理、`b` 缓冲、`s` 采样器、`p` 管线；标签照抄渲染器的）：
  - `resources`：这一帧引用到的 `textures`（`label`、`size`、`format`、`mipLevelCount`、`usage`：渲染器要的用途，读回补的 COPY_SRC 不算）、
    `buffers`、`samplers`（描述）、`pipelines`（`label`、`topology`、`cullMode`、`frontFace`、`vertex`：顶点缓冲布局、`targets`：格式、
    补齐缺省值的 `blend`、`writeMask`，`depth`，`shaders`：模块标签与入口）；
  - `passes[]`：`index`（编码顺序，`beginRenderPass` 的先后）、`label`（场景的 pass 标签带图层与步骤，如 `layer 179 VHS Time and Date text glyphs`、
    `scene`、`bloom 3 …`、`clear composite`）、`encoder`（命令编码器标签，读回帧是 `probe frame`）、`submit`（帧内第几次提交）、
    `colorAttachments[]`（`texture`、`label`、`mip`、`layer`、`loadOp`、`storeOp`、清屏时的 `clearValue`）、`depthAttachment`、`draws[]`、
    `readback`（读回图的键）/ `readbackError`；
  - `draws[]`：`index`（帧内全局序号）、`pipeline`、生效的 `viewport` `[x, y, w, h, minDepth, maxDepth]` 与 `scissor`（没设时是附件整张）、
    `call`（`kind` draw / drawIndexed、`count`、`instances`、`first`、`baseVertex`、`firstInstance`）、`bindings[]`（`group`、`binding`、
    `kind` buffer / texture / sampler、`id`、`label`，缓冲带 `offset` / `size`（含动态偏移），纹理带视图的 `mip` / `layer`）、`vertexBuffers`、
    `indexBuffer`、`uniforms` / `rawUniforms`、`indices`、`vertices`；
  - `copies[]`：帧内的拷贝（`copyTextureToTexture`，快照 `_rt_FullFrameBuffer` 就在这里，`copyTextureToBuffer` 等；队列上的
    `queue.writeTexture` / `queue.copyExternalImageToTexture` 是视频帧、图集），`order` 是它之前已开始了几个 pass；
  - `errors`：记录器自己出的错（建场景时出的带「（记录之外）」前缀）与读回帧的 WebGPU 校验错误（后者说明这一帧本身可能没画成）。
- **取值时刻**：draw 引用的缓冲内容在 `queue.submit` 那一刻从影子字节里取（`writeBuffer`、`mappedAtCreation` 都同步进影子），同 WebGPU：
  提交前的写入对这次提交的全部 draw 可见，编码之后、提交之前写的也算。
- **uniform**：渲染器建 uniform 缓冲时登记翻译器的反射（`render/scene.ts`、`render/bloom.ts` 的 `traceUniforms`，非 dev 构建是空操作），
  `uniforms` 按名字解码（规则同 `UniformBlock`：标量是数，向量、数组按声明分量展平，矩阵按列主序展平；两阶段拆开的同名 uniform 叫
  `kb_vs_<名字>` / `kb_fs_<名字>`）。没登记的（比如读回画布的铺放缓冲）在 `rawUniforms` 里按 float32 原样给。和 RenderDoc 的常量比时，
  名字就是 WPE 着色器里的 `g_*`，矩阵先确认两边的排列再比。
- **顶点**：按管线的顶点缓冲布局解码，每个 draw 取前 `maxVertices` 个（缺省 64，1–4096）被引用的顶点，同 RenderDoc `vs_in` 按行列：
  带索引时 `indices` 是前 `maxVertices` 个索引（原值，从 `firstIndex` 起），第 i 行是顶点 `indices[i] + baseVertex`，重复的索引照样重复；
  不带索引时是 `first` 起的连续顶点。键是 `loc<location>:<格式>`，按实例步进的属性（rope 的段）另加 `@instance`、按实例号取。
- **读回**：`readback` 选中的 pass（下标，或 pass 标签 / 颜色附件纹理标签的子串）结束后，在同一个编码器里把颜色附件 0 当时那一级 mip、
  那一层拷出来，读回的是这个 pass 刚画完的内容（之后的 pass 再改它不影响）。要读回时，带 RENDER_ATTACHMENT 的颜色纹理在建的时候补上
  COPY_SRC（场景目标、合成 RT、fbo、泛光 RT 本来都有）。格式不认识、附件纹理不是经记录器建的、命令缓冲到最后没提交时不拷，pass 里写
  `readbackError`。
- **和 RenderDoc 对照**：WPE 抓帧里 `get_draw_calls` 的绘制事件按顺序大致对应 `passes[].draws`，但两边的 pass 划分不一定一一对应
  （我们有只清屏的 pass、快照走拷贝、同一目标上连着的绘制合进一个 pass），按目标纹理与图层标签对齐。`get_pipeline_state` 的
  `render_targets` / `viewports` / `color_blends` 对应 pass 的 `colorAttachments`、draw 的 `viewport` 与管线的 `targets[].blend`，常量的
  名字与值对应 `uniforms`，`get_mesh_data` 的 `vs_in` 逐属性列对应 `vertices`（行对应 `indices`）；RT 用 `save_texture` 存出来和
  `pass-<下标>.png` 逐像素比。自动对齐、报第一处不同（`kbp cmp draws`）还没有。
- **护栏**：轨迹与读回图合计超过 64 MB 时 vite 回 413（先按探针报的大小判、不取；少读回几个 pass 或调小 `maxVertices`）；宿主产物不认识
  `trace`（改了探针没重建）时 vite 报 409 `[host]`；vite 插件是旧的、没回轨迹时 MCP 报 `[local]`。
- 实时宿主的「下一帧记一次」没做：只有探针 `renderFrame` 的读回帧能记。

```text
render_scene { imageId: <id>, replay: { timeline: { log: "…-log.txt", frame: 240 } }, canvas: [1920, 1080],
               trace: { save: "ignore/p6/b1e/trace-e3clock", readback: ["text glyphs"], maxVertices: 8 } }
  → trace.json + pass-<下标>.png（黑字层的合成 RT），结果里一行摘要
```

### 批量渲染（`apps/kabegame-dev-mcp/src/renderFrames.ts`，最终走查）

一份 WPE 录制要逐帧比时，按帧批量渲染我们这边（`.claude/plans/wpe-import/3-scene/FINAL_CHECK.md`「工具」）。独立的 Deno CLI，不经会话、
图片不回到任何会话：

```bash
deno run -A apps/kabegame-dev-mcp/src/renderFrames.ts --image <id> --frames 241,242,250-255 --out <目录> \
  [--timeline-log <日志> [--timeline-track <轨迹>] [--cursors log|track] [--cursor x,y] [--window WxH] [--gap error|split] \
   [--audio <录制>] [--seed N | --mt19937 N] [--passes 1|2] [--random <表> …] [--no-fr]] \
  [--fps N | --time 秒] [--canvas WxH] [--postprocess disabled|enabled|ultra|follow] [--pointer x,y] \
  [--video-time 秒|JSON] [--user-properties <JSON 文件或串>] [--scripts [--clock 毫秒] [--script-seed N]] \
  [--trace-frames 250 [--trace-readback 0,"text glyphs"] [--trace-max-vertices N]] [--reuse-host] [--timeout 秒] [--overwrite]
```

- **同一份实现**：进程内 `createDevMcpServer(defaultDeps())`（和 stdio MCP 同一个工厂与依赖）经 MCP SDK 的 `InMemoryTransport` 连一个客户端，
  每帧 `callTool("render_scene", …)`。时间线、`canvas` 与窗口的校验、FR 涂色、逐 draw 轨迹落盘都在工具里，和会话里调 MCP 逐字相同；
  CLI 只拼参数（`renderArgs`）、收结果，不另写时间线逻辑，也不改 `render_scene` 的语义。
- **两种模式**：给 `--timeline-log` 时第 f 帧传 `replay: { timeline: { log, …, frame: f } }`（规则见「粒子回放」，`--no-fr` 即
  `replay.fr: false`）；不给时第 f 帧传 `time: f / fps`（`--fps`，名义时间）或固定的 `--time`，粒子是预热后的状态（同不给 replay）。
  两种模式的参数互斥，回放专用参数在时刻模式下报错。
- **`--random`**（P11b2 走查后补，回放专用）：合成 `replay.random`，每一帧都带整张表（每帧都从第 1 帧回放，按出生顺序用掉前若干项）。
  `<表>` 是 JSON 对象（串或文件），或 `<objects 下标>=<R 数组的 JSON 串或文件>`（`kbp cmp random` 的输出就是这种数组）；可以给多次，同一个
  下标两次报错，形状先查、错了不开宿主。2026-11-19 `3799462430` 樱花复制工程 `--random 0=<表> --frames 225-228`：四帧对 WPE 最大差 2，
  同 P11b2 走查逐帧调 `render_scene` 的结果。
- **`--scripts`**（kabegame-chromium 第 7 批）：每一帧的 `render_scene` 都带 `scripts`（`true`，给了 `--clock`（毫秒时间戳）/
  `--script-seed`（0–2³²−1）时是 `{ clock?, seed? }`；这两个只跟着 `--scripts`），探针照宿主跑场景脚本（见「跑场景脚本」）。两种模式都收；
  回放时 FR 由脚本自己画、不再涂色（`--no-fr` 可以同给）。每帧各自从加载开始跑一遍脚本，帧之间不共用脚本状态。
- **输出**：`<out>/ours-f<帧>.png`（`save`，原尺寸，`inline: false`）；`<out>/frames.json`：`options`、`notes`（第一个成功帧的说明行：宿主、
  时间线、读回、FR、像素摘要……）、`frames[]`（`frame`、`png`、`pngSha256`（PNG 文件本身，同结果里的「原图 PNG 文件 sha256」）、`meta`
  （探针元数据整份）、`lines`、`trace`、`ms`、`error`、`skipped`）、`failed`、`skipped`；`--trace-frames` 的帧另把轨迹写到
  `<out>/trace-f<帧>/`（要在 `--frames` 里）。stdout 一行 JSON 摘要（`ok`、`rendered`、`failed`、`skipped`、`seconds`），进度写 stderr。
  已有 `frames.json`、要写的 PNG 或轨迹目录时拒绝，`--overwrite` 覆盖。和 WPE 的图比用 kbp-tools 的 `kbp cmp frames <out> <WPE 目录>`
  （缺省模式正好配 `ours-f<帧>.png` 与 `kbp rdc frame --present` 的 `wpe-<标签>-f<帧>.png`）。
- **出错**：某帧工具报错（`[timeline]`、`[host]` …）记在那一帧、接着渲染别的帧；`[vite]` / `[cdp]` 时剩下的帧不再试（记 `skipped`）。
  参数错退出码 2，有帧失败 1。路径按当前目录解析，交给工具的一律是绝对路径。
- **`--reuse-host`**：经 `host_open` / `host_close` 工具开一个屏外宿主给全部帧用（`render_scene` 的 `host`），省掉每帧开关宿主（约 1 s）。
  2026-11-14 `p10-curves` 时刻模式 3 帧：每帧开关与共用宿主的 PNG 逐字节相同。
  - **走查一律不用它**（P10a 走查，2026-11-14）：有一批复用宿主的结果和单开宿主不同、单开宿主的与 WPE 一致，事后复用宿主再跑又和单开
    逐字节相同；期间别的会话重建过 dev 场景宿主产物，单开时说明行里的「宿主产物」文件名变过，复用时当时不记产物，查不了。现在复用时把
    `host_open` 回的 `entry` 记进日志与 `frames.json` 的 `hostEntry`；和 WPE 比的结果只用单开宿主（每帧说明行里有产物名）的。
- **前提**：用户自己跑着 `deno task dev -c kabegame`，本工具不启动、不重启任何进程；工程先用 `projects_import` 导入，用完 `projects_remove`。
- 单测 `renderFrames.test.ts`（进程内 MCP + 假 REST，不连真 app）。
- 2026-11-14 真机：`projects_import` 导入 `ignore/p10/proj/p10-curves`，时刻模式（`--fps 20 --frames 20,40,60 --canvas 1920x1080
  --trace-frames 40`）3 帧共 7.3 s、轨迹写出；回放模式（借 `p10-zoom-fps20` 的 `[kbp]` 日志当 dt 序列，`--frames 100,150-151 --reuse-host`）
  3 帧共 3.1 s，时间线说明与 FR 涂色行进了 `notes`；之后 `projects_remove`。

### 重建场景宿主产物（`apps/kabegame-dev-mcp/src/buildSceneHost.ts`）

```bash
deno run -A apps/kabegame-dev-mcp/src/buildSceneHost.ts [--out-dir <目录>] [--staging <目录>] [--keep-staging]
```

- **为什么要它**：dev 只在启动时构建一次场景宿主（`scripts/plugins/wpe-scene-host-plugin.ts`），之后不监听 `apps/wpe-scene`。改了宿主
  代码（修 bug、加 `// DEBUG-<主题>` 插桩验证一个推断）要让跑着的应用用上，以前只能重启 dev。
- **做什么**：照 dev 插件同一条命令（`deno task build --mode development`）构建到暂存目录（缺省 `<target>/wpe-scene-staging`），核对有
  `index.html`、产物带 dev 探针（`__kabegameSceneProbe`），再换进 `<target>/debug/resources/wpe-scene`：先拷新的资源，`index.html` 最后，
  再删新产物里没有的旧哈希文件。不直接构建进去：vite 会先清空输出目录，构建期间别的会话加载宿主会失败。约 4–6 s。
- **影响**：换掉**所有会话**正在用的宿主产物，产物里是工作区的代码（含别的会话未提交的改动），和重启 dev 一样。之后新开的宿主（`render_scene`、
  `renderFrames.ts` 单开、预览重开）用新产物，已经开着的还跑旧代码。临时插桩验证完要撤掉，再跑一次把产物换回来。
- **输出**：stdout 一行 JSON `{ ok, outDir, index, previous, copied, removed, seconds }`，`index` / `previous` 是新旧 `assets/index-*.js`
  （`render_scene` 的说明行与 `renderFrames.ts` 的 `frames.json` 里的「宿主产物」就是它）。构建失败或产物没有 dev 探针时 `ok: false`、
  输出目录不动。
- **前提**：用户自己跑着 dev；本工具不启动、不重启任何进程。单测 `buildSceneHost.test.ts`（换入与列文件，不跑真构建）。
- 2026-11-14 用法（P10b 走查）：临时把视差点的推进改成逐步 float32，重建、重渲 `3336377291` 复制工程的第 76 帧，和 WPE 逐像素相同；撤回后再
  重建换回。

## REST（`/__kabegame_dev/*`，vite 上）

请求和响应都是 JSON，截图回 `image/png`（带 `X-Png-Width` / `X-Png-Height`，以及原图的 `X-Png-Original-Width` / `-Height`）。
截图、渲染、安卓整屏可选带 **`resize: { scale?, maxWidth?, maxHeight? }`**（GET 用同名 query），规则同 MCP 的 `size`，在 vite 里缩小后再回；
**不带时回原图**。渲染带 `resize` 时 `png` 是缩小后的，`pngSha256` / `pngBytes` 仍说的是原图，`size` 报两者尺寸。
出错回 `{ error, layer, … }`：参数错 400（粒子相关的参数带 `field`，指到错的那一项，例如 `particles.dts[3]`）；来源不对、测试工程护栏 403；句柄或任务不存在 404（提示 vite 可能重启过）；页面抛错、找不到
目标或元素、应用命令被拒、PNG 格式不支持缩小（`png`）422；宿主产物问题、主窗口里有宿主时打开预览 409；CDP 不可用 503（带 `endpoint`
结论）；超时 504；轨迹 / 四角结果超过 32 MB 413；插件内部错误 500。

| 方法 与 路径 | 做什么 | 平台 |
|---|---|---|
| `GET /health` | `{ vite: true, android, cdp: 端点或端点错误, session }`，每次现探 CDP | 都有 |
| `GET /targets` | page 与 iframe 目标 | 都有 |
| `POST /eval` | `{ target, expression, timeoutMs? }` → `{ value, type }` | 都有 |
| `POST /screenshot` | `{ target, selector? \| clip? \| fullPage?, resize? }` → PNG | 都有 |
| `POST /click`、`POST /text` | `{ target, selector }` | 都有 |
| `POST /invoke` | `{ command, args? }` → `{ value }` | 都有 |
| `POST /cmd` | `{ name, args?, timeoutMs? }` → `{ value }`：调前端挂的 dev 命令 | 都有 |
| `POST /console`、`GET /console/:id?since=`、`DELETE /console/:id` | 开始收集 / 取新增 / 停 | 都有 |
| `GET /app/state` | 应用状态快照 | 都有 |
| `POST /app/show-window` | 把主窗口带到前台 → `{ front, path, before, after, steps }` | 桌面 |
| `POST /app/open-preview` | `{ imageId, timeoutMs?, show? }` → `{ imageId, before, route, preview, window, ms }`（`preview.mode`：`in-view` / `single`） | 桌面 |
| `GET /android/screen` | `adb exec-out screencap` → PNG；`?scale=&maxWidth=&maxHeight=` 同 `resize` | 安卓 |
| `GET /hosts`、`POST /hosts`、`DELETE /hosts/:h` | 列出 / 开（`{ hidden?, scene? }`）/ 关场景宿主 | 桌面 |
| `POST /hosts/:h/eval` | 在宿主里求值 | 桌面 |
| `POST /hosts/:h/render` | `{ imageId, time? \| particles?, postprocess?, userProperties?, pointer? \| pointers?, window?, canvas?, scriptValues?, scripts?, videoTime?, gifDts?, media?, trace?, resize? }` → `{ meta, png(base64), pngSha256, pngBytes, size, trace?, traceImages? }`；`particles: { dts, times?, seed? | mt19937?, passes?, random?, audio? }` 原样交给探针回放，和 `time` 互斥（`audio` 见「粒子回放」的频谱）；`pointers` 是逐帧的 `g_PointerPosition`（和 `particles.dts` 等长、要有 `particles`、不和 `pointer` 同给），`window` 是抓帧窗口 `[宽, 高]`；`canvas` 是读回画布 `[宽, 高]`（两个正整数、各不超过 16384，和 `window` 都给时要相同，否则 400 `field: "canvas"`），`meta` 带 `canvas`、`sceneTarget`（见「读回画布」）；`scriptValues` 是 `[{ object, field, value, optional? }]`（最多 64 项，`object` 是非负整数或非空字符串、`field` 是图层字段或文本字段，或不给 `field` 改给 `constant` 与可选的 `effect`（材质常量的脚本值，P11a）、`value` 是 1–4 个有限数或布尔，文本字段另收最长 4096 的字符串、图层字段给字符串 400，不合法 400 带 `field`），探针写进状态，`meta.scriptValues` 逐项回 `applied`，有文本值时结清重排、`meta.textSyncs` 回 `sync` 次数（见「FR 帧号块」的文本字段）；`scripts` 是 `true` 或 `{ clock?: 毫秒时间戳（有限数、绝对值不超过 8.64e15）, seed?: 0–2³²−1 的整数 }`（不认识的字段、不合法、和 `scriptValues` 同给 400 带 `field`），探针照宿主跑场景脚本，`meta.scripts` 见「跑场景脚本」，宿主产物不认识时 409；`videoTime` 是非负秒数或 `{ <纹理 path>: 秒 }`（最多 64 项，不合法 400 带 `field`，键不是视频纹理时探针报错回 422），`meta.videos` 回每段实际取的时刻（`path`、`time`、`duration`、`width`、`height`、`failed`、`error?`），宿主产物不认识时 409；`videoTime` 也作用于用户视频（键可以是用户视频的值）；`gifDts` 是非负有限数（秒）的数组（最多 10000 项，空数组也转，不合法 400 带 `field`），逐项推进用户纹理里的 GIF，`meta.userTextures` 里有项缺 `kind` 时（宿主产物早于 P11b 步骤 4、不认识）409，场景没有属性来源时不回 `userTextures`、不报；`media` 是 `[{ frame, messages }]`（最多 10000 步、每步 64 条，`frame` 是从 1 起的整数、每条消息是带字符串 `type` 的对象，不合法 400 带 `field`），探针按帧派发系统媒体消息（P11c），`meta.media` 回步数、事件数、各帧派发的 flags 与场景媒体状态；`trace` 是 `true` 或 `{ readback?: (非负整数 \| 非空字符串)[]（最多 64 项）, maxVertices?: 1–4096 }`（不认识的字段、不合法 400 带 `field`），响应多 `trace`（解析后的轨迹 JSON）与 `traceImages: [{ pass, format, kind: "png" \| "f32", width, height, bytes, data(base64) }]`，`meta.trace` 是探针的摘要（键、大小、计数、`readbackErrors`），合计超过 64 MB 回 413、宿主产物不认识时 409（见「逐 draw 轨迹」） | 桌面 |
| `POST /hosts/:h/particle-track` | `{ imageId, dts, times?, frames, passes, seed? | mt19937?, random?, cursors?, window?, tag? }` → 探针 `particleTrack` 的轨迹 JSON（同 `rd-*.json`）；`cursors` 是逐帧的 `g_PointerPosition`，`window` 要和它一起给 | 桌面 |
| `POST /hosts/:h/particle-corners` | `{ imageId, particles?, pointers?, window?, layer?, limit?, postprocess?, userProperties?, wgsl? }` → 探针 `particleCorners` 的各层结果；`pointers` / `window` 同 render | 桌面 |
| `POST /projects/remove` | `{ manifest, allowPrefix? }` | 桌面 |
| `POST /jobs` | `{ kind: "host-task" \| "hash-baseline" \| "projects-import", params }` → 任务记录 | 桌面 |
| `GET /jobs`、`GET /jobs/:id`、`DELETE /jobs/:id` | 列出 / 查（状态、进度、结果）/ 取消 | 都有 |

## 脚本写法

验收脚本不必经 MCP，直接用 typed 客户端（Deno 跑；Node 能直接跑 TS 时也行）：

```ts
import { createClient } from "../../apps/kabegame-dev-mcp/src/client.ts"; // 按脚本位置写相对路径
const dev = createClient(); // 端口取 KABEGAME_DEV_SERVER_PORT，缺省 1420
console.log(await dev.health());
const mode = await dev.invoke("get_wallpaper_mode");
const { restore } = await dev.settingsSet({ wpeFps: 60 }); // 改设置；收尾 await dev.settingsSet(restore)
const png = await dev.screenshot("main", { clip: { x: 0, y: 0, width: 200, height: 100 } });
const small = await dev.screenshot("main", { resize: { maxWidth: 800 } }); // 不带 resize 回原图
const opened = await dev.openImagePreview("13515"); // 重载主窗口打开预览，再带到前台；opened.preview.mode 是 in-view / single
const job = await dev.jobStart("hash-baseline", { from: "ignore/p4/c1/out/hash-after.json" });
const done = await dev.waitJob(job.id, { onProgress: (p) => console.error(p) });

// 粒子回放：时间线在脚本里组（同 MCP），再交给宿主
import { buildTimeline } from "../../apps/kabegame-dev-mcp/src/timeline.ts";
const tl = buildTimeline({ log: "ignore/p4/out/p4c-cp-fps60-log.txt", track: "ignore/p4/tracks/rd-p4c-cp-fps60.json" }, { root: "D:/Codes/kabegame" });
const host = await dev.hostOpen({ scene: "14182" }); // 屏外宿主
const track = await dev.hostParticleTrack(host.handle, {
  imageId: "14182", dts: tl.dts, times: tl.times, frames: tl.captured, passes: tl.passes?.passes ?? 1,
});
const frame = await dev.hostRender(host.handle, { imageId: "14182", particles: { dts: tl.dts, times: tl.times, passes: 1 } });
await dev.hostClose(host.handle);
```

出错统一抛 `KabegameDevError`，`layer` 同上。也可以直接 curl（本机设了 `HTTP_PROXY` 时要加 `--noproxy '*'`，否则请求会交给代理）：

```bash
curl -s --noproxy '*' localhost:1420/__kabegame_dev/health
curl -s --noproxy '*' localhost:1420/__kabegame_dev/eval -d '{"target":"url:surf","expression":"location.href"}'
curl -s --noproxy '*' localhost:1420/__kabegame_dev/screenshot -d '{"target":"main"}' -o shot.png
```

`client.ts` 内部用 `node:http` 直连（`localHttp.ts`），不读代理环境变量，不需要 `NO_PROXY`。

## 长任务

画面哈希要渲染几十次、导入要等后台任务完成，都是几分钟的事，由 vite 的任务表跑：`POST /jobs` 立刻回任务 id，再查进度和结果；
结束的任务只留最近 20 个。MCP 的 `hash_baseline`、`projects_import` 自己起任务并等完成，期间发 MCP 进度通知；`job wait` 等任意任务。
MCP 请求被取消时会顺手取消 vite 里的任务（协作式）。

- `hash_baseline`：每张场景按档位（缺省 disabled / enabled / ultra）、固定时刻（缺省 1.5 s）各渲染两次，两次不同就停；格式同旧
  `hash-*.json`。`from` 给旧基线时按 `input.path` 找库里现在的图片 id（测试工程重新导入后 id 会变）。`out` 已存在时拒绝，除非
  `overwrite: true`。10 张 × 3 档约 90 s。
- **直接走 REST 的画面哈希任务**（`POST /jobs { kind: "hash-baseline", params: { ids? | from?, time?, levels?, host? } }`）：结束后
  `GET /jobs/:id` 的 `result` 是 `{ ok, unstable, baseline }`——`baseline` 才是 `hash-*.json` 的内容，`unstable` 是停下的那组
  `{ id, postprocess }`（`ok: true` 时为 null）。**REST 没有 `out` 参数**，不落盘；落盘只在 MCP 的 `hash_baseline` 里做，脚本要自己写
  `JSON.stringify(result.baseline)`。
- `hash_compare`：A、B 按 `input.path` 对应；sha256、stable、postprocess、bloomLevels、尺寸、格式、unsupported（按集合）、输入算差异；
  targetBytes、metadataId 单独列。两边是同一份宿主产物时会提醒「相同只说明可复现」。
- `projects_import` → `projects_remove`：清单 `{ <目录>: { image, task, preexisting } }`，移除时 `manifestFile` 传同一个文件。

## Android

dev 用 `--mode android` 跑时 vite 就知道是安卓（`vite.config.pub.ts` 的 `isAndroid`），端点改由 vite 经 adb 现找：

```
adb shell pidof app.kabegame.dev → <pid>        （KABEGAME_ANDROID_PACKAGE 可覆盖包名，ANDROID_SERIAL 选设备；都是 vite 进程的环境变量）
├── /proc/net/unix 里确认 @webview_devtools_remote_<pid> 存在
├── adb forward --list 有指向这个 socket 且应答的转发 → 复用；否则 adb forward tcp:0 新建
└── 移除指向别的 webview_devtools_remote_* 的旧转发
```

- **只对 dev 包有效**：prod 包 `app.kabegame` 的 devtools 为 false，没有调试 socket。
- **pid 每次启动都会变**，所以每次连接前都重新 `pidof`；转发端口不缓存。
- **主窗口 URL 是 `http://tauri.localhost/...`**（dev 也一样，不是 `:1420`），`main` 已认这个 host。
- **CDP 截图只有 WebView 内容**：系统状态栏、原生权限弹窗、通知、Kotlin 侧 UI（如 picker）都截不到，要看就用 `android_screen`。
- 场景宿主、渲染、测试工程、起任务只在桌面，安卓上报 `[platform]`。

| `status` 第 2 层的端点层 | 处理 |
|---|---|
| `adb` | 找不到 adb：platform-tools 没装或不在 vite 进程的 PATH 里 |
| `device` | `adb devices` 看是否未授权 / 多台设备未设 `ANDROID_SERIAL` |
| `app` | 请用户跑 `deno task dev -c kabegame --mode android` 或手机上打开 dev 包 |
| `socket` | 装的是 prod 包，或 WebView 还没创建完 |
| `forward` | 转发建不起来或不应答，`adb forward --list` 看看 |

## 端点链路

排查「找不到 CDP」时按这条链走：

1. `scripts/plugins/component-plugin.ts` — dev（且非 CLI）注入 `KABEGAME_CEF_DEBUG_PORT=random`。**只在 dev 注入**，build / 打包
   路径不经过这里。显式设了这个 env（含 `=0` 关闭）时尊重用户的值。
2. `src-tauri/tauri-runtime-kbcef/src/runtime.rs` — `remote_debugging_port()` 解析 `random` → 内核分配空闲回环端口，结果 memoize 在
   `OnceLock`（每次重算会让 `CefSettings` 里 bind 的端口和事后上报的对不上）。command-line hook 用的是 `remote_debugging_requested()`
   （纯 env 判断，不分配端口）——它在每个子进程都跑，去分配端口有概率抢掉 browser 进程要用的号。
3. `src-tauri/kabegame/src/debug_ingest.rs` — `spawn_cdp_register()` 轮询 `/json/version` 直到真的应答，**然后**才 POST 给 vite。
   所以「vite 上有登记」等价于「CDP 曾经就绪」。
4. `scripts/vite-debug-server.ts` — `/__kabegame_cdp/register`（POST 登记）与 `/__kabegame_cdp`（GET 查询）。登记在模块级内存里，
   **并落盘**到 `.kabegame/debug/cdp-port.json`（gitignored）；`currentCdpRegistration` 内存优先、没有再读落盘。vite 重启会清空内存，
   落盘是这条链路唯一跨得过重启的环节。
5. `scripts/kabegame-dev/endpoint.ts` — `resolveEndpoint`：桌面读登记，再用 `/json/version` 的 `webSocketDebuggerUrl` 验活；安卓走上面的
   adb 流程。没有别的发现途径（不再扫端口）。
6. `scripts/kabegame-dev/session.ts` — 懒建立唯一一条浏览器级 WebSocket，断开后下一次请求经 `resolveEndpoint` 重连；连接换过，
   旧句柄失效（报 `[handle]`）。
7. `scripts/kabegame-dev/rest.ts` → `apps/kabegame-dev-mcp/src/client.ts` → MCP 工具。

## Gotchas

- **不经 vite 跑 dev 二进制时没有这组工具**：端点只从 vite 的登记里来。只重启 vite 时登记有落盘，起来就恢复。
- **vite 重启会丢句柄、任务和控制台流**（改 `vite.config.*` 或它 import 的本地文件，包括 `scripts/kabegame-dev/` 与
  `scripts/vite-debug-server.ts`，vite 都会自己重启一次，app 页面随之整页刷新）。旧 id 回 404 `[handle]`，重开即可；
  vite 关闭时会移除它开的屏外 iframe、取消任务。`uno.config.ts` 不在 vite 的 config 依赖里，不触发重启。
- **一次改几个插件文件时，vite 可能拷到一半就重启、读到新旧混合的文件**（2026-11-09 实测：一条 `cp` 拷 8 个文件，新 `rest.ts` 生效、
  最后拷的 `backend.ts` 还是旧的，接口回 500 `backend.hostParticleTrack is not a function`；重启进行中的后续改动被合并掉，不会再重启）。
  拷完要打一下新接口核对；不一致就 `touch` 一个插件文件再触发一次重启。
- **登记没有撤销机制**：app 退出后 vite 与磁盘上都仍留着旧端口，所以每次用之前都验 `/json/version`；不应答就报第 2 层 `cdp`。
- **验活必须看 `webSocketDebuggerUrl`，不能只看 HTTP 状态码**：vite 的 SPA 兜底对任意路径都回 200 text/html。
- **随机端口有极小的 TOCTOU 窗口**：探号的 socket 释放后、CEF 真正 bind 前，别的进程可能抢先占上。表现为 CDP 起不来，重启 dev 换个号即可。
- **场景宿主要用 `--mode development` 构建**：dev 探针（`window.__kabegameSceneProbe`，在 `apps/wpe-scene/src/dev/`）只在 development
  构建里有；没有探针时 `host_open` 报 `[host]`。探针接口（`renderFrame` 与它的 `particles`、`particleTrack`、`particleCorners`、
  `chunk`）改了要同步 `scripts/kabegame-dev/scene.ts` 与参数校验 `replay.ts`（不认识的字段一律 400，探针新增参数要在这里放行）。
- **只信任新加载的宿主**：只认「文档入口脚本 = 磁盘上 `<target>/debug/resources/wpe-scene/index.html` 的入口脚本」的新 frame
  （P3c 的教训：旧 frame 跑旧代码，档位选项会被悄悄忽略）。宿主产物重新构建后，旧宿主不会被复用。
- **屏外宿主截不到图，也不跑帧循环**：`screenshot` 报 `[host]`，取画面用 `render_scene` / `host_render`；看动起来的样子用
  `open_image_preview`（见上方「屏外宿主是计算沙箱」）。非屏外宿主（主窗口预览）按 iframe 位置从主窗口截。
- **预览由图片网格管**：预览开没开、是哪张、第几页都问 `preview.state`（`host_close` 的 `before` / `after`、`open_image_preview` 都用它，
  图片、视频、网页、场景都认），没有网格的页面按没有预览算。缺省的屏外宿主不碰用户的预览。
- **`open_image_preview` 会整页重载主窗口**（网格只在挂载时读一次 `pvwimgid`），用户正在看的界面会变：原来的预览被换掉、页码回到
  目标页。主窗口里有 vite 开的宿主时拒绝（`[host]`，重载会把它们一起销毁），先 `host_close`。用完要恢复就关掉预览（`pvwimgid` 随之从 URL
  去掉），路由与 query 就回到原样；页码是网格自己的状态，不在 URL 里，跳过页就要重新导航回原地址。
- **`open_image_preview` 一返回就截图，会截到弹窗淡入的半透明画面**，场景 / 网页壁纸也还没出首帧：等 1 s 左右再截，或先在宿主里求值确认
  在出帧。
- **`show_window` 会抢走用户当前窗口的焦点**，只在要让用户看到某个画面时用。到没到前台看结果里的 `visibilityState`（被别的窗口完全挡住、
  最小化时是 `hidden`）与 `hasFocus`。不会无条件 unminimize / show：CEF 的 restore 会把最大化的窗口还原。
- **测试工程只移除、不删除**：`projects_remove` 只调 `batch_remove_images`，不删磁盘文件；只动目录在仓库 `ignore/` 之下（且在
  `allowPrefix` 之下）的行，任务也必须是只导入这些目录、已结束的 `wpe-import`，有一行不符就整批拒绝、库不变。**绝不调
  `batch_delete_images`**（会连源文件一起删），`invoke` 里也不要调。验收后核对没有残留行与任务。
- **Windows 上壁纸窗口挂到 `WorkerW` 后 CDP 截不到图**：`screenshot target=wallpaper` 等帧超时（`[page]`）。这**不是**页面降频——
  2026-10-26 在页面内直接计时：rAF 稳定约 144Hz（dev 调试面板 `.debug-panel` 第一行有 MIN / AVG 帧率），fade 过渡 prep → enter 相隔
  10ms、提交由 800ms `transitionend` 触发。要测壁纸窗口的时序，在页面里装 `MutationObserver` / `performance.now()` 记时间线，再一次性
  读出，不要靠多次 eval 推算。验证壁纸窗口改用 `eval target=wallpaper` 读 DOM（`img.base` 的 `naturalWidth`、`<video>` 的 `paused` /
  `volume` / `playbackRate`、`.debug-panel` 的文字）。
- **截到全屏壁纸**：选中了壁纸窗口（`index.html?window=wallpaper`）。`main` 的规则是「应用自身页面（:1420、`tauri:` 或
  `tauri.localhost`）且路径不以 `.html` 结尾」；别用 `url:localhost:1420`，它会同时命中壁纸窗口。
- **`click` 是强制点击**：页面上的亀ちゃん吉祥物（`.kamechan-mascot`）是常驻浮层，经常盖住侧栏底部；点不到时检查选择器是否命中隐藏元素。
- **`eval` 查 DOM 少了某些条目**：工具箱里 `整理` / `检查更新` 是自定义 `comp`，渲染在 `.tool-row-comp` 而非 `.tool-row`。
- **截图全白**：页面还在加载；`eval document.readyState` 确认，或稍等后重截。
- **别靠包装 `window.__TAURI_INTERNALS__.invoke` 统计 IPC 调用**：它是不可写、不可配置的属性，赋值静默失败，计数恒为空，会被误读成
  「没有调用」；CEF 下普通 invoke 走 `fetch(ipc://)` 主通道，回退时走 `cef-ipc://` postMessage 桥，抓网络请求看不全。要观测调用次数 /
  顺序，用 `cocs/debug/DEBUG_INGEST.md` 的 debug ingest 插桩（前端 `sendDebugEvent`），本 skill 只负责驱动 UI。
- **下载行为**：原来的 playwright 连接会下发 `Browser.setDownloadBehavior`，把页面触发的下载截走、且断开后仍残留，CEF 的
  `CefDownloadHandler` 收不到。kabegame-dev 插件不发 `Browser.setDownloadBehavior`、不开全局 auto-attach，**预期不再劫持桌面 CEF 的
  下载，但未实测**；测 WebView 插件的页面自发下载前先实测一次，再改这条。
- **Android WebView 连过 CDP 之后，页面附件下载（含 http 的 `Content-Disposition: attachment`）都不再触发 `setDownloadListener` 的
  `onDownloadStart`**，WebView 照样发了请求、服务端看得到 GET，且改回 `default` 也无效（和 playwright 无关）。测页面自发下载必须先
  强制停止应用、全程不连 CDP，由人在手机上点，靠 logcat / debug ingest 被动观察。
- **安全**：调试端口一开，本机任意进程都能完全控制该 browser（读 cookie、执行任意 JS）。所以只在 **dev** 注入、端口**随机**、
  **发布包默认不监听**；要在 dev 下关掉就 `KABEGAME_CEF_DEBUG_PORT=0`，别把这个 env 写进 shell profile。app 侧还有
  `--remote-allow-origins=*`（Chromium 111+ 要求 CDP WebSocket 握手带白名单 origin，否则 403），仅在端口确实开启时追加。
  REST 只接受回环地址的请求，带 `Origin` 时只认 localhost / 127.0.0.1 / [::1]，`Host` 也只认这几个（防 DNS 重绑定）。
- **`cef-example` 不走这条路径**：它在 `examples/cef-example.rs` 里有自己独立的 `Settings`，改 `runtime.rs` 不影响它，也没法拿它验证 CDP。

## 相关

- `.cursor/rules/debug-empirically.mdc` —— 调试要跑真东西，lint 证明不了运行时行为。
- `cocs/debug/DEBUG_INGEST.md` —— 另一条调试路子：前端 / Rust 插桩事件汇总到 NDJSON，与本 skill 共用 `scripts/vite-debug-server.ts`
  这个 vite 侧通道（CDP 端口寄存）。
- `.claude/plans/tools/kabegame-chromium-lib.md` —— 本套工具的设计与实施记录。
- `src-tauri/tauri-runtime-kbcef/README.md` —— CEF backend 架构。
