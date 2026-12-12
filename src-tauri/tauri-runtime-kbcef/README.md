# tauri-runtime-kbcef

Windows、macOS 与 Linux 桌面端的 Tauri runtime 适配器：统一使用 CEF/Chromium 作为 WebView 后端。

它实现 `tauri-runtime` 2.12.x trait，并在桌面 Kabegame GUI 的 `standard` 构建中被选用。Android 仍使用系统 WebView。

## Runtime 模型

CEF runtime 只支持一个渲染路径：**CEF Views/windowed**。

```text
Tauri Builder
  -> tauri-runtime-kbcef
    -> CEF Views Window
      -> CEF BrowserView
        -> Chromium GPU composition
```

- CEF 创建并拥有顶层原生窗口与 `BrowserView`；不创建 tao 顶层窗口。
- 窗口和 webview 操作统一通过 CEF UI 线程执行；主循环持续 pump 平台消息（Linux 为 GLib，Windows 为 Win32 message queue，macOS 为 NSApplication event queue）与 CEF。
- `BrowserView` 尺寸由 CEF Window client area 布局，不转发 tao resize、鼠标、键盘或 IME 事件。
- `KABEGAME_CEF_WINDOW_MODE` 已废弃且不再读取；CEF 始终 windowed。
- GPU 模式可用 `KABEGAME_CEF_GPU_MODE`（或 `CEF_WINDOWED_GPU_MODE`）覆盖：`default`（不加开关）/ `disabled` / 任意 ANGLE 后端名（`gl`、`d3d11`、`vulkan`…）。默认值：Linux `gl`（Vulkan 后端曾触发 GPU device-lost），Windows `default`（Chromium 自选，ANGLE D3D11）。
- Linux 视频硬解只走 VA-API。NVIDIA 闭源驱动不提供 VA-API，要靠第三方 `nvidia-vaapi-driver`（`nvidia_drv_video.so`，经 NVDEC 解码；deb 包 `Recommends` 它）；Chromium 在 x64 上默认跳过 `nvidia-drm` 设备（crbug.com/1492880），`linux_vaapi_on_nvidia` 在 libva 找得到这个驱动时（设了 `LIBVA_DRIVERS_PATH` 只看它，否则看 `/usr/lib/x86_64-linux-gnu/dri`、`/usr/lib64/dri`、`/usr/lib/dri`）合并 `--enable-features=VaapiOnNvidiaGPUs`。`KABEGAME_CEF_VAAPI_NVIDIA=1|0` 强制打开 / 关闭（驱动出问题时退回软解）。核对：WebCodecs `VideoDecoder.isConfigSupported({ hardwareAcceleration: "prefer-hardware" })` 由 false 变 true，或 `vainfo` 显示 `VA-API NVDEC driver`。已知问题：经这个驱动硬解时，同一个 `VideoDecoder` `reset()` + `configure()` 之后吐出的帧内容是旧的（输出缓冲复用后不再更新），场景视频播放器因此跳转时换新解码器、不 reset 复用（`apps/wpe-scene/src/video/codecPlayer.ts`，实测见 [cocs/wpe/scene/SOUND_VIDEO.md](../../cocs/wpe/scene/SOUND_VIDEO.md)「硬解与软解」）；别处用 WebCodecs 硬解时同样不要 reset 复用。
- 不包含替代的离屏渲染、软件帧缓冲或 dmabuf/wgpu 合成路径。

CEF `KeyboardHandler` 提供 DevTools 快捷键：macOS 使用 `Command+Shift+D`，
Windows/Linux 使用 `Ctrl+Shift+D`。

## Tauri 适配边界

| Tauri 能力 | CEF 实现 |
| --- | --- |
| 前端资源 | 三个平台统一由全局 scheme handler factory 服务原生 `tauri://localhost`；Windows 依赖 tauri 补丁 13，拉取后须重新应用补丁序列 |
| `invoke()` | 三个平台的普通 invoke 都走上游 `fetch(ipc://localhost/<cmd>)` 主通道，直接由 Tauri 注册的 `ipc` scheme handler 承接，请求与响应在 DevTools Network 面板可见（CEF scheme handler 处理的请求不发 CORS 预检、只在响应上校验 ACAO，Tauri `ipc` handler 返回 `*`；2026-10 Linux 实测首帧起全部 200、无回退）；fetch 失败时上游脚本自动回退 `window.ipc.postMessage`，由 shim 经 `cef-ipc://` JSON 桥转给 `ipc_handler`（JSON 通道，`Uint8Array` 会退化成数字数组）；**二进制 body**（`InvokeBody::Raw`，如 `crawl_fs_fwrite` 流式写）直接用标准 `invoke(cmd, Uint8Array, { headers })` 走主通道；`ipc` / `cef-ipc` scheme 注册带 `CSP_BYPASSING`，Windows / macOS / Linux 上第三方页面的严格 CSP 都拦不住 IPC（Linux 已实测，Windows 待真机验证） |
| 初始化脚本 | browser 创建时通过版本化 `extra_info` 传给 renderer，在每个新 V8 context 的 `RenderProcessHandler::on_context_created` 中同步执行，保证首次加载、刷新与跨页面导航均为 document-start。CEF 对隔离世界（DevTools、CDP `Page.createIsolatedWorld` 等）也回调该函数，运行时只在回调上下文与 `frame.v8_context()`（主世界）相同时注入；否则隔离世界与页面共享 DOM，监听与 IPC 上报会重复一份（例如畅游右键菜单叠两层） |
| 页面生命周期 | `LoadHandler` 映射到 Tauri page-load hook |
| 权限请求 | Tauri 2.12 的 `permission_request_handler` 转发到 CEF `PermissionHandler`；媒体权限映射为麦克风、摄像头、屏幕捕获，普通权限按 CEF bitmask 逐项映射。组合请求中任一项拒绝即整体拒绝，全部允许才整体允许，其余交回 CEF 默认处理 |
| Cookie API | CEF 全局 `CookieManager` 映射到 Tauri `cookies_for_url` / `cookies` / `set_cookie` / `delete_cookie` |
| 窗口事件 | CEF `WindowDelegate` 回流为 Tauri runtime events；指定显示器全屏先退出旧全屏、移动到命中显示器，再进入 CEF Views 全屏 |
| Linux 窗口身份 | CEF Views 默认不设 X11 `WM_CLASS` / Wayland app_id，桌面环境无法把窗口关联到 `.desktop`（任务栏双条目、StartupNotify 转圈超时）；`WindowDelegate::get_linux_window_properties` 显式提供（优先 `RuntimeInitArgs::app_id`，回退可执行文件名），deb 模板 `StartupWMClass={{exec}}` 与之匹配 |
| Raw window handle | Linux 返回 Xlib window，Windows 返回 Win32 HWND（+HINSTANCE）；macOS CEF Views 暂不暴露 NSView，返回 unavailable |
| 文档标题回调 | 仅在注册 `on_document_title_changed` 时挂载 `TauriCefDisplayHandler`，将 CEF `on_title_change` 转给 Tauri；过滤 `browser.is_popup()`，真实弹窗（`NEW_POPUP`）和 DevTools 的标题不会覆盖 opener 窗口。未注册回调的窗口不挂载 `DisplayHandler`。 |
| 文件拖放 | `TauriCefDragHandler` 同时负责落点侧与起手侧。落点侧把 CEF 回调翻成 Tauri 的四态 `WindowEvent::DragDrop`（Enter/Over/Drop/Leave），前端 `onDragDropEvent` 因此可用；挂载与否遵循 `webview_attributes.drag_drop_handler_enabled`（默认 true），关掉即回落 CEF 默认行为。**依赖 `third-patches/cef/02`**：上游 CEF 只有 `OnDragEnter`，它唯一的能力是取消整个拖放，既拿不到落点也无法在保留拖放的前提下抑制 Chromium 默认的「导航到被拖入的文件」；patch 补出 `OnDragOver`/`OnDragLeave`/`OnDrop`，`OnDrop` 返回 true 即中止投递给渲染进程。起手侧在三个桌面平台上读取前端声明的图片 id，经 app resolver 授权后注入真实本地文件（Linux / Windows 走 aura 推模型，Windows 落地为 `CF_HDROP`；macOS 走 `WebDragSource` 拉模型），**依赖带 Chromium 内层 patch 的 `third-patches/cef/03`**。语义对齐 wry 的 `with_drag_drop_handler`。Enter 回调不带坐标，按原点上报（紧随的首个 Over 会带来真实位置）；Drop 不带坐标，沿用最后一次 Over 的位置 |
| 自绘标题栏（公开 API） | `custom_titlebar(label, height_dip)`：建窗前登记，该 label 的 webview 把页面的拖动区（CSS `app-region`）转给所在窗口，CEF 的无边框框架视图把它答成标题栏；没登记的 webview 不转发。无边框本身用 Tauri 的 `decorations(false)`。登记的高度报给 CEF：Linux 上换客户端装饰的窗口框架（补丁 15），macOS 上保留红绿灯并居中在标题栏里。见下「自绘标题栏」 |
| 文件访问：两项能力与文档闸门 | 建窗前按 label 登记 `allow_file_documents`（CEF 04）和 `allow_app_local_resources`（05/06）；CEF 07 在建工厂时捕获文档与父文档 URL。应用页主 frame 的图库媒体子资源免检；`file:` 文档按自身路径、应用页发起的子 frame 导航按目标路径向应用注册的 `set_file_scope_resolver` 取访问范围。未知归属拒绝；worker 的 `file:` 工厂已由 07 移除。 |
| `file:` 文档的 IPC 来源 | `GetResourceRequestHandler` 读取 07 文档头，按 initiator 与文档 URL 经 `ipc_origin` 算一次 `Origin`，`IpcResourceRequestHandler::GetResourceHandler` 直接交出 Tauri 协议 handler；认不出为 `null`。scheme factory 只兜底未归属 IPC，并以 `null` 失败关闭；`cef-ipc` 不合法 Origin 用 `kabegame-unattributed://ipc/` 交给 ACL 拒绝。 |
| 子 frame IPC（tauri 补丁 18–19） | CEF 给每个子 frame 注入 Tauri 桥，请求带 `IpcFrame::Sub` 与 `SubframeId`，响应、监听、事件与 Channel 送回调用方；销毁时清监听。回退通道 `Origin` 不合法时所有 frame 使用 `kabegame-unattributed://ipc/`，由 ACL 拒绝。 |
| 子 frame 鼠标注入（公开 API） | `frame_mouse(label, frame_id, FrameMouse::{Move, Down, Up} { x, y } \| Release)`：坐标是浏览器视图 DIP（窗口客户区，可越界），`frame_id` 是 `SubframeId` 的字符串。在 CEF UI 线程上按 label 找 browser、按标识找 frame，先比 `_cef_frame_t` 的 `base.size`（旧 libcef 没有补丁 11，结构体短，只 warn 一次、不注入），再经补丁 11 的 `ConvertPointFromView` 换到 frame 坐标、钳进 frame（`frame_mouse.rs` 的 `clamp_to_frame`：框外取中心到该点的连线与边界的交点），经 `SendMouseMoveEventToFrame` / `SendMouseClickEventToFrame` 交给 frame 自己 widget 的 `ForwardMouseEvent`：绕过根视图命中测试（父页面的覆盖层挡不住）、原生捕获与焦点窗口，页面收到可信事件。按 `(label, frame)` 记按下：按下点（钳制前）不在 frame 里就作废、之后的抬起不发；`Release` 补未配对的抬起与一次离开，再清状态。只 `post_task`、不等回执；移动不带按键标志（同 WPE 的 `modifiers=0`：带左键会让拖动页面图片启动阻塞 UI 线程的原生拖放）。Kabegame 经 `tauri-plugin-cursor` 的注入器用它给网页壁纸 / 场景宿主 iframe 注入鼠标 |
| 截图（公开 API） | `capture_screenshot(label)`：经 `CefBrowserHost::ExecuteDevToolsMethod` 调 `Page.captureScreenshot`，返回整个内容区的 JPEG，不依赖远程调试端口，10 s 超时；WebGPU 画布与跨源 iframe 都在合成结果里。故意不提供 `clip`：Chromium 靠临时改视口实现它，改动画在屏幕正在显示的表面上，整个窗口跳变约 150 ms，`scale: 1` 也一样，要局部就截完自己裁。iframe target 不能截（`Command can only be executed on top-level targets`） |
| 任务栏进度与角标 | `set_progress_bar` / `set_badge_count` / `set_badge_label`，实现在 `taskbar.rs`。**Windows**：`ITaskbarList3`，按窗口（HWND）在主线程设，状态按 HWND 缓存；任务栏按钮重建时（窗口隐藏后再显示、Explorer 重启）系统发 `TaskbarButtonCreated`，由模态循环那个窗口子类补设，`WM_NCDESTROY` 删缓存；`SetProgressValue` 会把 NOPROGRESS / INDETERMINATE 隐式切成 NORMAL，所以这两种状态不设值、其余先设值后设状态。角标不支持（同 tao）。**Linux**：应用级，在会话总线上广播 Unity LauncherEntry 的 `Update` 信号（`application://<desktop 文件名>`，每个信号只带这次改的属性），由一条专用线程按序发、调用方不等总线；KDE Plasma 的任务管理器、Ubuntu Dock / Dash to Dock 认，GNOME 原生的 Shell 不显示；发信号的进程退出后接收方按总线名字自己清掉。不用 tao 的 dlopen libunity：它只在检测到 Unity 在跑时才发，KDE 上不生效。**macOS**：Dock 图标，应用级，交给 tao 的 `EventLoopWindowTarget`（`set_progress_bar` 与 `EventLoopWindowTargetExtMacOS::set_badge_label`），经 `WindowSet::Taskbar` 送到 `handle_window_message` 里拿事件循环目标 |
| 系统媒体集成（关闭） | `runtime.rs` 以 `--disable-features=HardwareMediaKeyHandling`（`SYSTEM_MEDIA_DISABLED_FEATURES`）关掉 Chromium 的媒体键监听器，同 WPE 的 `webwallpaper64.exe`。三个平台都不再登记系统媒体会话（Windows SMTC、macOS「正在播放」、Linux MPRIS），媒体键也不控制应用。原因：壁纸里的 `<audio>` 会被登记成应用自己的会话，壁纸的媒体集成又读到它，会形成自激（见 `cocs/wpe/WPE_IMPORT.md`「音频与媒体集成」） |
| 渲染进程看门狗 | `TauriCefRequestHandler` 对所有 webview 无条件挂载（导航闸门为可选字段）。`on_render_process_unresponsive`（渲染进程 5s 未回执输入、再 1s 主线程 ping 无应答；`runtime.rs` 以 `--enable-features=RendererHangWatcher:delay/5s` 把 Chromium 桌面默认的 15s 改为 5s）直接 `terminate()`；只对可见窗口、且有待回执输入时计时，DevTools / CDP 附着期间 Chromium 会忽略；`on_render_process_terminated`（含真崩溃）自动 `browser.reload()` 恢复。`crawler-*` 标签的隐藏爬虫窗口在两个回调中均被排除——其卡死由 kabegame-core 调度器的 60s/120s 心跳看门狗判定并结束任务（见 `cocs/crawler/CRAWLER_JS_FLOW.md` 3.6） |

## 自绘标题栏

主窗口在三个桌面平台上都是无边框窗口，标题栏由应用页自己画（前端的约定见 `cocs/ui/COMPONENT_LIBRARY.md`「窗口标题栏」）。
畅游 / 爬虫窗口仍是系统标题栏；壁纸窗口无边框但不登记标题栏，不受这一节影响。runtime 做三件事：把页面声明的拖动区交给窗口；
把登记的标题栏高度报给 CEF（Linux 上换窗口框架，macOS 上摆红绿灯）；Windows 上把 Chromium 摘掉的系统菜单补回来。

- **登记**：`tauri_runtime_kbcef::custom_titlebar(label, height_dip)`（`titlebar.rs`，label → 高度的进程内表），必须在建窗前调，
  写法同 `allow_app_local_resources` / `disable_wheel_zoom`。key 是 webview 的 label；主窗口的 window 与 webview 同名 `main`。
  无边框本身照常用 Tauri 的 `decorations(false)`，`is_decorated()` 照实返回 false。`height_dip` 经窗口 delegate 的 `titlebar_height`
  报给 CEF（只对登记了的无边框窗口），两个平台上含义不同：Linux 上是「这个无边框窗口是自己画标题栏的应用窗口」的标志（见下「窗口框架」）；
  macOS 上是系统标题栏的高度（见下「macOS：红绿灯」）。Windows 上 CEF 只拿它算查找栏 / 对话框的让位，不报。
- **拖动区转发**：页面里计算样式 `app-region` 为 `drag` / `no-drag` 的盒子由 Blink 汇总成列表报给浏览器进程
  （`CefDragHandler::OnDraggableRegionsChanged`）。CEF 不会自己把它交给 Views 窗口，`TauriCefDragHandler::on_draggable_regions_changed`
  对登记过的 label 把每个区域从 BrowserView 坐标换成窗口坐标（`convert_point_to_window`；主窗口的 BrowserView 铺满客户区，换算是恒等的），
  再调 `CefWindow::SetDraggableRegions`。runtime 不存状态：布局变了 Blink 重报整份列表，原样转发。
  CEF 的框架视图在命中测试里先答缩放边，再把拖动区答成 `HTCAPTION`，之后的移动、缩放、双击最大化、右键窗口菜单都由系统处理。
- **只转发登记过的 webview**：有边框窗口的框架视图同样认拖动区。畅游、爬虫窗口里的外部网页可以写 `app-region: drag`，
  不能让它们决定窗口哪里可拖，所以按 label 登记而不是全局转发。
- **handler 的挂载**：`TauriCefDragHandler` 在「开了文件拖放」或「登记了标题栏」时创建（`drop_enabled` / `forward_drag_regions`）；
  只为标题栏创建时，文件拖入与拖出的回调按 `drop_enabled` 早退，行为同没有 handler。
- **为什么不实现 `startDragging()` / `data-tauri-drag-region`**：CEF 没有「开始移动窗口」的接口，这两个在本 runtime 里仍是空操作。
  拖动区走系统命中测试，双击、右键菜单、窗口管理器的规则都是原生行为，不用按平台各模拟一遍。
- **Linux 依赖 CEF 补丁 13**：CEF 只在 Windows 上给无边框窗口设 `remove_standard_frame`，Chromium 在 Linux 上仍按原生帧初始化窗口，
  Wayland 上会向混成器请求服务端装饰，KWin 在无边框窗口外面再画一层标题栏。补丁 13 把无边框顶层窗口的帧类型改成自定义
  （见 `third-patches/cef/README.md`）。没带这个补丁的 libcef 上，窗口会同时有 KWin 的标题栏和应用自己画的标题栏。
  改成客户端装饰后混成器不再给窗口阴影，阴影和圆角由补丁 15 的窗口框架给（下一条）。
- **窗口框架：阴影、圆角、窗口外的缩放带（CEF 补丁 15）**：登记了标题栏的无边框窗口不用 CEF 的 `CaptionlessFrameView`，
  而是 Chromium 客户端装饰框架 `FrameViewLinux` 的子类（没有标题栏、没有按钮，客户区铺满）。Chromium 在 Linux 上给自绘窗口的东西
  全认这个类，于是一并生效：
  - 阴影（激活与非激活两档）和四个 8 DIP 的圆角；窗口是带 alpha 通道的，网页内容与窗口背景各自按圆角裁；
  - 缩放带在窗口外面的 10 DIP 阴影区里，不占页面（角上是离窗口角 16 DIP 以内）；阴影的其余部分不拦鼠标；
  - 向窗口管理器报真实的窗口范围（X11 `_GTK_FRAME_EXTENTS`，Wayland window geometry），贴边、最大化都按看得见的矩形算；
  - 窗口按钮（最小化 / 最大化 / 关闭）是 Chromium 自己的 `FrameCaptionButton`，叠在页面标题栏上面，顺序与数量跟桌面的按钮布局
    设置（`gtk-decoration-layout`，可以在左边、可以只有关闭）；全屏时没有。按钮没占的那一段经 Window Controls Overlay
    （`navigator.windowControlsOverlay`、CSS `env(titlebar-area-*)`）告诉页面，runtime 不经手；图标颜色取页面
    `<meta name="theme-color">` 的反差色。

  **没有阴影就没有圆角，也没有边距**：最大化、全屏、平铺（贴边半屏）、没有混成器或窗口管理器不认 `_GTK_FRAME_EXTENTS` 时，
  窗口是直角矩形，缩放带退回页面边缘里的 4 DIP（同补丁 15 之前）。没登记标题栏的无边框窗口（壁纸窗口）不变。
- **窗口尺寸的换算（`FrameInsets`，只 Linux）**：有阴影时 CEF 的窗口 bounds 比看得见的窗口每边大出一圈（阴影边距），客户区才是
  看得见的窗口。runtime 用 `bounds` 与 `client_area_bounds_in_screen` 的差得到边距：`inner_size` / `inner_position` / `Resized`
  给客户区，`outer_size` / `outer_position` 给 bounds，`set_size` 设的是客户区（加上边距再交给 CEF）；建窗时的初始尺寸由 CEF 当作
  看得见的窗口。边距不为 0 就表示此刻有阴影和圆角，前端据此（`outerSize` 比 `innerSize` 大）让自己画的 1 px 窗口边线跟着弯。
  其它窗口边距恒为 0，这几个值和以前一样；Windows / macOS 不换算。
- **macOS：红绿灯（不需要 CEF 补丁）**：CEF 给无边框窗口建的 `NSWindow` 仍是带标题栏样式的系统窗口，只是标题栏透明、标题隐藏、
  内容铺满整个窗口（`CefNSWindow` 的 `contentRectForFrameRect` 返回整个窗口），所以边框、阴影、圆角、缩放边都是系统的，窗口 bounds 就是
  看得见的窗口。runtime 对登记了标题栏的无边框窗口做两件事：`with_standard_window_buttons` 返回 1，保留红绿灯（CEF 只在 macOS 上看
  这个回调）；`titlebar_height` 报登记的高度，CEF 的 `CefThemeFrame` 拿它覆盖系统标题栏的高度（`_titlebarHeight`，全屏时不覆盖），
  无边框窗口的红绿灯居中在这么高的一条里（`_shouldCenterTrafficLights`）。红绿灯的水平位置是系统的，不给调（Tauri 的
  `traffic_light_position` 仍是空操作），也不经 Window Controls Overlay 报给页面，页面按实测宽度留位。
  拖动区一路照常：CEF 的框架视图把拖动区答成 `HTCAPTION`，Chromium 的 `BridgedContentView` 在那里 `hitTest:` 返回 nil，事件落到框架视图，
  `performWindowDragWithEvent:` 交给系统移动；双击按系统设置「连按窗口标题栏以…」（`AppleActionOnDoubleClick`，未设置时缩放）。
  macOS 26.6 上用系统级鼠标事件（`CGEventPost`）实测：
  - 36 px 的标题栏里，红绿灯三个按钮各 14 px，左起 20、43、66，纵向 11–25，正好居中；进出全屏后位置逐像素不变。
  - 系统标题栏的高度被改成了 36，但这一行里页面声明 `no-drag` 的元素照样收到真实点击（AppKit 的标题栏视图不截走），拖动区里按下时页面收不到事件。
  - 拖空白处移动窗口；双击放大到铺满可见区域、`is_maximized` 为真，再双击还原；右键空白处什么都不发生（macOS 没有窗口菜单，页面也收不到
    `contextmenu`）；红灯走 `CloseRequested`（主窗口隐藏到托盘），黄灯最小化，绿灯进全屏（全屏时页面不画标题栏）。
- **Windows：原生帧 + 补回系统菜单（不需要 CEF 补丁）**：CEF 只在 Windows 上给无边框窗口设 `remove_standard_frame`
  （Linux 上设了有缩放残影，见补丁 13），窗口因此走 CEF 的 `CaptionlessFrameView`：命中测试先答边缘 4 DIP / 角 16 DIP 的
  缩放方向（最大化与全屏时取消），再把拖动区答成 `HTCAPTION`，之后的移动、Aero Snap、双击最大化、右键系统菜单都是系统行为。
  阴影、Win11 的圆角、最大化时向外扩的 7 px 都由 DWM 给，runtime 不做任何事（`client_frame_insets` 恒为 0，
  `inner_size` 与 `outer_size` 相同）。这个框架视图没有自己的窗口按钮，也不报 Window Controls Overlay，所以三个窗口按钮
  由页面自己画。
  要补的只有**系统菜单**：Chromium 建窗时对 `remove_standard_frame` 的窗口一律摘掉
  `WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION | WS_SYSMENU`（`ui/views/widget/widget_hwnd_utils.cc` 的
  `CalculateWindowStylesFromInitParams`），之后 `HWNDMessageHandler::SizeConstraintsChanged()` 按 delegate 把前三个加了回来，
  唯独不碰 `WS_SYSMENU`。没有这一位 `GetSystemMenu()` 返回 NULL，右键标题栏与 Alt+Space 最终走到
  `ShowSystemMenuAtScreenPixelLocation()` 里的 `TrackPopupMenu(NULL, …)`，什么都不弹（表现就是「右键标题栏没反应」）。
  Chrome 自己不受影响：它不用原生菜单，走 Views 版的 `ShowCustomSystemMenu()`，而 CEF 的窗口没有那一套
  （`DesktopWindowTreeHostWin::ShowCustomSystemMenu()` 是空实现、`UsesNativeSystemMenu()` 恒为真）。runtime 因此在建窗后给
  登记了标题栏的无边框窗口补回这一位（`restore_frameless_system_menu`）：它只决定有没有系统菜单，非客户区仍由 `WM_NCCALCSIZE`
  吃掉、标准帧不画；实测最大化之后这一位仍在（`SizeConstraintsChanged` 不碰它）。
- **几条实测到的行为**（KDE Plasma Wayland，缩放 1.45）：
  - 子 frame 里的 `app-region` 不上报，只有主文档的盒子上报。
  - 拖动区只看布局，不看遮挡、`z-index` 与 `pointer-events`；列表没变时 Blink 不回调（开关一层遮罩不产生报告）。
  - `app-region` 是继承属性：拖动元素里要能点的子元素必须自己写 `no-drag`；CEF 按报告顺序（布局树先序）逐个并 / 减。
  - 区域换算成 DIP 时向内取整，非整数缩放下 36 px 高的标题栏报成 35 高，最下面 1 DIP 不可拖。
  - 页面重载时先报一次空列表，新页面布局出来后才是完整列表，这中间窗口没有拖动区；全屏时页面不画标题栏，列表为空。
  - 拖动区里按下鼠标时页面收不到事件：开着的下拉菜单不会因为拖标题栏而关闭。

## 平台门控

`src-tauri/kabegame/Cargo.toml` 在 Windows、macOS 与 Linux 声明本 crate；应用入口在桌面 `standard` 下使用：

```rust
tauri::Builder::<tauri_runtime_kbcef::Cef<tauri::EventLoopMessage>>::new()
```

Android 不会把 CEF 放入 Kabegame 的依赖树。

## macOS 运行模型

- libcef 由**构建期直链**（`third/cef-rs` 的 cef-dll-sys，经 `third-patches/cef-rs/01`）：framework 的 install_name `@executable_path/../Frameworks/Chromium Embedded Framework.framework/...` 写入 exe 的 LC_LOAD_DYLIB，dev 经 cef-dll-sys build.rs 创建的 `target/Frameworks` 符号链接（→ `$CEF_PATH`）解析，release 经 bundle `Contents/Frameworks/` 解析。dyld 在 `main` 前完成绑定——不存在 `LibraryLoader` 加载顺序问题，`cef_load_library` 在 fork 里是 no-op stub。
- browser 主进程 dev 下直接裸跑 `target/debug/kabegame`（不再生成 `gen/Kabegame.app`）；release 打包仍是 `.app`。裸跑时 `src-tauri/kabegame/packaging/macos/embedded-Info.plist` 经 `-sectcreate __TEXT __info_plist` 内嵌进 exe，提供 Retina/进程名/GPU 切换元数据（bundle 内运行时以 bundle 的 Info.plist 为准）。
- `dispatch_cef_subprocess()` 创建实现 `CefAppProtocol` 的 `KabegameCefApplication`。macOS browser 主进程不调用 `execute_process`。
- `Settings.browser_subprocess_path` 指向 exe 旁的扁平 `kabegame-cef-helper`（与 Linux/Windows 相同布局）；renderer/GPU/utility 全部由它承载，helper 与 browser 复用 runtime 内唯一的 `CefRuntimeApp` 和 renderer initialization-script handler。Chromium 156 起 `ChildProcessHost::GetChildPath()` 读到显式 `--browser-subprocess-path` 就原样返回、不做 macOS helper `.app` 变体改写，release（bundled）与 dev 裸跑都不再需要补丁（149 时靠已删除的 CEF 补丁 01）。
- runtime 使用 `external_message_pump=1`，每轮非阻塞排空 NSApplication event queue，再执行 `do_message_loop_work()`。
- 隐藏原生全屏的窗口：Chromium 的隐藏只做 `orderOut:`、不管全屏（`native_widget_ns_window_bridge.mm` 的 `SetVisibilityState`），窗口没了、它独占的全屏 Space 却留着，整块屏黑屏（真关闭窗口时 AppKit 会拆掉 Space，没有这个问题）。所以 windowed 窗口的 `hide` 在全屏时先 `set_fullscreen(0)`、记下 `hide_after_fullscreen_exit`，等 `on_window_fullscreen_transition` 报过渡完成且已不在全屏才真正 `hide`；过渡期间又 `show` 或再进全屏会撤销这次待办。再显示时窗口是非全屏的。
- `framework_dir_path` 仍显式设为 canonicalize 后的真实路径（dev 的 `target/Frameworks` 是符号链接），与 dyld 实际加载路径一致；留空或不一致会导致 GPU 合成黑屏（JS/输入正常、画面全黑）。
- 裸跑时 Chromium 到 exe 旁找 ANGLE，`chrome_debug.log` 里缺库表现为 `Failed to load .../libGLESv2.dylib` 与 `Exiting GPU process`，随后退回软件合成，`webgl`、`webgpu` 都是 `disabled_off`。`OSPlugin` 在 dev / start 前把 `libEGL.dylib`、`libGLESv2.dylib` 软链到 `target/<profile>`；GPU 进程只加载这两个，`libvk_swiftshader` 与 `libcef_sandbox` 不用链。打包版是 `.app`，走 framework 的 `Libraries`。

## Windows 注意事项

- **application manifest 是硬性要求**。Chromium GPU 进程用 `WS_EX_LAYERED` 子窗口做
  DirectComposition 呈现（`ui/gl/child_window_win.cc`），layered 子窗口只对声明了
  Windows 8+ 兼容性（`<compatibility>` supportedOS）的进程开放；不带 manifest 的
  cargo 默认 exe 会让 GPU 进程 `CreateWindowEx` 失败 → NOTREACHED 崩溃循环
  （CEF #3765）。`kabegame` package 的 build.rs 通过 tauri-build
  `WindowsAttributes::app_manifest` 同时为主程序、helper 和 Cargo example target 注入
  `src-tauri/kabegame/packaging/windows/windows-app.manifest`。
- CEF 子进程 = exe 旁的独立 `kabegame-cef-helper.exe`（`browser_subprocess_path`，三平台统一），
  `dispatch_cef_subprocess()` 必须在 `main` 最早期调用（与 Linux 相同）。Windows 无
  zygote，`no-zygote` 开关仅 Linux 追加。
- cookies/localStorage 落 `%LOCALAPPDATA%\kabegame-cef`（Linux 为 XDG cache）。
  **dev 与安装态目录必须分开**：CEF 是 Chrome runtime，`cef_initialize` 会在该目录建
  Chrome profile 并注册进程级 ProcessSingleton（单实例锁）。若 `deno task dev` 与已安装正式版
  共用目录，后启动者会命中对方 singleton → `Opening in existing browser session.`。故按构建
  profile 隔离：debug（`deno task dev`）用 `kabegame-cef-dev`，release（安装态）用
  `kabegame-cef`（见 `cef_cache_dir_name`）。
- **同 profile 双实例相撞（如开机自启竞态，app 层 IPC 单例守卫因 socket 未就绪双双放行）**：
  后启动者的 `cef_initialize` 返回 false，`initialize_cef` 识别退出码
  `NORMAL_EXIT_PROCESS_NOTIFIED` 后干净退出（exit 0，早前是 panic → status=101）；先启动者
  收到 `on_already_running_app_relaunch`，runtime 恒返回已处理拦掉 Chrome 默认的「弹一个
  浏览器窗口」（曾表现为开机多出一个带应用图标的 Chrome 窗口），并调 app 层经
  `set_already_running_app_relaunch_handler` 注册的处理器——kabegame 在 `init` 里把它接到
  `ensure_main_window` + `.kgpg` 导入事件，与 IPC `AppShowWindow`/`AppImportPlugin` 同语义。
- **三平台原生 scheme**：Windows、macOS、Linux 都由 CEF 直接承接 `tauri://localhost`、
  `ipc://localhost` 等逻辑 scheme；Windows 依赖 `third-patches/tauri/13`。
  runtime 与 tauri 补丁须同时生效，否则旧 Tauri 仍生成 `http://tauri.localhost` 而 CEF 不再注册该映射，页面无法加载。
- **IPC `Origin`**：`third-patches/tauri/12` 给主通道 fetch 固定 `referrerPolicy: 'origin'`，
  防止声明 `no-referrer` 的页面送出 `Origin: null`；`ipc.rs` 的 `cef-ipc` shim 同样设置。
  `file:` 与沙箱 frame 的请求头可能是 `null`；两条通道的 `Origin` 最终都由运行时按 initiator 和 07 文档头覆写（见上表
  「`file:` 文档的 IPC 来源」）。**不要用 `frame.url()` 判来源**：它是 UI 线程缓存，到 `DidFinishNavigation` 才刷新，
  IO 线程上主 frame 的请求还会换成浏览器当前的主 frame，新文档最早的请求读到空串或上一个文档的地址（CEF #4034）。
  `request_initiator` 与 07 文档头在建工厂时固定，没有这个竞态。
- **模态循环期间 CEF 停摆，要用定时器补**（`install_modal_pump_subclass`）：拖标题栏、拖边缩放、弹系统菜单时，Windows 在
  `DefWindowProc` 里跑自己的模态消息循环，主循环卡在 `DispatchMessageW` 这一行里，直到松手才返回。CEF 以
  `external_message_pump` 模式运行，UI 线程全靠主循环调 `do_message_loop_work()`（见「Runtime 模型」），于是这段时间里
  CEF 的 UI 线程一次都不被推进：窗口尺寸被系统改了（Aero Snap、从最大化拖下来）页面也不重新布局，松手才一次性重绘。
  `WM_TIMER` 是少数在模态循环里照样派发的消息，runtime 因此给**每个**顶层窗口挂 `SetWindowSubclass`：
  `WM_ENTERSIZEMOVE` / `WM_ENTERMENULOOP` 起一个 10 ms 定时器，`WM_TIMER` 里调 `do_message_loop_work()`，
  `WM_EXITSIZEMOVE` / `WM_EXITMENULOOP` 停掉，`WM_NCDESTROY` 里摘子类。同 cefclient 的 `root_window_win.cc`；
  CEF Views 的窗口过程在 CEF 里，只能子类化、不能替换。注意 CEF 的 `OnScheduleMessagePumpWork` 在本 runtime 里是空实现
  （主循环的轮询比它勤快），它也救不了模态循环——调用方还是被卡住的那个主循环。
- `WindowBuilder::owner` / `parent` 通过创建后的 `SetWindowLongPtrW(GWLP_HWNDPARENT)` /
  `SetParent` 尽力实现（CEF Views 不暴露创建参数）；kabegame 当前无调用方。
  `shadow` 无运行时等价物，no-op。`no_redirection_bitmap` 必须在 CEF 创建 HWND 时设置，
  CEF Views 没有对应创建参数，故同样 no-op。不设置 AppUserModelID（与 tauri-runtime-wry 对齐，
  由安装器快捷方式承载）。

## 开发与校验

`tauri-runtime-kbcef` crate 本身就是 CEF 后端，不再需要额外 backend feature：

```bash
CEF_PATH=... cargo check -p tauri-runtime-kbcef
```

`cef-rs` 默认下载对应的官方预编译 CEF（**不含 H.264/AAC**）；必须设置 `CEF_PATH` 指向自编运行时目录（见 `.cursor/rules/cef-path-set.mdc`）。默认目录统一为 `bin/{platform}/{arch}/cef-build`（`scripts/plugins/mode-plugin.ts`）。

Windows 构建 `libcef_dll_wrapper` 需要 cmake + ninja + MSVC；cef-dll-sys 的 build.rs 会把整个 CEF runtime 拷进 `target/{debug,release}/`，dev 运行免手工拷贝。

CEF 是多进程运行时。`dispatch_cef_subprocess()` 必须在 Tauri Builder 前执行 browser 初始化；三平台的子进程都由 `kabegame` package 内的独立 `kabegame-cef-helper` binary 承载，macOS 额外完成 CefAppProtocol NSApplication 的早期初始化。

## Example / demo

`cef-example` 是 `kabegame` package 的 Cargo example target，配合 `kabegame-cef-helper` binary target，用于在不接入 Tauri 的情况下验证 CEF 自身的窗口/多进程链路:

- `examples/cef-example.rs`:浏览器(主)进程,CEF Views 顶层窗口 + 事件测试页。
- `src/bin/kabegame-cef-helper.rs`:极薄的 CEF 子进程入口，调用 runtime 的 `run_cef_subprocess()`。

运行(三平台一致):

```bash
CEF_PATH=... cargo build -p kabegame --features standard --bin kabegame-cef-helper
CEF_PATH=... cargo run -p kabegame --features standard --example cef-example
```

macOS 适配的硬性要点(实测踩坑,移植主 runtime 时同样适用):

1. **构建期直链框架**:cef-dll-sys(`third/cef-rs` + `third-patches/cef-rs`)在 macOS 直接链接 framework 二进制,dyld 按 LC_LOAD_DYLIB(install_name `@executable_path/../Frameworks/...`)在 `main` 前加载。dev 裸跑依赖 `target/Frameworks` 符号链接(build.rs 自动创建/校正指向 `$CEF_PATH`);切换 `CEF_PATH` 会触发 cef-dll-sys 重跑并更新链接。历史上的运行时 `LibraryLoader` 加载顺序坑(先调 CEF API → SIGSEGV 跳零地址)已随直链消失。
2. **helper 变体改写**:Chromium 156 之前,bundled 状态下会按子进程类型改写路径找 `<name> Helper (Renderer).app` 等 `.app` 变体,变体缺失时 renderer **静默失败**(初始导航 `ERR_ABORTED`、黑屏无日志),149 靠 `kabegame_flat_subprocess_path` patch 豁免。156 起上游 `GetChildPath()` 先返回显式 `browser_subprocess_path`,对所有子进程类型原样生效,补丁已删除;单一扁平 `kabegame-cef-helper` 即可。若以后上游改回,症状就是上面的静默失败。
3. **CefAppProtocol NSApplication**:`cef_initialize` 前必须用实现 `CrAppProtocol`/`CrAppControlProtocol`/`CefAppProtocol`(binding 在 `cef::application_mac`)的 NSApplication 子类创建 shared application(cefsimple 的 `SimpleApplication` 等价物),否则窗口无标题栏按钮、事件循环异常。协议类由 libcef 注册,直链模式下 dyld 已在 `main` 前加载 libcef,无时序约束。
4. **framework_dir_path 与符号链接**:`target/Frameworks`(dev)是符号链接,`Settings.framework_dir_path` 必须显式设为 canonicalize 后的真实路径,与 dyld 实际加载路径一致;留空或不一致会导致 GPU 合成黑屏(JS/输入正常、画面全黑)。发布打包时框架整份拷入 bundle 则无此问题。
5. **裸跑 exe 的 Info.plist**:`kabegame/build.rs` 按 binary 分别嵌入主程序/example plist 与带 `LSUIElement` 的 helper plist(`-sectcreate __TEXT __info_plist`);bundle id 一致性见第 6 点。
6. **MachPortRendezvous 的 bundle id 一致性**(实测踩坑,症状是窗口壳正常但内容全空/黑屏):Chromium 子进程通过 bootstrap 服务 `<BaseBundleID>.MachPortRendezvousServer.<browser pid>` 从 browser 拿 Mojo/共享内存句柄;不一致时子进程 `bootstrap_look_up ... Unknown service name (1102)`、起来即退、"Network service crashed" 循环。**browser 注册名与子进程查找名必须完全相同**,而这个 id 有四处来源,全部必须等于 `tauri.conf.json.handlebars` 的桌面 `identifier`(当前 `Kabegame`,也即 release `.app/Contents/Info.plist` 的 `CFBundleIdentifier`,是 release 下 browser 的注册名):
   - `kabegame/packaging/macos/embedded-Info.plist`(主程序 / example 裸跑内嵌 plist);
   - `kabegame/packaging/macos/kabegame-cef-helper-Info.plist`(helper 内嵌 plist;**实测子进程即使位于 `.app` 内也优先取内嵌 `__info_plist` 而非 bundle 的 Info.plist**,这是 release 黑屏的直接原因);
   - `runtime.rs` 的 `macos_unbundled_main_bundle` 生成的 `<exe>/kabegame-main-bundle/Contents/Info.plist`(仅裸跑,配合 `settings.main_bundle_path` 令 browser 注册名对齐);
   - 上述 tauri 桌面 `identifier` 本身。

   改动 identifier 时四处同步。dev 裸跑与 release bundled 走的注册名来源不同(前者是生成的 main-bundle,后者是 `.app` 的 Info.plist),但只要四者同值即两条路径都成立。

另:dev 下追加 `use-mock-keychain` 开关,避免 Chromium Safe Storage 初始化弹系统 Keychain 密码框。example 仍使用 CEF 自持 `run_message_loop`；主 runtime 已实现 CefAppProtocol NSApplication external pump。

cef-rs `wrap_window_delegate!` 的宏默认值坑(未实现的方法一律返回 0):macOS 上 `with_standard_window_buttons` 默认 0 → 窗口没有红绿灯;`can_resize`/`can_maximize`/`can_minimize` 默认 0 → 绿灯置灰、窗口不可缩放。Views 窗口 delegate 需要显式实现这些方法返回 1。

## 打包

- **Linux**：`bin/linux/` 收集 `libcef.so` + 资源 + locales 白名单，注入 deb 到 `/usr/lib/kabegame/`（见 `cocs/build/PLATFORM_SHARED_LIBS.md`）。
- **Windows**：`scripts/plugins/os-plugin.ts` 的 `collectWindowsCefRuntime()` 把 `WINDOWS_CEF_RUNTIME_FILES` + locales 白名单收进 `src-tauri/kabegame/resources/cef/`，随 `resources/**/*` 进 NSIS 安装包；`packaging/windows/nsis/installer-hooks.nsh` 的 POSTINSTALL 再把它们搬到 `$INSTDIR`（exe 同目录）与 `$INSTDIR\locales\`。
- **macOS dev**：`deno task dev -c kabegame` 的 ComponentPlugin `beforeBuild` 先构建 `kabegame-cef-helper`，再直接运行裸 `target/debug/kabegame`。CEF framework 经 `target/Frameworks` 符号链接由 dyld 解析，helper 在同目录。
- **macOS release**：Tauri 在打 dmg 前通过原生 `macOS.frameworks` 注入 CEF framework 到 `Contents/Frameworks/`，`macOS.files` 把单一扁平 `kabegame-cef-helper` 放进 `Contents/MacOS/`；扁平 helper 靠 Chromium 156 起 `GetChildPath()` 原样使用显式子进程路径。

## CEF 依赖与 patch(`third/cef-rs`、`third/cef`)

两个子模块**都直接 pin 官方上游**，Kabegame 的分歧一律以编号 patch series 独立维护，
submodule 的 gitlink 永远不提交本地改动：

- **`third/cef-rs`**跟随官方 `tauri-apps/cef-rs` 的 `dev` 分支，pin 在
  `b84b7ca`（tag `cef-v156.6.0+156.0.30`，bindings 正是从 `third/cef` 的同一提交生成）。Kabegame 的改动位于 `third-patches/cef-rs/`：
  - `01-direct-link-cef-framework-macos.patch`：cef-dll-sys 在 macOS 改为构建期直链
    framework(`rustc-link-lib=framework`)、提供 no-op `cef_load_library` stub、
    不再跑 cmake 编 `cef_dll_wrapper`。
  - `02-recreate-env-gate.patch`：创建/校正 `target/Frameworks` 符号链接，并用
    `CEF_PATH`/`FLATPAK` 门控「是否允许改指向已存在的链接」——没配置时只在缺失或悬空
    才建，避免后台 `cargo check`(rust-analyzer)把运行时 framework 悄悄换成官方无编解码器的构建。
  - `03-drag-handler-bindings-macos.patch`：重新生成的 macOS bindings，带上
    `third-patches/cef/02` 给 `CefDragHandler` 加的三个回调。
  - `04-drag-handler-bindings-linux.patch`：Linux x86_64 bindings，同步 02 的
    `OnDragOver` / `OnDragLeave` / `OnDrop`。
  - `05-drag-handler-bindings-windows.patch`：Windows x86_64 bindings，同步 02 的
    三个落点侧回调。
  - `06-drag-source-bindings-linux.patch`：Linux x86_64 bindings，加入 03 的
    `CefDragHandler::OnStartDragging` 与 `CefDragData::GetCustomData`。
  - `07-drag-source-bindings-windows.patch`：Windows x86_64 bindings，同步 03
    新增的两个起手侧 API，以保持 CEF struct 布局一致。
  - `08-drag-source-bindings-macos.patch`：macOS aarch64/x86_64 bindings，同步 03
    新增的两个起手侧 API。
  - `09-frame-mouse-injection-bindings.patch`：四套目标的 bindings，同步 `third-patches/cef/11`
    给 `CefFrame` 加的三个方法（`_cef_frame_t` 248 → 272 字节）。`_cef_frame_t` 由 libcef 分配，调用前
    必须按 `base.size` 判断 libcef 带不带补丁 11（`frame_mouse` 已做）。

  根 `Cargo.toml` 以 `[patch.crates-io]` 同时接入 `cef-dll-sys = { path = "third/cef-rs/sys" }`
  与 `cef = { path = "third/cef-rs/cef" }`——**两层必须同源**：只 patch sys 而让安全层走
  registry 会让新回调在 Rust 侧不存在、且两份 bindings 对同一个 C 结构体的字段数不一致。
  与 `third/cef` 不同，这里的 bindings **必须**进 patch series：`{cef,sys}/src/bindings/*.rs`
  是入库源码、被上面的 path patch 直接编译，不打就编不过。当前应用使用的 Linux x86_64、
  Windows x86_64 与 macOS aarch64/x86_64 bindings 均已同步，`tauri-runtime-kbcef` 可在三个
  桌面平台构建；新增其它 target 时仍须为对应 triple 生成 bindings。
- **`third/cef`**直接跟随官方 `chromiumembedded/cef` 的 `8078` 分支，pin 在
  `6028375a4`（CEF 156.0.30，Chromium 156.0.8078.96）。Kabegame 的改动位于
  `third-patches/cef/`（编号保持稳定，01 在升 156 时删除，见该目录 README）：
  - `02-drag-drop-client-events.patch`：给 `CefDragHandler` 补 `OnDragOver` /
    `OnDragLeave` / `OnDrop`（`added=experimental`），让 client 能观察完整拖放序列
    并消费落点。详见 `third-patches/cef/README.md`。生成的 C API 与 `libcef_dll`
    胶水不入 patch——它们由 `cef_create_projects.sh` 里的 `version_manager.py` 产出。
  - `03-drag-source-filenames.patch`：在 Linux 与 macOS Chromium 的起手侧加入
    `WebContentsViewDelegate::GetDragFilenames`，并通过 CEF 的
    `CefDragHandler::OnStartDragging` / `CefDragData::GetCustomData` 暴露给 client，允许
    app 将前端声明的图片 id 授权为真实本地文件。macOS 侧还需教 `WebDragSource`
    声明并提供 `NSPasteboardTypeFileURL`——它原本没有任何 filenames 通路——并在 delegate
    已背书文件时摘掉 `org.chromium.renderer-initiated-drag`；该 flavor 在 macOS 上会随
    pasteboard 传到接收方，令其 `FilterDropData()` 清空 filenames，不摘则只有原生应用
    收得到文件，Chrome 与所有 Electron 应用一概无反应。其 Chromium
    内层 patch 与 CEF API 是同一功能的两半，必须同进同退；生成的 C API 与胶水同样
    由构建流程产出。
  - `11-frame-mouse-injection.patch`：给 `CefFrame` 加三个实验版方法：`ConvertPointFromView`
    （UI 线程，浏览器视图 DIP → frame 坐标，并给出 frame 视口尺寸，用合成器命中测试的变换）与
    `SendMouseMoveEventToFrame` / `SendMouseClickEventToFrame`（直接交给 frame 自己 widget 的
    `ForwardMouseEvent`）。只改 `//cef`，只支持自己有 widget 的 frame（主 frame 与跨进程子 frame）。
    其余编号（04–10）见 `third-patches/cef/README.md`。

`scripts/build-chromium.ts` 在构建前以仓库内 `third/cef` 为本地源码引用:
把它的路径和当前提交分别传给 `automate-git.py --url` / `--checkout`。首次或
`--clean` 构建会从该引用创建 `third/chromium/chromium_git/cef`，增量构建会把已有
checkout 的 origin 校正到该引用、同步当前提交，并由 CEF 标准 patch 流程将
`kabegame_*` 内层补丁（拖出、rAF）应用到 Chromium 源码。构建前需初始化子模块并手动
应用 Kabegame patch series：

```bash
git submodule update --init third/cef
deno task patch cef
deno task build:chromium
```

**automate-git 只认提交，固化由构建脚本自动完成。** `automate-git.py` 对
`third/chromium/chromium_git/cef` 做的是 `git fetch` + `git checkout <hash>`，有两个后果：

1. **只看提交，不看工作区。** `deno task patch cef` 只改工作区，若直接把 `rev-parse HEAD`
   （= 上游 pin）交给它，产出的 CEF 里一个 kabegame patch 都没有，且全程无任何报错。
2. **必须在分支上。** `git fetch` 只取 `refs/heads/*`；游离提交 fetch 不到，
   `git checkout <hash>` 直接 `exit 128`。

`scripts/build-chromium.ts` 的 `stageCefPatchesAsCommit()` 在构建前自动满足这两点：把工作区
状态经临时 index + `commit-tree` 固化成分支 `kabegame-build` 上的一个提交，再把该提交交给
automate。它**不触碰工作区、也不动仓库 index**，构建前后 `git status` 一致；工作区若没有
任何 patch（说明忘了 `deno task patch cef`），它会直接报错拦下而不是静默产出无 patch 的 CEF。

**固化提交的身份只由内容决定（防误触发全量重编）。** commit 对象的 SHA 含提交时间戳，
内容相同的 `commit-tree` 每次也会得到新 hash；而 automate 全凭 hash 判断「cef 变没变」，
判定为变会 `delete_directory(src/cef)` + 整树重拷（几万文件 mtime 全新）并强制进编译，
ninja 按 mtime 判脏 → 内容零变化也能重编数万 target、耗时数小时。对策有三层，全在
`build-chromium.ts`：

1. **memo**：`kabegame-build` 已指向同一 `(parent, tree)` 时直接复用旧提交；新建提交时把
   日期钉在上游 pin 的 committer date、身份固定，hash 成为 `(tree, parent)` 的纯函数
   （分支丢失/换机器重算也撞回同一 hash）。
2. **判定权交还 automate**：增量构建不再传 `--force-cef-update`（它会无视 hash 比对恒判
   「变了」）；保留 `--force-build`（无脏文件时 ninja 秒级 no-op，兜底中断残留）与
   `--force-distrib`（分钟级，保证只改导出规则——如 CEF locale 白名单——不用重编即生效）。
3. **mtime 保全**：cef 内容真变时，同步阶段（`--no-build --no-distrib` 先行一趟）前后对
   `src/cef` 全树 + 被 CEF patch 的 chromium 文件做 `(sha1, mtime)` 快照比对，内容未变的
   写回原 mtime——整删重拷的 churn 被中和，ninja 只重编真实变更的依赖锥，并在日志中列出
   变更文件。

因此纯 rerun / 只改导出逻辑时增量构建为分钟级（同步跳过 + no-op ninja + 重打包导出）；
只有 patch 内容或上游 pin 真变时才触发重编，且范围贴近真实依赖锥。

**只有一套构建档位（official build + PGO），dev/prod variant 已删除。** 这不是简化文档，
是上面三层增量优化治不了的一类全量重编：两个 variant 共用同一个 `out/Release_GN_*`，而
`GN_DEFINES` 不同（`is_official_build=true` + PGO vs 非 official），切换时 `args.gn` 被
改写、gn 重新生成**所有编译命令**，ninja 按命令行 hash 判脏 → 全量重编并覆盖另一 variant
的对象文件。磁盘上永远只存在最后一次构建那个 variant 的编译缓存。

绕开它的每条路代价都超过 dev 档位省下的那点编译时间：`out/` 目录名按 variant 分开
（`Release_GN_arm64_dev`）走不通——automate-git 里目录名写死为 `Release_GN_<arch>`，
得 patch automate 本身；各备一套工作区要多一份数十 G 的 checkout（APFS 的 `cp -Rpc`
写时复制只是让克隆瞬间完成，后续各自编译的差异仍真正吃盘）；ccache/sccache 则是缓存
数十 GB 且首次填充仍全量。而 CEF 产物本就只需编一次——dev/check/test/build 共用
`bin/{platform}/{arch}/cef-build` 这一份即可，check/test 更是只需要任意有效 CEF 目录
做链接。

因此 `third/cef` 的 gitlink **始终指向官方上游 pin**（当前 `0d0eeb611`），Kabegame 的分歧
只以 `third-patches/cef/*.patch` 为准，与其它 `third/` 子模块完全同构。

> 历史包袱：这里一度靠人工维护一条 `kabegame-7827` fork 分支，且父仓库 gitlink 误指向该
> 分支的 tip —— 那个提交只存在于本地，别人 clone 后 `git submodule update` 必然失败。
> 2026-08 已回到上游 pin + 标准 patch 系列，分支删除。

**构建空间必须待在任何 `node_modules` 之外——用 `CEFBUILD` 指到仓库外。** chromium 树内的
TS 编译（`tools/typescript/ts_library.py`）走 node 模块解析：逐级向上遍历 `node_modules`，
没有「仓库边界」概念。只要 checkout 落在一个 JS 仓库里，树内解析不到的裸 import 就会一路向上
命中外部依赖，而官方独立 checkout 下它们本该解析失败。两种后果都会中断构建，触发点都是
`//ui/webui/resources/tools/eslint:build_ts`：

- **解析到不兼容的类型 → tsc 报错。** chromium vendor 了 `@types/esquery`，其 `index.d.ts`
  首行 `import { Node } from "estree"`，但树内没有 vendor `@types/estree`。命中
  `<repo>/node_modules/@types/estree` 后，esquery 的 `Node` 变成 estree 的联合类型，与
  `@typescript-eslint/types` 的 TSESTree 互不兼容，报 13 个 TS2345/TS2352。（`siso` 只提示
  `see out/<config>/siso_output`，真正的类型错误全在那个文件里。）
- **解析成功但文件在树外 → `validateDefinitionDeps` 断言**「Undeclared dependencies to
  definition files」。`@types/node`（由该 target 的 `types: ["node", …]` 引入）依赖
  `undici-types`，而 chromium 把树内那份**裁剪成只剩 `LICENSE` + `package.json`**（`types`
  仍写着不存在的 `index.d.ts`），解析在该层失败后继续向上，命中 `<repo>/node_modules/undici-types`。

注意这里**没有「打存根挡住」的解法**，两个方向都是死路：树内被裁剪的 `undici-types` 本身就是
一个解析失败的存根，TS 照样越过它继续向上——可见失败的存根拦不住向上遍历；而能真正命中的存根
（曾经的 `writeTsResolutionBarrier()`，往 `chromium_git/node_modules/@types/estree` 写
`export type Node = any`）又会变成一个未声明的树外 `.d.ts`，直接把错误从 tsc 换成上面那条断言。
`tsconfig_base.json` 的 `preserveSymlinks: true` 也让「软链到仓外」无效——TS 按书写路径算祖先。

唯一可靠的办法是让构建空间物理上待在任何 `node_modules` 之外：

```bash
CEFBUILD=~/kabegame-cefbuild deno task build:chromium
```

`checkNoNodeModulesAncestor()` 在构建前从构建空间逐级向上扫描，发现装了包的 `node_modules`
祖先就直接报错拦下（只剩 `.yarn-integrity` 这类点条目的空壳不算——包名不可能以 `.` 开头）。
默认值 `CHROMIUM_DIR` 仍是 `third/chromium`，忘了带 `CEFBUILD` 会被这道护栏挡住并提示命令。
已有 checkout 用同卷 `mv` 迁移即可，是秒级 rename，不复制 60GB。

升级 CEF 大版本时两边都走同一套 re-vendor 流程：先 `deno task patch <dir> -r` 还原成
干净的上游树，再 bump 官方 pin，最后修复 context 漂移并重新生成整个 patch series，
同步更新 `third-patches/<dir>/README.md` 的 vendor base。cef-rs 侧还要重跑
`update-bindings` 并把结果作为新编号 patch 追加。

应用页 `fetch(file:)` 还需运行时对该 origin 登记 CEF 跨源白名单；补丁 06 的私有 CORS 列表只授予该文档 origin，profile 共享列表不变。

## 当前限制

- CEF Views 对部分 Tauri window API 没有等价能力；运行时对这些 API 返回保守值或 no-op。
  窗口图标是实现了的：建窗时的 `icon` 与运行中的 `Window::set_icon` 走同一个 `apply_window_icon`
  （`CefWindow::SetWindowIcon` + `SetWindowAppIcon`，RGBA 原样交给 CEF）。Linux 上 X11 写 `_NET_WM_ICON`，
  Wayland 要混成器支持 `xdg_toplevel_icon_v1`（KWin 6.3 起），不支持时窗口图标跟 app id 的 `.desktop` 走、设置无效；
  macOS 的窗口没有图标。
  Wayland 上图标挂在只在窗口显示时才存在的 `xdg_toplevel` 上，Chromium 原本会把显示之前、隐藏期间设的图标丢掉
  （窗口显示成 Chromium 的默认图标），CEF 补丁 16 让它记住并在每次显示时设上，runtime 不用管设的时机。
- Linux CEF 的 GL 后端固定 ANGLE/GL；ozone 后端由 `linux_ozone_platform()` 按会话探测（`WAYLAND_DISPLAY` 有值走原生 Wayland，否则 X11），`GDK_BACKEND` 与 `--ozone-platform` 取同一个值，`KABEGAME_OZONE_PLATFORM=x11|wayland` 可强制覆盖。**不要在别处另行判断后端。**
- 三个桌面平台在 **CEF standard** 模式下都安装拖出 resolver；当使用已重编且包含
  `third-patches/cef/03-drag-source-filenames.patch` 的 CEF 时，图库拖出会交付真实本地
  文件路径（Windows 为 `CF_HDROP`），绘图软件、浏览器上传框、文件管理器与资源管理器不再依赖
  目标端下载 URL。桌面前端因此**只**写自定义 mime 里的 image id 并设 `effectAllowed = "copy"`，
  不再写 `DownloadURL` / `text/uri-list` / `text/plain`（写了也会被 Chromium 一并清掉）。代价是
  没有 URL 兜底：resolver 未安装、id 未获授权或仍在用未包含 03 的旧 CEF 时，目标端拿到的是
  Blink 为 `<img>` 自动填充的缩略图载荷。Windows 半边是 Phase 6d 加入的，旧的 Windows CEF 需重编；
  Web 版不经 CEF，仍写 `DownloadURL`。详见 `cocs/tauri/LINUX_REAL_FILE_DRAG_OUT.md`。
- Wayland 会话下**不能**用 `KABEGAME_OZONE_PLATFORM=x11` 退回 X11：XWayland 客户端往原生
  Wayland 目标拖出会被合成器直接拒绝（光标显示禁止符号），拖出在源头就失败，与上面这条
  链路是否生效无关。本机 Chrome 强制 `--ozone-platform=x11` 可独立复现。
- Windows 下 tauri `theme` 恒报 Light；`shadow` 为 best-effort。`WindowBuilder::drag_and_drop`
  （tao 层的 OLE drop target）仍是 best-effort 且实际不生效——CEF 的 browser view 覆盖在
  tao 窗口之上，拖放命中的是 CEF；文件拖放走 `TauriCefDragHandler`，见「Tauri 适配边界」。
- `OnDrop` 挂在 `WebContentsViewDelegate` 上，而窗口外（OSR/windowless）浏览器不创建该
  delegate。kabegame 用的是 windowed CEF Views，不受影响；OSR 场景只会收到
  Enter/Over/Leave，没有 Drop。
- `third/cef-rs` 已覆盖应用当前使用的 Linux x86_64、Windows x86_64 与 macOS
  aarch64/x86_64 target。若要增加其它 CEF target，需在对应平台上运行
  `cargo run -p update-bindings -- --bindgen --target <triple>`（bindgen 需要该平台的
  sysroot），并将结果加入 patch series。
