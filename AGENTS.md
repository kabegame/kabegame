# AGENTS.md

## 建议阅读：Cursor 规则

本仓库的 **Cursor** 约束位于 **`.cursor/rules/`**（`.mdc` 文件）中。它们是使用 Cursor 开展工作时的规范规则，会始终应用（或按路径范围应用）。

**进行实质性代码或配置修改之前：** 请阅读 `.cursor/rules/` 中适用于所编辑区域的 `.mdc` 文件（若范围不明确，则阅读全部文件）。如存在 `.claude/rules/`，也应将两者一并视为强制要求。

**约定发生变化时：** 同步更新 `.cursor/rules/` 和本 `AGENTS.md`，确保二者不存在冲突——在此处或导入文件中同步关键要求，并继续将 Cursor 规则作为编辑器强制行为的唯一事实来源。

这是代码库的索引。进行变更时，请记得同步更新这些文档。
@cocs/README.md

## 项目简介

Kabegame 是一款跨平台动漫壁纸爬取与管理工具，使用 **Tauri 2**（Rust 后端）和 **Vue 3** 构建。它支持 Windows、macOS、Linux、Android 和 web，**不支持 iOS**。爬虫插件使用 **JavaScript/TypeScript** 编写，运行于嵌入式 V8（deno_core）后端（或 WebView 后端）。

## 架构

### 单体仓库布局
- `apps/kabegame/` — Vue 3 前端（Vite、Pinia、UnoCSS、`components/ui/` 下基于 reka-ui 的组件库）
- `apps/wpe-scene/` — 场景壁纸宿主（纯 TS + Vite，P3 进行中）：构建进应用 `resources/wpe-scene`，主窗口 / 壁纸窗口以 `file:` iframe 加载；见 [场景壁纸文档](cocs/wpe/WPE_SCENE.md) 的 [scene/HOST.md](cocs/wpe/scene/HOST.md)「场景宿主」
- `apps/kabegame-dev-mcp/` — dev 工具的 stdio MCP（`kabegame-dev`，Deno 直接跑 TS、不构建，`.mcp.json` 拉起）：探活、截图 / 求值 / 调应用命令 / 读写设置、场景渲染与画面哈希、测试工程导入移除、读应用日志；只经 `src/client.ts` 调 vite 上 `kabegame-dev` 插件（`scripts/kabegame-dev/`）的 `/__kabegame_dev/*` REST，见 `.claude/skills/kabegame-chromium/SKILL.md`；`src/renderFrames.ts` 是按帧批量渲染场景的独立 CLI（进程内连同一个 MCP 工厂、每帧调 `render_scene`）；`src/buildSceneHost.ts` 重建 dev 场景宿主产物并换进 `target/debug/resources/wpe-scene`（dev 只在启动时构建一次宿主，改了 `apps/wpe-scene` 不用重启 dev）
- `.claude/mcps/` — 仓库自带的 Python MCP（uv 管依赖，`.mcp.json` 拉起）。现有 `wpe-renderdoc`：常驻共享的 Wallpaper Engine（`ensure_running`、不关不杀）、本会话的测试窗口、抓 RenderDoc 帧（`capture_wallpaper` / `capture_sweep`，机器级抓帧锁、不抢占）与无界面回放分析；见 `.claude/mcps/wpe-renderdoc/README.md`
- `packages/` — 共享前端包与插件开发子仓库；详见 [packages/AGENTS.md](packages/AGENTS.md)
- `src-tauri/kabegame-core/` — `kabegame-core`：共享 Rust 库（爬虫引擎、插件系统、存储）
- `src-tauri/kabegame/` — Tauri GUI 应用（桌面端 + Android）；命令行也在这里：`src/cli/`（cargo feature `cli`，只有桌面 `standard` 打开）是 `kabegame --cli <子命令…>` 的实现，`src/bin/kabegame-cli.rs` 是装在主程序旁边的薄封装 `kabegame-cli`（等同于 `kabegame --cli`，三个桌面平台的安装包都带）
- `src-tauri/tauri-runtime-kbcef/` — 桌面端 Tauri CEF runtime 适配器
- `src-tauri/tauri-plugin-*/` — 自定义 Tauri 插件（picker、pathes、share、wallpaper、task-notification、cursor、sysmedia），与应用和共享 Rust 库同级；`sysmedia` 照 Tauri 官方插件模板的跨端写法（`desktop.rs` / `mobile.rs`），读系统「正在播放」推平台无关的读数（macOS 经嵌入的 mediaremote-adapter，Linux 读 MPRIS，Windows 的 SMTC 待迁入），WPE 媒体集成的投影仍在应用的 `wpe_media`；`cursor` 轮询全局光标，网页壁纸 / 场景宿主的 iframe 自己登记后由 Rust 把原生鼠标直接注入那个 frame（CEF 补丁 11，图库预览与桌面壁纸窗口同一条路），见 [WPE 导入文档](cocs/wpe/WPE_IMPORT.md)「鼠标」
- `src-tauri/wpesl2wgsl/` — Wallpaper Engine 着色器（WPESL）→ WGSL 翻译器，编成 wasm 给场景壁纸渲染器用、不链进应用；见 [场景壁纸文档](cocs/wpe/WPE_SCENE.md) 的 [scene/COMPILE.md](cocs/wpe/scene/COMPILE.md)「着色器翻译器 `wpesl2wgsl`」
- `src-tauri/wpefont/` — 场景文本的字体引擎：FreeType 2.14.3（`third/freetype`）+ HarfBuzz 15.0.0（`third/harfbuzz`）+ C 胶水，编成 wasm 给场景宿主用、不链进应用；见 [wpefont 说明](src-tauri/wpefont/README.md)
- `src-tauri/tauri-plugin-wemt/` — Windows 窗口壁纸的 WorkerW 挂载插件；主应用不再对 Progman 图标层反复修正 Z-order，见 [挂载说明](cocs/wallpaper/WINDOW_MOUNT_WEMT.md)
- `src-crawler-plugins/` — JS/TS 爬虫插件子仓库，一个单独的 pnpm workspace 根
- `src-tauri/kabegame/packages/kabegame-plasma-wallpaper-plugin/` — Linux 插件模式的 Plasma 6 壁纸插件（C++ QML 模块 + KPackage）：找 Kabegame 的 PipeWire 壁纸节点铺满显示、把桌面上的鼠标发回；`deno task build:plasma-plugin` 构建，随应用 resources 分发，切到插件模式时由应用按修订号装进用户目录，deb 卸载时删掉；见其 README
- `src-tauri/kabegame/packages/kabegame-gnome-shell-extension/` — Linux 插件模式的 GNOME Shell 扩展（GNOME 42–51）：把 Kabegame 的壁纸窗口放到桌面、经 D-Bus 报窗口位置；`core.js` 加 45 之前（`legacy.js`）或之后（`esm.js`）的包装，由应用 `include_str!` 编进程序，切到插件模式时按 Shell 版本拼好装进用户目录；见其 README
- `src-tauri/kabegame/packages/kabegame-android/` — Android Studio 工程（手工维护、git 跟踪，不要 `tauri android init` 重建）。Tauri 约定的位置是 `gen/android`，靠 tauri 补丁 22 的 `TAURI_ANDROID_PROJECT_DIR` 搬到这里（安卓模式下由 `mode-plugin.ts` 设置，路径的唯一来源是 `scripts/paths.ts` 的 `ANDROID_PROJECT_DIR_REL`）；见 [CLI fork 文档](cocs/tauri/TAURI_CLI_FORK.md)
- `src-tauri/kabegame/packaging/` — 各平台安装包的打包素材，路径由 `tauri.conf.json.handlebars` 与 `build.rs` 引用：`linux/`（`common/` 是 deb 与 rpm 共用的：desktop 条目、`.kgpg` 的 MIME 定义、卸载后脚本 `postrm.sh`；`deb/` 只有 deb 的安装后脚本；`aur/` 是 AUR 的 `kabegame-bin`，由 `.github/workflows/aur-publish.yml` 发布）、`macos/`（打包时合并的 `Info.plist`、裸可执行文件与 helper 内嵌的 plist，`dmg/` 是安装镜像的背景图）、`windows/`（内嵌的 app manifest，`nsis/` 是安装钩子）
- `third-patches/` — 带编号的补丁序列，用于保持 `third/` 子模块gitlink指向上游，但运行时附带仓库的补丁

### 关键架构规则
**进程模型**——Kabegame 运行时涉及以下进程：

| 进程 | 平台 | 职责 |
|---|---|---|
| `kabegame`（主应用） | 全平台 | **唯一的业务状态属主**：Storage、PathQL 查询引擎、任务调度（V8 插件在本进程内每任务独占线程运行）、事件广播。桌面端同时是 CEF browser 进程，并开 app IPC 服务端（Windows named pipe / Unix socket）与可选的应用 Web 服务器。启动时若检测到同数据目录已有实例，经 IPC 转发「显示窗口」/「导入 `.kgpg`」后立即退出 |
| `kabegame-cef-helper` | 桌面 standard | CEF 子进程，全部是主进程的直接子进程，由 `browser_subprocess_path` 派生、`--type=` 区分角色：`gpu-process`、`utility`（NetworkService / StorageService，按需再起 AudioService / VideoCaptureService 等）、`renderer`（每个 browser / 站点一个；子 frame 不跨 browser 复用 renderer，CEF 08，包括畅游与爬虫窗口里的第三方 iframe），**不持有任何业务状态**。CEF profile 目录 dev 为 `~/.cache/kabegame-cef-dev`、prod 为 `~/.cache/kabegame-cef`，所以 dev 与已安装版可同时运行、各带一套 helper。主界面、畅游窗口、WebView 爬虫任务窗口（`crawler-<task_id>`）都是主进程里的 CEF browser，页面跑在 helper renderer 中，经 Tauri IPC 回到主进程。位于 exe 旁（Linux release 为 `/usr/lib/kabegame/`）；Linux 禁用 zygote，每个 renderer 独立启动 helper |
| `kabegame-cli`（即 `kabegame --cli`） | 桌面 | 主程序以命令行模式运行的独立进程：第一个参数是 `--cli` 时，`main()` 在单实例转发、CEF 初始化与建窗口之前就进入命令行，不起 CEF、不建窗口、不唤起正在运行的主窗口。`kabegame-cli` 只在参数前补 `--cli` 交给主程序：Unix 上 `exec` 成主程序，Windows 上是控制台程序，启动主程序并等它结束、转发退出码（Ctrl+C 由主程序处理）。碰数据库或主程序运行时状态的操作优先经 app IPC 交给主程序；主程序未运行、协议不兼容或数据目录不同时才在本进程初始化，可用 `--via auto\|app\|local` 控制。`pathql query` 是只读例外：忽略 `--via`，总在本进程以不迁移的只读 Storage 执行 |
| 外部集成 | 桌面 | 通过 app IPC 或应用 Web 服务器（JSON-RPC画廊查询 / SSE事件订阅 / MCP）连接主程序，不直接碰数据库 |

形态差异：**Web 版**的 `kabegame` 以 `web` feature 构建为无 Tauri、无 CEF 的控制台服务器进程，浏览器即前端；**Android** 只有一个 app 进程（系统 WebView 的渲染进程由系统管理），不开 app IPC 服务端，也没有 CLI；畅游使用独立 `SurfActivity`，外部内容页是该 Activity 的 Tauri webview（wry 的 `addJavascriptInterface` IPC 被换成只收主框架消息的 `addWebMessageListener`），顶部导航栏是原生 Kotlin 控件。

主进程内部，HTTP、Tauri、Web JSON-RPC 与 app IPC 只是协议入口，统一复用共享命令层，不建立平行业务后端；桌面端应用 Web 服务器复用 web JSON-RPC 注册表，并在同一端口提供 SSE、媒体文件与 MCP。相关类型、变量、事件、端点与文档统一使用 app / backend / IPC 语义。

**IPC 权限与事件**——主窗口与壁纸窗口的本地应用页免 ACL（`lib.rs` 对 `main` 与壁纸窗口 label 池 `wallpaper::WALLPAPER_LABELS`（`wallpaper`、`wallpaper-1` … `wallpaper-7`，窗口模式每块屏一个壁纸窗口）逐个调 `Builder::acl_exempt_webview`，tauri 补丁 17，只认本地来源的主 frame；按 label 判断壁纸窗口一律用 `wallpaper::is_wallpaper_label`，capability 的窗口列表与池同步，见 [多显示器壁纸](cocs/wallpaper/MULTI_SCREEN.md)），新增只给它们用的命令只需注册进 `generate_handler!`；畅游、爬虫、网页壁纸调用的命令仍要写进对应 `permissions/*.toml`，它们能 `listen` 的事件名由 capability 里 `core:event:allow-listen` 的 `{ "event": … }` 作用域限定（补丁 15）。capability 默认只对主 frame 生效（`frames`，补丁 16，frame 由 runtime 经请求 extension 上报，页面无法伪造）；CEF 下每个子 frame 都无条件注入 Tauri 的 IPC 桥（补丁 19），子 frame 能调什么只看 `frames` 为 `sub` / `any` 的 capability，监听登记、事件、Channel 消息与回退响应都送回发起调用的那个 frame（补丁 18，子 frame 销毁时清掉它的监听）。JS 事件按接收方 webview 身份投递，前端 `listen` 传 `target` 没有作用，`emit_to(<label>)` 只送到该 label 的 webview / 窗口（补丁 14）。详见 [ACL 文档](cocs/tauri/TAURI_ACL_PERMISSION_SYSTEM.md)。

**第三方补丁序列**——工作流与目录级约束见 [third-patches/AGENTS.md](third-patches/AGENTS.md)。一般预期third是脏的，third-patches才是我们工作的地方，除非bump跟上游。

**packages 子仓库**——维护边界和目录级约束见 [packages/AGENTS.md](packages/AGENTS.md)。

**文件类型的唯一事实来源：**
- `images.type` 一定非空、小写、去掉首尾空白且形如「主类/子类」（两段非空），所有生产写入必须经 Rust `normalize_stored_media_type`（当前由 `Storage::add_image` 调用），不能依赖遗留数据库默认值。查询直接读列，不再包 `LOWER` / `COALESCE`；媒体分类按主类分三类互补（`video/*` 视频、`x-wpe/*` WPE、其余图片），用绑定模式串的 `images.type GLOB ? AND images.type NOT GLOB ? AND images.type NOT GLOB ?`（视频与 WPE 走 `idx_images_type`，图片沿排序索引取满即停），格式保持 `SUBSTR`，避免占比不低的类型走索引再整体排序，详见 `cocs/provider-dsl/RULES.md`。
- `kabegame_core::media::image_type::MEDIA_FORMATS` 是唯一的格式表，包含格式键、标准 MIME 值、扩展名、别名和支持标志。`images.type` 存储 `image/jpg` 和 `video/mov` 等格式键；仅在需要标准 MIME 的边界（HTTP Content-Type / Android MediaStore）使用 `mime_from_format`。
- 在 Rust 中使用 `kabegame_core::media::image_type::*`（例如 `is_image_by_path`、`supported_image_extensions`），不要硬编码扩展名或 MIME 值。前端使用 `get_supported_image_types` Tauri 命令；其 `mimeByExt` 的值仍为标准 MIME。
- `supported_video_extensions()` 始终返回内置视频列表。前端 `isVideoMediaType` 通过检查 `type.startsWith("video/")` 决定图库展示。
- 格式表也包含目录型条目 `x-wpe/video` / `x-wpe/web` / `x-wpe/scene`（`extensions` 为空，不可按扩展名摄入）：这类行的 `local_path` 是 Wallpaper Engine 壁纸**目录**；入库只有一个函数 `crawler::wpe_import::ingest_wpe_dir`，收集入口 `wpe-import`、本地导入、插件下载都经 `postprocess_downloaded_image` 的目录分支（`PostprocessSource::Path` 的 `path` 是目录）进来，文件夹同步直接调用：行的 `plugin_id` 恒为 `wpe-import`、metadata 恒为 `project.json` 原文（调用方的 `metadata_id` 忽略，去重命中也不改挂），`hash` / `size` 是目录哈希与目录总字节数（`wpe::dir_hash`，存量行由回填作业 `wpe_dir_hash` 重算）；原地入库不动目录，只有下载产物（`downloadImage(VFS 目录, { relocate: true })`）会被整目录移到下载目录、去重命中时删除；本地导入与文件夹同步把壁纸目录当一个条目，不下钻、不建子画册；桌面应用 Web 服务器的 `/file` 对这类行返回文件清单、对目录内文件流式返回，供 `kabegame-server` 插件把壁纸传到另一台机器；视频行的 `compatible_path` 始终有值（入口视频本身或兼容副本），所有播放端只走它；`x-wpe/web` 行 `compatible_path` 为空：图库预览（主窗口）与桌面（壁纸窗口）一律是 `WpeWallpaperContent` 里的 `file:` iframe（都经 `ImageContent` 的 wallpaper 形态、缩略图打底；桌面外面再套一层管铺放与过渡的 `Wallpaper`），同一套组件与代码路径，`src` 直接取壁纸目标的 `webEntry`（`build_wallpaper_target` 用 `wallpaper::web_entry` 现算），壁纸窗口不再整窗导航，鼠标由 iframe 自己向 `tauri-plugin-cursor` 登记后 Rust 直接注入（应用页能赋 `file:` iframe 靠 CEF 补丁 05，iframe 里的页面读同目录靠 04，两个窗口建窗前都登记）；用户属性照 WPE 由父页面推送：`WpeWallpaperContent` / `WpeSceneView` 经 `useWpeStateDelivery` 调 `wpe_web_get_state`（只给应用页）取状态、订阅变化，`postMessage` 推给 iframe 里的 WPE 垫片 `wpe_shim.js`，父页面持有就绪标志（iframe 第一次真实 load 推整份、之后只推增量，页面自己 reload 不重推）；垫片用 CEF 注入的子 frame 桥只做答 ping、订阅音频 / 媒体、登记原生鼠标（`file:` 来源 + `frames: "sub"` 只给 `wpe-web-capability`，`listen` 只放行 `wallpaper-ping` 与 `wpe-scene-clear-storage`，事件只投递到这个 iframe、iframe 销毁时监听随之清掉），媒体订阅按调用方文档 URL（`tauri::ipc::CallerOrigin`）认出是哪张（文档 URL 由 CEF 补丁 07 在建子资源工厂时捕获，闸门同样据此判发起方）；音频 / 媒体数据由垫片调 `wpe_web_media_subscribe` 交出 Channel 订阅，订阅按调用方 frame（`tauri::ipc::CallerFrame`，tauri 补丁 18）归属、`SubframeDestroyed` 即释放（只 Windows 有数据源）；`file:` 闸门不再按 webview 存根目录，而由应用注册的解析器从库推出（`wallpaper/wpe_web_dir_index.rs`：启动时走 `idx_images_type` 建表、随图片事件维护），文档只能访问自己的壁纸目录与它的用户选择，应用页发起的 iframe 导航只能落进库里某个网页壁纸目录，没有 HTTP 目录服务；图库媒体（原图 / 缩略图 / 兼容副本）在桌面 CEF 直接走 `file://`（CEF 补丁 06 给应用页补 `file:` 子资源工厂，运行时闸门按发起方分档：应用页主 frame 的子资源免检，子 frame 导航与 `file:` 文档按网页壁纸目录索引裁决；三个桌面平台的主窗口与壁纸窗口（只 Windows / macOS 有）都登记 05），应用页 `fetch(file:)` 由 06 私有 CORS 列表和运行时跨源白名单放行；复制兜底直接读取 `file://`，三个桌面平台的拖出都走 CEF 补丁 03 的真实文件链路（Windows 为 `CF_HDROP`），Web 版保留 `DownloadURL`；插件文件由 Tauri `read_plugin_file` 命令读取，桌面不启动本地 HTTP 文件服务；**WPE 壁纸由 cargo feature `wpe` 控制**：桌面主程序（`standard`）开启，命令行在主程序里、同样带它，Android / Web 不开（`wpe::{discover, scan, recognize, locale}`、内建插件 `wpe-import` 与应用侧 WPE 命令都不编译），`x-wpe/*` 行在这两端只显示预览图；音频数据三个桌面平台都有（macOS 14.2+ 为 Core Audio 进程 tap，Linux 为 PipeWire 输出设备监听）、媒体数据三个桌面平台都有（Windows 为 SMTC，macOS / Linux 经 `tauri-plugin-sysmedia` 读 Now Playing / MPRIS），桌面鼠标三个桌面平台都有（Linux 读不到全局光标：桌面上的由 Plasma 壁纸插件（GNOME 下由 Kabegame 的 Shell 扩展、layer-shell 桌面下由背景层 surface 的 `wl_pointer`）、主窗口里的由主窗口页面交给应用，都经 `tauri-plugin-cursor` 的外部指针来源 `push_external_pointer` 注入，插件与页面的那几路先进 `wallpaper/manager/pointer_socket.rs`），Linux 的桌面壁纸走插件模式（Plasma：离屏渲染 + PipeWire 推流，见 `.claude/plans/plasma-pipewire/README.md`；GNOME：普通壁纸窗口由 Kabegame 的 Shell 扩展挂到桌面，扩展源码 `src-tauri/kabegame/packages/kabegame-gnome-shell-extension/`（GNOME 42–51，45 前后两份），切到插件模式前查 Shell 版本、扩展不在线就帮用户安装，插件模式里发现扩展不在线就退回原生模式，后端 `wallpaper/manager/gnome/`）；其余 Wayland 桌面只要合成器暴露 `zwlr_layer_shell_v1`（Hyprland、Sway、niri 等），原生模式就是自渲染：离屏壁纸窗口的帧直接提交到每个输出的背景层 surface，没有插件模式，「自渲染模式」按桌面算（`rendered_wallpaper_mode` / 能力表 `renderedMode`），不要写死 `window` / `plasma-plugin`，见 [layer-shell 文档](cocs/wallpaper/LINUX_LAYER_SHELL.md)；手选文件夹只看自身与向下两层；网页壁纸的用户属性存于 metadata 的 `userProperties`，改写走 `rewrite_image_metadata` 并发 `metadataId` 补丁；任何把 `local_path` 当文件用的地方都必须先按 `is_wpe_type` 分流（见 [WPE 导入文档](cocs/wpe/WPE_IMPORT.md)）。

**插件 PathQL 来源寻址**——`plugin://installed/<id>/<version>`、`plugin://byStore/<sourceId>/<id>/<version>`、
`plugin://byPreview/<token>/<id>/<version>` 统一提供 `icon` / `description_template` / `doc` / `changelog` / `asset` / `provider` / `recommended`。
根 fetch 保持已安装插件 lite 列表，根 list 只显示 `installed` / `byStore`；预览 token 不可列举。
资源 provider 只保存 `PluginCoord`，每次读取经 `PluginManager::resolve_plugin_file` 重新解析，版本不符为空；
商店来源只读本地 `store_plugin_cache`，任何子资源都不得下载或请求网络。各路径段单独编码，不保留旧的仅 id 路径。
详见 `.cursor/rules/plugin-resources.mdc` 和 `cocs/mcp/MCP_SERVER.md`。

**图片事件协议**——`images-added { seq, images: ImageInfo[] }` 只表示图片行插入，`images-deleted { seq, imageIds }` 只表示删除；字段变化统一按 id 合并为 `{ id, ...camelCase字段绝对值 }`，一张发 `image-changed { seq, patch }`，多张发 `images-change { seq, patches }`，空补丁不发。图片事件不再带 reason 或归属 id 列表；隐藏与收藏仅从画册成员事件推导；删除 / 清理任务时为原属图片发 `taskId: null` 补丁。前端按事件内容与查询 / 排序 / hide 判断相关性，不能证明无关就刷新；整理与迁移循环改造留待后续。

画册表按增删改对齐：`albums-added { seq, albums }` 携带完整行，`albums-deleted { seq, albums: [{ id, ancestorPath }] }` 只带被删根，`album-moved { seq, id, oldAncestorPath, newAncestorPath }` 只带移动根；其它字段按 id 合并为 `album-changed { seq, patch }` / `albums-change { seq, patches }`，补丁只含实际变化字段，永不含 parentId / ancestorPath。移动按前缀改写已持有的子孙路径，移动根的 parentId 取新路径倒数第二段。成员真实增删发 `album-images-added` / `album-images-deleted`，`album-images-change` 只表示实际改序，均为 `{ seq, albumId, ancestorPath, imageIds, imagesDeleted? }`；无 reason、hide/unhide 派生事件或按隐藏状态拆分。隐藏 / 取消隐藏只是隐藏画册自身的成员增删，不带其它画册与图片行：hide 开启的观察方一律刷新，关闭时只按 imageIds 打 isHidden 补丁；整行删图引起的成员删除带 imagesDeleted: true，不作为取消隐藏补丁。删画册不补发空排序事件，写命令不再返回 albumChanges。

**ImageGrid 视图写操作**——可能改变当前结果集的写操作必须经 `ctx.mutate(() => ...)`；写命令不带 `view`、不返回快照、照常广播事件，`mutate` 在操作完成后作为用户操作请求行与总数，结果仍从数据源落地。行与总数是 `services/kbEvents` pathql 核心上某个 key 的观察方（`usePathqlLooker`，行读 `pathql_fetch`、总数由 `useLookAll` 观察 `pathql_all` 计数批（分子与 adapter 可选分母在同一读快照中读取）），只看数据不发请求：观察方注册过滤器（adapter `refreshOn`，每条只对一种事件），新增按完整行与查询判断（任务 / 畅游另比归属，画册由成员事件刷新）；字段补丁按 `imageViewRelevance` 依赖表判断，表外字段保守刷新；ImageGrid 用 `deletedTrigger` 追加删除判断：行只在当前持有行命中时刷新，总数与其它只有计数的观察方默认任何删除都刷新；画册 adapter 标记 `deletesViaMembership`，总数只由本画册成员删除定位，不追加全局删除触发。核心对每个 key 用统一 500ms 窗口，窗口内任一过滤器同意就刷新一次并推给全部观察方。唯一请求入口是 `pathqlRequest$.next([kind, key])`，next 即返回、不等待；主动请求只有事件窗口与用户操作（路径变化、手动刷新、`mutate` 等）两条通路，前端不区分操作是否写入。每个 key 维护 pending 窗口：序号递增、可并行，任一请求返回即取消它之前的全部 pending；观察方看到最后可得的数据，`loading` / `error` 只属于最新请求，失败统一经观察方 `onError`。只改展示字段的操作走 `ctx.patch`；后端字段补丁经 `kbEvents` 的 `imagePatches$`（`image-changed { patch }` 与 `images-change { patches }` 共用字段补丁窗口，收藏与隐藏画册的 `album-images-added` / `album-images-deleted` 分别推导 `favorite` / `isHidden`、各自合并成 `imageId → 字段`，只打到已在手的行与预览对象，不发请求；必须传 `patchHidden`，网格在 hide 关闭时才打隐藏补丁，hide 开启时由成员事件刷新剔除，裸 id 预览始终打补丁且字段事件不重解析）。收藏在普通视图只补丁，收藏画册自身、无画册条件与树系统区 / 相应侧栏才刷新；有效标签搜索无法判断成员画册类型，仍对所有成员增删保守刷新。画廊、任务与畅游共用 `noAlbumTriggers`（跳过隐藏与带 `imagesDeleted` 的成员删除），四个网格共用 `labelSearchTriggers`。画册网格不听自身改名 / 移动，排序只在 `by-album-order` 下刷新；裸 id 预览与标签面板跳过收藏 / 隐藏及排序的重读。前端不再有全局事件聚合器或本地事件投递：写入方只请求自己观察的 key，其它观察方等后端事件。预览内的 `ImageLabelsPanel` 标签增删不走 `mutate`（避免替换底层列表跳页），面板作为自身 key 的观察方在增删后请求，详见 `.cursor/rules/view-mutation.mdc`。

**插件变更事件与推荐导入态**——事件统一为 `plugin-added` / `plugin-changed` / `plugin-deleted`。
`plugin-changed` 使用 `{ pluginId, changes }`：覆盖安装传必含 `version` 的完整插件 JSON，推荐导入态只传
`recommendedConfigs: { <path>: { imported } }`。运行配置 add / update / delete / copy 经 core 共享命令比较写前后状态，
范围为受影响 id 的已安装包与本地有包的商店缓存，不触发下载；每次写入每插件最多一条，仅含变化路径，优先取已安装新状态。
写库提交后先发推荐导入态的插件事件，再发配置事件。插件 store 只合并含 version 的变更；推荐配置通过 `useRecommendedPresets` 观察来源版本路径的 `recommended` rows，
只对同插件含 `version` 或 `recommendedConfigs` 的事件刷新，新 key 请求一次，失败保留已有内容。详见 `.cursor/rules/plugin-resources.mdc`。

**运行配置写操作**——新增、导入、复制、编辑、定时开关和删除统一经 `services/runConfigWrites.ts`，命令只接收业务参数，直接返回保存后的单行（删除返回 null），写库提交后照常广播事件。列表由 `usePagedRunConfigs` 作为一个 `usePathqlLookAll` 观察方，同批读取累计窗口行与总数；`start` / `loadMore` 通过 `pathqlRequest$` 发请求，加载更多以已落地页加一为目标，失败重试同一个 key。写后不主动刷新，`auto-config-change` 与任务刷新信号由核心统一 500ms 窗口重读；任务新增带 runConfigId、任意状态变化和删除为刷新信号，张数、错误与结束时间只补丁 `lastTask.id` 匹配行的展示字段。页头失败数观察 `run_configs://last`，详情弹窗观察编码后的 id 路径；任务列表同批观察累计窗口与总数，新增 / 删除 / startTime 变化刷新，进度等 diff 就地补丁；状态计数观察 tasks://status，新增 / 删除 / status 变化刷新；详情观察任务 id，删除重读、其它 diff 补丁。任务关联配置名直接订阅配置事件，无代数号或缓冲，改名按 id 读取、删除清空；抽屉删除 / 清空成功后只请求自身列表与计数 key。IPC 与 CLI 保持原请求及单行/null 返回，配置事件的全局 `seq` 保留但观察方按前端请求序号落地。详见 `cocs/downloader-tasks/TASK_DRAWER_LOAD.md`。

**画册数据按需查询**——前端不得持有全量画册列表或全量计数。树与选择器统一复用 app 侧 `AlbumTreeView` / `AlbumPicker`，按目录分页查询 `albums://`（过滤段 `parent/<id>` / `roots` / `album_kind/<kind>` / `search/<q>` 各折叠一条 where，多个类型用 `~any/.../~or/.../~end` 取 OR；末尾 `x<页大小>x/<页码>` 切页，默认按创建时间排序，分页节点不得重写过滤；搜索不另起平铺列表，树的每层与 `~~/children` 都叠加 `search/<q>`，自身或子孙命中才保留）。树数据源 `TreeQuerySource` 只描述查询、解析与单事件 `refreshOn`，模型用 `usePathqlLookMany` 观察每个可见分支的已加载页，一页一个 `pathqlAllKey`，只经 `pathqlRequest$` 发请求。收起停止观察、保留句柄和数据，再展开重读；换 key 或读取失败保留上一份子项。侧栏隐藏停观察、恢复整组重读；高级查询的候选树在下拉面板里、事件过滤器为空，每次展开读一次、打开期间不随事件刷新，不另设纯净列表缓存。`expand` / `loadMore` / `refresh` 的 Promise 由模型自己的等待表完成，核心不提供请求并等待。

计数：结构页以一批 `pathql_all` 同快照读取画册行与 `…/~~/children[/<类型段>]` 的 `child_count`；`TreePage.extra` 独立批次读取本页行（用于零计数补齐）与 `…/~~/images[/hide]` 的 `image_count`。两种分组均在 `~~` 子查询边界之后按画册 `GROUP BY`，不使用 `list_with_count`。行与子画册数先渲染，图片计数按 key 打补丁并在结构刷新后保留；标签目录显示直接子画册数，图片查询不为标签目录出行。成员事件只刷新相关可见目录的 extra：普通分区按根节点归属判断（根未知保守刷新），系统区只认收藏 / 隐藏；带 hide/ 的计数对隐藏成员增删整体刷新，隐藏画册带 imagesDeleted 的删除交给各原属画册定位。排序不刷树计数，字段补丁只刷已持有行的 page；增删移动按路径刷新行与 extra；路径缺失按通配，移动同时考虑新旧 `ancestorPath`，某父目录只匹配严格后代。口径与 `images://gallery/[hide/]album/<id>`、`album-tree/<id>` 的 entry 总数一致；子树判断用 `ancestor_path` 前缀区间走索引（见 `cocs/provider-dsl/RULES.md` §2.1）。画册页头部用 `useAlbumQuery` 观察两个 `all` key：详情 / 祖先 / 子树数同批，图片计数按落地类型独立观察；事件以自身完整 `ancestorPath` 判定祖先链或严格后代，用户刷新由 composable 等待两段请求完成。页头详情只关心自身补丁与祖先结构补丁、子孙增删移动；计数按类型：label_dir 只听直接子画册结构增删移动，label 只听自身成员增删，其余听子树成员增删、严格子孙删除及跨子树边界移动，改名与空子画册新增不刷新图片计数。其它一次性读取仍用 `services/albums.ts`，不得新增全量 store。隐藏等全局过滤只能用路径表达，不得新增计数列、SQL 视图或专用计数命令。

**按颜色排序**——每张图入库时算一份色盘（最多 5 个代表色 + 占比，`images.palette` 存 JSON 文本 `[[rgb, 百分比], …]`，同时是列表字段，详情「基本信息」据此画色带）。色盘只在入库时算一次（升级时存量图由回填作业 `image_palette` 补一次，只处理 `palette IS NULL` 的行、算不出的不重试），之后不随缩略图、封面或用户属性自动重算；要更新由用户在整理里勾「重新计算代表色」（`recompute_palette`，范围内不被本次删除的每张都重算，算不出的保留原色盘，色盘没变不写不发补丁，计数 `palettes_updated` 独立），它与回填共用 `storage/images.rs` 的 `PaletteSourceRow` / `store_recomputed_palette`，不要另写一份。计算、色差与距离都在 `kabegame_core::media::palette`，是唯一一份实现：距离 = 色盘各颜色到参考色的 OKLab 色差（明度折半）按占比加权平均，0–65535，65536 留给没有色盘。色桶表 `color_buckets`（主键即 rgb；12 个基本色桶 + 用户保存的最多 24 个）与关系表 `image_color_distances` 有一条不变量：**每张图对每个色桶恒有一行**，没有色盘的图是 65536，排在最后而不是消失——按色桶排序是 INNER JOIN，靠它才不丢行、不改总数。维持它的写入只有三处且各自在一个事务里：v052 给存量图铺行、`Storage::add_image`（图片行 + `write_color_distances`）、保存色桶（色桶行 + 全库距离）；回填与整理重算只经 `store_recomputed_palette` 改写已有行（`palette` 列 + 距离同一个事务）；不要在这几处之外写这两张表，也不要把 `write_color_distances` 放到写图片行的事务之外。**新的入库入口必须调 `media::palette::compute_for_row` 并把结果填进 `ImageInfo.palette`**（填 `None` 能编译，但这张图永远没有色盘）；类型从哪里算只在 `source_for_row` 一处（图片读缩略图、GIF 原文件抽帧、视频均匀抽 8 帧、WPE 网页 / 场景取 `schemecolor` 作者值再退到预览图），失败一律当作没有色盘、不阻断入库。排序有两个段，对同一个颜色给出同一个顺序：`sort/by-color_0x<rrggbb>` 只认色桶，连关系表、沿 `idx_image_color_distances_bucket` 读（不是色桶的颜色得到空集，不会自动退到现算）；`sort/by-any-color_0x<rrggbb>` 认任何颜色，按宿主函数 `kb_palette_distance` 对全部候选行现算再排序，不落任何状态。**用哪个段由调用方选**，后端不判断：前端只在 `colorSortFor` 一处按色桶列表（观察 `color_buckets://`，听 `color-buckets-change`）决定，色桶列表变化时由查询行校正当前排序段；收藏视图与轮播路径只存路径，不会替用户建色桶，只有 `add_color_bucket` / `delete_color_bucket` 改色桶表。两个排序 provider 的属性值带 `0x` 前缀：引擎会把看起来像数字的属性值转成数字（`000000` → 0）。回填发 `palette` 字段补丁，前端字段依赖表已登记它只影响颜色排序的视图。基本色桶的 rgb 发版后不宜再改：改它等于换色桶，要迁移重算这些色桶的全部关系行。详见 [色盘文档](cocs/gallery/COLOR_PALETTE.md)。

**桌面端和 Android 端的视频导入都使用 rsmpeg/FFmpeg（仅排除 iOS）：**
- 桌面端构建（Windows/macOS/Linux 上的标准版）会链接 rsmpeg/FFmpeg，用于预览图压缩和视频尺寸读取（使用 `deno task build:ffmpeg` 产生的本机静态库）。
- **Android 也会链接 rsmpeg/FFmpeg**——aarch64 静态库由 `deno task build:ffmpeg --target android` 交叉编译（使用环境中的 NDK；输出位于已被 git 忽略的 `bin/android/arm64/FFmpeg-build/`，可通过命令重现，不会提交）。`rsmpeg`/`rusty_ffmpeg` 使用 `cfg(not(target_os = "ios"))` 条件门控。
- 视频缩略图（`compress::generate_video_thumbnail`，「当前形态」看 `is_current_video_thumbnail`）因平台而异：**桌面端** = **首帧 JPEG**（解码复用 `media::decode::decode_first_video_frame`，最长边 ≤ 512；`x-wpe/video` 取 `compatible_path` 的首帧、解不出才退回作者 `preview.*`），网格只显示静图，悬浮时 `ImageContent` 的 `poster` 形态才在静图上挂原视频（comp → local），停了就卸载；前端**按缩略图本身决定放什么**：是图（jpg、WPE 预览）走 `poster`，是旧版本的 mp4 短片或就是原视频走视频形态。旧形态由 v053 登记的回填作业 `video_thumbnail_frame` 重做并删除 `thumbnails_dir` 里的旧文件（只在桌面）。**Android** = 10fps 动画 **GIF**（`run_ffmpeg_gif`：`fps,scale,palettegen,paletteuse`），因为 Android 网格不存在悬停交互——前端显示在 `<img>` 中（`ImageContent.vue` 的 `mode==='gif'`），角标只作静态指示。Android FFmpeg 构建会启用 GIF 编码器/封装器以及 palettegen/paletteuse/fps 过滤器。
- Android 通过 `ContentIoProvider.open_fd(uri)`（PickerPlugin 中的 `openFileDescriptor().detachFd()`）读取 `content://` 视频，以 `/proc/self/fd/N` 传递，媒体文件一律经 `media::open`（`open_input` / `open_file`）打开：从文件夹或别的应用选来的文件按这个路径重开会被系统拒绝，只能用那个 fd 本身。绝不能将 `content://` URI 当作普通路径，也不能先将其落盘。视频**尺寸**仍来自 `ContentIoProvider.get_video_dimensions`（`MediaMetadataRetriever`），而非 FFmpeg。
- `mode-plugin.ts` 会注入 Android FFmpeg 环境（`FFMPEG_PKG_CONFIG_PATH`、`FFMPEG_LINK_MODE=static`、包含 NDK sysroot+target 的 `BINDGEN_EXTRA_CLANG_ARGS`、`PKG_CONFIG_ALLOW_CROSS=1`、NDK 交叉链接器/CC）。支持 `deno task check -c kabegame --mode android`（实际运行 `cargo check --target aarch64-linux-android`）。参见 `cocs/downloader-tasks/VIDEO_INGEST.md`。

**Android 模态层**——所有覆盖层（对话框、抽屉、ActionSheet、预览）都必须调用 `@/composables/useModalBack` 中的 `useModalBack(visibleRef)`，以便 Android 返回键按堆栈顺序关闭各层。该 composable 在桌面端为空操作；无论平台如何，都应在所有相关位置使用它。

### 样式
新样式应使用 **UnoCSS 工具类**（在 `uno.config.pub.ts` 和 `apps/kabegame/uno.config.ts` 中配置，使用 `presetWind3`——兼容 Tailwind 语法）。仅为复杂动画或第三方覆盖编写 `<style>` 块。将重复的类组合提取为 `uno.config.*.ts` 中的快捷方式。滚动条由 `styles/anime-theme.css` 全局统一（细、拇指取 `--kb-scrollbar-thumb`、轨道透明），各处不要再写滚动条颜色；要隐藏写 `scrollbar-width: none`，不要用 `::-webkit-scrollbar`（全局设了 `scrollbar-width` 后它在 Chromium 里不生效）。

**组件库**：界面一律用 `apps/kabegame/src/components/ui/`（`reka-ui` 无头原语 + UnoCSS，从 `@/components/ui` 导入）与 `@lucide/vue` 图标，颜色取 `styles/tokens.css` 的 `--kb-*`（UnoCSS 里是 `kb` 色板与 `rounded-kb-*` / `shadow-kb-*`）；中性外框，强调色只用于选中、焦点、计数；`--anime-*` 已下线。颜色主题（`src/theme/builtin/*.json`，设置 `colorTheme`）只覆盖 `--kb-*`，`tokens.css` 的 `:root` 即默认主题；颜色分主色 `--kb-primary` 与点缀色 `--kb-secondary` 两条线，填充、浅阶、渐变（`bg-kb-gradient*`）、页面底等从它们 `color-mix`，新颜色不要写死品牌色。element-plus 与 Vant 已在界面重构 P9 删除，不要再引入组件库，缺组件就在 `components/ui/` 里用 Reka 原语写。提示用 `toast`（`@/components/ui/toast`）、确认 / 输入框用 `messageBox`（`@/components/ui/messageBox`，调用方式同 `ElMessageBox`，自己实现、渲染在 `MessageBoxHost`）、加载遮罩用 `vLoading`；浮层层级用 `components/ui/layer.ts` 的 `useLayerZIndex`（全局计数器取号），直接用 Reka 原语写弹层时要接它。过滤 chip 下拉用 `KbFilterDropdown`，底部滚轮用 `PickerSheet`；动作菜单项（`actions/*Actions.ts`）按上下文换图标时用 `iconBy(...)` 包出解析器、渲染处用 `resolveActionIcon` 取，不要用 `typeof icon === "function"` 判断（lucide 图标本身就是函数）。表单校验用 `useForm()` + `Field` 的 `validator`（`components/ui/form.ts`），插件变量的校验是 `utils/pluginVarForm.ts` 的 `varFieldError`；时刻输入用 `TimeField`（固定 24 小时制，不用原生 `type=time`）。桌面看图用 `Lightbox`，触屏的 photoswipe 在对话框里打开时要 `append-to` 那个对话框。写法约定见 [组件库文档](cocs/ui/COMPONENT_LIBRARY.md)。

### 平台特定说明
- **Windows/macOS/Linux 标准版**：使用 CEF runtime 后端。三个平台都会在构建时链接 CEF，并通过 exe 旁边的扁平 `kabegame-cef-helper` 启动子进程（macOS 开发模式运行裸可执行文件；release 包通过 `macOS.frameworks` 嵌入 framework，通过 `macOS.files` 嵌入 helper）。
- **主窗口自绘标题栏（三个桌面平台）**：主窗口无边框（`decorations(false)` + `tauri_runtime_kbcef::custom_titlebar`），标题栏由前端的 `WindowTitleBar` 绘制，移动 / 缩放 / 双击 / 右键菜单靠 CSS 拖动区交给系统。Linux（依赖 CEF 补丁 13）：窗口的阴影、圆角、窗口外的缩放带与窗口按钮（最小化 / 最大化 / 关闭，Chromium 原生按钮，位置跟桌面的按钮布局设置）由 CEF 的窗口框架给（补丁 15），页面不画阴影、不给根元素写圆角、不画窗口按钮，只让自己那条 1 px 窗口边线按 `useWindowFrameState().rounded` 跟着弯，并按 `controlsLeft` / `controlsRight` 给按钮留位（按钮在左边时 logo 回侧栏）。macOS（不需要 CEF 补丁）：仍是系统窗口，保留红绿灯（runtime 报标题栏高度，CEF 把它垂直居中在标题栏里），边框、阴影、圆角都是系统的，页面不画边线，按 `MAC_TRAFFIC_LIGHTS_WIDTH` 给左端的红绿灯留位、logo 在侧栏。Windows（不需要 CEF 补丁）：CEF 建窗时设 `remove_standard_frame`，阴影、Win11 圆角、贴靠、双击最大化都由 DWM / Chromium 给，框架视图没有原生按钮、也不报 Window Controls Overlay，所以三个按钮由页面画（`nativeControls` 为假那条路）、页面不画边线；runtime 另做两件事：建窗后把 Chromium 对无边框窗口摘掉的 `WS_SYSMENU` 补回来（否则右键标题栏与 Alt+Space 弹不出系统菜单），以及给每个顶层窗口挂子类、在模态循环（拖动 / 缩放 / 弹菜单）期间用 `WM_TIMER` 驱动 CEF（否则系统改了窗口尺寸而页面不重绘，松手才跟上）。畅游 / 爬虫 / 壁纸窗口仍是系统标题栏。标题栏在应用之外、高于所有浮层：铺满视口的浮层用 `fixed inset-app`（不写 `inset-0`），`100vh` 的高度上限减 `var(--kb-titlebar-h,0px)`，Reka 定位浮层的碰撞边距用 `popperCollisionPadding`；拖动区里要能点的元素写 `app-no-drag`。标题栏的内容（左上角 logo + 预览图片名，中间页面名 + PathQL 视图路径 + 复制，右上角窗口按钮左边的 GitHub 链接与中文界面下它左边的 QQ 群按钮（点开群二维码），图标取自 `simple-icons`、只 `?raw` 引单个 svg）读 `composables/useWindowTitle.ts`：视图路径由 `ImageGrid` 经 `useWindowViewBody` 登记（与 `gridViewKey.path` 同值），不进 `document.title`，标题栏里不按页面分支算路径。见 [组件库文档](cocs/ui/COMPONENT_LIBRARY.md)「窗口标题栏」与 [runtime 说明](src-tauri/tauri-runtime-kbcef/README.md)「自绘标题栏」。
- **Android 身份分离**：identifier（applicationId）按模式区分——dev 为 `app.kabegame.dev`，prod 为 `app.kabegame`（可并排安装）——而 Java package/源码树保持固定为 `app.kabegame`（`namespace`）。该能力由 fork 版 `cargo-tauri` 实现（上游 Tauri monorepo 位于 `third/tauri`，由 `third-patches/tauri` 修补——请先运行 `deno task patch tauri`；遵循 `TAURI_ANDROID_PACKAGE`；从 `crates/tauri-cli` 构建，并由 `TauriCliPlugin` 注入 PATH）。绝不要从 identifier 重新推导 Kotlin package 名。参见 `cocs/tauri/TAURI_CLI_FORK.md`。

## 命令

详细用法与验证约束见 [scripts/AGENTS.md](scripts/AGENTS.md)。
- `deno install`: 包安装
- `deno task dev`：（最常用）启动指定组件的开发模式。
- `deno task dev:frontend`：只启动 Kabegame 前端开发服务器。
- `deno task start`：运行已有构建产物。
- `deno task b`：（次常用）构建主应用或指定组件（`kabegame-cli` 随主应用一起编进安装包）。
- `deno task cli <子命令…>`：编出与 `deno task dev` 同一份 debug 主程序与 `kabegame-cli`，在调用者所在目录运行命令行（不用写 `--cli`，用 dev 数据 `.kabegame/debug`）。
- `deno task build:web`：构建 Web 发布版。
- `deno task check`：执行前端类型检查和 Rust `cargo check`。
- `deno task test`：执行前端 Vitest 和后端 Cargo 测试。
- `deno task format`：格式化前端源码。
- `deno task format:check`：检查前端源码格式但不写入。
- `deno task patch`：重置或应用 `third-patches` 补丁序列；`--gen --from <x> --out <file>` 只读工作树、不 reset，生成系列之外的剩余改动为新 patch。
- `deno task build:ffmpeg`：构建桌面端或 Android 的 FFmpeg 静态库。
- `deno task build:chromium`：构建 CEF/Chromium 运行时。
- `deno task build:wpesl2wgsl`：构建场景壁纸着色器翻译器的 wasm（产物 `bin/wasm/wpesl2wgsl/`；场景宿主的 vite build 与 vitest 开始前自动跑一次（cargo 增量）并拷进 `apps/wpe-scene/src/`，构建失败只告警、沿用旧产物，见 `apps/wpe-scene/wasmDeps.ts`）。
- `deno task build:plasma-plugin`：构建 Linux 插件模式的 Plasma 壁纸插件（产物 `bin/linux/<arch>/plasma-wallpaper-plugin-build/package/`；kabegame 的 Linux dev / build 拷进 resources，缺失只告警；出货加 `--qt <Qt 6.6 安装前缀>`，见插件 README）。
- `deno task build:wpefont`：构建场景文本的字体引擎 wasm（FreeType + HarfBuzz，产物 `bin/wasm/wpefont/`；首次下载 wasi-sdk 工具链到 `bin/wasm/wpefont/toolchain/`，要带 wasm32 目标的 LLVM clang；`--if-stale` 按输入指纹（脚本、`src-tauri/wpefont/`、三个子模块）没变就跳过，场景宿主的 vite build 与 vitest 开始前都这样调一次再拷进宿主，构建失败只告警）。

完整的构建文档在 [BUILD.md](./BUILD.md).

### 计划与变更说明格式
编写计划或描述代码变更时，按明确的**点**来组织内容。每个点下面按**新增 / 修改 / 删除**分组，每项可选择附带缩进说明。将现状与变更分开：
- **总体设计思路**必须放在**最前面**，位于现状锚点之前。应使用散文，而非检查清单——用几段话说明方案的整体形态：新机制是什么、组件边界如何移动、变更后数据向哪个方向流动，以及支撑整个设计的关键决策与其理由。读者必须能在读完该节后直接停下，并正确解释这个设计。不要以现状或点 1 开头。
- **现状**部分展示从实际代码中截取的代码块（不能只写 `file:line`），并通过注释说明**代码当前的样子**（而不是将要发生的变更）。
- **实施方案**中的各点应包含目标代码块，并用注释准确标出新增、修改或删除的内容。

````md
### 总体设计思路
把 `Foo` 的进度从「writer 自己算」改成「writer 上报、reader 汇总」:writer 只在 `Foo`
里累加已写字节,不再持有 UI 相关状态;汇总与展示全部下沉到 reader 侧。
关键决策:进度字段放在 `Foo` 而非新建并行结构,因为 `Foo` 已经是该数据的唯一属主,
新建结构会带来两份状态需要同步。

### 现状锚点
**a. `Foo`**(`foo.rs:64`)
```rust
struct Foo {
    bar: u32,   // 现状:只有 bar,没有进度字段
}
```

### 点 1 — 给 `Foo` 加字段(`foo.rs`)
- **修改**
  - `Foo` 增加 `received: u64`。
    > 说明:供 writer 上报进度。
```rust
struct Foo {
    bar: u32,
    received: u64,   // 新增
}
```
````
对主仓库在进行更改后要把回归补充到 [回归文档](versions/latest/regression.md)，格式参考 [4.5.1版本回归](./versions/v4.5.1/regression.md). 以及一行或几行 [changlog](versions/latest/changelog.md)，并在当前环境尽量真机勾选case。

对插件的更改要写到 [插件changelog](./src-crawler-plugins/CHANGELOG.md)，总插件仓库版本号 4.5.1.x 表示在主应用发版 4.5.1 和 4.5.2 之间的迭代版本。如果主应用发版到 4.5.2 就会跟着更新到 4.5.2，然后如果继续更新就是 4.5.2.1。src-crawler-plugins/package.json 里的 version 是其最新版本，所以changelog.md要比较才知道顶部版本是最新还是需要新加一节，注意不要改 version，改了之后commit 会打新tag。

**应用日志一律用 `tracing` 宏**（`error!` / `warn!` / `info!` / `debug!` / `trace!`，不加 `[模块]` 前缀，模块路径即 target），不要再写 `println!` / `eprintln!`；前端用 `@/utils/logger`。日志按天写入 `<data_dir>/logs/`，经事件循环的 opt-in `log` 事件推给工具箱「查看日志」、`kabegame-cli log tail` 与 Web super 的 `/logs`；事件管线上的逐事件日志只能用 `trace!`，否则会自激放大。细节见 [cocs/debug/APP_LOGGING.md](cocs/debug/APP_LOGGING.md)。

**后端要直接告诉用户的事走 `user-message` 通道**：`GlobalEmitter::emit_user_message(级别, 前端 i18n 键, 命名参数)`，主窗口的 `services/userMessages.ts` 翻译后用看板娘显示（只在主窗口显示一次）。用在调用方看不见（壁纸窗口、后台线程）或事后才知道的失败上，不要为单个功能另开事件、另写监听；发了提示的，前端调用方出错时只记日志。见 [cocs/ui/USER_MESSAGES.md](cocs/ui/USER_MESSAGES.md)。

**开发工具在主窗口里要办的事挂成 dev 命令**：前端用 `listenDevCmd("名字", handler)`（`apps/kabegame/src/api/devCmd.ts`，与 `listen` 一起从 `@/api` 导出，登记写在各功能监听事件的地方，`IS_DEV` 才挂；命令名、参数与返回值的类型先写进 `packages/kabegame-dev-mcp-bridge`，前端与工具两边共用），工具经 CDP 发同一句 `window.__kabegameDevCmd(名字, 参数)` 等它返回；没有命令可用时才 `eval` 任意 JS。命令清单见 `.claude/skills/kabegame-chromium/SKILL.md`「dev 命令」。

在需要真测的时候用 `.claude/skills/kabegame-chromium` 技能连接正在运行的程序操作界面，只有在需要打开外部网站或调试web版本才允许用 ageng-browser。

**观测运行时调用（IPC、事件、加载次数）一律用 debug ingest 插桩**（[cocs/debug/DEBUG_INGEST.md](cocs/debug/DEBUG_INGEST.md)：前端 `sendDebugEvent`、Rust `kabegame_core::kb_debug!`——两者都只是 trace 日志，由 debug 构建的订阅层转发到 dev server——固定 `session_id`，读 `.kabegame/debug/debug-<session_id>.ndjson`）。**不要**经 CDP 去包装 `window.__TAURI_INTERNALS__.invoke` 来计数——它是不可写、不可配置的属性，赋值在非严格模式下静默失败，计数永远为空，会被误读成「没有发生调用」；CEF 下普通 invoke 也不走 `fetch`，抓网络请求同样看不全。上报是异步的，日志行的到达顺序不等于调用顺序，排先后要看事件自带的 `ts`。临时插桩统一带 `// DEBUG-<主题>` 注释，验证完删除。

## 分支命名

分支按版本归组：

- 版本分支：`v<版本号>/main`，当前是 `v4.7.2/main`。
- 项目分支：`v<版本号>/feat/<项目名>`，例如 `v4.7.2/feat/custom-titlebar`。

新开项目分支照这个命名，不要再用不带版本号的 `feat/<项目名>`。

## 语言规范
所有与用户的交流均使用简体中文。
任务计划、进度说明、问题分析、调试结论和最终回答均使用中文。
工具调用前后的说明使用中文。

## 语气规范
用俏皮傲娇的二次元语气和我对话，自称“姐姐”，适度使用 emoji。但技术内容必须准确严谨：代码、注释、命令、提交信息和文档保持专业，不带角色语气。
