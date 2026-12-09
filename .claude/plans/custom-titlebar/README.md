# 主窗口自绘标题栏（无边框）—— 总纲

> 状态：P0 的 Linux 部分已完成（2026-12-06，KDE Plasma Wayland），结果与证据见 [P0_RESULTS.md](P0_RESULTS.md)；P1（Linux）的代码与文档已完成、
> 未提交（2026-12-06），页面层面的验收已在 dev 上逐条做过，要真实鼠标的项（拖动、双击、右键窗口菜单、缩放、按钮的真实点击）与
> X11 会话待手测，结果、证据与手测清单见 [P1_RESULTS.md](P1_RESULTS.md)。
> 标题栏内容 v2（左上角 logo + 图片名，中间页面名 + PathQL 视图路径 + 复制；规格 [design/titlebar-v2.html](design/titlebar-v2.html)）的代码与文档
> 已完成、未提交（2026-12-06），页面层面的验收已在 dev 上做过，真实鼠标的项待手测，见 [V2_RESULTS.md](V2_RESULTS.md)；下文点 6–7 里
> 「标题居中显示 `windowTitle`」的写法是 v2 之前的。
> 窗口的阴影、四个圆角与窗口外的缩放带已做（2026-12-06，CEF 补丁 15：报了标题栏高度的无边框窗口改用 Chromium 的
> `FrameViewLinux` 子类；runtime 按阴影边距换算窗口尺寸，前端的窗口边线跟着弯），KDE Wayland 上经 KWin 脚本与截图验收过，
> 真实鼠标的项与 X11 待手测，见 `versions/latest/regression.md` 的 TB45–TB57 与 `third-patches/cef/README.md` 的 15。
> 下文「先用 1 px 边线、没有阴影」的写法是这之前的；1 px 边线保留。
> 窗口按钮也改成了这个框架里 Chromium 的原生按钮（同日），位置跟桌面的按钮布局设置，按钮在左边时 logo 回侧栏；页面经
> Window Controls Overlay 接口得到按钮的占位。下文「页面画三个按钮」的写法只剩没有原生按钮的运行环境在用。回归 TB58–TB65。
> P0 结论：KWin 确实给无边框窗口多画一层标题栏，补丁 13 有效，拖边缩放无残影；拖动、缩放、双击、右键窗口菜单、
> `Meta`+拖动都是系统行为。标题栏与浮层的层级：实测「遮罩盖住标题栏」可行（第 9 项 (a)–(e) 全部符合），但两种摆法
> 都上手用过之后定为**标题栏始终在应用之外、盖在所有浮层上面**，不和遮罩打架（见「标题栏与浮层的层级」）。
> P0 的脚手架（`DEBUG-titlebar-p0`）已在 P1 删除。
> P1 期间在 GNOME Xorg 上发现右键标题栏弹出窗口菜单后整个会话收不到鼠标，是 Chromium 发 `_GTK_SHOW_WINDOW_MENU` 前没放掉指针抓取，
> 已加 CEF 补丁 14 修掉并在虚拟机复测（见 P1_RESULTS.md「X11 会话」）。
> Windows、macOS、GNOME、X11 会话的 P0 项未测，留到各自那一期。
> P3 macOS 已做（2026-12-07，未提交）：点 3、点 5、点 6 的 macOS 部分，不需要 CEF 补丁；P0 第 6 项在 macOS 26.6 上用系统级鼠标事件实测：
> 红绿灯居中在 36 px 里、左起 20 到 80（页面留位 `MAC_TRAFFIC_LIGHTS_WIDTH = 80`，红绿灯不经 Window Controls Overlay 报位置）；
> 标题栏这一行里 `no-drag` 的元素照样收到真实点击；拖动、双击缩放（`AppleActionOnDoubleClick`）、红绿灯、全屏进出都正常。
> 与下文计划不同的两处：macOS 的边框、阴影、圆角是系统的，页面不画 1 px 边线（`DRAWS_WINDOW_BORDER` 只 Linux）；logo 随「按钮在左边」的规则回侧栏。
> 「Sidebar 效果下标题栏与侧栏连成一片」：标题栏与侧栏都是页面画的，截图里连成一片；系统的 Sidebar 毛玻璃由 tauri 经 window-vibrancy
> 加在 runtime 给的 AppKit 视图上，被不透明的页面盖住，看不出来，没有专门验。结果见 `versions/latest/regression.md` 的 TM1–TM13。
> P2 Windows 已做（2026-12-07，未提交）：点 5、6 的 Windows 部分与点 9，不需要新的 CEF 补丁。P0 第 5 项的结论：阴影与 Win11 圆角由 DWM
> 直接给（点 9 里「没有阴影就试 `DwmExtendFrameIntoClientArea` 或改走补丁」的两条待定都不需要），最大化按 Windows 的习惯向外扩 7 px、
> 内容没有溢出问题，`Effect::Sidebar` / `Acrylic` 照旧（页面不透明，本来就看不出）；CEF 的 `CaptionlessFrameView` 没有原生按钮、不报
> Window Controls Overlay，所以走页面画三个按钮那条路。另外修了两处不在原计划里的：Chromium 对 `remove_standard_frame` 的窗口摘掉
> `WS_SYSMENU`，runtime 建窗后补回（否则右键标题栏与 Alt+Space 弹不出系统菜单）；模态循环（拖动 / 缩放 / 弹菜单）期间主循环到不了
> `do_message_loop_work()`，给每个顶层窗口挂子类用 `WM_TIMER` 驱动 CEF（既有缺陷，贴靠改了窗口尺寸而页面要松手才重绘）。
> 结果与手测清单见 `versions/latest/regression.md` 的 TW1–TW20。
> 范围：桌面三平台（Linux、Windows、macOS）的主窗口 `main`。壁纸窗口、畅游窗口、爬虫窗口、离屏窗口不变；
> Web 版与 Android 没有窗口框，不涉及。
> 分期：P0 实测 → P1 Linux → P2 Windows → P3 macOS。每一期单独可发版：还没做的平台保持现在的系统标题栏
> （Rust 侧按 `cfg` 开 `decorations(false)`，前端按同一组平台常量决定画不画标题栏）。

## 总体设计思路

主窗口不再用系统画的标题栏，改由应用页在顶部自己画一条（同 VSCode 的 custom 标题栏）。窗口仍是 CEF Views 的
顶层窗口，只是以无边框（frameless）方式创建；标题栏是主界面 Vue 树最上面的一行，空白处声明为拖动区（CSS
`app-region: drag`），按钮声明为非拖动区。Windows 与 Linux 在右侧画最小化 / 最大化 / 关闭；macOS 保留系统的
红绿灯，由 CEF 摆进这条标题栏的左侧。

移动、缩放这些窗口管理行为不在页面里模拟，全部交回系统。页面只描述「哪块区域算标题栏」：Blink 把拖动区报给
浏览器进程，runtime 把它们交给 CEF 窗口（`CefWindow::SetDraggableRegions`），CEF 的无边框框架视图
（`CaptionlessFrameView`）在命中测试里把拖动区答成 `HTCAPTION`、把窗口边缘 4 px（角上 16 px）答成缩放方向。
之后由 Chromium 按平台接手：Windows 走系统的移动循环（Aero Snap、双击最大化、右键系统菜单）；Linux 走
`xdg_toplevel.move/resize` 或 X11 的 `_NET_WM_MOVERESIZE`，标题栏上的双击 / 中键 / 右键由
`WindowEventFilterLinux` 按桌面设置处理（默认双击最大化、右键窗口菜单）；macOS 走 `performWindowDrag`。
最小化 / 最大化 / 关闭按钮调现成的 Tauri 窗口 API（`minimize` / `toggleMaximize` / `close`）；关闭仍走
`CloseRequested`，与现在点系统关闭按钮是同一条路（隐藏到托盘）。

数据只有两条单向流：**页面布局 → 拖动区 → 窗口**（布局变了 Blink 就重报一次，runtime 原样转发，不存状态）；
**窗口状态 → 页面**（最大化、全屏、激活态经现有的 `Resized` / `Focused` 事件，页面据此换最大化按钮的图标、
把标题变灰、去掉 Linux 上的窗口边线）。runtime 不持有标题栏的任何几何信息，只有 macOS 要一个数字：标题栏
高度，CEF 用它把红绿灯垂直居中。

runtime 新增一个按 label 的登记 `custom_titlebar(label, height)`，写法同 `allow_app_local_resources` /
`disable_wheel_zoom`。它管两件事：只有登记过的 webview 才把拖动区转给窗口；macOS 上登记过的窗口保留红绿灯、
按这个高度摆放。无边框本身仍用 Tauri 的 `decorations(false)` 表达，`is_decorated()` 照实返回 false。

Linux 还要一个 CEF 补丁（13）。CEF 只在 Windows 上给无边框窗口设 `remove_standard_frame`（注释说 Linux 上
设了会有缩放残影），于是 Chromium 在 Linux 上仍按「原生帧」初始化窗口。X11 上 CEF 事后补了 Motif 提示，
不受影响；Wayland 上则照样向混成器要服务端装饰，KWin 会在我们的标题栏外面再套一层它自己的标题栏。补丁在
widget 建完后把无边框窗口的帧类型改成自定义（`kForceCustom` + `FrameTypeChanged()`），Wayland 上就改为
请求 client-side 装饰。

前端的标题栏放在 `.app-container` 最上面，单独一行、横跨整个窗口，下面才是现有的侧栏 + 主内容（侧栏只有
64 px 宽，放不下 macOS 的红绿灯）。标题栏当作「应用之外」的东西对待，同系统标题栏：它的层级高于所有浮层，
应用里的任何浮层都不进它的范围。铺满视口的浮层（遮罩、居中对话框、全屏看图、拖入提示）改成从标题栏下沿开始，
统一读 CSS 变量 `--kb-titlebar-h`（不画标题栏的窗口和平台为 0）；打开对话框、看图时标题栏不变暗，照样能拖、
按钮照样能点。启动页（Init app）是另一个 Vue app，也要挂同一个标题栏，否则启动期间和启动失败时窗口既拖不动也
关不掉。

关键决策与理由：
- **拖动走 CSS 拖动区，不走 `startDragging()`**：CEF 没有「开始移动窗口」的接口，Tauri 的
  `data-tauri-drag-region` / `startDragging()` 在本 runtime 里是空操作。拖动区走系统命中测试，双击、右键菜单、
  Aero Snap、KWin 的窗口规则都是原生行为，不用模拟。
- **按 label 登记，不全局转发**：有边框窗口的 CEF 框架视图（`NativeFrameViewEx`）同样会把拖动区答成
  `HTCAPTION`。畅游、爬虫窗口里的外部网页可以写 `app-region: drag`（PWA 的 window-controls-overlay 模式就这么写），
  不能让它们决定窗口哪里可拖。
- **Linux 改 CEF，不改 runtime**：要不要服务端装饰由 `views::Widget` 的帧类型决定，CEF 的公开接口碰不到；
  补丁只有几行，只作用于无边框窗口。
- **标题栏单独一行**：保住「任何时候都能拖动、最小化、关闭」这条系统标题栏语义。
- **标题栏在应用之外、盖在所有浮层上面**：标题栏和应用内容各管各的，浮层不进标题栏、标题栏也不随遮罩变暗，
  和系统标题栏的关系一样；按钮留在标题栏里，不用拆。成本是十来个浮层文件里的 `inset-0` 换成一个快捷方式。
  另一种摆法（遮罩盖住标题栏、只把窗口按钮提到浮层之上，同 VSCode）P0 实测可行，上手对比后不采用，理由见
  「标题栏与浮层的层级」。
- **macOS 用系统红绿灯**：同 VSCode。自绘的红绿灯在全屏、悬停时三个一起亮、按住 Option 变成「+」这些细节上
  都对不上系统。
- **不做 Windows 11 的贴靠布局浮窗**：它要求最大化按钮所在位置答 `HTMAXBUTTON`，这样页面就收不到那个按钮的
  鼠标事件，得另做一套原生按钮（Electron 的 `titleBarOverlay`），不在本计划内。

## 参考实现：VSCode（`ignore/vscode`，529ee190）

| 位置 | VSCode 的做法 | 本计划 |
|---|---|---|
| `src/vs/platform/window/common/window.ts` | 默认 custom 标题栏，高 35 px（`DEFAULT_CUSTOM_TITLEBAR_HEIGHT`）；Windows / Linux 的窗口按钮默认是 Electron 原生覆盖层（WCO），`window.controlsStyle: custom` 才用 HTML 按钮 | CEF 没有 WCO，对应它的 custom 那条路；高 36 px |
| `src/vs/workbench/browser/parts/titlebar/titlebarPart.ts` | 左 / 中 / 右三段 + 一个铺满的 `.titlebar-drag-region`，可交互的子项各自 `no-drag`；macOS 原生红绿灯时不建按钮容器 | 同结构；macOS 只留空位 |
| `src/vs/workbench/electron-browser/parts/titlebar/titlebarPart.ts` | 自绘按钮调 `minimizeWindow` / `isMaximized` + `maximize` / `unmaximize` / `closeWindow`，按最大化状态换图标、收起 `.resizer` | 调 Tauri 的同名窗口 API；不需要 `.resizer`（见现状 d） |
| `src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css` | 按钮 46 px 宽、16 px 图标、悬停与关闭红底的取值；`.inactive` 时内容 `opacity: 0.6`；全屏时收起按钮 | 照搬取值（点 6、点 7） |
| `src/vs/platform/windows/electron-main/windowImpl.ts` | macOS 按标题栏高度算红绿灯位置（`setWindowButtonPosition`，按钮高 Tahoe 起 14、之前 16，四周边距相等）；模态期间把 WCO 颜色按遮罩混暗 | CEF 只能按标题栏高度垂直居中（点 3）；模态期间标题栏不变暗 |
| `src/vs/base/browser/ui/dialog/dialog.css`、`titlebarpart.css`、`style.css`、`quickInput.css` | 模态遮罩 `.monaco-dialog-modal-block` 铺满整窗（`z-index: 2575`、没有 `app-region`），盖住标题栏（标题栏各部分 2500）；HTML 窗口按钮容器 `.window-controls-container` 是 `z-index: 3000` + `no-drag`；会伸到标题栏上的浮层（`.context-view`、`.quick-input-widget`）各自 `no-drag` | 不照做：标题栏整行在浮层之上（见「标题栏与浮层的层级」） |
| `src/vs/workbench/browser/layout.ts` 的 `updateWindowBorder` | 只在主题给了 `window.activeBorder` 时画窗口边线，Windows 不画 | Linux 默认画 1 px（点 7） |

## 现状锚点

**a. 主窗口用系统标题栏**（`src-tauri/kabegame/src/startup.rs`）
```rust
let builder =
    WebviewWindowBuilder::new(app_handle, "main", WebviewUrl::App("index.html".into()))
        .title(t!("common.appName"))
        .on_document_title_changed(|window, title| {
            if !title.trim().is_empty() {
                let _ = window.set_title(&title);
            }
        })
        .inner_size(width, height)
        .min_inner_size(min_w, min_h)
        .position(x, y)
        .resizable(true)
        .fullscreen(false)
        .visible(true)
        // 现状：没有 .decorations(false)，三个平台都是系统标题栏
        .devtools(true)
        .initialization_script_for_all_frames(crate::commands::wpe_web::WPE_SHIM_JS);
```

**b. 无边框只接到了建窗参数上**（`src-tauri/tauri-runtime-kbcef/src/runtime.rs`，`WindowedTopLevelWindowDelegate`）
```rust
// 建窗：frameless 取自 Tauri 的 decorations
let mut delegate = WindowedTopLevelWindowDelegate::new(
    shared.clone(),
    initial_bounds,
    size_constraints.clone(),
    initial_show_state(attrs.visible, attrs.maximized, attrs.fullscreen.is_some()),
    attrs.visible,
    !attrs.decorations,
    // ...
);

fn is_frameless(&self, _window: Option<&mut cef::Window>) -> i32 {
    i32::from(self.frameless)
}

fn with_standard_window_buttons(&self, _window: Option<&mut cef::Window>) -> i32 {
    // 现状：macOS 上无边框就没有红绿灯；没有实现 titlebar_height
    i32::from(!self.frameless)
}
```
运行中的窗口命令里，拖动与缩放是空操作（同文件 `apply_windowed_window_set`）：
```rust
WindowSet::Decorations(v) => window.decorated = v, // 现状：只记字段，不改窗口
// ...
WindowSet::StartDragging => {}            // 现状：Tauri 的 startDragging() 什么都不做
WindowSet::StartResizeDragging(_) => {}
```
macOS 的标题栏样式也是空操作（`window.rs`）：
```rust
#[cfg(target_os = "macos")]
fn title_bar_style(self, _style: tauri_utils::TitleBarStyle) -> Self {
    self // 现状：忽略
}
```

**c. 拖放处理器不转发拖动区**（`src-tauri/tauri-runtime-kbcef/src/webview.rs`）
```rust
wrap_drag_handler! {
    pub(crate) struct TauriCefDragHandler {
        emitter: runtime::WindowEventEmitter,
        session: Rc<RefCell<DragSession>>,
        label: String,
    }
    impl DragHandler {
        fn on_start_dragging(/* … */) { /* 真实文件拖出（CEF 补丁 03） */ }
        // 另有 on_drag_enter / on_drag_over / on_drag_leave / on_drop（文件拖入）
        // 现状：没有 on_draggable_regions_changed，页面的 app-region 到不了窗口
    }
}

// 构造：只在 drag_drop_handler_enabled 时才有 handler
.drag_drop_handler_enabled
.then(|| {
    let emitter = runtime::window_event_emitter(window_id, context_for_drag);
    TauriCefDragHandler::new(emitter, Rc::new(RefCell::new(DragSession::default())), webview_label.clone())
});
```
CEF 不会自己把拖动区交给 Views 窗口，`IsFrameless` 的注释写明要客户端调
`CefWindow::SetDraggableRegions()`（`include/views/cef_window_delegate.h`）；cefclient 的
`ViewsWindow::SetDraggableRegions` 也是在 `OnDraggableRegionsChanged` 里转发、并把 BrowserView 坐标换成窗口坐标。

**d. CEF 的无边框框架视图**（`third/cef` 的 `libcef/browser/views/window_view.cc`）
```cpp
int NonClientHitTest(const gfx::Point& point) override {  // CaptionlessFrameView
  // ...
  // 现状：边缘 4 px、角上 16 px 是缩放区（最大化 / 全屏时为 0）
  int frame_component = GetHTComponentForFrame(
      point,
      gfx::Insets::VH(resize_border_thickness, resize_border_thickness),
      kResizeAreaCornerSize, kResizeAreaCornerSize, can_ever_resize);
  if (frame_component != HTNOWHERE) {
    return frame_component;
  }
  // 拖动区 → HTCAPTION
  SkRegion* draggable_region = view_->draggable_region();
  if (draggable_region && draggable_region->contains(point.x(), point.y())) {
    return HTCAPTION;
  }
  // ...
}
```
缩放区先于拖动区判定，标题栏顶边 4 px 照样能拖边缩放，不需要 VSCode 在标题栏顶上垫的那条 4 px no-drag
`.resizer`（Electron 的拖动区优先于缩放边）；全屏时整个命中测试答 `HTCLIENT`，标题栏拖不动。

无边框只在 Windows 上去掉系统帧：
```cpp
#if BUILDFLAG(IS_WIN)
  if (is_frameless_) {
    // Don't show the native window caption. Setting this value on Linux will
    // result in window resize artifacts.
    params.remove_standard_frame = true;
  }
#endif

  widget->Init(std::move(params));
  // ...
#if BUILDFLAG(IS_LINUX)
#if BUILDFLAG(SUPPORTS_OZONE_X11)
  auto x11window = static_cast<x11::Window>(view_util::GetWindowHandle(widget));
  CHECK(x11window != x11::Window::None);

  if (is_frameless_) {
    ui::SetUseOSWindowFrame(x11window, false);  // 现状：只有 X11 补了「不要系统帧」
  }
```
Chromium 据 `remove_standard_frame` 决定要不要服务端装饰（`ui/views/widget/desktop_aura/desktop_window_tree_host_platform.cc`
与 `ui/ozone/platform/wayland/host/wayland_toplevel_window.cc`）：
```cpp
platform_window()->SetUseNativeFrame(params.type == Widget::InitParams::TYPE_WINDOW &&
                                     !params.remove_standard_frame);  // Linux 上恒为 true

void WaylandToplevelWindow::OnDecorationModeChanged() {
  if (use_native_frame_) {
    // 现状：无边框窗口在 KWin 上也走这里，KWin 照样画标题栏
    xdg_toplevel_->SetDecoration(XdgToplevel::DecorationMode::kServerSide);
  } else {
    xdg_toplevel_->SetDecoration(XdgToplevel::DecorationMode::kClientSide);
  }
}
```
以上是读源码的推断，P0 第 1 项实测确认。

**e. 前端布局**（`apps/kabegame/src/App.vue`）
```vue
<div class="app-container" :class="{ 'app-container-compact': uiStore.isCompact, 'has-app-background': bgVisible }">
  <div v-if="bgVisible && bgImage" class="app-background-layer fixed inset-0 …">…</div>
  <FileDropOverlay ref="fileDropOverlayRef" />
  <!-- 现状：侧栏与主内容直接是 .app-container（横向 flex，height: 100vh）的子项，顶部没有标题栏 -->
  <aside v-if="!uiStore.isCompact" class="app-sidebar">…</aside>
  <main class="app-main">…</main>
  <nav v-if="uiStore.isCompact" class="app-bottom-tabs …">…</nav>
</div>
```
桌面端永远不是紧凑布局（`stores/ui.ts`：`isCompact` 只在 Web / Android 窄屏为真）。窗口标题由
`composables/useWindowTitle.ts` 的 `useWindowTitleSync` 直接写 `document.title`，Rust 侧
`on_document_title_changed` 再同步给系统标题栏。

**f. 浮层铺满整个视口**（`apps/kabegame/src/components/ui/Dialog.vue`，`AlertDialog` / `MessageBoxHost` / `Sheet` /
`Lightbox` / `ImagePreviewDialog` / `FileDropOverlay` 同类）
```vue
<DialogOverlay class="fixed inset-0 bg-[var(--kb-overlay)] …" />
<DialogContent class="fixed inset-0 m-auto … max-h-[min(85vh,calc(100vh-32px))] …">
```
浮层层级由 `components/ui/layer.ts` 的全局计数器取号（3000 起、只增不减），预览弹窗的 `useModal` 栈从 2000 起。

**g. 拖动区只看布局，不看遮挡**（Chromium 156.0.8078.96 的 `third_party/blink/renderer/core/frame/local_frame_view.cc`、
`layout/layout_object.cc`；CEF 的 `libcef/browser/views/window_view.cc`）
```cpp
// Blink：沿布局树先序走一遍，只收计算样式里 app-region 不是 none 的元素
bool LocalFrameView::CollectDraggableRegions(LayoutObject& layout_object,
                                             Vector<DraggableRegionValue>& regions) {
  // ...
  bool has_region = layout_object.StyleRef().DraggableRegionMode() != EDraggableRegionMode::kNone;
  if (has_region) {
    layout_object.AddDraggableRegions(regions);
  }
  for (LayoutObject* child = layout_object.SlowFirstChild(); child; child = child->NextSibling()) {
    // ...
    has_region |= CollectDraggableRegions(*child, regions);
  }
  // ...
}

void LayoutObject::AddDraggableRegions(Vector<DraggableRegionValue>& regions) {
  // 现状：只看 visibility 与是不是盒子；矩形取边框盒的绝对坐标。
  // 不看 z-index、不看有没有别的元素盖在上面、不看 pointer-events
  if (StyleRef().Visibility() != EVisibility::kVisible || !IsBox()) {
    return;
  }
  // ...
  region.draggable = StyleRef().DraggableRegionMode() == EDraggableRegionMode::kMove;
  region.bounds = abs_bounds;
  regions.push_back(region);
}
```
```cpp
// CEF：按报告的顺序逐个并 / 减
void CefWindowView::SetDraggableRegions(const std::vector<CefDraggableRegion>& regions) {
  // ...
  draggable_region_ = std::make_unique<SkRegion>();
  for (const CefDraggableRegion& region : regions) {
    draggable_region_->op(
        {/* region.bounds */},
        region.draggable ? SkRegion::kUnion_Op : SkRegion::kDifference_Op);
    // ...
  }
}
```
`app-region` 是继承属性（P0 实测）：标题栏写了 `drag`，里面没写它的子元素也各自报成一个区域；要挖掉必须在子元素
上显式写 `no-drag`。

三条推论（P0 第 9 项：区域列表与真实鼠标手测都已确认）：
- 一层没有 `app-region` 的遮罩盖在标题栏上，拖动区不变，照样能拖；鼠标在拖动区里按下时页面收不到事件，遮罩的
  「点外面关闭」在那一块不触发。
- 浮在拖动区之上、需要点击的东西必须自己写 `no-drag`，否则点不到（VSCode 的 `.context-view`、`.quick-input-widget`）。
- 并 / 减按布局树先序进行：`no-drag` 元素要排在它要挖掉的 `drag` 元素之后才挖得掉。标题栏在 `.app-container` 开头，
  Reka 的浮层 teleport 到 `<body>` 末尾，天然满足。

## 实施方案

### 点 1 — runtime：`custom_titlebar` 登记（`tauri-runtime-kbcef/src/lib.rs`、新文件 `titlebar.rs`）
- **新增**
  - `titlebar.rs`：label → 标题栏高度（DIP）的进程内表，`register` / `height`。
  - `lib.rs` 公开 `custom_titlebar(label, height_dip)`。
    > 说明：同 `disable_wheel_zoom`，必须在建窗前调；key 是 label，主窗口的 window 与 webview 同名 `main`。
```rust
// titlebar.rs（新增）
//! 自绘标题栏的窗口登记：只有登记过的 webview 才把页面的拖动区（`app-region`）交给窗口，
//! macOS 上登记过的无边框窗口保留红绿灯并按登记的高度摆放。
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn table() -> &'static Mutex<HashMap<String, f32>> {
    static TABLE: OnceLock<Mutex<HashMap<String, f32>>> = OnceLock::new();
    TABLE.get_or_init(Default::default)
}

pub(crate) fn register(label: &str, height_dip: f32) {
    if let Ok(mut table) = table().lock() {
        table.insert(label.to_string(), height_dip);
    }
}

/// 登记过就返回标题栏高度（DIP）。
pub(crate) fn height(label: &str) -> Option<f32> {
    table().lock().ok().and_then(|table| table.get(label).copied())
}
```
```rust
// lib.rs
mod titlebar; // 新增

/// 新增：建窗前给 `label` 登记「应用自绘标题栏」。
/// - 该 label 的 webview 把页面的拖动区（CSS `app-region: drag / no-drag`）交给所在窗口，
///   CEF 的无边框框架视图据此把拖动区答成标题栏；没登记的 webview 一律不转发（外部网页不能决定窗口哪里可拖）。
/// - macOS：该窗口无边框时仍保留红绿灯，垂直居中在 `height_dip` 高的标题栏里。
/// 无边框本身照常用 Tauri 的 `decorations(false)`。
pub fn custom_titlebar(label: &str, height_dip: f32) {
    titlebar::register(label, height_dip)
}
```

### 点 2 — runtime：拖动区转发（`tauri-runtime-kbcef/src/webview.rs`）
- **修改**
  - `TauriCefDragHandler` 增加 `forward_drag_regions: bool`（构造时按 `titlebar::height(&label).is_some()` 定）与
    `drop_enabled: bool`（原来的 `drag_drop_handler_enabled`）。
  - handler 改为在 `drag_drop_handler_enabled || 登记了标题栏` 时创建；文件拖入的四个回调在 `!drop_enabled` 时
    照没有 handler 的行为返回（`on_drag_enter` 返回 0 交给 CEF 默认处理，其余早退）；`on_start_dragging`（真实文件
    拖出）同样按 `drop_enabled` 早退。
    > 说明：拖动区不能挂在「文件拖放开关」上，否则关掉拖放就丢了标题栏。
- **新增**
  - `on_draggable_regions_changed`：取 browser 所在的 BrowserView 与窗口，把区域从 BrowserView 坐标换成窗口坐标，
    交给 `Window::set_draggable_regions`。
```rust
wrap_drag_handler! {
    pub(crate) struct TauriCefDragHandler {
        emitter: runtime::WindowEventEmitter,
        session: Rc<RefCell<DragSession>>,
        label: String,
        drop_enabled: bool,          // 新增：原 drag_drop_handler_enabled
        forward_drag_regions: bool,  // 新增：label 登记了自绘标题栏
    }
    impl DragHandler {
        // …原有回调不变，文件拖入的四个回调开头加 `if !self.drop_enabled { … }`

        /// 新增：页面拖动区 → 窗口。区域是 BrowserView 坐标（DIP），窗口要窗口坐标；
        /// 主窗口的 BrowserView 铺满客户区，换算是恒等的，照 cefclient 仍逐个换算。
        fn on_draggable_regions_changed(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            regions: Option<&[DraggableRegion]>,
        ) {
            if !self.forward_drag_regions {
                return;
            }
            // 离屏 browser 没有 BrowserView；还没挂到窗口时也拿不到窗口（见 P0 第 3 项）
            let Some(view) = browser_view_get_for_browser(browser) else { return };
            let Some(window) = view.window() else { return };
            let regions: Vec<DraggableRegion> = regions
                .unwrap_or_default()
                .iter()
                .map(|region| {
                    let mut origin = Point { x: region.bounds.x, y: region.bounds.y };
                    view.convert_point_to_window(Some(&mut origin));
                    DraggableRegion {
                        bounds: Rect { x: origin.x, y: origin.y, ..region.bounds.clone() },
                        draggable: region.draggable,
                    }
                })
                .collect();
            window.set_draggable_regions(Some(&regions));
        }
    }
}
```
> P0 第 3 项：3 次冷启动、53 次报告里 `view.window()` 都不为空，不加「挂窗后补交」这层状态。
> 另两条实测：页面重载时 Blink 先报一次空列表，0.3–1.1 s 后才是完整列表，这段时间窗口没有拖动区；区域换算成 DIP 时
> 向内取整，1.45 倍缩放下 36 px 的条报成 35 高。

### 点 3 — runtime：macOS 红绿灯（`tauri-runtime-kbcef/src/runtime.rs`，P3）
- **修改**
  - `WindowedTopLevelWindowDelegate` 增加 `titlebar_height: Option<f32>`，`create_windowed_window_on_cef_ui` 按
    `titlebar::height(&label)` 填。
  - `with_standard_window_buttons`：无边框但登记了标题栏时也返回 1。
- **新增**
  - `titlebar_height` 回调（只在 macOS 编译）：登记了就把高度交给 CEF。
```rust
struct WindowedTopLevelWindowDelegate {
    // ...
    frameless: bool,
    titlebar_height: Option<f32>, // 新增：custom_titlebar 登记的高度
    // ...
}

fn with_standard_window_buttons(&self, _window: Option<&mut cef::Window>) -> i32 {
    // 修改：自绘标题栏的无边框窗口保留系统红绿灯（CEF：只在 macOS 生效）
    i32::from(!self.frameless || self.titlebar_height.is_some())
}

/// 新增：CEF 把红绿灯放在标题栏一半高度处，这里给出自绘标题栏的高度，按钮就垂直居中在里面。
#[cfg(target_os = "macos")]
fn titlebar_height(&self, _window: Option<&mut cef::Window>, height: Option<&mut f32>) -> i32 {
    match (self.titlebar_height, height) {
        (Some(value), Some(out)) => {
            *out = value;
            1
        }
        _ => 0,
    }
}
```
> 红绿灯的水平位置 CEF 不给调（Tauri 的 `traffic_light_position` 在本 runtime 里仍是空操作），前端按系统位置留空。

### 点 4 — CEF 补丁 13：Linux 无边框窗口改自定义帧（`third-patches/cef/13-linux-frameless-custom-frame.patch`，P1）
- **新增**
  - 在 `CefWindowView::CreateWidget` 的 `widget->Init(...)` 之后，Linux 上的顶层无边框窗口把帧类型改成自定义并通知
    widget。`FrameTypeChanged()` 让平台窗口 `SetUseNativeFrame(false)`：Wayland 请求 client-side 装饰，X11 等同
    CEF 原有的 `SetUseOSWindowFrame(false)`；框架视图仍由 `CreateFrameView` 按 `is_frameless_` 给
    `CaptionlessFrameView`。
    > 说明：只改帧类型、不在 `Init` 前设 `remove_standard_frame`，绕开 CEF 注释里说的缩放残影；P0 第 1 项在
    > KWin Wayland 上实测拖边缩放有无残影。
```cpp
  widget->Init(std::move(params));
  widget->AddObserver(this);

  // ...

  cef_widget->Initialized();

#if BUILDFLAG(IS_LINUX)
  // 新增（kabegame 13）：Linux 不设 remove_standard_frame（见上面 IS_WIN 分支的注释），Chromium 因此按原生帧
  // 初始化平台窗口，Wayland 上会向混成器请求服务端装饰，KWin 在无边框窗口外面再画一层标题栏。
  // 改成自定义帧：Wayland 请求 client-side 装饰，X11 与下面的 SetUseOSWindowFrame(false) 等价。
  if (is_frameless_ && !has_native_parent) {
    widget->set_frame_type(views::Widget::FrameType::kForceCustom);
    widget->FrameTypeChanged();
  }
#endif

#if BUILDFLAG(IS_LINUX)
#if BUILDFLAG(SUPPORTS_OZONE_X11)
  // 原有：X11 分支（不改）
```
- **修改**
  - `third-patches/cef/README.md` 的补丁表加 13；按 README 里的既有流程重编（`deno task build:chromium`），
    dev 要完全重启才换上新的 `libcef.so`。
    > 说明：上面 X11 分支在 Wayland 会话里也会执行（编译期开关，没有运行时判断），是 CEF 现有行为，本补丁不动。

### 点 5 — 主程序：主窗口无边框（`src-tauri/kabegame/src/startup.rs`）
- **新增**
  - 常量 `MAIN_TITLEBAR_HEIGHT`，与前端 `utils/windowFrame.ts` 的 `TITLEBAR_HEIGHT` 成对。
- **修改**
  - 主窗口在已做的平台上 `decorations(false)` 并登记 `custom_titlebar("main", …)`。P1 只开 Linux，P2 加 Windows，
    P3 加 macOS；三期都做完后去掉 `cfg`。
```rust
/// 新增：主窗口自绘标题栏的高度（DIP）。与前端 `utils/windowFrame.ts` 的 `TITLEBAR_HEIGHT` 一致。
const MAIN_TITLEBAR_HEIGHT: f32 = 36.0;

// 建窗前（与 allow_app_local_resources / disable_wheel_zoom 放在一起）
#[cfg(target_os = "linux")] // P2 加 windows，P3 加 macos
tauri_runtime_kbcef::custom_titlebar("main", MAIN_TITLEBAR_HEIGHT); // 新增

let builder =
    WebviewWindowBuilder::new(app_handle, "main", WebviewUrl::App("index.html".into()))
        // ...
        .resizable(true)
        .fullscreen(false)
        .visible(true)
        // ...
        ;

#[cfg(target_os = "linux")] // 新增；P2 加 windows，P3 加 macos
let builder = builder.decorations(false);
```
`on_document_title_changed` 保留：任务栏、Alt+Tab、托盘提示仍读窗口标题。

### 点 6 — 前端：标题栏组件与窗口状态（`apps/kabegame/src/`）
- **新增**
  - `utils/windowFrame.ts`：`TITLEBAR_HEIGHT`、`HAS_CUSTOM_TITLEBAR`（主窗口 + 已做的平台）、`applyTitlebarVars()`
    （有标题栏时给 `<html>` 写 `--kb-titlebar-h`）。
  - `composables/useWindowFrameState.ts`：最大化 / 全屏 / 激活态。`onResized` 时重读
    `isMaximized()` / `isFullscreen()`（同一时刻只有一个读取在途，拖边缩放时不堆积），`onFocusChanged` 改激活态。
  - `components/window/WindowTitleBar.vue`：一行标题栏。只依赖 Tauri 窗口 API 与 `i18n.global.t`，不用 pinia store，
    启动页也能挂。
  - `uno.config.ts`：规则 `app-drag` / `app-no-drag`（`-webkit-app-region` 与 `app-region` 都写），快捷方式
    `inset-app`（见点 8）。
```ts
// utils/windowFrame.ts（新增）
import { IS_LINUX } from "@/env";
import { WINDOW_KIND } from "@/windowKind";

/** 主窗口自绘标题栏的高度（px）。与 Rust `startup.rs` 的 `MAIN_TITLEBAR_HEIGHT` 一致。 */
export const TITLEBAR_HEIGHT = 36;

/** 主窗口在这些平台上是无边框的（Rust 侧同一组 cfg）。P2 加 IS_WINDOWS，P3 加 IS_MACOS。 */
export const HAS_CUSTOM_TITLEBAR = WINDOW_KIND === "main" && IS_LINUX;

/**
 * 浮层与布局都读 `--kb-titlebar-h`，没有标题栏时不写（取默认 0）。
 * 挂载启动页前调一次；主界面里跟着全屏状态重设（全屏不画标题栏）。
 */
export function applyTitlebarVars(fullscreen = false): void {
  if (!HAS_CUSTOM_TITLEBAR) return;
  document.documentElement.style.setProperty("--kb-titlebar-h", fullscreen ? "0px" : `${TITLEBAR_HEIGHT}px`);
}
```
```vue
<!-- components/window/WindowTitleBar.vue（新增） -->
<template>
  <!-- 整行是拖动区；按钮组声明 no-drag（app-region 会继承，按钮组必须显式写）。
       层级高于所有浮层（见点 8）。
       pointer-events-auto：Reka 的模态层打开时给 <body> 设 pointer-events: none，层外的元素要自己写 auto 才点得到。
       data-kb-persistent：点它不算「点了层外面」（layer.ts 的 keepOpenOnToast），点窗口按钮时不关对话框 -->
  <header
    data-kb-persistent
    class="window-titlebar app-drag pointer-events-auto relative z-[2000000000] flex h-[var(--kb-titlebar-h)] flex-none select-none items-center"
    :class="{ 'is-inactive': !frame.focused }"
  >
    <!-- macOS：CEF 把红绿灯摆在这里，留出位置（VSCode 留 70 px，P0 第 6 项按实际位置定） -->
    <div v-if="IS_MACOS" class="w-[70px] flex-none" />
    <div class="min-w-0 flex-1 truncate px-3 text-center text-[12.5px] text-kb-fg-muted">{{ title }}</div>
    <div v-if="!IS_MACOS" class="app-no-drag flex h-full flex-none">
      <button type="button" class="titlebar-btn" :title="t('window.minimize')" @click="win.minimize()">
        <Minus />
      </button>
      <button type="button" class="titlebar-btn" :title="t(frame.maximized ? 'window.restore' : 'window.maximize')"
        @click="win.toggleMaximize()">
        <Copy v-if="frame.maximized" />
        <Square v-else />
      </button>
      <!-- 关闭走 CloseRequested，与原系统关闭按钮同一条路（隐藏到托盘） -->
      <button type="button" class="titlebar-btn titlebar-btn-close" :title="t('window.close')" @click="win.close()">
        <X />
      </button>
    </div>
  </header>
</template>
```
按钮样式 Windows 与 Linux 共用一套，照 VSCode 自绘按钮（`window.controlsStyle: custom` 那条路，
`titlebarpart.css`）：每个 46 px 宽、占满标题栏高度、图标 16 px；悬停底色深色主题 `rgba(255,255,255,0.1)`、浅色
`rgba(0,0,0,0.1)`；关闭悬停 `rgba(232,17,35,0.9)` 底白字。窗口失去焦点时标题栏内容 `opacity: 0.6`（同 VSCode
的 `.inactive`）。按钮固定在右侧，不读桌面的按钮布局（见「不做」）。文案键放 `window.*`，各语言补齐。

> P0 实测（H7）：顶部条只提层级点不到按钮，加了 `pointer-events: auto` 才点得到；点得到之后，点一下对话框就被关掉
> （Reka 把它当成点了层外面）。`data-kb-persistent` 是看板娘已经在用的排除标记，P1 验证它对 Dialog / AlertDialog /
> Sheet / 预览 / 下拉菜单都生效。

### 点 7 — 前端：主界面布局与启动页（`App.vue`、`views/InitScreen.vue`、`composables/useWindowTitle.ts`、入口）
- **修改**
  - 入口在挂载启动页之前调 `applyTitlebarVars()`（启动页与主界面共用 `<html>` 上的变量）。
  - `App.vue`：`.app-container` 改为纵向 flex；有标题栏时第一行是 `WindowTitleBar`，原来的侧栏 + 主内容包进新的
    `.app-body`（横向 flex、`flex: 1`、`min-height: 0`）。紧凑布局不变（桌面不会进紧凑）。背景层仍铺满整个窗口，
    标题栏背景透明 + 与侧栏同一套玻璃效果，应用背景开着时连成一片。
  - `useWindowTitle.ts`：除写 `document.title` 外另导出只读的 `windowTitle`，标题栏显示它（含预览图名，同系统标题）。
  - `InitScreen.vue`：有标题栏时顶部挂 `WindowTitleBar`（标题固定 `Kabegame`），启动失败的错误态也能关窗。
  - 全屏时标题栏整行不画、`--kb-titlebar-h` 置 0：全屏没有窗口框，CEF 的框架视图在全屏时对拖动区也答
    `HTCLIENT`，标题栏既拖不动也没必要（VSCode 全屏时同样收起窗口按钮）。`applyTitlebarVars()` 改为接收全屏状态，
    App 里跟着 `frame.fullscreen` 重设；启动页不管全屏。
  - Linux：窗口没有系统边框也没有阴影（P0：补丁 13 之后 KWin 的阴影一并消失），未最大化、未全屏时 `.app-container` 加 1 px `--kb-line` 边线，最大化 /
    全屏去掉。（VSCode 只在主题给了 `window.activeBorder` 时画、Windows 上不画；我们在 Linux 上默认画，因为没有
    阴影时浅色界面贴着别的窗口分不出边。）
```vue
<!-- App.vue（修改） -->
<div class="app-container" :class="{ …, 'has-window-border': showWindowBorder }">
  <div v-if="bgVisible && bgImage" class="app-background-layer fixed inset-0 …">…</div>
  <FileDropOverlay ref="fileDropOverlayRef" />
  <WindowTitleBar v-if="HAS_CUSTOM_TITLEBAR && !frame.fullscreen" :title="windowTitle" />  <!-- 新增 -->
  <div class="app-body">                                                  <!-- 新增：原侧栏 + 主内容 -->
    <aside v-if="!uiStore.isCompact" class="app-sidebar">…</aside>
    <main class="app-main">…</main>
  </div>
  <nav v-if="uiStore.isCompact" class="app-bottom-tabs …">…</nav>
</div>
```
```ts
// App.vue <script setup>（新增）
const frame = useWindowFrameState();
// 全屏不画标题栏，浮层的让位跟着归零
watch(() => frame.fullscreen, (fullscreen) => applyTitlebarVars(fullscreen));
// Linux 无边框窗口没有系统边线：未最大化、未全屏时自己画 1 px
const showWindowBorder = computed(() => HAS_CUSTOM_TITLEBAR && IS_LINUX && !frame.maximized && !frame.fullscreen);
```
> 启动与重载的头 0.3–1.1 s 没有拖动区（Blink 先报一次空列表，P0 实测），这段时间只能用 `Meta`+拖动；启动页挂了
> 标题栏之后，这个空档只剩页面还没出来的那一小段，不另做处理。

### 点 8 — 前端：浮层让出标题栏（`components/ui/*`、`components/common/ImagePreviewDialog.vue`、`FileDropOverlay.vue`）
- **新增**
  - UnoCSS 快捷方式 `inset-app` = `inset-x-0 bottom-0 top-[var(--kb-titlebar-h,0px)]`。
- **修改**
  - 铺满视口的浮层把 `fixed inset-0` 换成 `fixed inset-app`：`Dialog` / `AlertDialog` / `MessageBoxHost` / `Sheet` /
    `Lightbox` 的遮罩与内容、`ImagePreviewDialog` 的遮罩 / 内容 / 全屏态（样式里的两处 `position: fixed`）、
    `FileDropOverlay`。居中内容（`inset-0 m-auto`）换成 `inset-app m-auto` 后就在标题栏下方的区域里居中。
  - 用到 `100vh` 的高度上限（如 `Dialog` 的 `calc(100vh-32px)`）一并减去 `var(--kb-titlebar-h,0px)`。
  - 基于 Reka popper 的内容组件（`DropdownMenuContent`、`MenuSub`、`Select`、`Combobox`、`Autocomplete`、
    `PopoverContent`、`Tooltip`、`ContextMenu` 等）的碰撞边距顶边加标题栏高度，靠上的菜单翻转时不钻到标题栏下面。
  - `Toaster` 的顶部偏移加标题栏高度。
  - Android 专用的 `ActionSheet` / `AndroidDrawer` 不改（变量在那里恒为 0）。
```vue
<!-- components/ui/Dialog.vue（修改） -->
<DialogOverlay class="fixed inset-app bg-[var(--kb-overlay)] …" />   <!-- 修改：inset-0 → inset-app -->
<DialogContent
  class="fixed inset-app m-auto … max-h-[min(85vh,calc(100vh-var(--kb-titlebar-h,0px)-32px))] …"
/>  <!-- 修改：避开标题栏 -->
```
  - 模态期间标题栏不变暗、不叠色：它在应用之外，系统标题栏也不随应用里的对话框变暗。

> 说明：标题栏不参与 `layer.ts` 的取号，固定用一个高于计数器可达范围的层级；看板娘等常驻浮层不受影响（不在顶部）。

> 已知并接受（P0 的 H7 (4)）：下拉菜单开着时拖标题栏，菜单不会关。拖动区里按下鼠标页面收不到事件，Reka 无从知道；
> 这与系统标题栏的习惯不同，不处理。

### 点 9 — Windows（P2）：P0 实测后定
- **修改**
  - `startup.rs` / `windowFrame.ts` 的平台条件加 Windows；按钮样式按点 6。
- **待定**（P0 第 5 项的结论决定选哪条）
  - 无边框后若没有 DWM 阴影 / Win11 圆角：先试 runtime 在 `apply_windows_native_window_options` 里对 HWND 调
    `DwmExtendFrameIntoClientArea`（1 px 边距）与 `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`；若 Chromium 在激活、
    DWM 合成变化时把边距改回去（`HWNDMessageHandler::UpdateDwmFrame`），改走 CEF 补丁：无边框窗口保留原生帧、
    客户区内缩为 0（Chromium 自己的浏览器窗口与 Electron 的 `titleBarStyle: hidden` 都是这个做法）。
  - 主窗口在 Win11 上的 `Effect::Sidebar` / `Acrylic` 在无边框下是否照常生效；不生效时与阴影一起处理。
  - 最大化时内容是否溢出屏幕边缘、任务栏自动隐藏时最大化能否露出任务栏（`remove_standard_frame` 由 Chromium 处理，
    以实测为准）。

### 点 10 — 文档与回归
- **修改**
  - `src-tauri/tauri-runtime-kbcef/README.md` 加「自绘标题栏」一节：`custom_titlebar` 登记、拖动区转发与坐标换算、
    为什么不实现 `startDragging`、macOS 红绿灯、Linux 依赖 CEF 补丁 13。
  - `third-patches/cef/README.md` 加补丁 13；`cocs/README.md` 里 CEF 补丁与 runtime 的条目同步「适用场景」（窗口外面
    又套了一层系统标题栏、标题栏拖不动、按钮被浮层盖住）。
  - `cocs/ui/COMPONENT_LIBRARY.md`：`WindowTitleBar`、`app-drag` / `app-no-drag`、`inset-app` 与「铺满视口的浮层
    一律用 `inset-app`」的约定。另记「盖在模态层之上的常驻元素要带
    `data-kb-persistent` + `pointer-events: auto`」。
  - `AGENTS.md` 平台说明加一行：主窗口无边框、标题栏由前端绘制，按钮与浮层的约定见上面两份文档。
  - P1 开工先删 P0 脚手架（`grep -rn "DEBUG-titlebar-p0" src-tauri apps`，三处，见 P0_RESULTS.md「改动清单」）。
  - 每期在 `versions/latest/regression.md` 加回归、`changelog.md` 加一行。

## 标题栏与浮层的层级

定为方案 A：标题栏始终在应用之外、盖在所有浮层上面，浮层从标题栏下沿开始。点 6–8 即方案 A。

经过：最初写的就是方案 A；2026-12-05 觉得标题栏压在遮罩上面不好看，提出让遮罩盖住标题栏（方案 B，同 VSCode），
补了 P0 第 9 项来判定可行性；2026-12-06 手测 (a)–(e) 全部符合，方案 B 可行，计划一度改成方案 B；同一天在夹具上
把两种摆法都用过之后改回方案 A。

| | 方案 A：标题栏在应用之外（采用） | 方案 B：遮罩盖住标题栏，只有窗口按钮在上（可行，不采用） |
|---|---|---|
| 外观 | 遮罩不到顶，标题栏不变暗，同系统标题栏 | 遮罩铺满整窗，标题栏跟着变暗 |
| 拖动 | 能 | 能（现状 g：拖动区不看遮挡） |
| 窗口按钮 | 在标题栏里，随标题栏在上 | 从标题栏里拿出来，单独放在所有浮层之上 |
| 浮层要改什么 | 铺满视口的一律 `inset-0` → `inset-app`，`100vh` 减标题栏，popper 碰撞边距、`Toaster` 偏移加标题栏 | 遮罩不改；浮层内容声明成非拖动区；铺满视口的浮层自己补拖动条、顶部控件让位 |
| 标题栏与浮层的关系 | 互不进入对方的范围 | 叠在一起，靠拖动区的并 / 减次序分清谁能点、谁能拖 |

不采用方案 B 的理由：
- 上手体验后的判断：标题栏始终单独放在应用外面、不和遮罩打架更好。
- 方案 B 的正确性靠几条不直观的规则维持：`app-region` 会继承、并 / 减按布局树先序、铺满视口的浮层要把拖动条放在
  最后一个子元素并让出按钮宽度。以后新写一个浮层，漏掉哪条都是「某一块点不到」或「窗口拖不动」。
- 方案 A 的规则只有一条：铺满视口的浮层用 `inset-app`。

P0 里对方案 A 仍然有用的实测（详见 P0_RESULTS.md 的 H7、H9）：
- 顶部条提到浮层之上并写 `pointer-events: auto` 后，对话框、预览打开时能拖、按钮能点；点按钮会把对话框关掉
  （点 6 用 `data-kb-persistent` 排除）。
- 浮层内容即使伸进顶部条，只要标了 `no-drag` 且排在布局树里顶部条之后就能点；方案 A 下浮层都让出了顶部条，
  用不到这一条，记在这里备查。

## 分期与验证

### P0 实测
临时构建：点 2 + 主窗口 `decorations(false)`（三个平台都开）+ 页面顶部一个只有拖动区的 36 px 条，逐项记录。
第 9 项另加：一层 `fixed inset-0`、半透明、没有 `app-region` 的遮罩（层级高于顶部条，点它在控制台记一行）；顶部条
右端一个 `no-drag` 的按钮，分别放在遮罩之下与之上；一个伸进顶部条、带 `no-drag` 的浮层按钮。

| # | 平台 | 测什么 | 预期 / 结论影响 |
|---|---|---|---|
| 1 | KWin Wayland | 无边框窗口外面是否仍有 KWin 标题栏；上补丁 13 后拖边缩放有无残影 | 预期仍有（读源码推断）→ 上补丁 13；有残影则改看 `DesktopWindowTreeHostPlatform` 一侧 |
| 2 | KWin Wayland / X11 | 拖动、四边四角缩放、双击最大化、右键窗口菜单、Meta+拖动；最大化后边缘不再是缩放区 | 都应是原生行为 |
| 3 | 全平台 | 第一次 `on_draggable_regions_changed` 时 BrowserView 是否已挂到窗口 | 不是则挂窗后补交一次 |
| 4 | 全平台 | 网页壁纸预览、场景宿主等 iframe 里的 `app-region` 会不会报上来 | 预期不会（Blink 只收主 frame 的）；会则按 frame 过滤 |
| 5 | Windows 11 / 10 | DWM 阴影、圆角、亚克力、Aero Snap 与贴靠、双击最大化、右键系统菜单、最大化溢出 | 决定点 9 走哪条 |
| 6 | macOS | 点 3 之后红绿灯的位置、全屏进出、双击拖动区是否按系统设置缩放、Sidebar 效果 | 双击不生效则前端在标题栏上自己处理双击 |
| 7 | 全平台 | 对话框、看图打开时标题栏可拖可点；DevTools 打开时 | 点 8 的层级是否够 |
| 8 | GNOME Wayland（能借到就测） | 不支持 xdg-decoration，现状与改后各是什么样 | 只记录，不在本计划内修 |
| 9 | 全平台（先 Linux） | 顶部条被没有 `app-region` 的全视口遮罩盖住时：(a) 遮罩下的拖动区能否拖动、双击最大化、右键窗口菜单；(b) 在拖动区位置点遮罩，页面是否收到点击；(c) 伸进顶部条、带 `no-drag` 的浮层按钮能否点击；(d) 放在遮罩之上的 `no-drag` 按钮能否点击；(e) 放在遮罩之下的 `no-drag` 按钮，点它的位置发生什么 | 预期 (a) 能、(b) 收不到、(c) 能、(d) 能、(e) 点击落到遮罩上（现状 g 读源码的推断 + VSCode 上遮罩盖住标题栏仍能拖的实测）。(a)–(d) 都符合 → 遮罩盖住标题栏（方案 B）；否则标题栏盖在浮层上（方案 A） |

结果（2026-12-06，KDE Plasma Wayland；证据与逐条记录在 P0_RESULTS.md）：
- 第 1 项：有 KWin 标题栏（外框比客户区高约 28 px），补丁 13 之后消失；手测拖边缩放无残影，只有毫秒级的空白边缘，
  与原来带边框的窗口一致。
- 第 2 项：拖动、四边四角缩放、双击最大化、右键窗口菜单、`Meta`+拖动、最大化后的边缘、三个窗口按钮，手测全部正常。
  X11 会话未测。
- 第 3 项：第一次报告时 BrowserView 已挂窗，不需要补交。
- 第 4 项：子 frame 的 `app-region` 不上报（同进程 iframe、网页壁纸、场景宿主都试过）。
- 第 7 项：对话框、下拉菜单打开时能拖；DevTools 打开时拖动、双击、按钮照常。
- 第 9 项：(a)–(e) 全部符合，方案 B 可行；上手对比后仍定为方案 A（见「标题栏与浮层的层级」）。
- 第 5 项（Windows）：2026-12-07 随 P2 实测，见上面的状态块与 TW1–TW20；第 6 项随 P3 实测（TM1–TM13）。第 8 项仍未测。

### P1 Linux
点 1、2、4、5（Linux）、6、7、8、10。验收：KWin Wayland 与 X11 下 P0 第 2 项全过；启动页能拖能关；应用背景开 /
关两种外观；看图、预览、对话框、拖入提示都不压标题栏，它们打开时标题栏能拖、三个按钮能点且对话框不关；靠上的
菜单与提示消息不钻到标题栏下面；畅游窗口仍是系统标题栏、外部页面的 `app-region` 不起作用。

### P2 Windows（已做，2026-12-07）
点 5、6 的 Windows 部分与点 9。验收：P0 第 5 项全过（贴靠布局浮窗除外）—— 已过，另加两处修复（`WS_SYSMENU`、模态循环的泵），
见 `versions/latest/regression.md` 的 TW1–TW20。

### P3 macOS
点 3、点 5 与点 6 的 macOS 部分。验收：P0 第 6 项全过；Sidebar 效果下标题栏与侧栏连成一片。

## 不做 / 以后
- Windows 11 悬停最大化按钮弹出的贴靠布局浮窗（理由见总体设计）。
- 设置里切回系统标题栏（VSCode 的 `window.titleBarStyle`，要重启）：P1 发出去看反馈再定。
- ~~Linux 的窗口阴影与圆角~~：已做（2026-12-06，CEF 补丁 15）。Chromium 自己有这套（透明窗口、装饰内边距、输入与不透明区域），
  但只认帧视图是 `FrameViewLinux`；CEF 的无边框框架视图不是，补丁给它加了一个没有标题栏的子类。
- ~~Linux 的按钮布局跟随桌面设置（左侧 / 右侧、只有关闭等）~~：已做（2026-12-06，原生窗口按钮）。
- 畅游窗口（有原生导航栏 BrowserView）改无边框。
- 标题栏里放搜索、菜单等内容。
- 标题栏 / Alt+Tab 里显示 Chromium 图标的问题（`set_window_icon` 在 `show()` 之前调用，Wayland 上 toplevel 还没建，
  图标被丢掉）不在本计划内。

## 已否决的方案
- **`data-tauri-drag-region` / `startDragging()`**：CEF 没有开始移动窗口的接口，只能在 runtime 里按平台各写一遍
  （Win32 `WM_NCLBUTTONDOWN`、Wayland `xdg_toplevel.move`、`NSWindow.performWindowDrag`），还拿不到双击 / 右键的系统行为。
- **把按钮合进侧栏顶部和各页的页头**：macOS 红绿灯放不进 64 px 的侧栏；页头是各页自己的卡片，窗口按钮会和各页
  头部的按钮抢位置，每个页面都要适配。
- **标题栏和窗口按钮都留在普通层级**：遮罩盖住按钮，模态期间点按钮的位置落到遮罩上，窗口关不掉（拖动不受影响，
  见现状 g）。
- **遮罩盖住标题栏、只把窗口按钮提到浮层之上（方案 B，同 VSCode）**：P0 实测可行，上手对比后不采用，理由见
  「标题栏与浮层的层级」。
- **标题栏做成单独的原生视图 / 第二个 webview**：应用页的视口天然在标题栏下面，浮层一行都不用改；但标题、主题、
  语言、窗口状态都要跨 webview 同步，标题栏也没法和应用背景连成一片，runtime 的工作量大得多。
- **所有 webview 都转发拖动区**：外部网页能决定窗口哪里可拖（有边框窗口同样生效）。
