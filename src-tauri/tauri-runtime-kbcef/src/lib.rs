//! # tauri-runtime-kbcef
//!
//! 一个面向 **桌面端** 的 Tauri CEF(Chromium Embedded Framework)
//! webview 后端。
//!
//! ## Why this exists
//!
//! Tauri uses the OS-native webview (WebView2 on Windows, WKWebView on macOS,
//! WebKitGTK on Linux). On Linux + NVIDIA, WebKitGTK is unstable: kabegame hits
//! native heap corruption (`free(): invalid pointer`) on ordinary UI
//! interactions, and gallery scrolling is not smooth. These bugs live inside
//! WebKitGTK's C++ and cannot be debugged or fixed from the Rust/JS layer, so we
//! use Chromium via CEF as the desktop rendering engine.
//!
//! See the platform gating in `src-tauri/kabegame/Cargo.toml` and the kabegame
//! entry point.
//!
//! ## What this crate is
//!
//! An **adapter**. Tauri's framework talks to its webview only through the
//! `tauri-runtime` trait set. `tauri-runtime-wry` implements those traits on top
//! of `wry`; this crate implements the *same* traits on top of `cef`
//! (tauri-apps/cef-rs). We never fork the `tauri` source — we depend on the
//! published `tauri-runtime` trait crate. See README.md.
//!
//! ```text
//!   tauri (framework)
//!        │  Runtime / WebviewDispatch / WindowDispatch traits
//!        ▼
//!   tauri-runtime-kbcef   ← THIS CRATE (adapter)
//!        │  calls
//!        ▼
//!   cef (cef-rs)        ← engine binding (prebuilt Chromium)
//! ```
//!
//! ## 当前状态
//!
//! 本 crate 直接实现 `tauri-runtime` 的核心 trait。Windows/macOS/Linux 上
//! CEF Views 创建并管理原生窗口及 GPU 组合；`kabegame` 的桌面 standard 构建依赖它。

#![allow(dead_code)]

use tauri_runtime::UserEvent;

#[cfg(target_os = "macos")]
mod app_mac;
mod file_access;
mod frame_mouse;
mod offscreen;
mod page_zoom;
mod runtime;
mod subprocess;
mod taskbar;
mod titlebar;
mod webview;
mod window;

// The IPC bridge (`window.ipc.postMessage` → Rust) and the custom URI scheme
// handler (`tauri://` serving the bundled frontend) are the two
// Tauri-specific pieces that wry hides behind one-liners but CEF needs wired up
// through its multi-process render handler.
mod ipc;
mod protocol;

/// Start a native CEF download from the webview identified by `webview_label`.
pub fn start_download(webview_label: &str, url: &str) -> Result<(), String> {
    webview::start_download(webview_label, url)
}

// ---- 文件访问：两项能力 + 应用 origin 跨源白名单 + 按发起方分档的闸门 ----
//
// 应用在建窗前按 label 登记能力，启动时注册访问范围解析器。两项能力都写进建 browser 时的
// `extra_info`，由 CEF 补丁只给这个 browser 打开：
// - 文件文档（`kabegame.allow_file_access_from_file_urls`，补丁 04）：`file://` 页面可以
//   `fetch` / XHR 读本地文件（WPE 网页壁纸读同目录文件）；
// - 应用页加载本地资源（`kabegame.allow_local_resources`，补丁 05 + 0006）：最外层主 frame 里的
//   非 `file:` 文档可以给 `<iframe>` 赋 `src = file:…`（WPE 网页壁纸 iframe，0005），也可以用 `<img>` /
//   `<video>` / CSS `url()` 加载 `file:` 子资源（图库媒体，0006 补上子资源工厂）；应用页 `fetch(file:)` 还需
//   0006 私有 CORS 列表和运行时跨源白名单。
// 补丁只开门；登记了任一能力的 label 的 `file:` 请求按发起方分档：应用页主 frame 的子资源在登记了 0005 时
// 免检；`file:` 文档只能访问它自己所在的网页壁纸，应用页发起的子 frame 导航只能落进库里某个网页壁纸目录，
// 范围都由应用注册的解析器（[`set_file_scope_resolver`]）现算，运行时不存目录。
// `file:` 文档照常注入初始化脚本，子 frame 还会无条件注入 Tauri 的 IPC 桥；IPC 来源在协议层按 frame URL
// 判成远程 `file:`，权限由应用的 ACL 限定。

/// 建窗前给 `webview_label` 登记「文件文档」能力：该 label 的 browser 在 `extra_info` 里带
/// `kabegame.allow_file_access_from_file_urls = true`（CEF 补丁 04 据此打开文件访问偏好），
/// 并启用 `file:` 闸门（解析器注册之前拒绝所有要过闸门的 `file:` 请求）。
pub fn allow_file_documents(webview_label: &str) {
    file_access::allow_file_documents(webview_label)
}

/// 建窗前给 `webview_label` 登记「应用页加载本地资源」能力：该 label 的 browser 在 `extra_info`
/// 里带 `kabegame.allow_local_resources = true`，CEF 补丁 05 据此让最外层主 frame 的非 `file:`
/// 文档能加载 `file:`（渲染侧放过 `CanDisplay`，浏览器侧给所在进程 `file` 请求权；弹窗里提交的文档、
/// 子 frame 不授，弹窗的初始 `about:blank` 按 Blink 规则从 opener 继承但仍过同一闸门）。0005 只放开显示与
/// 导航；CEF 补丁 06 再给同一主 frame 塞带私有 CORS 列表的 `file:` 子资源工厂，运行时为应用 origin
/// 登记跨源白名单，让 `<img>` / `<video>` 与 `fetch(file:)` 都能读取。同时表示该 label 的应用页（主 frame
/// 非 `file:` 文档）发起的 `file:` 子资源**不过闸门**；子 frame 导航与 `file:` 文档的请求仍按解析器给出的
/// 访问范围裁决。同样启用 `file:` 闸门。
pub fn allow_app_local_resources(webview_label: &str) {
    file_access::allow_app_local_resources(webview_label)
}

pub use file_access::{
    file_path_key, set_file_scope_resolver, FileAccessScope, FileGrant, FileScopeResolver,
};

/// 建窗前给 `webview_label` 登记「不随 Ctrl+滚轮缩放」：该 label 的 browser 在 `extra_info` 里带
/// `kabegame.disable_wheel_zoom = true`，CEF 补丁 10 据此忽略任一 frame 里没被页面取消的 Ctrl+滚轮
/// （主文档的监听收不到子 frame 的滚轮事件，壁纸 iframe 上滚动会缩放整个应用）。主 frame 每次加载完时，
/// 缩放不是默认值就复位，清掉以前按 host 存进 profile 的缩放。弹窗不带这个键。
pub fn disable_wheel_zoom(webview_label: &str) {
    page_zoom::disable_wheel_zoom(webview_label)
}

/// 建窗前给 `label` 登记「应用自绘标题栏」。
/// - 该 label 的 webview 把页面的拖动区（CSS `app-region: drag / no-drag`）交给所在窗口，CEF 的无边框
///   框架视图据此把拖动区答成标题栏（移动、双击、右键窗口菜单都由系统处理）；没登记的 webview 一律不转发，
///   外部网页不能决定窗口哪里可拖（有边框窗口的框架视图同样认拖动区）。
/// - Linux：该窗口无边框时换上 CEF 补丁 15 的客户端装饰框架（阴影、圆角、窗口外的缩放带、原生窗口按钮）。
/// - macOS：该窗口无边框时仍保留红绿灯，垂直居中在 `height_dip` 高的标题栏里；水平位置是系统的，
///   页面在标题栏左端给它留出位置。
///
/// 无边框本身照常用 Tauri 的 `decorations(false)`。key 是 webview 的 label；主窗口的 window 与 webview
/// 同名。
pub fn custom_titlebar(label: &str, height_dip: f32) {
    titlebar::register(label, height_dip)
}

// ---- 子 frame 鼠标注入 ----

/// 注入到某个 frame 的鼠标输入。坐标是浏览器视图坐标（DIP，相对 browser 视图左上角，即窗口客户区），
/// 光标在窗口外时也照给（可为负或越界）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameMouse {
    /// 移动：换算到 frame 坐标后钳进 frame（[`clamp_to_frame`]）再注入。不带按键标志，页面里不会启动
    /// 拖放 / 拖选（同 WPE）。
    Move { x: f64, y: f64 },
    /// 左键按下：换算后的点（钳制前）落在 frame 里才注入，否则这次按下作废，之后的抬起也不发。
    Down { x: f64, y: f64 },
    /// 左键抬起：只在按下被注入过时注入（钳进 frame）。
    Up { x: f64, y: f64 },
    /// 停止向这个 frame 注入：按下未抬起就补抬起，再发一次离开，然后清掉它的状态。frame 已不在时只清状态。
    /// 之后再来移动照常注入（页面看到重新进入），所以「光标离开」也用它。
    Release,
}

/// 向 `webview_label` 里标识为 `frame_id` 的 frame（`tauri::webview::SubframeId` 的字符串）注入鼠标输入。
///
/// 走 CEF 补丁 11 的 `CefFrame::SendMouse*EventToFrame`：事件直接交给 frame 自己的输入通道，不经浏览器视图的
/// 命中测试，所以父页面盖在 frame 上的元素（预览的覆盖层）挡不住它；也不经原生窗口，不抢鼠标捕获与焦点，
/// 页面里收到的是可信事件（`isTrusted`）。只支持自己有 widget 的 frame（主 frame 与跨进程的子 frame）。
///
/// 只投递到 CEF UI 线程、不等回执。frame 已不在时静默忽略；libcef 没有补丁 11（`_cef_frame_t` 比绑定短）、
/// 或换算失败（同进程 frame、还没合成）时不注入，只记一次 warn。投递失败（CEF 未运行）返回 Err。
pub fn frame_mouse(webview_label: &str, frame_id: &str, input: FrameMouse) -> Result<(), String> {
    webview::frame_mouse(webview_label, frame_id, input)
}

pub use frame_mouse::clamp_to_frame;

// ---- 离屏 browser ----

pub use offscreen::{
    DmaBufPlane, OffscreenFrame, OffscreenFrameSink, OffscreenGeometry, OffscreenOptions,
    OffscreenPixelFormat,
};

/// 建窗前给 `webview_label` 登记离屏：这个 label 的窗口不建原生窗口，改建 windowless browser，每一帧交给
/// [`set_offscreen_frame_sink`] 登记的接收器。窗口操作照常经 Tauri：`show` / `hide` → `WasHidden`、`set_size`（逻辑尺寸）
/// → `WasResized`、`close` / `destroy` → 关掉 browser（不经 `CloseRequested`，browser 关掉后照常上报 `Destroyed`）。
/// 只在 Linux 的 CEF 打开了离屏渲染支持。
pub fn register_offscreen(webview_label: &str, options: OffscreenOptions) {
    offscreen::register_offscreen(webview_label, options)
}

/// 撤销登记：之后再建这个 label 的窗口就是普通窗口。不影响已经建好的离屏 browser。
pub fn unregister_offscreen(webview_label: &str) {
    offscreen::unregister_offscreen(webview_label)
}

/// 登记（`Some`）或摘掉（`None`）`webview_label` 的帧接收器；可以在建窗前后任意时刻换，没有接收器时帧被丢弃。
pub fn set_offscreen_frame_sink(
    webview_label: &str,
    sink: Option<std::sync::Arc<dyn OffscreenFrameSink>>,
) {
    offscreen::set_frame_sink(webview_label, sink)
}

/// 改离屏视图的几何（逻辑尺寸与缩放）。缩放变了先 `NotifyScreenInfoChanged`，再 `WasResized`。只投递、不等回执。
pub fn resize_offscreen(webview_label: &str, geometry: OffscreenGeometry) -> Result<(), String> {
    offscreen::resize(webview_label, geometry)
}

/// 隐藏（停止出帧、页面 `visibilitychange` 为 hidden）或恢复离屏 browser，不改 Tauri 窗口的可见性状态。
pub fn set_offscreen_hidden(webview_label: &str, hidden: bool) -> Result<(), String> {
    offscreen::set_hidden(webview_label, hidden)
}

/// 改离屏 browser 的最高帧率（CEF 下限 1）。
pub fn set_offscreen_frame_rate(webview_label: &str, frame_rate: u32) -> Result<(), String> {
    offscreen::set_frame_rate(webview_label, frame_rate)
}

/// 请 CEF 重画一整帧（新的消费者接上时用，静态页面不会自己再出帧）。
pub fn invalidate_offscreen(webview_label: &str) -> Result<(), String> {
    offscreen::invalidate(webview_label)
}

/// 离屏 browser 当前的视图几何（逻辑尺寸即浏览器视图坐标的范围，外部来源的指针按它换算）；browser 还没建好或已关掉时
/// `None`。任意线程可调。
pub fn offscreen_geometry(webview_label: &str) -> Option<OffscreenGeometry> {
    offscreen::view_for(webview_label).map(|view| view.geometry())
}

// ---- 截图 ----

/// 截 `webview_label` 的整个内容区，返回 JPEG 字节。合成器的输出里 WebGPU 画布与跨源 iframe 都已画好。
///
/// 走 CEF 的 `ExecuteDevToolsMethod`，不依赖远程调试端口；在 tokio 运行时里调用，10 s 超时。
///
/// 故意不提供 CDP 的 `clip`：Chromium 靠临时改视口实现它，而这次改动就画在屏幕正在显示的表面上，整个窗口会跳变
/// 约 150 ms，`scale: 1` 也一样。要局部就截整窗后自己裁。CDP 也不接受对 iframe target 截图（只认顶层）。
pub async fn capture_screenshot(webview_label: &str) -> Result<Vec<u8>, String> {
    webview::capture_screenshot(webview_label).await
}

/// CEF 驱动的 Tauri runtime。
///
/// 桌面应用通过 `tauri::Builder::<Cef<EventLoopMessage>>::new()` 选择这个
/// runtime,替代 Tauri 默认的 `Wry`。窗口和 webview 均由 CEF Views 管理。
#[derive(Debug)]
pub struct Cef<T: UserEvent> {
    pub(crate) inner: runtime::CefRuntime<T>,
}

/// 正在运行的 [`Cef`] runtime 的线程安全句柄。
///
/// Tauri 会在非主线程使用它投递创建窗口、创建 webview、退出请求和主线程任务。
/// CEF/tao 的实际操作仍会被转发到 runtime 主事件循环中执行。
#[derive(Debug, Clone)]
pub struct CefHandle<T: UserEvent> {
    pub(crate) context: runtime::CefContext<T>,
}

/// 向 CEF runtime 事件循环投递用户事件的代理。
///
/// 这是 `tauri_runtime::EventLoopProxy` 的 CEF 版本,把 Tauri 用户事件转换成
/// runtime 内部消息队列项。
#[derive(Debug, Clone)]
pub struct CefEventLoopProxy<T: UserEvent> {
    pub(crate) context: runtime::CefContext<T>,
}

/// 在 Tauri 启动前初始化 CEF browser 主进程。
pub use runtime::dispatch_cef_subprocess;

/// 运行 CEF renderer/GPU/utility 子进程；仅供独立 helper binary 调用。
pub use runtime::run_cef_subprocess;

/// 为 macOS 裸 executable 准备与 helper bundle id 一致的最小 main bundle。
#[cfg(target_os = "macos")]
pub use runtime::macos_unbundled_main_bundle;

/// 本进程实际启用的 CDP 远程调试端口(dev-only;未启用时 `None`)。
///
/// `KABEGAME_CEF_DEBUG_PORT=random` 时是内核分配的随机号,已 memoize,与
/// `CefSettings::remote_debugging_port` 是同一个值。app crate 用它把端口上报给
/// vite dev server,供 `.claude/skills/kabegame-chromium/` 发现。
pub use runtime::remote_debugging_port;

/// 注册「已有实例被第二个实例拉起」(Chrome ProcessSingleton relaunch)的处理器。
///
/// runtime 恒拦截 Chrome 默认的「在本进程弹一个浏览器窗口」;app 通过此处理器把
/// 这次拉起转成显示主窗口等应用语义。回调参数为发起方的完整 argv。
pub use runtime::set_already_running_app_relaunch_handler;

/// 注册把 `(webview_label, image_id)` 解析为已授权本地文件的拖拽导出回调。
pub use runtime::set_drag_file_resolver;
