//! Runtime / RuntimeHandle / EventLoopProxy 实现。
//!
//! 这一层负责把 Tauri 的 runtime trait 映射到 tao 事件循环和 CEF 外部消息泵。
//! 所有 CEF browser 操作都应通过内部 `Message` 投递回主循环,避免跨线程直接
//! 调用 CEF UI 对象。

mod imp {
    #![allow(non_upper_case_globals)]
    use std::{
        any::Any,
        cell::{Cell, RefCell},
        collections::{BTreeMap, VecDeque},
        fmt,
        sync::{
            atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
            mpsc::{channel, Sender},
            Arc, Mutex, OnceLock,
        },
        thread::{current as current_thread, ThreadId as StdThreadId},
        time::{Duration, Instant},
    };

    use cef::{args::Args, *};
    #[cfg(target_os = "linux")]
    use gtk::glib::MainContext;
    #[cfg(target_os = "macos")]
    use tao::platform::macos::EventLoopExtMacOS;
    #[cfg(target_os = "linux")]
    use tao::platform::unix::EventLoopBuilderExtUnix;
    #[cfg(target_os = "windows")]
    use tao::platform::windows::EventLoopBuilderExtWindows;
    use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
    use tauri_runtime::window::WindowId;
    use tauri_runtime::{
        dpi::{PhysicalPosition, PhysicalSize, Position, Size},
        monitor::Monitor,
        webview::{DetachedWebview, PendingWebview, SubframeId},
        window::{
            DetachedWindow, DetachedWindowWebview, PendingWindow, RawWindow, WebviewEvent,
            WindowEvent,
        },
        DeviceEventFilter, Error, EventLoopProxy as RuntimeEventLoopProxy,
        ExitRequestedEventAction, Result, RunEvent, Runtime, RuntimeHandle, RuntimeInitArgs,
        UserEvent, WebviewEventId, WindowEventId,
    };
    use tauri_utils::Theme;

    use crate::{webview, window, Cef, CefEventLoopProxy, CefHandle};
    use crate::titlebar::FrameInsets;

    /// runtime 内部使用的 webview 标识。
    ///
    /// Tauri 的 `WindowId` 来自 `tauri-runtime`,但 webview 没有直接暴露一个
    /// 可复用的公开 id 类型,所以这里维护独立递增 id。
    pub(crate) type WebviewId = u32;

    static WINDOWED_QUIT: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    static WINDOWED_CONTEXT_INITIALIZED: AtomicBool = AtomicBool::new(false);
    /// app 层注册的「已有实例被再次拉起」处理器(Chrome ProcessSingleton relaunch),
    /// 参数为发起方(第二个实例)的完整 argv。回调发生在 CEF UI 线程(即主线程),
    /// app 侧不要在其中同步阻塞等待主循环,窗口操作应转投异步上下文。
    static ALREADY_RUNNING_RELAUNCH_HANDLER: OnceLock<Box<dyn Fn(Vec<String>) + Send + Sync>> =
        OnceLock::new();
    /// 拖拽导出解析器:把渲染进程声明的图片 id 翻成真实本地文件路径。
    ///
    /// 渲染进程发起的拖拽无法携带文件路径,而判定谁有资格导出哪个文件属于 app
    /// 策略。runtime 是通用适配层,不能依赖 `kabegame-core`,因此由 app 注入回调。
    /// 不安装 resolver 就不注入文件,同时承担功能的平台门控。
    pub type DragFileResolver =
        dyn Fn(&str, &str) -> Option<std::path::PathBuf> + Send + Sync + 'static;

    static DRAG_FILE_RESOLVER: OnceLock<Box<DragFileResolver>> = OnceLock::new();
    const CHROME_ONLY_DISABLED_FEATURES: &[&str] = &[
        "ImmersiveReadAnything",
        // 开发期 debug ingest 仍会触发 Chromium 的 Local / Private Network Access
        // 检查；CEF 窗口无授权弹窗，故保留禁用。
        "LocalNetworkAccessChecks",
        "PrivateNetworkAccessPermissionPrompt",
        "PrivateNetworkAccessRespectPreflightResults",
        "PrivateNetworkAccessSendPreflights",
        "BlockInsecurePrivateNetworkRequests",
    ];
    // 不接系统媒体集成（Windows SMTC、macOS「正在播放」、Linux MPRIS）与媒体键:
    // Chromium 只在这个特性开着时建 MediaKeysListenerManagerImpl,系统媒体控件
    // 挂在它下面。开着时壁纸里的 <audio>(场景声音、网页壁纸的音乐)会被登记成
    // 应用自己的系统媒体会话,壁纸的媒体集成又读到这个会话,脚本按「有媒体在放」
    // 暂停自己的音乐、会话变暂停后再恢复,每秒自激一次;媒体键也会被壁纸的声音抢走。
    // WPE 的 webwallpaper64.exe / wallpaperui.exe 同样带着这一项。
    const SYSTEM_MEDIA_DISABLED_FEATURES: &[&str] = &["HardwareMediaKeyHandling"];
    // Chromium 桌面默认 15s(Android 5s)无输入回执才判渲染进程卡死,之后再等 1s
    // 主线程 ping。我们的 on_render_process_unresponsive 直接 terminate + reload,
    // 15s 体感太长,改用 Android 的 5s。
    const RENDERER_HANG_WATCHER_FEATURE: &str = "RendererHangWatcher:delay/5s";

    fn windowed_quit() -> Arc<AtomicBool> {
        WINDOWED_QUIT
            .get_or_init(|| Arc::new(AtomicBool::new(false)))
            .clone()
    }

    /// Linux 下 CEF Views 窗口的 X11 WM_CLASS / Wayland app_id。
    ///
    /// CEF 只在 `WindowDelegate::get_linux_window_properties` 提供时才设置
    /// WM_CLASS;不提供则窗口完全没有该属性,桌面环境无法把窗口关联到
    /// `.desktop`(任务栏出现游离的第二条目,StartupNotify 反馈转圈到超时)。
    /// 优先取 `RuntimeInitArgs::app_id`(tauri `app.enable_gtk_app_id`),
    /// 否则退回可执行文件名,与 `.desktop` 的 `Exec`/`StartupWMClass` 对应。
    #[cfg(target_os = "linux")]
    static LINUX_WINDOW_CLASS: OnceLock<String> = OnceLock::new();

    #[cfg(target_os = "linux")]
    fn linux_window_class() -> &'static str {
        LINUX_WINDOW_CLASS.get_or_init(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .unwrap_or_default()
        })
    }

    /// 把 `features` 合并进 `--enable-features` / `--disable-features`。同名开关
    /// 重复 append 时后写的整串会覆盖先写的,所以必须读出已有值再追加;已有同名
    /// 特性(忽略 `:参数` 后缀)时保留命令行上的写法。
    fn merge_feature_switch(command_line: &CommandLine, switch_name: &str, features: &[&str]) {
        let switch = CefString::from(switch_name);
        let mut value = if command_line.has_switch(Some(&switch)) == 1 {
            CefString::from(&command_line.switch_value(Some(&switch))).to_string()
        } else {
            String::new()
        };
        fn feature_name(entry: &str) -> &str {
            entry.split(':').next().unwrap_or(entry)
        }

        for feature in features {
            if value
                .split(',')
                .any(|entry| feature_name(entry) == feature_name(feature))
            {
                continue;
            }
            if !value.is_empty() {
                value.push(',');
            }
            value.push_str(feature);
        }

        command_line
            .append_switch_with_value(Some(&switch), Some(&CefString::from(value.as_str())));
    }

    /// CDP 调试端口是否被请求——**纯 env 判断,不分配端口**。
    ///
    /// command-line hook 在每个 CEF 进程(含 renderer/GPU/utility helper)里都会跑,
    /// 那里只需要知道"要不要放行 CDP origin",不能去调
    /// [`remote_debugging_port`]：`random` 模式下那会让每个子进程各自 bind 一个空闲
    /// 端口来探号,理论上可能抢掉 browser 进程正要 bind 的那个。
    fn remote_debugging_requested() -> bool {
        match std::env::var("KABEGAME_CEF_DEBUG_PORT") {
            Ok(raw) => !matches!(raw.trim(), "" | "0" | "off" | "false"),
            Err(_) => false,
        }
    }

    static RESOLVED_REMOTE_DEBUGGING_PORT: OnceLock<Option<u16>> = OnceLock::new();

    /// 解析开发期 CDP(Chrome DevTools Protocol)远程调试端口。
    ///
    /// 取值：`random` / `auto` → 内核分配的随机空闲端口；其它按整数端口解析；
    /// `0` / `off` / `false` / 未设置 → 不启用。
    ///
    /// 端口一旦监听,本机任意进程都能完全控制该 browser(读 cookie、执行任意 JS),
    /// 因此**发布包默认不监听任何调试端口**：只有 `deno task dev` 会由
    /// ComponentPlugin 注入 `random`(见 `scripts/plugins/component-plugin.ts`),
    /// build/打包路径不注入；随机端口也比固定 9222 少一点被守株待兔的面。
    /// 需要在 dev 下关掉就显式设 `KABEGAME_CEF_DEBUG_PORT=0`。
    ///
    /// 结果 memoize 在 `OnceLock` 里：`random` 每次调用都重算会让 `CefSettings` 里
    /// 真正 bind 的端口和事后上报的端口对不上。
    ///
    /// 供 `.claude/skills/kabegame-chromium/` 驱动截图与 UI 自动化——browser 进程起来
    /// 后由 app crate 把实际端口 POST 给 vite dev server(`/__kabegame_cdp/register`),
    /// 于是 skill 只认死端口 1420 就能发现这个随机端口。
    pub fn remote_debugging_port() -> Option<u16> {
        *RESOLVED_REMOTE_DEBUGGING_PORT.get_or_init(|| {
            let raw = std::env::var("KABEGAME_CEF_DEBUG_PORT").ok()?;
            let raw = raw.trim();
            if !remote_debugging_requested() {
                return None;
            }
            if matches!(raw, "random" | "auto") {
                return pick_free_loopback_port();
            }
            match raw.parse::<u16>() {
                // 0 已被 remote_debugging_requested 挡掉,这里兜底保持同一语义。
                Ok(0) => None,
                Ok(port) => Some(port),
                Err(_) => {
                    tracing::warn!(
                        "KABEGAME_CEF_DEBUG_PORT={raw:?} is not a valid port \
                         (expected an integer, `random` or `auto`); \
                         remote debugging stays disabled"
                    );
                    None
                }
            }
        })
    }

    /// 让内核分配一个空闲回环端口,读到号后立刻释放,把号交给 CEF 去 bind。
    ///
    /// 释放与 CEF 真正 bind 之间有极小的 TOCTOU 窗口(别的进程可能抢先占上),
    /// dev-only 场景可接受；真撞上了表现为 CDP 起不来,重启 dev 换个号即可。
    fn pick_free_loopback_port() -> Option<u16> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .inspect_err(|error| {
                tracing::warn!("cannot allocate a free CDP port: {error}");
            })
            .ok()?;
        listener
            .local_addr()
            .inspect_err(|error| {
                tracing::warn!("cannot read probe socket addr: {error}");
            })
            .ok()
            .map(|addr| addr.port())
    }

    fn apply_windowed_gpu_mode(command_line: &CommandLine) {
        let mode = std::env::var("KABEGAME_CEF_GPU_MODE")
            .or_else(|_| std::env::var("CEF_WINDOWED_GPU_MODE"))
            .unwrap_or_else(|_| default_windowed_gpu_mode().to_string());

        match mode.as_str() {
            "" | "default" => {}
            "disabled" | "disable" | "off" => {
                command_line.append_switch(Some(&CefString::from("disable-gpu")));
                command_line.append_switch(Some(&CefString::from("disable-gpu-compositing")));
            }
            angle_backend => {
                command_line.append_switch_with_value(
                    Some(&CefString::from("use-angle")),
                    Some(&CefString::from(angle_backend)),
                );
                if angle_backend == "vulkan" {
                    merge_feature_switch(command_line, "enable-features", &["Vulkan"]);
                }
            }
        }
    }

    fn default_windowed_gpu_mode() -> &'static str {
        if cfg!(target_os = "linux") {
            // Linux 视频合成在 ANGLE/GL 下比 Vulkan 更稳。
            "gl"
        } else {
            "default"
        }
    }

    /// Linux 桌面后端(ozone platform)的唯一决策点。
    ///
    /// 三处必须取同一个值:`GDK_BACKEND`(GTK 侧,托盘与系统对话框走它)、CEF 命令行
    /// 的 `--ozone-platform`(Chromium 的窗口与输入)、以及被子进程继承的同一份环境。
    /// 任何一处不一致都会割裂成「窗口在 Wayland、托盘在 XWayland」这类状态,所以
    /// 不要在别处另行判断后端,一律调这里。
    ///
    /// 为什么按会话探测而不是固定 X11:XWayland 客户端往原生 Wayland 目标(Dolphin
    /// 等)**拖出**文件会被拒绝,光标显示禁止符号——拖出去的 `text/uri-list` 送不到
    /// 目标端。同一台机器上把系统 Chrome 强制 `--ozone-platform=x11` 可复现同样的
    /// 拒绝,改回原生 Wayland 立即正常。因此 Wayland 会话下必须跑原生 Wayland。
    ///
    /// `KABEGAME_OZONE_PLATFORM=x11|wayland` 可强制覆盖,用于两种后端对比排查。
    #[cfg(target_os = "linux")]
    fn linux_ozone_platform() -> &'static str {
        static PLATFORM: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
        *PLATFORM.get_or_init(|| {
            let forced = std::env::var("KABEGAME_OZONE_PLATFORM").unwrap_or_default();
            let forced = forced.trim();
            if forced.eq_ignore_ascii_case("wayland") {
                return "wayland";
            }
            if forced.eq_ignore_ascii_case("x11") {
                return "x11";
            }
            if !forced.is_empty() {
                tracing::warn!("无法识别 KABEGAME_OZONE_PLATFORM={forced:?},改为按会话探测");
            }
            // 判据取 WAYLAND_DISPLAY 而不是 XDG_SESSION_TYPE:前者直接表示「能否真的
            // 连上合成器」,后者在部分登录管理器下缺失或与实际不符,不能单独作准。
            if std::env::var("WAYLAND_DISPLAY")
                .map(|display| display.trim().is_empty())
                .unwrap_or(true)
            {
                "x11"
            } else {
                "wayland"
            }
        })
    }

    /// 是否让 Chromium 在 NVIDIA 显卡上用 VA-API 硬解视频。
    ///
    /// Linux 版 Chromium 的硬解只有 VA-API 一条路,而 NVIDIA 闭源驱动不提供 VA-API,
    /// 要靠第三方 `nvidia-vaapi-driver`(`nvidia_drv_video.so`,经 NVDEC 解码;deb 包
    /// 以 Recommends 带上)。Chromium 在 x64 上默认跳过 `nvidia-drm` 设备
    /// (crbug.com/1492880),要开实验性特性 `VaapiOnNvidiaGPUs` 才放行。
    ///
    /// 默认在 libva 能找到这个驱动时打开;没有 NVIDIA 显卡时该特性不起作用。
    /// `KABEGAME_CEF_VAAPI_NVIDIA=1|0` 可强制打开 / 关闭,用于对比排查或驱动出问题时退回软解。
    #[cfg(target_os = "linux")]
    fn linux_vaapi_on_nvidia() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            match std::env::var("KABEGAME_CEF_VAAPI_NVIDIA").as_deref().map(str::trim) {
                Ok("1") => return true,
                Ok("0") => return false,
                _ => {}
            }
            // 照 libva 的查找顺序:设了 LIBVA_DRIVERS_PATH 就只看它,否则看各发行版的缺省目录。
            let dirs: Vec<std::path::PathBuf> = match std::env::var("LIBVA_DRIVERS_PATH") {
                Ok(paths) if !paths.trim().is_empty() => {
                    paths.split(':').filter(|dir| !dir.is_empty()).map(Into::into).collect()
                }
                _ => ["/usr/lib/x86_64-linux-gnu/dri", "/usr/lib64/dri", "/usr/lib/dri"]
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            };
            dirs.iter().any(|dir| dir.join("nvidia_drv_video.so").is_file())
        })
    }

    /// CEF runtime 的主状态。
    ///
    /// 它只应在 tao 主事件循环线程上被实际驱动。`RefCell` 存储窗口/webview
    /// 表是因为 tao `run_return` 闭包在单线程内同步访问这些状态,不需要跨线程
    /// 锁；跨线程请求通过 `CefContext::send` 进入主循环。
    pub(crate) struct CefRuntime<T: UserEvent> {
        pub(crate) context: CefContext<T>,
        pub(crate) event_loop: EventLoop<Message<T>>,
        windows: Arc<CefWindows>,
        webviews: Arc<CefWebviews>,
        pub(crate) exit_code: Cell<i32>,
    }

    impl<T: UserEvent> fmt::Debug for CefRuntime<T> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("CefRuntime")
                .field("windows", &self.context.windows.0.borrow().len())
                .field("webviews", &self.context.webviews.0.borrow().len())
                .finish()
        }
    }

    /// 可克隆的 runtime 上下文。
    ///
    /// dispatcher/handle/proxy 都持有它,用 tao `EventLoopProxy` 把操作投递回
    /// runtime 主线程,并集中分配 window/webview/event listener id。
    #[derive(Clone)]
    pub(crate) struct CefContext<T: UserEvent> {
        tao_proxy: EventLoopProxy<Message<T>>,
        messages: Arc<CefMessageQueue<T>>,
        main_thread_id: StdThreadId,
        windows: Arc<CefWindows>,
        webviews: Arc<CefWebviews>,
        main_runtime: Arc<AtomicPtr<CefRuntime<T>>>,
        next_window_id: Arc<AtomicU32>,
        next_webview_id: Arc<AtomicU32>,
        next_window_event_id: Arc<AtomicU32>,
        next_webview_event_id: Arc<AtomicU32>,
        // 启动期(`new_any_thread`,event_loop 已建)枚举的显示器快照。
        // RuntimeHandle 在 setup 阶段(主循环尚未运行、`main_runtime` 仍为 null)
        // 也能据此返回 monitor —— kabegame 用它算主窗口居中坐标。
        monitors: Arc<Mutex<MonitorSnapshot>>,
    }

    #[derive(Default)]
    pub(crate) struct MonitorSnapshot {
        primary: Option<Monitor>,
        all: Vec<Monitor>,
    }

    /// 用 CEF/Chromium 的 `Display` 构造 `Monitor`。
    ///
    /// 关键:Chromium 正确处理 XWayland 下的小数缩放(`device_scale_factor` 给真实
    /// 1.4 等),而 tao/GTK 的 `MonitorHandle::scale_factor()` 在 XWayland 上会误报
    /// 整数 1.0,导致依赖 scale 的居中计算(kabegame 自己算窗口居中位置)整体偏移。
    ///
    /// CEF `bounds()` 是 DIP(逻辑像素);Tauri `Monitor` 约定 size/position 为物理
    /// 像素,故按 scale 换算回物理。
    fn monitor_from_cef_display(display: &Display) -> Monitor {
        let bounds = display.bounds();
        let work_area = display.work_area();
        let scale = f64::from(display.device_scale_factor()).max(1.0);
        let phys_i = |v: i32| (v as f64 * scale).round() as i32;
        let phys_u = |v: i32| (v.max(0) as f64 * scale).round() as u32;
        let position = PhysicalPosition::new(phys_i(bounds.x), phys_i(bounds.y));
        let size = PhysicalSize::new(phys_u(bounds.width), phys_u(bounds.height));
        let work_area_position = PhysicalPosition::new(phys_i(work_area.x), phys_i(work_area.y));
        let work_area_size = PhysicalSize::new(phys_u(work_area.width), phys_u(work_area.height));
        Monitor {
            name: None,
            position,
            size,
            work_area: tauri_runtime::dpi::PhysicalRect {
                position: work_area_position,
                size: work_area_size,
            },
            scale_factor: scale,
        }
    }

    /// 启动期从 CEF 枚举显示器快照。CEF 未就绪(返回空)时返回 `None`,调用方回退 tao。
    fn cef_monitor_snapshot() -> Option<MonitorSnapshot> {
        let primary = display_get_primary().map(|d| monitor_from_cef_display(&d));
        // `display_get_alls` uses the vector length as its output capacity. An
        // empty vector only asks CEF for the count and yields no display values.
        let mut displays = vec![None; display_get_count()];
        display_get_alls(Some(&mut displays));
        let all: Vec<Monitor> = displays
            .into_iter()
            .flatten()
            .map(|d| monitor_from_cef_display(&d))
            .collect();
        if primary.is_none() && all.is_empty() {
            return None;
        }
        Some(MonitorSnapshot {
            primary: primary.or_else(|| all.first().cloned()),
            all,
        })
    }

    fn tao_monitor_snapshot<T: UserEvent>(event_loop: &EventLoop<Message<T>>) -> MonitorSnapshot {
        MonitorSnapshot {
            primary: event_loop.primary_monitor().map(window::monitor_from_tao),
            all: event_loop
                .available_monitors()
                .map(window::monitor_from_tao)
                .collect(),
        }
    }

    impl<T: UserEvent> fmt::Debug for CefContext<T> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("CefContext").finish_non_exhaustive()
        }
    }

    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl<T: UserEvent> Send for CefContext<T> {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl<T: UserEvent> Sync for CefContext<T> {}

    impl<T: UserEvent> CefContext<T> {
        /// 向 runtime 主循环发送一条内部消息。
        ///
        /// CEF/GLib pump 轮询内部队列。调用方不应直接操作 CEF UI 对象。
        pub(crate) fn send(&self, message: Message<T>) -> Result<()> {
            match message {
                Message::UserEvent(_) | Message::RequestExit(_) => self.enqueue(message),
                message => {
                    if current_thread().id() == self.main_thread_id {
                        let runtime = self.main_runtime.load(Ordering::Acquire);
                        if !runtime.is_null() {
                            return unsafe { &*runtime }.handle_main_thread_message(message);
                        }
                        // 主循环尚未运行(`main_runtime` 为 null,如 Builder::build 阶段
                        // macOS 默认菜单经 run_on_main_thread 创建并同步等待结果):
                        // Task 只要求在主线程执行、不依赖 runtime 状态,必须内联执行,
                        // 否则入队后无人消费,调用方 recv 死锁。
                        if let Message::Task(task) = message {
                            task();
                            return Ok(());
                        }
                    }
                    self.enqueue(message)
                }
            }
        }

        fn enqueue(&self, message: Message<T>) -> Result<()> {
            self.messages.push(message);
            let _ = self.tao_proxy.send_event(Message::Wake);
            Ok(())
        }

        fn pop_message(&self) -> Option<Message<T>> {
            self.messages.pop()
        }

        /// 分配一个新的 Tauri window id。
        pub(crate) fn next_window_id(&self) -> WindowId {
            self.next_window_id.fetch_add(1, Ordering::Relaxed).into()
        }

        /// 分配一个新的内部 webview id。
        pub(crate) fn next_webview_id(&self) -> WebviewId {
            self.next_webview_id.fetch_add(1, Ordering::Relaxed)
        }

        /// 分配一个新的窗口事件监听器 id。
        pub(crate) fn next_window_event_id(&self) -> WindowEventId {
            self.next_window_event_id.fetch_add(1, Ordering::Relaxed)
        }

        /// 分配一个新的 webview 事件监听器 id。
        pub(crate) fn next_webview_event_id(&self) -> WebviewEventId {
            self.next_webview_event_id.fetch_add(1, Ordering::Relaxed)
        }
    }

    struct CefMessageQueue<T: UserEvent>(Mutex<VecDeque<Message<T>>>);

    impl<T: UserEvent> CefMessageQueue<T> {
        fn new() -> Self {
            Self(Mutex::new(VecDeque::new()))
        }

        fn push(&self, message: Message<T>) {
            self.0
                .lock()
                .expect("CEF message queue mutex poisoned")
                .push_back(message);
        }

        fn pop(&self) -> Option<Message<T>> {
            self.0
                .lock()
                .expect("CEF message queue mutex poisoned")
                .pop_front()
        }
    }

    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl<T: UserEvent> Send for CefMessageQueue<T> {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl<T: UserEvent> Sync for CefMessageQueue<T> {}

    struct CefWindows(RefCell<BTreeMap<WindowId, CefWindowState>>);
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for CefWindows {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for CefWindows {}

    struct CefWebviews(RefCell<BTreeMap<WebviewId, webview::CefWebviewState>>);
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for CefWebviews {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for CefWebviews {}

    /// runtime 内部消息。
    ///
    /// Tauri runtime trait 的大多数方法都可以被任意线程调用；这里把它们统一
    /// 表达为消息,由 tao 主循环消费后再操作窗口、webview 或回调上层 Tauri。
    pub(crate) enum Message<T: UserEvent> {
        /// Tauri 用户自定义事件。
        UserEvent(T),
        /// tao-only wakeup used after a message has been queued.
        Wake,
        /// 需要在主线程执行的一次性任务。
        Task(Box<dyn FnOnce() + Send>),
        /// 请求退出事件循环。
        RequestExit(i32),
        /// 在 CEF UI 线程创建 Views 窗口,并返回 Tauri detached window。
        CreateWindow {
            window_id: WindowId,
            pending: PendingWindow<T, Cef<T>>,
            after_window_creation: Option<Box<dyn Fn(RawWindow) + Send>>,
            tx: Sender<Result<DetachedWindow<T, Cef<T>>>>,
        },
        /// 在已存在 CEF Views 窗口上创建 BrowserView。
        CreateWebview {
            window_id: WindowId,
            webview_id: WebviewId,
            pending: PendingWebview<T, Cef<T>>,
            tx: Sender<Result<DetachedWebview<T, Cef<T>>>>,
        },
        /// 派发窗口操作或 getter。
        Window(WindowId, WindowMessage),
        /// 派发 webview 操作或 getter。
        Webview(WebviewId, WebviewMessage),
        /// windowed(CEF Views)的窗口事件回流:delegate 在 UI 线程产生,经
        /// `CefContext::enqueue` 投入队列,由主循环 `emit_mapped_window_event`
        /// 分发给该窗口的 listeners + `RunEvent::WindowEvent`。
        CefWindowEvent(WindowId, WindowEvent),
        /// webview 事件回流(如子 frame 销毁):CEF 回调在 UI 线程产生,入队后由主循环分发给该
        /// webview 的 listeners(见 [`webview_event_emitter`])。
        CefWebviewEvent(WebviewId, WebviewEvent),
        /// CEF `can_close` 首次被调用,需主循环向上层发 `CloseRequested` 裁决。
        /// 由 delegate 的 `close_requester` 投递;主循环处理后决定是否置
        /// `close_confirmed` 并再次触发 `cef_window.close()`。
        WindowCloseRequested(WindowId),
    }

    /// 类型擦除的窗口事件发射器,交给 CEF Views `WindowDelegate` 在回调里调用。
    ///
    /// 闭包内部捕获 `CefContext<T>` 与 `WindowId`,把事件 `enqueue` 成
    /// `Message::CefWindowEvent`;delegate 本身不需要泛型。
    pub(crate) type WindowEventEmitter = Arc<dyn Fn(WindowEvent) + Send + Sync>;

    /// 造一个投向 `window_id` 的窗口事件发射器。
    ///
    /// CEF 的各种回调都在 CEF UI 线程上,不能直接碰窗口 listener 列表;统一
    /// `enqueue` 成 `Message::CefWindowEvent`,由主循环串行分发。
    pub(crate) fn window_event_emitter<T: UserEvent>(
        window_id: WindowId,
        context: CefContext<T>,
    ) -> WindowEventEmitter {
        Arc::new(move |event| {
            let _ = context.enqueue(Message::CefWindowEvent(window_id, event));
        })
    }

    /// 类型擦除的 webview 事件发射器,交给 CEF 回调(如 `FrameHandler`)在 UI 线程调用。
    pub(crate) type WebviewEventEmitter = Arc<dyn Fn(WebviewEvent) + Send + Sync>;

    /// 造一个投向 `webview_id` 的 webview 事件发射器。
    ///
    /// 与 [`window_event_emitter`] 同理:CEF 回调里不能直接碰 webview 的 listener 列表(listener 可能
    /// 同步回调 runtime),统一 `enqueue` 成 `Message::CefWebviewEvent`,由主循环串行分发。
    pub(crate) fn webview_event_emitter<T: UserEvent>(
        webview_id: WebviewId,
        context: CefContext<T>,
    ) -> WebviewEventEmitter {
        Arc::new(move |event| {
            let _ = context.enqueue(Message::CefWebviewEvent(webview_id, event));
        })
    }

    impl<T: UserEvent> fmt::Debug for Message<T> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::UserEvent(event) => f.debug_tuple("UserEvent").field(event).finish(),
                Self::Wake => f.write_str("Wake"),
                Self::Task(_) => f.write_str("Task"),
                Self::RequestExit(code) => f.debug_tuple("RequestExit").field(code).finish(),
                Self::CreateWindow { window_id, .. } => {
                    f.debug_tuple("CreateWindow").field(window_id).finish()
                }
                Self::CreateWebview {
                    window_id,
                    webview_id,
                    ..
                } => f
                    .debug_tuple("CreateWebview")
                    .field(window_id)
                    .field(webview_id)
                    .finish(),
                Self::Window(id, _) => f.debug_tuple("Window").field(id).finish(),
                Self::Webview(id, _) => f.debug_tuple("Webview").field(id).finish(),
                Self::CefWindowEvent(id, _) => f.debug_tuple("CefWindowEvent").field(id).finish(),
                Self::CefWebviewEvent(id, _) => f.debug_tuple("CefWebviewEvent").field(id).finish(),
                Self::WindowCloseRequested(id) => {
                    f.debug_tuple("WindowCloseRequested").field(id).finish()
                }
            }
        }
    }

    /// 单个 CEF Views 窗口的运行期状态。
    ///
    /// 记录 Tauri label、原生窗口、窗口事件监听器以及挂载到该窗口上的 CEF
    /// webview id。
    pub(crate) struct CefWindowState {
        pub(crate) label: String,
        pub(crate) kind: CefWindowKind,
        pub(crate) listeners: window::WindowListeners,
        pub(crate) webviews: Vec<WebviewId>,
    }

    pub(crate) enum CefWindowKind {
        Windowed(WindowedWindowState),
        /// 离屏窗口（`offscreen.rs`）：没有原生窗口，只有一个 windowless browser。
        Offscreen(OffscreenWindowState),
    }

    /// 离屏窗口的运行期状态。窗口操作映射到 browser host：显示 / 隐藏 → `WasHidden`，改尺寸 → `WasResized`，
    /// 关闭 / 销毁 → `CloseBrowser`（不经 `CloseRequested`）；browser 关掉后由 `on_before_close` 上报 `Destroyed`。
    pub(crate) struct OffscreenWindowState {
        browser: webview::OffscreenBrowser,
        title: String,
        visible: bool,
        /// browser 已经关掉（`on_before_close` 置位）；退出时等它。
        closed: Arc<AtomicBool>,
    }

    pub(crate) struct WindowedWindowState {
        shared: Arc<Mutex<WindowedWindowShared>>,
        size_constraints: Arc<Mutex<CefWindowSizeConstraints>>,
        title: String,
        size: PhysicalSize<u32>,
        position: Option<PhysicalPosition<i32>>,
        resizable: bool,
        maximizable: bool,
        minimizable: bool,
        closable: bool,
        decorated: bool,
        visible: bool,
        fullscreen: bool,
        maximized: bool,
        minimized: bool,
        focused: bool,
        always_on_top: bool,
        #[cfg(target_os = "windows")]
        native_options: WindowsNativeWindowOptions,
    }

    impl WindowedWindowState {
        /// 在 CEF UI 线程上,用活的 CEF Views `Window` 执行闭包(窗口已创建时)。
        ///
        /// windowed getter 借此直接查询真实窗口状态(尺寸/位置/最大化/全屏/DPI…),
        /// 而非读可能过期的缓存;窗口尚未创建或不可用时返回 `None`,调用方回退到缓存。
        ///
        /// 仅应在窗口消息循环(= CEF UI 线程)上调用 —— 与 `apply_windowed_window_set`
        /// 一致;CEF Views API 要求在 UI 线程访问。
        fn with_cef_window<R>(&self, f: impl FnOnce(&cef::Window) -> R) -> Option<R> {
            let shared = self.shared.lock().ok()?;
            shared.window.as_ref().map(|w| f(&w.inner))
        }
    }

    struct WindowedWindowShared {
        window: Option<CefWindow>,
        browser_view: Option<webview::CefBrowserView>,
        browser_view_attached: bool,
        chrome_view: Option<webview::CefBrowserView>,
        chrome_view_attached: bool,
        quit: Arc<AtomicBool>,
        /// `can_close` 已向主循环发出 `CloseRequested` 请求,正等待裁决。
        close_requested: bool,
        /// 上层未拦截,已确认允许销毁,`can_close` 下次调用直接放行。
        close_confirmed: bool,
        /// macOS:隐藏请求到达时窗口在原生全屏里,已先发起退出全屏,等过渡完成再隐藏
        /// (见 `apply_windowed_window_set` 的 `Hide` 与 `on_window_fullscreen_transition`)。
        #[cfg(target_os = "macos")]
        hide_after_fullscreen_exit: bool,
    }

    /// CEF Views 窗口的内容区尺寸约束。
    ///
    /// Tauri/tao 用 `PixelUnit` 保留调用方传入的是物理像素还是逻辑像素；CEF
    /// delegate 则必须返回 DIP。约束与当前 display scale 放在同一把锁里，既让
    /// 创建期 delegate 能读取，也让运行时 setter 和跨屏缩放更新同一份状态。
    #[derive(Debug)]
    struct CefWindowSizeConstraints {
        inner: tao::window::WindowSizeConstraints,
        scale_factor: f64,
    }

    impl CefWindowSizeConstraints {
        fn new(inner: tao::window::WindowSizeConstraints, scale_factor: f64) -> Self {
            Self {
                inner,
                scale_factor: scale_factor.max(1.0),
            }
        }

        fn minimum_size(&self) -> cef::Size {
            cef_constraint_size(
                self.inner.min_width,
                self.inner.min_height,
                self.scale_factor,
                1,
            )
        }

        fn maximum_size(&self) -> cef::Size {
            // `CefSize::IsEmpty()` 在任一轴为 0 时都会把整组约束视为空。
            // 单轴最大值因此不能给未约束轴返回 0；用一个不会在加窗口边框时
            // 溢出的巨大 DIP 值表达“该轴实际上不设上限”。
            cef_constraint_size(
                self.inner.max_width,
                self.inner.max_height,
                self.scale_factor,
                i32::MAX / 4,
            )
        }
    }

    fn cef_constraint_size(
        width: Option<tao::dpi::PixelUnit>,
        height: Option<tao::dpi::PixelUnit>,
        scale_factor: f64,
        unconstrained_axis: i32,
    ) -> cef::Size {
        if width.is_none() && height.is_none() {
            return cef::Size::default();
        }

        let to_dip = |unit: tao::dpi::PixelUnit| {
            let value: f64 = unit.to_logical::<f64>(scale_factor.max(1.0)).0;
            value.round().clamp(1.0, i32::MAX as f64) as i32
        };
        cef::Size {
            width: width.map(to_dip).unwrap_or(unconstrained_axis),
            height: height.map(to_dip).unwrap_or(unconstrained_axis),
        }
    }

    pub(crate) struct CefWindow {
        inner: cef::Window,
    }

    #[cfg(target_os = "windows")]
    #[derive(Clone, Copy, Debug)]
    struct WindowsNativeWindowOptions {
        owner_hwnd: Option<isize>,
        parent_hwnd: Option<isize>,
        drag_and_drop: bool,
        shadow: Option<bool>,
    }

    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for CefWindow {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for CefWindow {}

    /// 允许 GTK window 跨内部 mpsc 返回的 wrapper。
    ///
    /// GTK 类型本身不是 `Send`,但这里的通道只用于主循环同步回复 dispatcher
    /// getter,使用方式与 `tauri-runtime-wry` 的 wrapper 相同。
    #[cfg(target_os = "linux")]
    pub(crate) struct GtkWindow(pub gtk::ApplicationWindow);
    #[cfg(target_os = "linux")]
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for GtkWindow {}

    /// 允许 GTK box 跨内部 mpsc 返回的 wrapper。
    #[cfg(target_os = "linux")]
    pub(crate) struct GtkBox(pub gtk::Box);
    #[cfg(target_os = "linux")]
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for GtkBox {}

    /// 允许 raw window handle 跨内部 mpsc 返回的 wrapper。
    pub(crate) struct SendRawWindowHandle(pub raw_window_handle::RawWindowHandle);
    unsafe impl Send for SendRawWindowHandle {}

    /// 窗口层消息。
    ///
    /// getter 使用 `Any` 装箱返回,由 dispatcher 按请求类型 downcast；setter 则
    /// 通过 `WindowSet` 聚合,避免为每个窗口操作定义一条顶层消息。
    pub(crate) enum WindowMessage {
        AddEventListener(WindowEventId, Box<dyn Fn(&WindowEvent) + Send>),
        Get(WindowGetterKind, Sender<Result<Box<dyn Any + Send>>>),
        MonitorFromPoint(Sender<Option<tao::monitor::MonitorHandle>>, f64, f64),
        SetFullscreenOnMonitor(PhysicalPosition<f64>),
        Set(WindowSet),
        Center,
        RequestUserAttention(Option<tao::window::UserAttentionType>),
    }

    /// 类型化窗口 getter 请求。
    ///
    /// `R` 只存在于编译期,帮助调用点表达期望返回类型；运行期实际发送的是
    /// `WindowGetterKind`,响应通过 `Any` downcast 回 `R`。
    pub(crate) struct WindowGetter<R> {
        pub(crate) kind: WindowGetterKind,
        _marker: std::marker::PhantomData<R>,
    }

    /// 窗口 getter 的运行期种类。
    #[derive(Clone, Copy)]
    pub(crate) enum WindowGetterKind {
        ScaleFactor,
        InnerPosition,
        OuterPosition,
        InnerSize,
        OuterSize,
        IsFullscreen,
        IsMinimized,
        IsMaximized,
        IsFocused,
        IsDecorated,
        IsResizable,
        IsMaximizable,
        IsMinimizable,
        IsClosable,
        IsVisible,
        IsEnabled,
        IsAlwaysOnTop,
        Title,
        CurrentMonitor,
        PrimaryMonitor,
        AvailableMonitors,
        #[cfg(target_os = "linux")]
        GtkWindow,
        #[cfg(target_os = "linux")]
        GtkBox,
        RawWindowHandle,
        Theme,
    }

    impl WindowGetter<f64> {
        pub(crate) const ScaleFactor: Self = Self::from_kind(WindowGetterKind::ScaleFactor);
    }

    /// 窗口 setter/命令的聚合枚举。
    ///
    /// 这些操作最终在主线程由 `apply_window_set` 映射到 tao window API。
    pub(crate) enum WindowSet {
        Resizable(bool),
        Enabled(bool),
        Maximizable(bool),
        Minimizable(bool),
        Closable(bool),
        Title(String),
        Maximize,
        Unmaximize,
        Minimize,
        Unminimize,
        Show,
        Hide,
        Close,
        Destroy,
        Decorations(bool),
        AlwaysOnBottom(bool),
        AlwaysOnTop(bool),
        VisibleOnAllWorkspaces(bool),
        ContentProtected(bool),
        Size(Size),
        MinSize(Option<Size>),
        MaxSize(Option<Size>),
        SizeConstraints(tauri_runtime::window::WindowSizeConstraints),
        Position(Position),
        Fullscreen(bool),
        Focus,
        Focusable(bool),
        /// 原始 RGBA 图标（宽、高）。窗口是 CEF Views 窗口，tao 的图标类型用不上。
        Icon(Vec<u8>, u32, u32),
        SkipTaskbar(bool),
        CursorGrab(bool),
        CursorVisible(bool),
        CursorIcon(tao::window::CursorIcon),
        CursorPosition(Position),
        IgnoreCursorEvents(bool),
        StartDragging,
        StartResizeDragging(tao::window::ResizeDirection),
        Theme(Option<Theme>),
        /// 任务栏进度 / 角标（Windows 这个窗口的任务栏按钮、macOS 的 Dock 图标）。要事件循环目标，
        /// 在 `handle_window_message` 里处理，见 [`apply_taskbar`]。
        Taskbar(crate::taskbar::TaskbarUpdate),
    }

    /// webview 层消息。
    ///
    /// Phase 3 起实现启动渲染所需的导航、脚本执行、尺寸和可见性控制；
    /// IPC、devtools、download handler 与 cookie bridge 按后续阶段补齐。
    pub(crate) enum WebviewMessage {
        AddEventListener(
            WebviewEventId,
            Box<dyn Fn(&tauri_runtime::window::WebviewEvent) + Send>,
        ),
        Get(WebviewGetterKind, Sender<Result<Box<dyn Any + Send>>>),
        WithWebview(Box<dyn FnOnce(Box<dyn Any>) + Send>),
        OpenDevTools,
        CloseDevTools,
        Navigate(String),
        Reload,
        Close,
        SetSize(Size),
        SetFocus,
        SetVisible(bool),
        Eval(String),
        /// 在指定子 frame 里执行脚本;frame 已不存在时静默丢弃。
        EvalInSubframe(SubframeId, String),
        SetAutoResize(bool),
        SetZoom(f64),
    }

    /// 类型化 webview getter 请求。
    pub(crate) struct WebviewGetter<R> {
        pub(crate) kind: WebviewGetterKind,
        _marker: std::marker::PhantomData<R>,
    }

    impl<R> WebviewGetter<R> {
        pub(crate) const fn from_kind(kind: WebviewGetterKind) -> Self {
            Self {
                kind,
                _marker: std::marker::PhantomData,
            }
        }
    }

    /// webview getter 的运行期种类。
    #[derive(Clone, Copy)]
    pub(crate) enum WebviewGetterKind {
        Url,
        Size,
        DevToolsOpen,
    }

    thread_local! {
        /// CEF app prepared by the executable's earliest subprocess-dispatch call.
        ///
        /// Keeping this thread-local preserves the exact app instance passed to
        /// `cef_execute_process` so runtime initialization does not dispatch the
        /// browser process a second time. Both operations happen on the UI thread.
        static PREPARED_CEF_APP: RefCell<Option<cef::App>> = const { RefCell::new(None) };
        static CEF_INITIALIZED: Cell<bool> = const { Cell::new(false) };
    }

    type CefUiTaskCallback = Box<dyn FnOnce() + Send>;

    wrap_task! {
        struct CefUiTask {
            task: Arc<Mutex<Option<CefUiTaskCallback>>>,
        }

        impl Task {
            fn execute(&self) {
                let Some(task) = self
                    .task
                    .lock()
                    .expect("CEF UI task mutex poisoned")
                    .take()
                else {
                    return;
                };
                task();
            }
        }
    }

    /// 注册「已有实例被第二个实例拉起」的处理器。
    ///
    /// 命中场景:另一个进程对同一 CEF profile 调 `cef_initialize`,Chrome
    /// ProcessSingleton 把那次启动的命令行转交给本进程。未注册时 runtime 仅拦截
    /// Chrome 默认行为(在本进程弹一个浏览器窗口);注册后可把这次拉起转成应用
    /// 语义(显示主窗口、处理 `.kgpg` 参数等)。重复注册只有首次生效。
    pub fn set_already_running_app_relaunch_handler(
        handler: impl Fn(Vec<String>) + Send + Sync + 'static,
    ) {
        let _ = ALREADY_RUNNING_RELAUNCH_HANDLER.set(Box::new(handler));
    }

    /// 注册拖拽导出解析器。
    ///
    /// 参数为 `(webview_label, image_id)`,`None` 表示维持原拖拽数据不变。
    /// 重复注册时仅首次生效。
    pub fn set_drag_file_resolver(
        resolver: impl Fn(&str, &str) -> Option<std::path::PathBuf> + Send + Sync + 'static,
    ) {
        let _ = DRAG_FILE_RESOLVER.set(Box::new(resolver));
    }

    pub(crate) fn drag_file_resolver() -> Option<&'static Box<DragFileResolver>> {
        DRAG_FILE_RESOLVER.get()
    }

    /// 在 Tauri 启动前初始化 CEF browser 主进程。
    pub fn dispatch_cef_subprocess() {
        // 必须在 CEF 解析进程环境、拉起任何子进程之前定下后端;GDK_BACKEND 要和
        // on_before_command_line_processing 追加的 --ozone-platform 取同一个值。
        #[cfg(target_os = "linux")]
        unsafe {
            std::env::set_var("GDK_BACKEND", linux_ozone_platform());
        }
        #[cfg(target_os = "macos")]
        {
            // dyld loads the directly linked CEF framework at process startup,
            // so CefAppProtocol setup has no runtime loader ordering constraint.
            crate::app_mac::init_cef_app_mac();
        }
        tracing::debug!("browser initialization (CEF Views/windowed)");
        let mut app = create_cef_app();
        initialize_cef(&mut app).expect("failed to initialize CEF before Tauri startup");
        PREPARED_CEF_APP.with(|prepared| prepared.replace(Some(app)));
        CEF_INITIALIZED.with(|initialized| initialized.set(true));
    }

    wrap_app! {
        struct CefRuntimeApp {
            windowed_quit: Arc<AtomicBool>,
            // CEF 每次派发回调都会重新调 GetRenderProcessHandler/GetBrowserProcessHandler;
            // handler 必须建一次、每次返回同一实例的 clone,否则 on_browser_created 存进
            // 实例 A 的初始化脚本会在 on_context_created 的新实例 B 上丢失(注入静默失效)。
            render_process_handler: RenderProcessHandler,
            browser_process_handler: BrowserProcessHandler,
        }
        impl App {
            fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
                let Some(registrar) = registrar else { return };
                let web_resource_options = (SchemeOptions::STANDARD.get_raw()
                    | SchemeOptions::SECURE.get_raw()
                    | SchemeOptions::CORS_ENABLED.get_raw()
                    | SchemeOptions::FETCH_ENABLED.get_raw()) as i32;
                for scheme in ["tauri"] {
                    registrar.add_custom_scheme(Some(&CefString::from(scheme)), web_resource_options);
                }

                // Tauri IPC is injected into third-party pages such as surf sessions.
                // Strict site CSP can block `fetch(ipc://...)` before it reaches the runtime,
                // so only the internal IPC schemes bypass CSP.
                let ipc_options = (web_resource_options
                    | SchemeOptions::CSP_BYPASSING.get_raw() as i32) as i32;
                for scheme in ["ipc", "cef-ipc"] {
                    registrar.add_custom_scheme(Some(&CefString::from(scheme)), ipc_options);
                }
            }

            fn on_before_command_line_processing(
                &self,
                _process_type: Option<&CefString>,
                command_line: Option<&mut CommandLine>,
            ) {
                let Some(cl) = command_line else { return };
                // 命令行已显式给了 --ozone-platform 时不覆盖,便于临时对比两种后端。
                #[cfg(target_os = "linux")]
                if cl.has_switch(Some(&CefString::from("ozone-platform"))) == 0 {
                    cl.append_switch_with_value(
                        Some(&CefString::from("ozone-platform")),
                        Some(&CefString::from(linux_ozone_platform())),
                    );
                }
                cl.append_switch(Some(&CefString::from("no-sandbox")));
                #[cfg(target_os = "macos")]
                cl.append_switch(Some(&CefString::from("use-mock-keychain")));
                // 壁纸窗口 setIgnoresMouseEvents,永远不会有用户手势;Chromium 默认
                // autoplay 策略下,无手势页面只允许静音自动播放,靠静音获准播放的
                // 视频一旦被取消静音(壁纸音量默认 >0)会被立即暂停,表现为视频
                // 壁纸停在第 0 帧。放开手势要求,允许壁纸窗口带声自动播放。
                cl.append_switch_with_value(
                    Some(&CefString::from("autoplay-policy")),
                    Some(&CefString::from("no-user-gesture-required")),
                );
                // Chromium 111+ 要求 CDP WebSocket 握手带白名单 origin;Playwright /
                // puppeteer 的 connectOverCDP 会带 origin 头,不放行会被 403。
                // 仅在调试端口确实开启时追加。用纯 env 判断而不是解析端口——见
                // remote_debugging_requested 的注释(子进程别去抢随机端口号)。
                if remote_debugging_requested() {
                    cl.append_switch_with_value(
                        Some(&CefString::from("remote-allow-origins")),
                        Some(&CefString::from("*")),
                    );
                }
                apply_windowed_gpu_mode(cl);
                // CEF WebContents are not Chrome browser tabs. Some Chrome UI
                // features assume tabs::TabInterface exists and crash on SPA
                // soft navigations when variations enable them.
                merge_feature_switch(cl, "disable-features", CHROME_ONLY_DISABLED_FEATURES);
                merge_feature_switch(cl, "disable-features", SYSTEM_MEDIA_DISABLED_FEATURES);
                merge_feature_switch(cl, "enable-features", &[RENDERER_HANG_WATCHER_FEATURE]);
                #[cfg(target_os = "linux")]
                {
                    // 禁用 zygote:Linux 下渲染进程默认从 zygote fork,**不会**重新
                    // `execute_process` → 不跑 `on_register_custom_schemes` → fork 出的
                    // renderer 不认 `ipc://` / `cef-ipc://`(`ERR_UNKNOWN_URL_SCHEME`),
                    // 导致 Tauri IPC 全断、ACL 因 `is_local=false` 拒命令。关掉 zygote
                    // 后每个 renderer 都会启动独立 helper,并自行注册自定义 scheme。
                    cl.append_switch(Some(&CefString::from("no-zygote")));
                    if linux_vaapi_on_nvidia() {
                        merge_feature_switch(cl, "enable-features", &["VaapiOnNvidiaGPUs"]);
                    }
                }
                // NOTE: 不要开 `single-process`。CEF/Chromium 单进程模式已弃用且极不
                // 稳定(并伴随 "Cannot use V8 Proxy resolver in
                // single process mode")。多进程下渲染/GPU 子进程由
                // `browser_subprocess_path` 指向的独立 helper 承载。
            }

            fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
                Some(self.browser_process_handler.clone())
            }

            fn render_process_handler(&self) -> Option<RenderProcessHandler> {
                Some(self.render_process_handler.clone())
            }
        }
    }

    wrap_window_delegate! {
        struct WindowedTopLevelWindowDelegate {
            shared: Arc<Mutex<WindowedWindowShared>>,
            initial_bounds: cef::Rect,
            size_constraints: Arc<Mutex<CefWindowSizeConstraints>>,
            initial_show_state: ShowState,
            // Tauri `visible: false`。**不能**用 `ShowState::HIDDEN` 表达:
            // `CEF_SHOW_STATE_HIDDEN` 只在 macOS 有效,其他平台 CEF 会把它翻译成
            // `kMinimized`(`libcef/browser/views/window_view.cc`),窗口会以最小化
            // 状态创建 —— WS_MINIMIZE、残留 stub 尺寸、渲染控件 0x0、永不出帧,
            // 且事后 `ShowWindow(SW_SHOW)` 不还原最小化窗口(需 SW_RESTORE)。
            // 故几何状态与"是否显示"拆成两个字段,由本字段单独门控 `show()`。
            initially_visible: bool,
            frameless: bool,
            resizable: bool,
            maximizable: bool,
            minimizable: bool,
            closable: bool,
            emitter: WindowEventEmitter,
            // 是否在首次显示前居中(Tauri `center: true`)。
            center: bool,
            // 应用图标 RGBA(宽、高),用于 CEF 窗口标题栏 + 任务栏图标。
            icon: Option<Arc<(Vec<u8>, u32, u32)>>,
            // 窗口销毁时是否直接停泵退出进程。仅独立 bootstrap 窗口为 true:
            // 它不在 Tauri 窗口注册表里,主循环无法据此判断”已无窗口”。
            // 真实 Tauri 窗口为 false —— 销毁时只上报 `Destroyed`,由主循环按
            // wry 语义决定是否退出(最后一个窗口关闭才发 `ExitRequested`),
            // 子窗口/主窗口关闭都不再无条件牵连整个进程。
            quit_on_destroy: bool,
            // 真实 Tauri 窗口关闭时向主循环投递 `WindowCloseRequested` 的回调。
            // bootstrap 窗口为 `None`,直接走 CEF 握手;真实窗口为 `Some`,
            // `can_close` 先否决、再异步询问上层,实现与 wry 一致的可拦截语义。
            close_requester: Option<Arc<dyn Fn() + Send + Sync>>,
            // 应用页自己画的标题栏高度（DIP），只有经 `custom_titlebar` 登记过的窗口有。
            // 无边框窗口把它报给 CEF（`titlebar_height`）：Linux 上 CEF 据此给窗口换上客户端装饰的
            // 框架（阴影、圆角、窗口外的缩放带，CEF 补丁 15）；macOS 上它是系统标题栏的高度，
            // 红绿灯垂直居中在这么高的一条里。
            titlebar_height: Option<f32>,
        }

        impl ViewDelegate {
            fn preferred_size(&self, _view: Option<&mut View>) -> cef::Size {
                cef::Size {
                    width: self.initial_bounds.width,
                    height: self.initial_bounds.height,
                }
            }

            fn minimum_size(&self, _view: Option<&mut View>) -> cef::Size {
                self.size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned")
                    .minimum_size()
            }

            fn maximum_size(&self, _view: Option<&mut View>) -> cef::Size {
                self.size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned")
                    .maximum_size()
            }
        }

        impl PanelDelegate {}

        impl WindowDelegate {
            fn on_window_created(&self, window: Option<&mut cef::Window>) {
                let Some(window) = window else { return };
                let mut shared = self.shared.lock().expect("windowed state mutex poisoned");
                shared.window = Some(CefWindow {
                    inner: window.clone(),
                });
                attach_windowed_browser_views(&mut shared, window);
                layout_windowed_browser_view(&shared, window);

                // 应用图标(标题栏 + 任务栏)。CEF Views 默认是 Chromium 图标,
                // tao 的 window_icon 在 windowed 路径用不上,故这里显式设置。
                if let Some(icon) = self.icon.as_ref() {
                    apply_window_icon(window, &icon.0, icon.1, icon.2);
                }

                // 居中(Tauri `center: true`)。在 show 前居中,避免可见跳动。
                // CEF Views `center_window` 按窗口所在 display 的工作区居中。
                if self.center {
                    // 带客户端装饰的窗口，CEF 建窗时已经把 bounds 加上了阴影边距，
                    // 按当前尺寸居中，别把它改回去。
                    let size = if self.titlebar_height.is_some() {
                        window.size()
                    } else {
                        cef::Size {
                            width: self.initial_bounds.width,
                            height: self.initial_bounds.height,
                        }
                    };
                    window.center_window(Some(&size));
                }

                if self.initially_visible {
                    window.show();
                    tracing::debug!("windowed top-level CEF window shown");
                } else {
                    tracing::debug!("windowed top-level CEF window created (not shown)");
                }
            }

            fn on_window_destroyed(&self, _window: Option<&mut cef::Window>) {
                self.shared
                    .lock()
                    .expect("windowed state mutex poisoned")
                    .window = None;
                if self.quit_on_destroy {
                    // 独立 bootstrap 窗口:不在 Tauri 注册表里,直接停泵退出。
                    self.shared
                        .lock()
                        .expect("windowed state mutex poisoned")
                        .quit
                        .store(true, Ordering::Release);
                } else {
                    // 真实 Tauri 窗口:仅上报销毁。主循环会移除该窗口,并仅在
                    // 最后一个窗口关闭时发 `ExitRequested`。单个子窗口(如 surf)
                    // 关闭不再连带退出整个应用。
                    (self.emitter)(WindowEvent::Destroyed);
                }
            }

            /// CEF Views 窗口尺寸/位置变化 → Tauri `Resized` + `Moved`。
            ///
            /// CEF Views bounds 是 DIP(逻辑像素),Tauri `WindowEvent` 要物理像素,
            /// 故按窗口所在 display 的 scale factor 换算。
            fn on_window_bounds_changed(
                &self,
                window: Option<&mut cef::Window>,
                new_bounds: Option<&cef::Rect>,
            ) {
                let Some(bounds) = new_bounds else { return };
                let mut frame_size = (0, 0);
                let scale = if let Some(window) = window {
                    let insets = client_frame_insets(window);
                    frame_size = (insets.width(), insets.height());
                    // 必须 try_lock:Windows 上 attach/layout 期间 SetWindowPos 会
                    // **同步**派发 WM_WINDOWPOSCHANGED → CEF 立刻回调本函数;此时
                    // `shared` 正被 on_window_created / 主流程持有,同线程重入
                    // `Mutex::lock` 直接死锁(主窗口创建即挂死,Linux 的 X11 bounds
                    // 事件是异步的所以从未暴露)。拿不到锁说明持锁方随后自会 layout,
                    // 跳过无损;scale 换算不需要锁。
                    if let Ok(shared) = self.shared.try_lock() {
                        layout_windowed_browser_view(&shared, window);
                    }
                    window
                        .display()
                        .map(|display| display.device_scale_factor() as f64)
                        .unwrap_or(1.0)
                } else {
                    1.0
                };
                self.size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned")
                    .scale_factor = scale.max(1.0);
                // `Resized` 给的是客户区：带客户端装饰的窗口，bounds 里还有阴影边距。
                let (frame_width, frame_height) = frame_size;
                let width = ((bounds.width - frame_width).max(0) as f64 * scale).round() as u32;
                let height = ((bounds.height - frame_height).max(0) as f64 * scale).round() as u32;
                let x = (bounds.x as f64 * scale).round() as i32;
                let y = (bounds.y as f64 * scale).round() as i32;
                (self.emitter)(WindowEvent::Resized(PhysicalSize::new(width, height)));
                (self.emitter)(WindowEvent::Moved(PhysicalPosition::new(x, y)));
            }

            /// macOS 的全屏切换是异步的:开始时 `is_completed` 为 0,动画结束后为 1。
            /// 隐藏时退出全屏的那次过渡结束、窗口已不在全屏里,才真正隐藏。
            #[cfg(target_os = "macos")]
            fn on_window_fullscreen_transition(
                &self,
                window: Option<&mut cef::Window>,
                is_completed: ::std::os::raw::c_int,
            ) {
                let Some(window) = window else { return };
                if is_completed == 0 || window.is_fullscreen() != 0 {
                    return;
                }
                // try_lock:同 on_window_bounds_changed,回调可能在本线程持锁的流程里同步到达,
                // 拿不到锁就不隐藏(窗口留着,至少不黑屏)
                let pending = self
                    .shared
                    .try_lock()
                    .map(|mut shared| std::mem::take(&mut shared.hide_after_fullscreen_exit))
                    .unwrap_or(false);
                // 锁已释放:hide 可能同步回调别的 delegate 方法
                if pending {
                    window.hide();
                }
            }

            /// CEF Views 窗口激活态变化 → Tauri `Focused`。
            fn on_window_activation_changed(
                &self,
                _window: Option<&mut cef::Window>,
                active: ::std::os::raw::c_int,
            ) {
                (self.emitter)(WindowEvent::Focused(active != 0));
            }

            fn can_close(&self, _window: Option<&mut cef::Window>) -> i32 {
                if !self.closable {
                    return 0;
                }
                let Some(requester) = &self.close_requester else {
                    // bootstrap 窗口:无需询问上层,直接走 CEF 浏览器关闭握手。
                    return try_close_browser_now(&self.shared);
                };
                // 真实 Tauri 窗口:实现三段式关闭:
                //   1. 首次请求 → 否决(返回 0)+ 向主循环投递 WindowCloseRequested
                //   2. 主循环裁决:被拦截 → 复位 close_requested;未拦截 → 置 close_confirmed + 再调 cef_window.close()
                //   3. 已确认 → 放行给 CEF 握手(try_close_browser),最终 on_window_destroyed
                let (close_confirmed, close_requested) = {
                    let shared = self.shared.lock().expect("windowed state mutex poisoned");
                    (shared.close_confirmed, shared.close_requested)
                };
                if close_confirmed {
                    // 上层已确认:走 CEF 握手(注意 try_close_browser_now 内部不持锁调用)
                    return try_close_browser_now(&self.shared);
                }
                if !close_requested {
                    // 首次:否决并向主循环异步请求
                    self.shared
                        .lock()
                        .expect("windowed state mutex poisoned")
                        .close_requested = true;
                    requester();
                }
                // 等待裁决期间:继续否决
                0
            }

            fn initial_bounds(&self, _window: Option<&mut cef::Window>) -> cef::Rect {
                self.initial_bounds.clone()
            }

            fn initial_show_state(&self, _window: Option<&mut cef::Window>) -> ShowState {
                self.initial_show_state
            }

            fn is_frameless(&self, _window: Option<&mut cef::Window>) -> i32 {
                i32::from(self.frameless)
            }

            /// 只有 macOS 看这个回调（红绿灯）。无边框窗口默认不要红绿灯；应用自己画标题栏的窗口要，
            /// 红绿灯叠在页面标题栏的左端（页面给它留出位置）。
            fn with_standard_window_buttons(&self, _window: Option<&mut cef::Window>) -> i32 {
                i32::from(!self.frameless || self.titlebar_height.is_some())
            }

            fn can_resize(&self, _window: Option<&mut cef::Window>) -> i32 {
                i32::from(self.resizable)
            }

            fn can_maximize(&self, _window: Option<&mut cef::Window>) -> i32 {
                i32::from(self.maximizable)
            }

            fn can_minimize(&self, _window: Option<&mut cef::Window>) -> i32 {
                i32::from(self.minimizable)
            }

            fn window_runtime_style(&self) -> RuntimeStyle {
                RuntimeStyle::ALLOY
            }

            // 只给登记了标题栏的无边框窗口报，两个平台上含义不同：
            // - Linux：表示「这个无边框窗口是自己画标题栏的应用窗口」，CEF 补丁 15 据此换上客户端装饰的窗口框架；
            // - macOS：CEF 拿它当系统标题栏的高度（`CefThemeFrame` 的 `_titlebarHeight`，全屏时不用），
            //   无边框窗口的红绿灯垂直居中在这么高的一条里，正好落在页面标题栏的中线上。
            // Windows 上 CEF 只拿它算查找栏 / 对话框的让位，不报。
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            fn titlebar_height(
                &self,
                _window: Option<&mut cef::Window>,
                titlebar_height: Option<&mut f32>,
            ) -> ::std::os::raw::c_int {
                match (self.frameless, self.titlebar_height, titlebar_height) {
                    (true, Some(height), Some(out)) => {
                        *out = height;
                        1
                    }
                    _ => 0,
                }
            }

            // CEF Views 默认不设置 X11 WM_CLASS / Wayland app_id,窗口会以
            // “无类名”状态 map,桌面环境无法关联 `.desktop`。返回 1 表示采用。
            #[cfg(target_os = "linux")]
            fn linux_window_properties(
                &self,
                _window: Option<&mut cef::Window>,
                properties: Option<&mut LinuxWindowProperties>,
            ) -> ::std::os::raw::c_int {
                let Some(properties) = properties else { return 0 };
                let class = linux_window_class();
                if class.is_empty() {
                    return 0;
                }
                // res_name 与 `Exec`/`StartupWMClass` 一致;res_class 按 X11
                // 惯例首字母大写(KDE/GNOME 匹配均不区分大小写)。
                let mut chars = class.chars();
                let capitalized = chars
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default();
                properties.wm_class_name = CefString::from(class);
                properties.wm_class_class = CefString::from(capitalized.as_str());
                properties.wayland_app_id = CefString::from(class);
                1
            }
        }
    }

    /// 向 CEF 发起浏览器关闭握手:依次取 browser_view → browser → host,
    /// 调用 `try_close_browser()`。无 browser 时返回 `1`(视为可关)。
    ///
    /// **关键**:先在短临界区内取出 owned `BrowserHost`(引用计数句柄),**释放
    /// `shared` 锁后**再调用 `try_close_browser()`。否则当 `try_close_browser()`
    /// 同步驱动关闭、回调 `on_window_destroyed`(也要 `shared.lock()`)时,会在
    /// 同一线程对非可重入的 `std::Mutex` 二次加锁而死锁,导致整个应用 freeze。
    fn try_close_browser_now(shared: &Mutex<WindowedWindowShared>) -> i32 {
        let host = {
            let s = shared.lock().expect("windowed state mutex poisoned");
            s.browser_view
                .as_ref()
                .and_then(|bv| bv.inner.browser())
                .and_then(|b| b.host())
            // shared 锁在此块结束时释放
        };
        match host {
            Some(host) => host.try_close_browser(),
            None => 1,
        }
    }

    /// 窗口此刻的客户端装饰边距，见 [`FrameInsets`]。
    #[cfg(target_os = "linux")]
    fn client_frame_insets(window: &cef::Window) -> FrameInsets {
        let bounds = window.bounds();
        let client = window.client_area_bounds_in_screen();
        FrameInsets::between(
            [bounds.x, bounds.y, bounds.width, bounds.height],
            [client.x, client.y, client.width, client.height],
        )
    }

    // Windows / macOS 的窗口没有客户端装饰；`inner_size` 等沿用窗口 bounds。
    #[cfg(not(target_os = "linux"))]
    fn client_frame_insets(_window: &cef::Window) -> FrameInsets {
        FrameInsets::default()
    }

    /// 把 RGBA 图标设成窗口图标与应用图标（标题栏、任务栏、切换器）。建窗时与
    /// `Window::set_icon` 共用；图标数据与宽高不符时 CEF 拒收，窗口保持原图标。
    ///
    /// 窗口显示之前、隐藏期间都可以设：X11 上图标是窗口属性；Wayland 上图标挂在只在窗口显示时
    /// 才存在的 `xdg_toplevel` 上，Chromium 原本会把这时设的图标丢掉，CEF 补丁 16 让它记住、
    /// 每次显示时设上。
    fn apply_window_icon(window: &cef::Window, rgba: &[u8], width: u32, height: u32) {
        let Some(mut image) = image_create() else {
            return;
        };
        if image.add_bitmap(
            1.0,
            width as i32,
            height as i32,
            ColorType::RGBA_8888,
            AlphaType::POSTMULTIPLIED,
            Some(rgba),
        ) != 0
        {
            window.set_window_icon(Some(&mut image));
            window.set_window_app_icon(Some(&mut image));
        }
    }

    fn attach_windowed_browser_views(shared: &mut WindowedWindowShared, window: &cef::Window) {
        if !shared.browser_view_attached {
            if let Some(browser_view) = shared.browser_view.as_ref() {
                let mut view = View::from(&browser_view.inner);
                window.add_child_view(Some(&mut view));
                shared.browser_view_attached = true;
            }
        }
    }

    /// Keep the sole content `BrowserView` aligned with the CEF Window client area.
    ///
    /// 仅用于「无导航栏」的普通窗口(main / wallpaper / crawler / 单 webview surf 之外)。
    /// 一旦窗口装上 surf 导航栏,布局改由 [`apply_surf_chrome_layout`] 安装的垂直
    /// BoxLayout 接管,这里直接返回,避免与 BoxLayout 争抢导致导航栏闪烁/错位。
    fn layout_windowed_browser_view(shared: &WindowedWindowShared, window: &cef::Window) {
        if shared.chrome_view.is_some() {
            return;
        }
        let client_area = window.client_area_bounds_in_screen();
        if let Some(browser_view) = shared.browser_view.as_ref() {
            browser_view.inner.set_bounds(Some(&cef::Rect {
                x: 0,
                y: 0,
                width: client_area.width.max(0),
                height: client_area.height.max(0),
            }));
        }
    }

    /// 把窗口从 CEF 默认的 fill 布局(所有 BrowserView 都铺满、后加的导航栏盖住
    /// 内容)切换为**垂直 BoxLayout**:顶部导航栏(固定 preferred 高度,见
    /// [`webview::SURF_NAVBAR_DIP_HEIGHT`])+ 内容 webview(flex=1 撑满剩余)。
    /// BoxLayout 会随窗口 resize 自动重排,无需手动 set_bounds。
    /// 前置条件:导航栏已通过 `add_child_view_at(_, 0)` 插到最上方(index 0)。
    fn apply_surf_chrome_layout(shared: &WindowedWindowShared, window: &cef::Window) {
        let settings = cef::BoxLayoutSettings {
            horizontal: 0, // 0 = 垂直堆叠
            main_axis_alignment: cef::AxisAlignment::START,
            cross_axis_alignment: cef::AxisAlignment::STRETCH, // 子视图占满宽度
            ..Default::default()
        };
        let Some(box_layout) = window.set_to_box_layout(Some(&settings)) else {
            return;
        };
        if let Some(content) = shared.browser_view.as_ref() {
            let mut content_view = View::from(&content.inner);
            box_layout.set_flex_for_view(Some(&mut content_view), 1);
        }
        // 导航栏是在默认 fill 布局下 add_child_view_at 的(此刻已被排成整窗),
        // 切到 BoxLayout 后必须显式触发一次重排,否则要等下一次窗口 resize。
        window.invalidate_layout();
    }

    wrap_browser_view_delegate! {
        struct WindowedBrowserViewDelegate {}

        impl ViewDelegate {}

        impl BrowserViewDelegate {
            fn browser_runtime_style(&self) -> RuntimeStyle {
                RuntimeStyle::ALLOY
            }
        }
    }

    wrap_client! {
        struct WindowedClient {
            life_span_handler: LifeSpanHandler,
            load_handler: LoadHandler,
        }

        impl Client {
            fn life_span_handler(&self) -> Option<LifeSpanHandler> {
                Some(self.life_span_handler.clone())
            }

            fn load_handler(&self) -> Option<LoadHandler> {
                Some(self.load_handler.clone())
            }
        }
    }

    wrap_life_span_handler! {
        struct WindowedLifeSpanHandler {
            quit: Arc<AtomicBool>,
        }

        impl LifeSpanHandler {
            fn on_after_created(&self, browser: Option<&mut Browser>) {
                let runtime_style = browser
                    .and_then(|browser| browser.host())
                    .map(|host| host.runtime_style());
                tracing::debug!("windowed browser created; runtime_style={runtime_style:?}");
            }

            fn on_before_close(&self, _browser: Option<&mut Browser>) {
                tracing::debug!("windowed browser closed; quitting external pump");
                self.quit.store(true, Ordering::Release);
                quit_message_loop();
            }
        }
    }

    wrap_load_handler! {
        struct WindowedLoadHandler;

        impl LoadHandler {
            fn on_load_error(
                &self,
                _browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                error_code: Errorcode,
                error_text: Option<&CefString>,
                failed_url: Option<&CefString>,
            ) {
                tracing::warn!(
                    "windowed load error: code={:?} text={} url={}",
                    error_code,
                    error_text.map(CefString::to_string).unwrap_or_default(),
                    failed_url.map(CefString::to_string).unwrap_or_default()
                );
            }
        }
    }

    wrap_browser_process_handler! {
        struct WindowedBrowserProcessHandler {
            client: RefCell<Option<Client>>,
            quit: Arc<AtomicBool>,
        }

        impl BrowserProcessHandler {
            fn on_schedule_message_pump_work(&self, _delay_ms: i64) {}

            // Chrome ProcessSingleton:第二个实例命中本进程的 SingletonLock 后,把它的
            // 命令行转交过来。Chrome 默认行为是在本进程弹一个浏览器窗口(任务栏顶着
            // 应用图标的"Chrome"),必须返回 1 拦下;应用语义交给 app 层注册的
            // relaunch 处理器(显示主窗口等)。
            fn on_already_running_app_relaunch(
                &self,
                command_line: Option<&mut CommandLine>,
                _current_directory: Option<&CefString>,
            ) -> i32 {
                let argv: Vec<String> = command_line
                    .map(|command_line| {
                        let mut list = CefStringList::default();
                        command_line.argv(Some(&mut list));
                        list.into_iter().collect()
                    })
                    .unwrap_or_default();
                tracing::debug!("already-running relaunch intercepted; argv={argv:?}");
                if let Some(handler) = ALREADY_RUNNING_RELAUNCH_HANDLER.get() {
                    handler(argv);
                }
                1
            }

            fn on_context_initialized(&self) {
                WINDOWED_CONTEXT_INITIALIZED.store(true, Ordering::Release);
                if std::env::var("KABEGAME_CEF_WINDOWED_BOOTSTRAP").as_deref() != Ok("1") {
                    return;
                }

                let url = CefString::from(
                    std::env::var("KABEGAME_CEF_WINDOWED_URL")
                        .or_else(|_| std::env::var("CEF_WINDOWED_URL"))
                        .unwrap_or_else(|_| "https://example.com".to_string())
                        .as_str(),
                );
                tracing::debug!("windowed url={url}");

                *self.client.borrow_mut() = Some(WindowedClient::new(
                    WindowedLifeSpanHandler::new(self.quit.clone()),
                    WindowedLoadHandler::new(),
                ));

                let settings = BrowserSettings::default();
                let mut client = self.client.borrow().clone();
                let mut browser_view_delegate = WindowedBrowserViewDelegate::new();
                let browser_view = browser_view_create(
                    client.as_mut(),
                    Some(&url),
                    Some(&settings),
                    None,
                    None,
                    Some(&mut browser_view_delegate),
                );
                tracing::debug!(
                    "windowed browser_view created = {}",
                    browser_view.is_some()
                );

                let mut window_delegate =
                    WindowedTopLevelWindowDelegate::new(
                        Arc::new(Mutex::new(WindowedWindowShared {
                            window: None,
                            browser_view: browser_view.map(|inner| webview::CefBrowserView { inner }),
                            browser_view_attached: false,
                            chrome_view: None,
                            chrome_view_attached: false,
                            quit: self.quit.clone(),
                            close_requested: false,
                            close_confirmed: false,
                            #[cfg(target_os = "macos")]
                            hide_after_fullscreen_exit: false,
                        })),
                        cef::Rect {
                            x: 0,
                            y: 0,
                            width: 1024,
                            height: 768,
                        },
                        Arc::new(Mutex::new(CefWindowSizeConstraints::new(
                            tao::window::WindowSizeConstraints::default(),
                            1.0,
                        ))),
                        ShowState::NORMAL,
                        // bootstrap 窗口创建后即显示。
                        true,
                        false,
                        true,
                        true,
                        true,
                        true,
                        // bootstrap 窗口不对接 Tauri window,无需事件回流。
                        Arc::new(|_| {}),
                        // bootstrap 窗口:不居中、无图标。
                        false,
                        None,
                        // bootstrap 窗口不在注册表里,关闭时直接停泵退出。
                        true,
                        // bootstrap 无需询问上层,close_requester = None。
                        None,
                        // bootstrap 窗口没有自绘标题栏。
                        None,
                    );
                let window = window_create_top_level(Some(&mut window_delegate));
                tracing::debug!(
                    "windowed window_create_top_level = {}",
                    window.is_some()
                );
            }
        }
    }

    /// 创建 browser 与 helper 共用的 CEF app。
    ///
    /// 版本必须是 `CEF_API_VERSION`(= EXPERIMENTAL/999999),**不能**是
    /// `CEF_API_VERSION_LAST`(= 最新已发布版,当前 14900)。
    ///
    /// `cef_api_hash` 的第一次调用即决定 libcef 拿哪一版的结构体布局去校验
    /// **client 侧分配**的 handler 结构体(`_cef_drag_handler_t` 等)。而 cef-rs 的
    /// bindings 一律按默认的 EXPERIMENTAL 生成(`sys::CEF_API_VERSION == 999999`),
    /// 即带上所有 `added=experimental` 成员。两者对不上时,libcef 的
    /// `CefCToCppRefCounted::Wrap` 会 `LOG(FATAL)`:
    /// `Cannot wrap struct with invalid base.size value (got 80, expected 56)`。
    ///
    /// 声明 LAST 是既有的错误配对,只是在 patch 02 给 `CefDragHandler` 加出
    /// 第一个「已发布版与 experimental 不同尺寸的 client 侧结构体」之前一直没被踩到。
    fn create_cef_app() -> cef::App {
        let _ = api_hash(sys::CEF_API_VERSION, 0);
        let quit = windowed_quit();
        CefRuntimeApp::new(
            quit.clone(),
            crate::subprocess::initialization_render_process_handler(),
            WindowedBrowserProcessHandler::new(RefCell::new(None), quit),
        )
    }

    /// 独立 helper binary 的 renderer/GPU/utility 进程入口。
    pub fn run_cef_subprocess() -> ! {
        // 必须先协商 API 版本:下面 as_cmd_line 已经进 CEF C API,
        // 版本未配置(-1)会触发 CppToC wrap 的 NOTREACHED,helper 直接 abort。
        let _ = api_hash(sys::CEF_API_VERSION, 0);
        let args = Args::new();
        let process_type = args
            .as_cmd_line()
            .map(|command_line| {
                CefString::from(&command_line.switch_value(Some(&CefString::from("type"))))
                    .to_string()
            })
            .unwrap_or_default();
        tracing::debug!(
            "cef_execute_process pid={} type={process_type} args={:?}",
            std::process::id(),
            std::env::args().collect::<Vec<_>>()
        );
        let mut app = create_cef_app();
        let code = execute_process(
            Some(args.as_main_args()),
            Some(&mut app),
            std::ptr::null_mut(),
        );
        std::process::exit(code.max(0));
    }

    fn helper_path() -> std::path::PathBuf {
        #[cfg(all(target_os = "linux", not(debug_assertions)))]
        {
            "/usr/lib/kabegame/kabegame-cef-helper".into()
        }
        #[cfg(any(not(target_os = "linux"), debug_assertions))]
        std::env::current_exe()
            .expect("failed to resolve current_exe")
            .parent()
            .expect("exe has no parent dir")
            .join(
                #[cfg(target_os = "windows")]
                "kabegame-cef-helper.exe",
                #[cfg(target_os = "macos")]
                "kabegame-cef-helper",
                #[cfg(target_os = "linux")]
                "kabegame-cef-helper",
            )
    }

    /// 裸 exe(无 .app bundle)运行时,为 CEF 生成并返回一个最小 main bundle 目录。
    ///
    /// Chromium 的 MachPortRendezvous 用 `<BaseBundleID>.MachPortRendezvousServer.<pid>`
    /// 作 bootstrap 服务名:browser 注册名来自 CEF `util_mac::OverrideBaseBundleID()`
    /// (= main bundle 的 CFBundleIdentifier;裸 exe 下 `GetAppBundlePath()` 找不到
    /// `.app` 祖先返回空 → override 成空串),子进程查找名来自其内嵌 __info_plist 的
    /// CFBundleIdentifier(**实测即使 helper 位于 .app 内,内嵌 plist 也优先于
    /// bundle 的 Info.plist**)。两者不一致时所有子进程 `bootstrap_look_up` 失败、
    /// 起来即退(窗口空白 + "Network service crashed" 循环)。把
    /// `settings.main_bundle_path` 指到本目录,让 browser 侧 override 与内嵌 plist
    /// 的 id 一致。
    ///
    /// 目录名**刻意不带 `.app` 后缀**:`AmIBundled()`(看 OuterBundle 路径后缀)保持
    /// false,stock CEF 才不会把子进程路径改写成 5 个 helper `.app` 变体。
    /// release(.app 内运行)返回 None:bundle 本身就是 main bundle,browser 注册名
    /// 因此来自 .app Info.plist 的 identifier(tauri.conf 桌面 identifier),而子进程
    /// 查找名仍来自内嵌 plist —— 所以下方 PLIST、两个内嵌 plist 与 tauri identifier
    /// 四者必须是同一个 id。
    #[cfg(target_os = "macos")]
    pub fn macos_unbundled_main_bundle() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let in_app_bundle = exe
            .components()
            .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"));
        if in_app_bundle {
            return None;
        }
        // CFBundleIdentifier 必须与 kabegame / kabegame-cef-helper 的内嵌 plist
        // 以及 tauri.conf.json.handlebars 的桌面 identifier(release .app 的
        // Info.plist)一致,否则 release 下 browser 注册名与子进程查找名分叉。
        const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>Kabegame</string>
    <key>CFBundleName</key>
    <string>Kabegame</string>
</dict>
</plist>
"#;
        let bundle_dir = exe.parent()?.join("kabegame-main-bundle");
        let plist_path = bundle_dir.join("Contents/Info.plist");
        if std::fs::read_to_string(&plist_path).ok().as_deref() != Some(PLIST) {
            std::fs::create_dir_all(plist_path.parent()?).ok()?;
            std::fs::write(&plist_path, PLIST).ok()?;
        }
        Some(bundle_dir)
    }

    /// 解析 CEF 资源目录(`*.pak` / `icudtl.dat` / `v8_context_snapshot.bin` /
    /// `locales/` 的所在目录)。
    ///
    /// 注意:CEF 初始化早于 Tauri app 构建,此时还没有 `AppPaths` /
    /// `tauri-plugin-pathes`,因此这里只能用 `current_exe()` 自算 —— 是 CLAUDE.md
    /// 「路径逻辑归 tauri-plugin-pathes」规则在 CEF 早期初始化下的唯一例外。
    ///
    /// 顺序:
    /// 1. `CEF_PATH` 环境变量(开发期,cef-rs 导出的运行时目录);
    /// 2. 安装态:`<exe>/../lib/kabegame`(deb `/usr/bin/kabegame` → `/usr/lib/kabegame`),
    ///    以是否存在 `icudtl.dat` 判定;
    /// 3. 都没有 → `None`(交给 CEF 默认:可执行文件同目录)。
    #[cfg(not(target_os = "macos"))]
    fn resolve_cef_resource_dir() -> Option<std::path::PathBuf> {
        if let Ok(cef_path) = std::env::var("CEF_PATH") {
            if !cef_path.is_empty() {
                return Some(std::path::PathBuf::from(cef_path));
            }
        }
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.join("../lib/kabegame");
        if dir.join("icudtl.dat").is_file() {
            return Some(dir.canonicalize().unwrap_or(dir));
        }
        None
    }

    /// CEF 用户数据目录名。**dev(debug)与安装态(release)必须分开**:
    ///
    /// CEF 用的是 Chrome runtime,浏览器进程在 `cef_initialize` 时按此目录建立 Chrome
    /// profile 并注册进程级 **ProcessSingleton**(单实例锁)。若 `deno task dev` 与已
    /// 安装的正式版共用同一目录,后启动者的 `cef_initialize` 会命中对方的 singleton。
    /// 按构建 profile 隔离:安装态恒为 release,dev 恒为 debug,两者目录不再冲突。
    ///
    /// 同一 profile 的两个实例仍可能相撞(如开机自启竞态双开,IPC 单例守卫因 socket
    /// 未就绪而双双放行):此时后启动者在 `initialize_cef` 里识别
    /// `NORMAL_EXIT_PROCESS_NOTIFIED` 后干净退出(exit 0),先启动者经
    /// `on_already_running_app_relaunch` 拦截 Chrome 默认的「弹一个浏览器窗口」,
    /// 转为 app 层注册的 relaunch 处理(显示主窗口)。
    const fn cef_cache_dir_name() -> &'static str {
        if cfg!(debug_assertions) {
            "kabegame-cef-dev"
        } else {
            "kabegame-cef"
        }
    }

    /// CEF 缓存/用户数据目录(cookies、缓存等)。
    /// Linux 优先 XDG / HOME;Windows 用 %LOCALAPPDATA%(GUI 启动时 HOME 通常不存在,
    /// 不能让 cookies/localStorage 落进会被系统清理的 Temp);都取不到才回退临时目录。
    /// 目录名由 [`cef_cache_dir_name`] 决定(dev/prod 隔离)。
    fn cef_root_cache_dir() -> std::path::PathBuf {
        let name = cef_cache_dir_name();
        #[cfg(target_os = "windows")]
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            if !local_app_data.is_empty() {
                return std::path::PathBuf::from(local_app_data).join(name);
            }
        }
        if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
            if !xdg.is_empty() {
                return std::path::PathBuf::from(xdg).join(name);
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return std::path::PathBuf::from(home).join(".cache").join(name);
            }
        }
        std::env::temp_dir().join(name)
    }

    /// 初始化 CEF browser 主进程。
    ///
    /// 关键配置:
    /// - `external_message_pump = 1`:由 runtime 主循环主动调用 `do_message_loop_work`。
    /// - CEF Views 创建真实顶层窗口并负责 GPU 组合。
    /// - `CEF_PATH`:可指定 CEF resources/locales 所在目录。
    fn initialize_cef(app: &mut cef::App) -> Result<()> {
        let args = Args::new();
        WINDOWED_CONTEXT_INITIALIZED.store(false, Ordering::Release);
        tracing::debug!("cef_initialize backend=windowed");
        let mut settings = Settings {
            no_sandbox: 1,
            external_message_pump: 1,
            log_severity: LogSeverity::ERROR,
            browser_subprocess_path: {
                let subprocess = helper_path()
                    .canonicalize()
                    .unwrap_or_else(|e| {
                        panic!("kabegame-cef-helper not found at {:?}: {e}", helper_path())
                    })
                    .to_string_lossy()
                    .into_owned();
                CefString::from(subprocess.as_str())
            },
            // cache_path 与 root_cache_path 相同是 CEF 允许的。
            // 设置 cache_path 后全局 RequestContext 在 cef_initialize 期间同步落盘初始化,
            // localStorage / cookies 跨会话持久化。
            cache_path: CefString::from(cef_root_cache_dir().to_string_lossy().as_ref()),
            root_cache_path: CefString::from(cef_root_cache_dir().to_string_lossy().as_ref()),
            // 离屏 browser（offscreen.rs）只在 Linux 有使用者（插件模式的壁纸）。CEF 注明打开它可能拖慢普通窗口，
            // 2026-11-21 实测 60 Hz 下窗口 browser 的帧率与帧时间分布看不出差别。
            windowless_rendering_enabled: cfg!(target_os = "linux") as _,
            ..Default::default()
        };
        // 开发期 CDP：仅在显式设置 KABEGAME_CEF_DEBUG_PORT 时监听（dev 由
        // ComponentPlugin 注入 random）。
        if let Some(port) = remote_debugging_port() {
            settings.remote_debugging_port = port as i32;
            tracing::info!(
                "remote debugging (CDP) listening on 127.0.0.1:{port} \
                 — anyone on this machine can drive this browser"
            );
        }
        #[cfg(not(target_os = "macos"))]
        match resolve_cef_resource_dir() {
            Some(dir) => {
                settings.resources_dir_path = CefString::from(dir.to_string_lossy().as_ref());
                settings.locales_dir_path =
                    CefString::from(dir.join("locales").to_string_lossy().as_ref());
            }
            None => {
                tracing::warn!(
                    "CEF resource dir not found \
                     (no CEF_PATH, no <exe>/../lib/kabegame/icudtl.dat); \
                     relying on CEF default next to executable"
                );
            }
        }
        // Dev resolves target/debug/../Frameworks through the symlink created
        // by cef-dll-sys; release resolves Contents/MacOS/../Frameworks in the
        // app bundle. canonicalize keeps this path identical to dyld's load.
        #[cfg(target_os = "macos")]
        {
            let framework_dir = std::env::current_exe()
                .expect("failed to resolve current_exe")
                .parent()
                .expect("exe has no parent dir")
                .join("../Frameworks/Chromium Embedded Framework.framework")
                .canonicalize()
                .expect("CEF framework not found in app bundle Frameworks/");
            settings.framework_dir_path = CefString::from(framework_dir.to_string_lossy().as_ref());
            if let Some(main_bundle) = macos_unbundled_main_bundle() {
                settings.main_bundle_path = CefString::from(main_bundle.to_string_lossy().as_ref());
            }
        }

        if initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(app),
            std::ptr::null_mut(),
        ) == 1
        {
            Ok(())
        } else {
            // Chrome ProcessSingleton:同一 CEF profile 已有实例在跑,本次启动的
            // 命令行已被转交给对方(触发对方的 on_already_running_app_relaunch)。
            // 按 Chrome 语义静默正常退出 —— 不能向上抛错变成 panic/非零码,否则
            // 开机自启竞态双开时 systemd/桌面会记一次 crash(曾以 status=101 退出)。
            let exit_code = get_exit_code();
            if exit_code == Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED.get_raw() as i32 {
                tracing::info!(
                    "another instance owns this CEF profile; \
                     launch forwarded to it, exiting cleanly"
                );
                std::process::exit(0);
            }
            Err(Error::CreateWebview(Box::new(std::io::Error::other(
                format!("cef::initialize failed (exit_code={exit_code})"),
            ))))
        }
    }

    impl<R> WindowGetter<R> {
        pub(crate) const fn from_kind(kind: WindowGetterKind) -> Self {
            Self {
                kind,
                _marker: std::marker::PhantomData,
            }
        }
    }

    impl WindowGetter<PhysicalPosition<i32>> {
        pub(crate) const InnerPosition: Self = Self::from_kind(WindowGetterKind::InnerPosition);
        pub(crate) const OuterPosition: Self = Self::from_kind(WindowGetterKind::OuterPosition);
    }
    impl WindowGetter<PhysicalSize<u32>> {
        pub(crate) const InnerSize: Self = Self::from_kind(WindowGetterKind::InnerSize);
        pub(crate) const OuterSize: Self = Self::from_kind(WindowGetterKind::OuterSize);
    }
    impl WindowGetter<bool> {
        pub(crate) const IsFullscreen: Self = Self::from_kind(WindowGetterKind::IsFullscreen);
        pub(crate) const IsMinimized: Self = Self::from_kind(WindowGetterKind::IsMinimized);
        pub(crate) const IsMaximized: Self = Self::from_kind(WindowGetterKind::IsMaximized);
        pub(crate) const IsFocused: Self = Self::from_kind(WindowGetterKind::IsFocused);
        pub(crate) const IsDecorated: Self = Self::from_kind(WindowGetterKind::IsDecorated);
        pub(crate) const IsResizable: Self = Self::from_kind(WindowGetterKind::IsResizable);
        pub(crate) const IsMaximizable: Self = Self::from_kind(WindowGetterKind::IsMaximizable);
        pub(crate) const IsMinimizable: Self = Self::from_kind(WindowGetterKind::IsMinimizable);
        pub(crate) const IsClosable: Self = Self::from_kind(WindowGetterKind::IsClosable);
        pub(crate) const IsVisible: Self = Self::from_kind(WindowGetterKind::IsVisible);
        pub(crate) const IsEnabled: Self = Self::from_kind(WindowGetterKind::IsEnabled);
        pub(crate) const IsAlwaysOnTop: Self = Self::from_kind(WindowGetterKind::IsAlwaysOnTop);
    }
    impl WindowGetter<String> {
        pub(crate) const Title: Self = Self::from_kind(WindowGetterKind::Title);
    }
    impl WindowGetter<Option<tao::monitor::MonitorHandle>> {
        pub(crate) const CurrentMonitor: Self = Self::from_kind(WindowGetterKind::CurrentMonitor);
        pub(crate) const PrimaryMonitor: Self = Self::from_kind(WindowGetterKind::PrimaryMonitor);
    }
    impl WindowGetter<Vec<tao::monitor::MonitorHandle>> {
        pub(crate) const AvailableMonitors: Self =
            Self::from_kind(WindowGetterKind::AvailableMonitors);
    }
    #[cfg(target_os = "linux")]
    impl WindowGetter<GtkWindow> {
        pub(crate) const GtkWindow: Self = Self::from_kind(WindowGetterKind::GtkWindow);
    }
    #[cfg(target_os = "linux")]
    impl WindowGetter<GtkBox> {
        pub(crate) const GtkBox: Self = Self::from_kind(WindowGetterKind::GtkBox);
    }
    impl WindowGetter<std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError>> {
        pub(crate) const RawWindowHandle: Self = Self::from_kind(WindowGetterKind::RawWindowHandle);
    }
    impl WindowGetter<Theme> {
        pub(crate) const Theme: Self = Self::from_kind(WindowGetterKind::Theme);
    }

    impl WebviewGetter<String> {
        pub(crate) const Url: Self = Self::from_kind(WebviewGetterKind::Url);
    }
    impl WebviewGetter<PhysicalSize<u32>> {
        pub(crate) const Size: Self = Self::from_kind(WebviewGetterKind::Size);
    }
    impl WebviewGetter<bool> {
        pub(crate) const DevToolsOpen: Self = Self::from_kind(WebviewGetterKind::DevToolsOpen);
    }

    impl<T: UserEvent> RuntimeEventLoopProxy<T> for CefEventLoopProxy<T> {
        /// 把 Tauri 用户事件包装成 runtime 内部消息并投递给 runtime 队列。
        fn send_event(&self, event: T) -> Result<()> {
            self.context.send(Message::UserEvent(event))
        }
    }

    impl<T: UserEvent> RuntimeHandle<T> for CefHandle<T> {
        type Runtime = Cef<T>;

        /// 从 handle 派生一个用户事件代理。
        fn create_proxy(&self) -> CefEventLoopProxy<T> {
            CefEventLoopProxy {
                context: self.context.clone(),
            }
        }

        #[cfg(target_os = "macos")]
        fn set_activation_policy(
            &self,
            activation_policy: tauri_runtime::ActivationPolicy,
        ) -> Result<()> {
            self.context.send(Message::Task(Box::new(move || {
                crate::app_mac::set_activation_policy(activation_policy)
            })))
        }

        #[cfg(target_os = "macos")]
        fn set_dock_visibility(&self, visible: bool) -> Result<()> {
            self.context.send(Message::Task(Box::new(move || {
                crate::app_mac::set_dock_visibility(visible)
            })))
        }

        /// 请求主循环退出。
        ///
        /// 实际退出前会触发 `RunEvent::ExitRequested`,上层仍可通过 tx 阻止退出。
        fn request_exit(&self, code: i32) -> Result<()> {
            self.context.send(Message::RequestExit(code))
        }

        /// 从非主线程请求创建窗口。
        ///
        /// 请求通过 mpsc 回复结果；真正的 tao window 创建发生在主循环线程。
        fn create_window<F: Fn(RawWindow) + Send + 'static>(
            &self,
            pending: PendingWindow<T, Self::Runtime>,
            after_window_creation: Option<F>,
        ) -> Result<DetachedWindow<T, Self::Runtime>> {
            let window_id = self.context.next_window_id();
            let (tx, rx) = channel();
            self.context.send(Message::CreateWindow {
                window_id,
                pending,
                after_window_creation: after_window_creation
                    .map(|f| Box::new(f) as Box<dyn Fn(RawWindow) + Send>),
                tx,
            })?;
            rx.recv().map_err(|_| Error::FailedToReceiveMessage)?
        }

        /// 从非主线程请求在指定窗口上创建 CEF webview。
        fn create_webview(
            &self,
            window_id: WindowId,
            pending: PendingWebview<T, Self::Runtime>,
        ) -> Result<DetachedWebview<T, Self::Runtime>> {
            let webview_id = self.context.next_webview_id();
            let (tx, rx) = channel();
            self.context.send(Message::CreateWebview {
                window_id,
                webview_id,
                pending,
                tx,
            })?;
            rx.recv().map_err(|_| Error::FailedToReceiveMessage)?
        }

        /// 把任务转发到 runtime 主线程执行。
        fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
            self.context.send(Message::Task(Box::new(f)))
        }

        fn display_handle(
            &self,
        ) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError>
        {
            Err(raw_window_handle::HandleError::Unavailable)
        }

        fn primary_monitor(&self) -> Result<Option<Monitor>> {
            let snapshot = self
                .context
                .monitors
                .lock()
                .map_err(|_| Error::FailedToGetMonitor)?;
            Ok(snapshot.primary.clone())
        }

        fn monitor_from_point(&self, x: f64, y: f64) -> Result<Option<Monitor>> {
            let snapshot = self
                .context
                .monitors
                .lock()
                .map_err(|_| Error::FailedToGetMonitor)?;
            Ok(snapshot
                .all
                .iter()
                .find(|m| {
                    let pos = m.position;
                    let size = m.size;
                    let (mx, my) = (pos.x as f64, pos.y as f64);
                    x >= mx && y >= my && x < mx + size.width as f64 && y < my + size.height as f64
                })
                .or(snapshot.primary.as_ref())
                .cloned())
        }

        fn available_monitors(&self) -> Result<Vec<Monitor>> {
            let snapshot = self
                .context
                .monitors
                .lock()
                .map_err(|_| Error::FailedToGetMonitor)?;
            Ok(snapshot.all.clone())
        }

        fn cursor_position(&self) -> Result<PhysicalPosition<f64>> {
            Err(Error::FailedToGetCursorPosition)
        }

        fn set_theme(&self, theme: Option<Theme>) {
            let _ = self.context.send(Message::Window(
                0.into(),
                WindowMessage::Set(WindowSet::Theme(theme)),
            ));
        }

        #[cfg(target_os = "macos")]
        fn show(&self) -> Result<()> {
            self.context
                .send(Message::Task(Box::new(crate::app_mac::show)))
        }

        #[cfg(target_os = "macos")]
        fn hide(&self) -> Result<()> {
            self.context
                .send(Message::Task(Box::new(crate::app_mac::hide)))
        }

        fn set_device_event_filter(&self, _filter: DeviceEventFilter) {}

        #[cfg(target_os = "macos")]
        fn fetch_data_store_identifiers<F: FnOnce(Vec<[u8; 16]>) + Send + 'static>(
            &self,
            cb: F,
        ) -> Result<()> {
            self.context
                .send(Message::Task(Box::new(move || cb(Vec::new()))))
        }

        #[cfg(target_os = "macos")]
        fn remove_data_store<F: FnOnce(Result<()>) + Send + 'static>(
            &self,
            _uuid: [u8; 16],
            cb: F,
        ) -> Result<()> {
            self.context
                .send(Message::Task(Box::new(move || cb(Ok(())))))
        }
    }

    fn create_cef_runtime<T: UserEvent>(args: RuntimeInitArgs, any_thread: bool) -> Result<Cef<T>> {
        // 与 dispatch_cef_subprocess 同理:后端必须在 CEF 初始化之前定下。
        #[cfg(target_os = "linux")]
        unsafe {
            std::env::set_var("GDK_BACKEND", linux_ozone_platform());
        }
        // 必须先于 initialize_cef:bootstrap 窗口在 CEF context 初始化回调里
        // 创建,届时 delegate 已经要读取窗口类名。
        #[cfg(target_os = "linux")]
        if let Some(app_id) = args.app_id.clone() {
            let _ = LINUX_WINDOW_CLASS.set(app_id);
        }
        tracing::debug!(
            "runtime init backend=windowed initialized={}",
            CEF_INITIALIZED.with(Cell::get)
        );
        if !CEF_INITIALIZED.with(Cell::get) {
            let mut app = create_cef_app();
            initialize_cef(&mut app)?;
            PREPARED_CEF_APP.with(|prepared| prepared.replace(Some(app)));
            CEF_INITIALIZED.with(|initialized| initialized.set(true));
        }

        let mut builder = EventLoopBuilder::<Message<T>>::with_user_event();
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if any_thread {
            builder.with_any_thread(true);
        }
        #[cfg(target_os = "macos")]
        let _ = any_thread;
        #[cfg(target_os = "linux")]
        if let Some(app_id) = args.app_id {
            builder.with_app_id(app_id);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = &args;
        let event_loop = builder.build();
        // tao 在 build 时装了自己的 app delegate,必须在其之后覆盖,否则 Dock 点击
        // 只会进 tao 那条我们不消费的队列。
        #[cfg(target_os = "macos")]
        crate::app_mac::install_app_delegate();
        let monitors = cef_monitor_snapshot().unwrap_or_else(|| tao_monitor_snapshot(&event_loop));
        tracing::debug!(
            "monitor snapshot source={} primary={:?}",
            if monitors.primary.is_some() {
                "cef"
            } else {
                "tao"
            },
            monitors.primary.as_ref().map(|monitor| (
                monitor.size,
                monitor.scale_factor,
                monitor.work_area,
            )),
        );
        let monitors = Arc::new(Mutex::new(monitors));
        let messages = Arc::new(CefMessageQueue::new());
        let windows = Arc::new(CefWindows(RefCell::new(BTreeMap::new())));
        let webviews = Arc::new(CefWebviews(RefCell::new(BTreeMap::new())));
        let context = CefContext {
            tao_proxy: event_loop.create_proxy(),
            messages,
            main_thread_id: current_thread().id(),
            windows: windows.clone(),
            webviews: webviews.clone(),
            main_runtime: Arc::new(AtomicPtr::new(std::ptr::null_mut())),
            next_window_id: Arc::new(AtomicU32::new(1)),
            next_webview_id: Arc::new(AtomicU32::new(1)),
            next_window_event_id: Arc::new(AtomicU32::new(1)),
            next_webview_event_id: Arc::new(AtomicU32::new(1)),
            monitors,
        };

        Ok(Cef {
            inner: CefRuntime {
                context,
                event_loop,
                windows,
                webviews,
                exit_code: Cell::new(0),
            },
        })
    }

    impl<T: UserEvent> Runtime<T> for Cef<T> {
        type WindowDispatcher = window::CefWindowDispatcher<T>;
        type WebviewDispatcher = webview::CefWebviewDispatcher<T>;
        type Handle = CefHandle<T>;
        type EventLoopProxy = CefEventLoopProxy<T>;

        /// 创建 runtime。
        ///
        fn new(args: RuntimeInitArgs) -> Result<Self> {
            create_cef_runtime(args, false)
        }

        /// 初始化 CEF、创建 tao event loop,并准备 runtime 状态表。
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        fn new_any_thread(args: RuntimeInitArgs) -> Result<Self> {
            create_cef_runtime(args, true)
        }

        /// 创建可用于投递 Tauri 用户事件的代理。
        fn create_proxy(&self) -> Self::EventLoopProxy {
            CefEventLoopProxy {
                context: self.inner.context.clone(),
            }
        }

        /// 获取 runtime handle,供 Tauri 在运行期创建窗口/webview 或退出。
        fn handle(&self) -> Self::Handle {
            CefHandle {
                context: self.inner.context.clone(),
            }
        }

        /// 同步创建窗口。
        ///
        /// 这是 Tauri `Builder::build` 阶段的主路径；因为已经在主线程,可以直接
        /// 调 `create_window_now`。
        fn create_window<F: Fn(RawWindow) + Send + 'static>(
            &self,
            pending: PendingWindow<T, Self>,
            after_window_creation: Option<F>,
        ) -> Result<DetachedWindow<T, Self>> {
            let window_id = self.inner.context.next_window_id();
            self.inner.create_window_now(
                &self.inner.event_loop,
                window_id,
                pending,
                after_window_creation.map(|f| Box::new(f) as Box<dyn Fn(RawWindow) + Send>),
            )
        }

        /// 同步创建 webview。
        fn create_webview(
            &self,
            window_id: WindowId,
            pending: PendingWebview<T, Self>,
        ) -> Result<DetachedWebview<T, Self>> {
            let webview_id = self.inner.context.next_webview_id();
            self.inner
                .create_webview_now(window_id, webview_id, pending)
        }

        fn primary_monitor(&self) -> Option<Monitor> {
            self.inner.context.monitors.lock().ok()?.primary.clone()
        }

        fn monitor_from_point(&self, x: f64, y: f64) -> Option<Monitor> {
            let snapshot = self.inner.context.monitors.lock().ok()?;
            snapshot
                .all
                .iter()
                .find(|monitor| {
                    let position = monitor.position;
                    let size = monitor.size;
                    x >= position.x as f64
                        && y >= position.y as f64
                        && x < position.x as f64 + size.width as f64
                        && y < position.y as f64 + size.height as f64
                })
                .or(snapshot.primary.as_ref())
                .cloned()
        }

        fn available_monitors(&self) -> Vec<Monitor> {
            self.inner
                .context
                .monitors
                .lock()
                .map(|snapshot| snapshot.all.clone())
                .unwrap_or_default()
        }

        fn cursor_position(&self) -> Result<PhysicalPosition<f64>> {
            self.inner
                .event_loop
                .cursor_position()
                .map_err(|_| Error::FailedToGetCursorPosition)
        }

        fn set_theme(&self, theme: Option<Theme>) {
            self.inner
                .event_loop
                .set_theme(theme.map(window::to_tao_theme));
        }

        #[cfg(target_os = "macos")]
        fn set_activation_policy(&mut self, activation_policy: tauri_runtime::ActivationPolicy) {
            crate::app_mac::set_activation_policy(activation_policy);
        }

        #[cfg(target_os = "macos")]
        fn set_activate_ignoring_other_apps(&mut self, ignore: bool) {
            self.inner
                .event_loop
                .set_activate_ignoring_other_apps(ignore);
        }

        #[cfg(target_os = "macos")]
        fn set_dock_visibility(&mut self, visible: bool) {
            crate::app_mac::set_dock_visibility(visible);
        }

        #[cfg(target_os = "macos")]
        fn show(&self) {
            crate::app_mac::show();
        }

        #[cfg(target_os = "macos")]
        fn hide(&self) {
            crate::app_mac::hide();
        }

        fn set_device_event_filter(&mut self, _filter: DeviceEventFilter) {}

        /// 单步驱动 CEF Views 与当前平台消息泵。
        fn run_iteration<F: FnMut(RunEvent<T>) + 'static>(&mut self, callback: F) {
            let mut callback = callback;
            pump_platform_messages();
            do_message_loop_work();
            callback(RunEvent::MainEventsCleared);
        }

        /// 运行 tao 主循环,返回应用退出码。
        fn run_return<F: FnMut(RunEvent<T>) + 'static>(self, callback: F) -> i32 {
            self.inner.run_loop(callback, false)
        }

        /// 运行 tao 主循环并以返回码结束进程。
        fn run<F: FnMut(RunEvent<T>) + 'static>(self, callback: F) {
            let code = self.run_return(callback);
            std::process::exit(code);
        }
    }

    impl<T: UserEvent> CefRuntime<T> {
        /// 在 CEF UI 线程立即创建 Views 窗口,并在需要时同步创建首个 webview。
        fn create_window_now(
            &self,
            event_loop: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
            window_id: WindowId,
            pending: PendingWindow<T, Cef<T>>,
            after_window_creation: Option<Box<dyn Fn(RawWindow) + Send>>,
        ) -> Result<DetachedWindow<T, Cef<T>>> {
            let _ = event_loop;
            self.create_windowed_window_now(window_id, pending, after_window_creation)
        }

        fn create_windowed_window_now(
            &self,
            window_id: WindowId,
            pending: PendingWindow<T, Cef<T>>,
            after_window_creation: Option<Box<dyn Fn(RawWindow) + Send>>,
        ) -> Result<DetachedWindow<T, Cef<T>>> {
            let context = self.context.clone();
            let windows = self.windows.clone();
            let webviews = self.webviews.clone();
            post_cef_ui_task(move || {
                Self::create_windowed_window_on_cef_ui(
                    context,
                    windows,
                    webviews,
                    window_id,
                    pending,
                    after_window_creation,
                )
            })
        }

        fn create_windowed_window_on_cef_ui(
            context: CefContext<T>,
            windows: Arc<CefWindows>,
            webviews: Arc<CefWebviews>,
            window_id: WindowId,
            pending: PendingWindow<T, Cef<T>>,
            after_window_creation: Option<Box<dyn Fn(RawWindow) + Send>>,
        ) -> Result<DetachedWindow<T, Cef<T>>> {
            if let Some(opts) = crate::offscreen::options_for(&pending.label) {
                return Self::create_offscreen_window_on_cef_ui(
                    context, windows, webviews, window_id, pending, opts,
                );
            }
            if after_window_creation.is_some() {
                tracing::warn!("windowed mode cannot expose a tao RawWindow during create_window");
            }

            let label = pending.label.clone();
            let mut pending_webview = pending.webview;
            let use_https_scheme = pending_webview
                .as_ref()
                .map(|w| w.webview_attributes.use_https_scheme)
                .unwrap_or(false);
            let attrs = pending.window_builder.inner.window.clone();
            // Tauri `center: true` 与应用图标:windowed(CEF Views)路径不建 tao 窗口,
            // 需在 delegate 里显式应用(见 on_window_created)。
            let center = pending.window_builder.center;
            let icon = pending.window_builder.icon_rgba.clone().map(Arc::new);
            #[cfg(target_os = "windows")]
            let native_options = WindowsNativeWindowOptions {
                owner_hwnd: pending.window_builder.owner_hwnd,
                parent_hwnd: pending.window_builder.parent_hwnd,
                drag_and_drop: pending.window_builder.drag_and_drop,
                shadow: pending.window_builder.shadow,
            };
            let size = tao_size_to_physical(attrs.inner_size, 1024, 768);
            let position = attrs
                .position
                .map(|position| position.to_physical::<i32>(1.0));
            let initial_bounds = cef::Rect {
                x: position.map(|p| p.x).unwrap_or(0),
                y: position.map(|p| p.y).unwrap_or(0),
                width: size.width as i32,
                height: size.height as i32,
            };
            let initial_scale_factor = display_get_matching_bounds(Some(&initial_bounds), 0)
                .or_else(display_get_primary)
                .map(|display| f64::from(display.device_scale_factor()))
                .unwrap_or(1.0)
                .max(1.0);
            let size_constraints = Arc::new(Mutex::new(CefWindowSizeConstraints::new(
                attrs.inner_size_constraints,
                initial_scale_factor,
            )));
            let shared = Arc::new(Mutex::new(WindowedWindowShared {
                window: None,
                browser_view: None,
                browser_view_attached: false,
                chrome_view: None,
                chrome_view_attached: false,
                quit: windowed_quit(),
                close_requested: false,
                close_confirmed: false,
                #[cfg(target_os = "macos")]
                hide_after_fullscreen_exit: false,
            }));

            let mut detached_webview = None;
            let mut webview_id = None;
            if let Some(webview) = pending_webview.take() {
                let id = context.next_webview_id();
                let label = webview.label.clone();
                let (state, browser_view) =
                    webview::create_cef_browser_view(window_id, id, context.clone(), webview)?;
                shared
                    .lock()
                    .expect("windowed state mutex poisoned")
                    .browser_view = Some(webview::CefBrowserView {
                    inner: browser_view,
                });
                webviews.0.borrow_mut().insert(id, state);
                detached_webview = Some(DetachedWindowWebview {
                    webview: webview::detached_webview(label, window_id, id, context.clone()),
                    use_https_scheme,
                });
                webview_id = Some(id);
            }

            // 窗口事件回流发射器:delegate 在 CEF UI 线程回调里调用,把事件
            // enqueue 成 `Message::CefWindowEvent`,由主循环分发到该窗口 listeners。
            let emitter: WindowEventEmitter = window_event_emitter(window_id, context.clone());
            // 关闭请求投递器:can_close 首次被调用时,向主循环投递
            // `WindowCloseRequested(window_id)`,主循环再发 CloseRequested 给上层裁决。
            let close_requester: Arc<dyn Fn() + Send + Sync> = {
                let context = context.clone();
                Arc::new(move || {
                    let _ = context.enqueue(Message::WindowCloseRequested(window_id));
                })
            };
            let mut delegate = WindowedTopLevelWindowDelegate::new(
                shared.clone(),
                initial_bounds,
                size_constraints.clone(),
                initial_show_state(attrs.visible, attrs.maximized, attrs.fullscreen.is_some()),
                attrs.visible,
                !attrs.decorations,
                attrs.resizable,
                attrs.maximizable,
                attrs.minimizable,
                attrs.closable,
                emitter,
                center,
                icon,
                // 真实 Tauri 窗口:销毁时上报 Destroyed,退出由主循环决定。
                false,
                // 真实 Tauri 窗口:关闭时先发 CloseRequested 询问上层。
                Some(close_requester),
                crate::titlebar::height(&label),
            );
            let window = window_create_top_level(Some(&mut delegate)).ok_or_else(|| {
                tracing::warn!("CEF failed to create a top-level Views window");
                Error::CreateWindow
            })?;
            if attrs.always_on_top {
                window.set_always_on_top(1);
            }
            #[cfg(target_os = "windows")]
            apply_windows_native_window_options(&window, native_options);
            // 拖动 / 缩放 / 弹菜单这些模态循环期间，主循环到不了 `do_message_loop_work()`，
            // 挂个子类用定时器补上（见 `install_modal_pump_subclass`）。
            #[cfg(target_os = "windows")]
            install_modal_pump_subclass(&window);
            // 自绘标题栏的无边框窗口：Chromium 摘掉的系统菜单要自己补回来，否则标题栏上的右键
            // 与 Alt+Space 弹不出系统菜单（见 `restore_frameless_system_menu`）。
            #[cfg(target_os = "windows")]
            if !attrs.decorations && crate::titlebar::height(&label).is_some() {
                restore_frameless_system_menu(&window);
            }
            window.set_title(Some(&CefString::from(attrs.title.as_str())));
            {
                let mut shared = shared.lock().expect("windowed state mutex poisoned");
                shared.window = Some(CefWindow {
                    inner: window.clone(),
                });
                attach_windowed_browser_views(&mut shared, &window);
                layout_windowed_browser_view(&shared, &window);
            }
            if attrs.visible {
                window.show();
            }
            tracing::debug!("windowed top-level CEF window created and attached");

            let mut webviews = Vec::new();
            if let Some(id) = webview_id {
                webviews.push(id);
            }
            windows.0.borrow_mut().insert(
                window_id,
                CefWindowState {
                    label: label.clone(),
                    kind: CefWindowKind::Windowed(WindowedWindowState {
                        shared,
                        size_constraints,
                        title: attrs.title,
                        size,
                        position,
                        resizable: attrs.resizable,
                        maximizable: attrs.maximizable,
                        minimizable: attrs.minimizable,
                        closable: attrs.closable,
                        decorated: attrs.decorations,
                        visible: attrs.visible,
                        fullscreen: attrs.fullscreen.is_some(),
                        maximized: attrs.maximized,
                        minimized: false,
                        focused: attrs.focused,
                        always_on_top: attrs.always_on_top,
                        #[cfg(target_os = "windows")]
                        native_options,
                    }),
                    listeners: Vec::new(),
                    webviews,
                },
            );

            Ok(DetachedWindow {
                id: window_id,
                label,
                dispatcher: window::CefWindowDispatcher { window_id, context },
                webview: detached_webview,
            })
        }

        /// 建离屏窗口（`offscreen.rs`）：不建原生窗口，只建窗口自带的那个 webview 的 windowless browser。
        /// browser 关掉时（`on_before_close`）置 `closed` 并上报 `Destroyed`，主循环照常回收窗口与 webview 状态。
        fn create_offscreen_window_on_cef_ui(
            context: CefContext<T>,
            windows: Arc<CefWindows>,
            webviews: Arc<CefWebviews>,
            window_id: WindowId,
            pending: PendingWindow<T, Cef<T>>,
            mut opts: crate::offscreen::OffscreenOptions,
        ) -> Result<DetachedWindow<T, Cef<T>>> {
            // 应用登记时没给尺寸：铺主显示器
            opts.geometry = opts.geometry.or_primary_display();
            let label = pending.label.clone();
            let attrs = pending.window_builder.inner.window.clone();
            let Some(webview) = pending.webview else {
                tracing::warn!("offscreen window '{label}' has no webview");
                return Err(Error::CreateWindow);
            };
            let use_https_scheme = webview.webview_attributes.use_https_scheme;
            let webview_label = webview.label.clone();
            let webview_id = context.next_webview_id();
            let closed = Arc::new(AtomicBool::new(false));
            let on_closed: webview::OffscreenClosed = {
                let context = context.clone();
                let closed = closed.clone();
                Arc::new(move || {
                    closed.store(true, Ordering::Release);
                    let _ = context.enqueue(Message::CefWindowEvent(
                        window_id,
                        WindowEvent::Destroyed,
                    ));
                })
            };
            let (state, browser) = webview::create_cef_offscreen_browser(
                window_id,
                webview_id,
                context.clone(),
                webview,
                &opts,
                on_closed,
            )?;
            if !attrs.visible {
                if let Some(host) = browser.browser.host() {
                    host.was_hidden(1);
                }
            }
            webviews.0.borrow_mut().insert(webview_id, state);
            windows.0.borrow_mut().insert(
                window_id,
                CefWindowState {
                    label: label.clone(),
                    kind: CefWindowKind::Offscreen(OffscreenWindowState {
                        browser,
                        title: attrs.title,
                        visible: attrs.visible,
                        closed,
                    }),
                    listeners: Vec::new(),
                    webviews: vec![webview_id],
                },
            );
            tracing::debug!("offscreen window '{label}' created");
            Ok(DetachedWindow {
                id: window_id,
                label,
                dispatcher: window::CefWindowDispatcher {
                    window_id,
                    context: context.clone(),
                },
                webview: Some(DetachedWindowWebview {
                    webview: webview::detached_webview(webview_label, window_id, webview_id, context),
                    use_https_scheme,
                }),
            })
        }

        /// 在已存在的 CEF Views 窗口上创建 BrowserView。
        fn create_webview_now(
            &self,
            window_id: WindowId,
            webview_id: WebviewId,
            pending: PendingWebview<T, Cef<T>>,
        ) -> Result<DetachedWebview<T, Cef<T>>> {
            self.create_windowed_webview_now(window_id, webview_id, pending)
        }

        fn create_windowed_webview_now(
            &self,
            window_id: WindowId,
            webview_id: WebviewId,
            pending: PendingWebview<T, Cef<T>>,
        ) -> Result<DetachedWebview<T, Cef<T>>> {
            let context = self.context.clone();
            let windows = self.windows.clone();
            let webviews = self.webviews.clone();
            post_cef_ui_task(move || {
                Self::create_windowed_webview_on_cef_ui(
                    context, windows, webviews, window_id, webview_id, pending,
                )
            })
        }

        fn create_windowed_webview_on_cef_ui(
            context: CefContext<T>,
            windows: Arc<CefWindows>,
            webviews: Arc<CefWebviews>,
            window_id: WindowId,
            webview_id: WebviewId,
            pending: PendingWebview<T, Cef<T>>,
        ) -> Result<DetachedWebview<T, Cef<T>>> {
            let label = pending.label.clone();
            if matches!(
                windows.0.borrow().get(&window_id).map(|w| &w.kind),
                Some(CefWindowKind::Offscreen(_))
            ) {
                tracing::warn!("offscreen windows host only their own webview; '{label}' rejected");
                return Err(Error::CreateWebview(Box::new(std::io::Error::other(
                    "offscreen windows host only their own webview",
                ))));
            }
            let (state, browser_view) =
                webview::create_cef_browser_view(window_id, webview_id, context.clone(), pending)?;
            let mut window_states = windows.0.borrow_mut();
            let Some(window) = window_states.get_mut(&window_id) else {
                return Err(Error::WindowNotFound);
            };
            let CefWindowKind::Windowed(windowed) = &mut window.kind else {
                return Err(Error::WindowNotFound);
            };
            let mut view = View::from(&browser_view);
            {
                let mut shared = windowed
                    .shared
                    .lock()
                    .expect("windowed state mutex poisoned");
                let is_chrome = label.ends_with("-navbar");
                if is_chrome {
                    shared.chrome_view = Some(webview::CefBrowserView {
                        inner: browser_view.clone(),
                    });
                    shared.chrome_view_attached = false;
                } else {
                    shared.browser_view = Some(webview::CefBrowserView {
                        inner: browser_view.clone(),
                    });
                    shared.browser_view_attached = false;
                }
                if let Some(window) = shared.window.as_ref() {
                    if is_chrome {
                        // 导航栏插到最上方(index 0),内容在其下方;随后切换为垂直
                        // BoxLayout 接管布局(取代默认 fill,否则两个 BrowserView 都会
                        // 铺满、导航栏盖住内容并居中显示)。
                        window.inner.add_child_view_at(Some(&mut view), 0);
                        apply_surf_chrome_layout(&shared, &window.inner);
                        shared.chrome_view_attached = true;
                    } else {
                        window.inner.add_child_view(Some(&mut view));
                        layout_windowed_browser_view(&shared, &window.inner);
                        shared.browser_view_attached = true;
                    }
                }
            }
            window.webviews.push(webview_id);
            drop(window_states);
            webviews.0.borrow_mut().insert(webview_id, state);

            Ok(webview::detached_webview(
                label, window_id, webview_id, context,
            ))
        }

        /// CEF Views 的外部消息泵。
        ///
        /// 这条路径不进入 tao `run_return`:CEF Views 自己创建真实窗口,并且
        /// Linux 上必须持续泵 GLib/X11；Windows 上必须持续泵 Win32 messages。
        /// Tauri runtime 消息从 `CefContext` 队列 drain。
        fn run_loop<F: FnMut(RunEvent<T>) + 'static>(mut self, mut callback: F, once: bool) -> i32 {
            tracing::debug!("windowed pure CEF platform pump started");
            let runtime_ptr = &mut self as *mut Self;
            self.context
                .main_runtime
                .store(runtime_ptr, Ordering::Release);
            callback(RunEvent::Ready);

            let quit = windowed_quit();
            loop {
                let mut control_flow = ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(if once { 0 } else { 1 }),
                );
                self.drain_messages(&self.event_loop, &mut callback, &mut control_flow);
                #[cfg(target_os = "macos")]
                if let Some(has_visible_windows) = crate::app_mac::take_pending_reopen() {
                    callback(RunEvent::Reopen {
                        has_visible_windows,
                    });
                }
                callback(RunEvent::MainEventsCleared);
                let did_platform_work = pump_platform_messages();
                do_message_loop_work();

                if matches!(control_flow, ControlFlow::Exit) || once || quit.load(Ordering::Acquire)
                {
                    tracing::debug!(
                        "run loop exiting (control_flow_exit={} once={once} quit={})",
                        matches!(control_flow, ControlFlow::Exit),
                        quit.load(Ordering::Acquire),
                    );
                    break;
                }
                if !did_platform_work {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }

            callback(RunEvent::Exit);
            tracing::debug!("RunEvent::Exit dispatched; closing remaining CEF windows");

            // `cef_shutdown()` 前必须先销毁所有 CEF 窗口/浏览器,否则 CEF 内部的
            // ObserverList 仍挂着 observer,shutdown 时 CHECK `observers_.empty()`
            // 崩溃(实测:托盘退出 / app.exit() 直接 break 出主循环时,壁纸窗口等
            // 仍存活)。协议:对每个存活窗口置 `close_confirmed` 绕过 CloseRequested
            // 裁决 → 锁外 `close()` 走 CEF 销毁握手 → 泵消息直到全部
            // `on_window_destroyed`,再短暂排空 browser/子系统 teardown。
            // 离屏窗口没有 Views 窗口：直接关 browser，等 on_before_close 置 closed。
            let mut remaining = Vec::new();
            let mut remaining_offscreen = Vec::new();
            for state in self.windows.0.borrow().values() {
                match &state.kind {
                    CefWindowKind::Windowed(w) => remaining.push(w.shared.clone()),
                    CefWindowKind::Offscreen(o) => {
                        if let Some(host) = o.browser.browser.host() {
                            host.close_browser(1);
                        }
                        remaining_offscreen.push(o.closed.clone());
                    }
                }
            }
            for shared in &remaining {
                let cef_window = {
                    let mut s = shared.lock().expect("windowed state mutex poisoned");
                    s.close_confirmed = true;
                    s.window.as_ref().map(|w| w.inner.clone())
                };
                if let Some(window) = cef_window {
                    window.close();
                }
            }
            let close_deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < close_deadline {
                let all_destroyed = remaining
                    .iter()
                    .all(|shared| shared.lock().map(|s| s.window.is_none()).unwrap_or(true))
                    && remaining_offscreen
                        .iter()
                        .all(|closed| closed.load(Ordering::Acquire));
                if all_destroyed {
                    break;
                }
                pump_platform_messages();
                do_message_loop_work();
                std::thread::sleep(Duration::from_millis(1));
            }
            // 窗口销毁后 browser/IO 线程的 teardown 仍在飞行,继续泵到连续 idle。
            let drain_deadline = Instant::now() + Duration::from_secs(1);
            let mut idle_streak = 0u32;
            while Instant::now() < drain_deadline {
                let did_platform_work = pump_platform_messages();
                do_message_loop_work();
                if did_platform_work {
                    idle_streak = 0;
                } else {
                    idle_streak += 1;
                    if idle_streak >= 50 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            tracing::debug!("windows destroyed; calling cef shutdown");

            shutdown();
            tracing::debug!("CEF shutdown complete");
            self.context
                .main_runtime
                .store(std::ptr::null_mut(), Ordering::Release);
            self.exit_code.get()
        }

        /// 主线程上的同步 runtime 调用必须立即执行。
        ///
        /// Tauri 会在 `RunEvent::Ready` 回调里通过 `RuntimeHandle` 创建配置窗口；
        /// 如果这时仍把消息投回同一个 tao loop 并等待回复，会造成主线程自锁。
        fn handle_main_thread_message(&self, message: Message<T>) -> Result<()> {
            match message {
                Message::Task(task) => task(),
                Message::CreateWindow {
                    window_id,
                    pending,
                    after_window_creation,
                    tx,
                } => {
                    let _ = tx.send(self.create_window_now(
                        &self.event_loop,
                        window_id,
                        pending,
                        after_window_creation,
                    ));
                }
                Message::CreateWebview {
                    window_id,
                    webview_id,
                    pending,
                    tx,
                } => {
                    let _ = tx.send(self.create_webview_now(window_id, webview_id, pending));
                }
                Message::Window(window_id, message) => {
                    self.handle_window_message(window_id, message, &self.event_loop);
                }
                Message::Webview(webview_id, message) => {
                    self.handle_webview_message(webview_id, message);
                }
                message @ (Message::UserEvent(_)
                | Message::RequestExit(_)
                | Message::CefWindowEvent(..)
                | Message::CefWebviewEvent(..)
                | Message::WindowCloseRequested(_)) => {
                    self.context.enqueue(message)?;
                }
                Message::Wake => {}
            }
            Ok(())
        }

        /// 处理 runtime 内部消息。
        ///
        /// 这是跨线程请求进入主线程后的统一入口。
        fn drain_messages<F: FnMut(RunEvent<T>) + 'static>(
            &self,
            target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
            callback: &mut F,
            control_flow: &mut ControlFlow,
        ) {
            while let Some(message) = self.context.pop_message() {
                self.handle_message(target, message, callback, control_flow);
                if matches!(*control_flow, ControlFlow::Exit) {
                    break;
                }
            }
        }

        fn handle_message<F: FnMut(RunEvent<T>) + 'static>(
            &self,
            target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
            message: Message<T>,
            callback: &mut F,
            control_flow: &mut ControlFlow,
        ) {
            match message {
                Message::UserEvent(event) => callback(RunEvent::UserEvent(event)),
                Message::Wake => {}
                Message::Task(task) => task(),
                Message::RequestExit(code) => {
                    let (tx, rx) = channel();
                    callback(RunEvent::ExitRequested {
                        code: Some(code),
                        tx,
                    });
                    if !matches!(rx.try_recv(), Ok(ExitRequestedEventAction::Prevent)) {
                        self.exit_code.set(code);
                        *control_flow = ControlFlow::Exit;
                    }
                }
                Message::CreateWindow {
                    window_id,
                    pending,
                    after_window_creation,
                    tx,
                } => {
                    let _ = tx.send(self.create_window_now(
                        target,
                        window_id,
                        pending,
                        after_window_creation,
                    ));
                }
                Message::CreateWebview {
                    window_id,
                    webview_id,
                    pending,
                    tx,
                } => {
                    let _ = tx.send(self.create_webview_now(window_id, webview_id, pending));
                }
                Message::Window(window_id, message) => {
                    self.handle_window_message(window_id, message, target)
                }
                Message::Webview(webview_id, message) => {
                    self.handle_webview_message(webview_id, message)
                }
                Message::CefWindowEvent(window_id, event) => {
                    let destroyed = matches!(event, WindowEvent::Destroyed);
                    self.emit_mapped_window_event(window_id, event, callback);
                    if destroyed {
                        self.handle_window_destroyed(window_id, callback, control_flow);
                    }
                }
                Message::WindowCloseRequested(window_id) => {
                    self.handle_window_close_requested(window_id, callback);
                }
                Message::CefWebviewEvent(webview_id, event) => {
                    self.emit_webview_event(webview_id, &event);
                }
            }
        }

        /// 把 webview 事件分发给该 webview 的 listeners。先把 listener 列表**临时 move 出**再调用:
        /// listener(Tauri 的处理器、应用注册的回调)可能同步回调 runtime(如 eval),主线程上会内联进
        /// `handle_webview_message`,不能在持有 webviews 借用时调用。调用期间新登记的 listener 合并回去。
        fn emit_webview_event(&self, webview_id: WebviewId, event: &WebviewEvent) {
            let listeners = {
                let mut webviews = self.webviews.0.borrow_mut();
                let Some(state) = webviews.get_mut(&webview_id) else {
                    return;
                };
                std::mem::take(&mut state.listeners)
            };
            for (_, listener) in &listeners {
                listener(event);
            }
            let mut webviews = self.webviews.0.borrow_mut();
            if let Some(state) = webviews.get_mut(&webview_id) {
                let added = std::mem::replace(&mut state.listeners, listeners);
                state.listeners.extend(added);
            }
        }

        /// 某个 CEF Views 窗口已销毁(用户点 X 或 `window.close()` 都汇聚到
        /// `on_window_destroyed`)。按 `tauri-runtime-wry` 语义处理:从注册表移除
        /// 该窗口及其 webview;仅当已无任何窗口时才发 `RunEvent::ExitRequested`,
        /// 未被上层拦截才真正退出消息循环。这样关闭单个子窗口/主窗口都不会无条件
        /// 终止进程,是否退出交由 Tauri 应用层(可 `prevent_exit`)决定。
        fn handle_window_destroyed<F: FnMut(RunEvent<T>) + 'static>(
            &self,
            window_id: WindowId,
            callback: &mut F,
            control_flow: &mut ControlFlow,
        ) {
            let Some(state) = self.windows.0.borrow_mut().remove(&window_id) else {
                return;
            };
            if let CefWindowKind::Offscreen(offscreen) = &state.kind {
                offscreen.browser.view.unregister();
            }
            // 连带回收该窗口的 webview 状态(协议表由 on_browser_destroyed 自清)。
            {
                let mut webviews = self.webviews.0.borrow_mut();
                for webview_id in &state.webviews {
                    webviews.remove(webview_id);
                }
            }
            if self.windows.0.borrow().is_empty() {
                let (tx, rx) = channel();
                callback(RunEvent::ExitRequested { code: None, tx });
                if !matches!(rx.try_recv(), Ok(ExitRequestedEventAction::Prevent)) {
                    *control_flow = ControlFlow::Exit;
                }
            }
        }

        /// 按 `tauri-runtime-wry` 语义处理关窗请求:
        ///
        /// 1. 调用该窗口的所有 per-window listeners + `RunEvent::WindowEvent::CloseRequested`
        /// 2. 读取 `signal_tx` 裁决:被拦截则复位状态(窗口留存);未被拦截则置
        ///    `close_confirmed=true` 并调 `cef_window.close()` 重进 `can_close`
        ///    的「已确认」分支,完成真正的 CEF 销毁握手。
        ///
        /// **锁序安全**:在调用 `cef_window.close()` 前已释放 `shared` mutex,
        /// 避免 `close()` 同步回调 `can_close` 时再次锁定同一 Mutex 造成死锁。
        fn handle_window_close_requested<F: FnMut(RunEvent<T>) + 'static>(
            &self,
            window_id: WindowId,
            callback: &mut F,
        ) {
            let (tx, rx) = channel::<bool>();
            // 取出 label / shared,并把 listeners **临时 move 出**(置空),以便在
            // **不持有 self.windows 借用**的情况下调用它们。
            //
            // 必须如此:Tauri 注册的 per-window listener 里含 crawler 的
            // `window.hide()` —— 它在主线程上同步走 `send` → `handle_window_message`
            // → `self.windows.0.borrow_mut()`。若我们调用 listener 时仍持有 windows
            // 的不可变借用,就会 RefCell 双借用 panic。wry 因 listeners 是
            // `Arc<Mutex<_>>` 可 clone 句柄后丢借用;此处 listeners 非 Arc,故改用
            // mem::take。
            let (label, shared, listeners) = {
                let mut windows = self.windows.0.borrow_mut();
                let Some(state) = windows.get_mut(&window_id) else {
                    return;
                };
                // 关窗请求只来自 Views 窗口的 can_close；离屏窗口的关闭直接关 browser，不走这里
                let CefWindowKind::Windowed(ref w) = state.kind else {
                    return;
                };
                let shared = w.shared.clone();
                let label = state.label.clone();
                let listeners = std::mem::take(&mut state.listeners);
                (label, shared, listeners)
                // windows 借用在此块结束时释放
            };

            // 不持 windows 借用地分发 CloseRequested
            for (_, listener) in &listeners {
                listener(&WindowEvent::CloseRequested {
                    signal_tx: tx.clone(),
                });
            }

            // 放回 listeners:其间若有 AddEventListener 追加到(已被清空的)列表,
            // 合并保留,避免丢失。
            {
                let mut windows = self.windows.0.borrow_mut();
                if let Some(state) = windows.get_mut(&window_id) {
                    let added = std::mem::replace(&mut state.listeners, listeners);
                    state.listeners.extend(added);
                }
            }

            // callback 同样在无 windows 借用下调用
            callback(RunEvent::WindowEvent {
                label,
                event: WindowEvent::CloseRequested { signal_tx: tx },
            });

            let prevented = matches!(rx.try_recv(), Ok(true));

            let cef_window_opt = {
                let mut s = shared.lock().expect("windowed state mutex poisoned");
                if prevented {
                    // 上层拦截:复位状态,窗口留存,下次关闭仍走完整流程
                    s.close_requested = false;
                    None
                } else {
                    // 未被拦截:确认销毁
                    s.close_confirmed = true;
                    s.window.as_ref().map(|w| w.inner.clone())
                }
                // mutex guard 在此块结束时释放
            };

            if let Some(cef_window) = cef_window_opt {
                // 锁已释放,再调 close() 不会与 can_close 形成死锁
                cef_window.close();
            }
        }

        /// 把一个已映射好的 Tauri `WindowEvent` 分发给该窗口的 listeners +
        /// `RunEvent::WindowEvent`。事件由 CEF Views 回流到消息队列。
        ///
        /// 同 [`Self::handle_window_close_requested`]：listeners 临时 move 出来，**不持 windows 借用**地调用
        /// listeners 与 callback。listener 里同步调窗口 API（如 `Focused` 时读 `is_visible`）在主线程上会就地走
        /// `handle_window_message` → `windows.borrow_mut()`，持着借用就 RefCell 双借用 panic；wry 允许这样调。
        fn emit_mapped_window_event<F: FnMut(RunEvent<T>) + 'static>(
            &self,
            window_id: WindowId,
            mapped: WindowEvent,
            callback: &mut F,
        ) {
            let (label, listeners) = {
                let mut windows = self.windows.0.borrow_mut();
                let Some(state) = windows.get_mut(&window_id) else {
                    return;
                };
                (state.label.clone(), std::mem::take(&mut state.listeners))
            };

            for (_, listener) in &listeners {
                listener(&mapped);
            }

            // 放回 listeners：其间 AddEventListener 追加到（已清空的）列表的合并保留；窗口已不在就随之丢弃
            {
                let mut windows = self.windows.0.borrow_mut();
                if let Some(state) = windows.get_mut(&window_id) {
                    let added = std::mem::replace(&mut state.listeners, listeners);
                    state.listeners.extend(added);
                }
            }

            callback(RunEvent::WindowEvent {
                label,
                event: mapped,
            });
        }

        /// 处理某个窗口的 getter/setter/listener 消息。
        fn handle_window_message(
            &self,
            window_id: WindowId,
            message: WindowMessage,
            target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
        ) {
            let mut windows = self.windows.0.borrow_mut();
            let Some(state) = windows.get_mut(&window_id) else {
                return;
            };
            match message {
                WindowMessage::AddEventListener(id, listener) => {
                    state.listeners.push((id, listener));
                }
                WindowMessage::Get(kind, tx) => {
                    let _ = tx.send(self.window_get(state, kind, target));
                }
                WindowMessage::MonitorFromPoint(tx, x, y) => {
                    let _ = tx.send(target.monitor_from_point(x, y));
                }
                WindowMessage::SetFullscreenOnMonitor(position) => {
                    if let Some(monitor) = find_monitor_for_physical_position(target, position) {
                        // CEF 没有“指定显示器全屏”接口：先退出旧全屏并移动到目标屏，
                        // 再调用同一条 CEF Views 全屏路径，得到等价行为。
                        apply_window_set(&mut state.kind, WindowSet::Fullscreen(false));
                        apply_window_set(
                            &mut state.kind,
                            WindowSet::Position(Position::Physical(monitor.position())),
                        );
                        apply_window_set(&mut state.kind, WindowSet::Fullscreen(true));
                    }
                }
                WindowMessage::Set(WindowSet::Taskbar(update)) => {
                    apply_taskbar(&state.kind, target, update);
                }
                WindowMessage::Set(set) => apply_window_set(&mut state.kind, set),
                WindowMessage::Center => {
                    if let CefWindowKind::Windowed(window) = &state.kind {
                        window.with_cef_window(|w| w.center_window(None));
                    }
                }
                WindowMessage::RequestUserAttention(_) => {}
            }
        }

        /// 执行窗口 getter,返回装箱结果供 dispatcher downcast。
        fn window_get(
            &self,
            state: &CefWindowState,
            kind: WindowGetterKind,
            target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
        ) -> Result<Box<dyn Any + Send>> {
            let window = match &state.kind {
                CefWindowKind::Windowed(window) => window,
                CefWindowKind::Offscreen(offscreen) => {
                    return offscreen_window_get(offscreen, kind, target)
                }
            };
            let value: Box<dyn Any + Send> = match kind {
                WindowGetterKind::ScaleFactor => Box::new(
                    window
                        .with_cef_window(|w| w.display().map(|d| d.device_scale_factor() as f64))
                        .flatten()
                        .unwrap_or(1.0),
                ),
                // inner 是客户区，outer 是窗口 bounds；只有带客户端装饰的窗口两者不同
                // （差出来的是阴影边距，见 `FrameInsets`）。
                WindowGetterKind::InnerPosition | WindowGetterKind::OuterPosition => Box::new(
                    window
                        .with_cef_window(|w| {
                            let p = w.position();
                            let insets = if matches!(kind, WindowGetterKind::InnerPosition) {
                                client_frame_insets(w)
                            } else {
                                FrameInsets::default()
                            };
                            PhysicalPosition::new(p.x + insets.left, p.y + insets.top)
                        })
                        .or(window.position)
                        .unwrap_or(PhysicalPosition::new(0, 0)),
                ),
                WindowGetterKind::InnerSize | WindowGetterKind::OuterSize => Box::new(
                    window
                        .with_cef_window(|w| {
                            let s = w.size();
                            let insets = if matches!(kind, WindowGetterKind::InnerSize) {
                                client_frame_insets(w)
                            } else {
                                FrameInsets::default()
                            };
                            PhysicalSize::new(
                                (s.width - insets.width()).max(0) as u32,
                                (s.height - insets.height()).max(0) as u32,
                            )
                        })
                        .unwrap_or(window.size),
                ),
                WindowGetterKind::IsFullscreen => Box::new(
                    window
                        .with_cef_window(|w| w.is_fullscreen() != 0)
                        .unwrap_or(window.fullscreen),
                ),
                WindowGetterKind::IsMinimized => Box::new(
                    window
                        .with_cef_window(|w| w.is_minimized() != 0)
                        .unwrap_or(window.minimized),
                ),
                WindowGetterKind::IsMaximized => Box::new(
                    window
                        .with_cef_window(|w| w.is_maximized() != 0)
                        .unwrap_or(window.maximized),
                ),
                WindowGetterKind::IsFocused => Box::new(
                    window
                        .with_cef_window(|w| w.is_active() != 0)
                        .unwrap_or(window.focused),
                ),
                WindowGetterKind::IsDecorated => Box::new(window.decorated),
                WindowGetterKind::IsResizable => Box::new(window.resizable),
                WindowGetterKind::IsMaximizable => Box::new(window.maximizable),
                WindowGetterKind::IsMinimizable => Box::new(window.minimizable),
                WindowGetterKind::IsClosable => Box::new(window.closable),
                WindowGetterKind::IsVisible => Box::new(
                    window
                        .with_cef_window(|w| w.is_visible() != 0)
                        .unwrap_or(window.visible),
                ),
                WindowGetterKind::IsEnabled => Box::new(true),
                WindowGetterKind::IsAlwaysOnTop => Box::new(
                    window
                        .with_cef_window(|w| w.is_always_on_top() != 0)
                        .unwrap_or(window.always_on_top),
                ),
                WindowGetterKind::Title => Box::new(window.title.clone()),
                WindowGetterKind::CurrentMonitor => {
                    Box::new(current_monitor_for_cef_window(window, target))
                }
                WindowGetterKind::PrimaryMonitor => Box::new(target.primary_monitor()),
                WindowGetterKind::AvailableMonitors => {
                    Box::new(target.available_monitors().collect::<Vec<_>>())
                }
                #[cfg(target_os = "linux")]
                WindowGetterKind::GtkWindow | WindowGetterKind::GtkBox => {
                    // CEF windowed runtime owns a top-level CEF Views window,
                    // so there is no GTK ApplicationWindow/default vbox to expose.
                    return Err(Error::CreateWindow);
                }
                WindowGetterKind::RawWindowHandle => {
                    Box::new(raw_window_handle_for_cef_window(window))
                }
                WindowGetterKind::Theme => Box::new(Theme::Light),
            };
            Ok(value)
        }

        /// 处理某个 CEF webview 的运行期操作。
        fn handle_webview_message(&self, webview_id: WebviewId, message: WebviewMessage) {
            let mut webviews = self.webviews.0.borrow_mut();
            let Some(state) = webviews.get_mut(&webview_id) else {
                return;
            };
            match message {
                WebviewMessage::AddEventListener(id, listener) => {
                    state.listeners.push((id, listener))
                }
                WebviewMessage::Get(kind, tx) => {
                    let _ = tx.send(webview_get(state, kind));
                }
                WebviewMessage::WithWebview(f) => f(Box::new(())),
                WebviewMessage::OpenDevTools => {
                    if let Some(host) = state.resolve_browser().and_then(|b| b.host()) {
                        host.show_dev_tools(
                            Some(&WindowInfo::default()),
                            None,
                            Some(&BrowserSettings::default()),
                            None,
                        );
                    }
                }
                WebviewMessage::CloseDevTools => {
                    if let Some(host) = state.resolve_browser().and_then(|b| b.host()) {
                        host.close_dev_tools();
                    }
                }
                WebviewMessage::Navigate(url) => {
                    if let Some(frame) = state.resolve_browser().and_then(|b| b.main_frame()) {
                        frame.load_url(Some(&CefString::from(url.as_str())));
                        state.url = url;
                    }
                }
                WebviewMessage::Reload => {
                    if let Some(browser) = state.resolve_browser() {
                        browser.reload();
                    }
                }
                WebviewMessage::Close => {
                    if let Some(host) = state.resolve_browser().and_then(|b| b.host()) {
                        host.close_browser(1);
                    }
                }
                WebviewMessage::SetSize(size) => {
                    let (w, h) = match size {
                        Size::Physical(s) => (s.width, s.height),
                        Size::Logical(s) => (s.width as u32, s.height as u32),
                    };
                    if let Some(browser_view) = &state.browser_view {
                        browser_view.inner.set_bounds(Some(&cef::Rect {
                            x: 0,
                            y: 0,
                            width: w as i32,
                            height: h as i32,
                        }));
                    }
                }
                WebviewMessage::SetFocus => {
                    if let Some(host) = state.resolve_browser().and_then(|b| b.host()) {
                        host.set_focus(1);
                    }
                }
                WebviewMessage::SetVisible(visible) => {
                    if let Some(browser_view) = &state.browser_view {
                        browser_view.inner.set_visible(i32::from(visible));
                    }
                    if let Some(host) = state.offscreen.as_ref().and_then(|o| o.browser.host()) {
                        host.was_hidden(i32::from(!visible));
                    }
                    state.visible = visible;
                }
                WebviewMessage::Eval(script) => {
                    if let Some(frame) = state.resolve_browser().and_then(|b| b.main_frame()) {
                        frame.execute_java_script(
                            Some(&CefString::from(script.as_str())),
                            Some(&CefString::from(state.url.as_str())),
                            0,
                        );
                    }
                }
                WebviewMessage::EvalInSubframe(subframe_id, script) => {
                    let frame = state.resolve_browser().and_then(|browser| {
                        browser.frame_by_identifier(Some(&CefString::from(subframe_id.as_str())))
                    });
                    match frame.filter(|frame| frame.is_valid() == 1) {
                        Some(frame) => {
                            let url = frame.url();
                            frame.execute_java_script(
                                Some(&CefString::from(script.as_str())),
                                Some(&CefString::from(&url)),
                                0,
                            );
                        }
                        // frame 已销毁:与主 frame 导航后 eval 落空一致,静默丢弃
                        None => tracing::trace!(
                            "eval target frame no longer exists: {}",
                            subframe_id.as_str()
                        ),
                    }
                }
                WebviewMessage::SetAutoResize(auto_resize) => state.auto_resize = auto_resize,
                WebviewMessage::SetZoom(scale_factor) => {
                    if let Some(host) = state.resolve_browser().and_then(|b| b.host()) {
                        host.set_zoom_level(scale_factor);
                    }
                }
            }
        }
    }

    /// 执行 webview getter,返回装箱结果供 dispatcher downcast。
    fn webview_get(
        state: &webview::CefWebviewState,
        kind: WebviewGetterKind,
    ) -> Result<Box<dyn Any + Send>> {
        let value: Box<dyn Any + Send> = match kind {
            WebviewGetterKind::Url => Box::new(state.url.clone()),
            WebviewGetterKind::Size => {
                if let Some(browser_view) = &state.browser_view {
                    let size = browser_view.inner.size();
                    Box::new(PhysicalSize::new(
                        size.width.max(1) as u32,
                        size.height.max(1) as u32,
                    ))
                } else if let Some(offscreen) = &state.offscreen {
                    let (width, height) = offscreen.view.geometry().physical_size();
                    Box::new(PhysicalSize::new(width, height))
                } else {
                    Box::new(PhysicalSize::new(1, 1))
                }
            }
            WebviewGetterKind::DevToolsOpen => Box::new(
                state
                    .resolve_browser()
                    .and_then(|browser| browser.host())
                    .is_some_and(|host| host.has_dev_tools() == 1),
            ),
        };
        Ok(value)
    }

    #[cfg(target_os = "linux")]
    fn pump_glib(main_context: &MainContext) -> bool {
        let mut did_glib_work = false;
        while main_context.pending() {
            did_glib_work |= main_context.iteration(false);
        }
        did_glib_work
    }

    fn pump_platform_messages() -> bool {
        #[cfg(target_os = "linux")]
        {
            return pump_glib(&MainContext::default());
        }

        #[cfg(target_os = "windows")]
        {
            return pump_windows_messages();
        }

        #[cfg(target_os = "macos")]
        {
            return crate::app_mac::pump_events();
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            false
        }
    }

    #[cfg(target_os = "windows")]
    fn pump_windows_messages() -> bool {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };

        let mut did_work = false;
        unsafe {
            let mut msg = std::mem::zeroed::<MSG>();
            while PeekMessageW(&mut msg, 0 as HWND, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                did_work = true;
            }
        }
        did_work
    }

    fn post_cef_ui_task<R, F>(task: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce() -> Result<R> + Send + 'static,
    {
        // 必须先等 CEF browser-process 上下文初始化完成,否则在 `on_context_initialized`
        // 之前发起的 `browser_view_create` / `window_create_top_level` 会因上下文未就绪
        // 而卡死(post 的任务在 do_message_loop_work 里 FIFO 执行,可能排在
        // on_context_initialized 之前)。在 UI 线程上同步 pump 直到 flag 置位。
        {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !WINDOWED_CONTEXT_INITIALIZED.load(Ordering::Acquire) {
                if Instant::now() >= deadline {
                    tracing::warn!("timed out waiting for windowed CEF context initialization");
                    return Err(Error::CreateWindow);
                }
                pump_platform_messages();
                do_message_loop_work();
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        let (tx, rx) = channel();
        let callback: CefUiTaskCallback = Box::new(move || {
            let _ = tx.send(task());
        });
        let mut task = CefUiTask::new(Arc::new(Mutex::new(Some(callback))));
        if post_task(ThreadId::UI, Some(&mut task)) == 0 {
            return Err(Error::CreateWindow);
        }

        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(result) => return result,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err(Error::FailedToReceiveMessage);
                }
            }
            pump_platform_messages();
            do_message_loop_work();
            std::thread::sleep(Duration::from_millis(1));
        }

        Err(Error::CreateWindow)
    }

    fn tao_size_to_physical(
        size: Option<tao::dpi::Size>,
        default_w: u32,
        default_h: u32,
    ) -> PhysicalSize<u32> {
        size.map(|size| size.to_physical::<u32>(1.0))
            .unwrap_or_else(|| PhysicalSize::new(default_w, default_h))
    }

    fn runtime_size_to_physical(size: Size) -> PhysicalSize<u32> {
        match size {
            Size::Physical(size) => size,
            Size::Logical(size) => PhysicalSize::new(size.width as u32, size.height as u32),
        }
    }

    fn runtime_size_to_pixel_units(size: Size) -> (tao::dpi::PixelUnit, tao::dpi::PixelUnit) {
        match size {
            Size::Physical(size) => (
                tao::dpi::PhysicalUnit::new(size.width).into(),
                tao::dpi::PhysicalUnit::new(size.height).into(),
            ),
            Size::Logical(size) => (
                tao::dpi::LogicalUnit::new(size.width).into(),
                tao::dpi::LogicalUnit::new(size.height).into(),
            ),
        }
    }

    fn runtime_constraints_to_tao(
        constraints: tauri_runtime::window::WindowSizeConstraints,
    ) -> tao::window::WindowSizeConstraints {
        tao::window::WindowSizeConstraints {
            min_width: constraints.min_width,
            min_height: constraints.min_height,
            max_width: constraints.max_width,
            max_height: constraints.max_height,
        }
    }

    fn refresh_cef_window_size_constraints(window: &cef::Window) {
        window.invalidate_layout();
        let bounds = window.bounds();
        window.set_bounds(Some(&bounds));
    }

    fn runtime_position_to_physical(position: Position) -> PhysicalPosition<i32> {
        match position {
            Position::Physical(position) => position,
            Position::Logical(position) => {
                PhysicalPosition::new(position.x as i32, position.y as i32)
            }
        }
    }

    /// 窗口的**几何**初始状态。与"是否显示"无关 —— 后者见
    /// `WindowedTopLevelWindowDelegate::initially_visible`。
    ///
    /// `ShowState::HIDDEN` 只在 macOS 表示"隐藏(无 dock 缩略图)";其他平台 CEF 的
    /// `window_view.cc` 会把 `CEF_SHOW_STATE_HIDDEN` 翻译成 `kMinimized`,窗口以
    /// 最小化状态创建后再也画不出东西。所以这里只在 macOS 上报 HIDDEN。
    fn initial_show_state(visible: bool, maximized: bool, fullscreen: bool) -> ShowState {
        #[cfg(target_os = "macos")]
        if !visible {
            return ShowState::HIDDEN;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = visible;

        if fullscreen {
            ShowState::FULLSCREEN
        } else if maximized {
            ShowState::MAXIMIZED
        } else {
            ShowState::NORMAL
        }
    }

    fn current_monitor_for_cef_window<T: UserEvent>(
        window: &WindowedWindowState,
        target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
    ) -> Option<tao::monitor::MonitorHandle> {
        let (x, y) = window.with_cef_window(|w| {
            let bounds = w
                .display()
                .map(|display| display.bounds())
                .unwrap_or_else(|| w.bounds());
            (
                bounds.x as f64 + (bounds.width.max(0) as f64 / 2.0),
                bounds.y as f64 + (bounds.height.max(0) as f64 / 2.0),
            )
        })?;
        target.monitor_from_point(x, y)
    }

    fn find_monitor_for_physical_position<T: UserEvent>(
        target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
        position: PhysicalPosition<f64>,
    ) -> Option<tao::monitor::MonitorHandle> {
        target.available_monitors().find(|monitor| {
            let monitor_position = monitor.position();
            let monitor_size = monitor.size();
            let left = f64::from(monitor_position.x);
            let top = f64::from(monitor_position.y);
            position.x >= left
                && position.x < left + f64::from(monitor_size.width)
                && position.y >= top
                && position.y < top + f64::from(monitor_size.height)
        })
    }

    fn raw_window_handle_for_cef_window(
        window: &WindowedWindowState,
    ) -> std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError> {
        window
            .with_cef_window(raw_window_handle_from_cef_window)
            .unwrap_or(Err(raw_window_handle::HandleError::Unavailable))
    }

    #[cfg(target_os = "windows")]
    fn raw_window_handle_from_cef_window(
        window: &cef::Window,
    ) -> std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError> {
        use std::num::NonZeroIsize;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWLP_HINSTANCE};

        let hwnd = window.window_handle().0 as isize;
        let Some(hwnd) = NonZeroIsize::new(hwnd) else {
            return Err(raw_window_handle::HandleError::Unavailable);
        };

        let mut handle = raw_window_handle::Win32WindowHandle::new(hwnd);
        let hinstance = unsafe {
            GetWindowLongPtrW(
                hwnd.get() as windows_sys::Win32::Foundation::HWND,
                GWLP_HINSTANCE,
            )
        };
        handle.hinstance = NonZeroIsize::new(hinstance);
        Ok(SendRawWindowHandle(
            raw_window_handle::RawWindowHandle::Win32(handle),
        ))
    }

    #[cfg(target_os = "linux")]
    fn raw_window_handle_from_cef_window(
        window: &cef::Window,
    ) -> std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError> {
        let window = window.window_handle();
        if window == 0 {
            return Err(raw_window_handle::HandleError::Unavailable);
        }
        Ok(SendRawWindowHandle(
            raw_window_handle::RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(
                window,
            )),
        ))
    }

    #[cfg(target_os = "macos")]
    fn raw_window_handle_from_cef_window(
        window: &cef::Window,
    ) -> std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError> {
        // macOS 上 `cef_window_handle_t` 即 `NSView*`（CefWindow 的根视图）。
        // tauri 的 `ns_window()` 期望拿到 `AppKit` 句柄，再经 `view.window()`
        // 反推 NSWindow，故这里必须回传 NSView 指针而非 Unavailable。
        let ns_view = window.window_handle();
        let Some(ns_view) = std::ptr::NonNull::new(ns_view) else {
            return Err(raw_window_handle::HandleError::Unavailable);
        };
        Ok(SendRawWindowHandle(
            raw_window_handle::RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(
                ns_view,
            )),
        ))
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    fn raw_window_handle_from_cef_window(
        _window: &cef::Window,
    ) -> std::result::Result<SendRawWindowHandle, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }

    #[cfg(target_os = "windows")]
    fn apply_windows_native_window_options(
        window: &cef::Window,
        options: WindowsNativeWindowOptions,
    ) {
        use windows_sys::Win32::{
            Foundation::HWND,
            UI::{
                Shell::DragAcceptFiles,
                WindowsAndMessaging::{SetParent, SetWindowLongPtrW, GWLP_HWNDPARENT},
            },
        };

        let hwnd = window.window_handle().0 as HWND;
        if hwnd == 0 as HWND {
            return;
        }

        unsafe {
            if let Some(parent) = options.parent_hwnd.filter(|hwnd| *hwnd != 0) {
                SetParent(hwnd, parent as HWND);
            } else if let Some(owner) = options.owner_hwnd.filter(|hwnd| *hwnd != 0) {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
            }

            DragAcceptFiles(hwnd, i32::from(options.drag_and_drop));
        }

        if let Some(_enabled) = options.shadow {
            // CEF Views does not expose a runtime shadow toggle. Decorated
            // top-level windows keep the OS default shadow; frameless shadow
            // policy is decided by CEF when the native HWND is created.
        }
    }

    /// 给自绘标题栏的无边框窗口补回 `WS_SYSMENU`（只有登记过 [`crate::custom_titlebar`] 的窗口调）。
    ///
    /// Chromium 建窗时对 `remove_standard_frame` 的窗口一律摘掉
    /// `WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION | WS_SYSMENU`
    /// （`ui/views/widget/widget_hwnd_utils.cc` 的 `CalculateWindowStylesFromInitParams`），之后
    /// `HWNDMessageHandler::SizeConstraintsChanged()` 按 delegate 把前三个加了回来，唯独不碰 `WS_SYSMENU`，
    /// 所以这一位永远是关的。没有它 `GetSystemMenu()` 返回 NULL，Chromium 在标题栏上的右键与 Alt+Space 最终走到
    /// `ShowSystemMenuAtScreenPixelLocation()` 的 `TrackPopupMenu(NULL, …)`，什么都不弹 —— 表现就是「右键标题栏
    /// 没反应」。Chrome 自己不受影响：它不用原生菜单，`BrowserDesktopWindowTreeHostWin` 走 Views 版的
    /// `ShowCustomSystemMenu()`，而 CEF 的窗口没有那一套（`DesktopWindowTreeHostWin::ShowCustomSystemMenu()`
    /// 是空实现、`UsesNativeSystemMenu()` 恒为真）。
    ///
    /// 补上之后窗口不会多画任何东西：非客户区仍由 `WM_NCCALCSIZE` 吃掉，标准帧不画；这一位只决定有没有系统菜单。
    /// 有边框的窗口本来就带着它，壁纸窗口无边框但没登记标题栏，都不进这里。
    #[cfg(target_os = "windows")]
    fn restore_frameless_system_menu(window: &cef::Window) {
        use windows_sys::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_STYLE, WS_SYSMENU},
        };

        let hwnd = window.window_handle().0 as HWND;
        if hwnd == 0 as HWND {
            return;
        }
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if style == 0 || (style as u32 & WS_SYSMENU) != 0 {
                return;
            }
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_SYSMENU as isize);
        }
        tracing::debug!("frameless window: restored WS_SYSMENU for the system menu");
    }

    /// 模态循环期间驱动 CEF 的定时器 id 与子类 id（只在本窗口内有效，取同一个值）。
    #[cfg(target_os = "windows")]
    const MODAL_PUMP_ID: usize = 0x4B42_5547; // "KBUG"
    /// 模态循环里多久给 CEF 一次时间片（毫秒）。系统定时器的实际精度约 15.6 ms，这里取下限。
    #[cfg(target_os = "windows")]
    const MODAL_PUMP_INTERVAL_MS: u32 = 10;

    /// 模态循环（拖动 / 缩放 / 菜单）期间给 CEF 喂时间片的窗口子类过程。
    ///
    /// `WM_TIMER` 是少数在模态循环里照样派发的消息，借它调 [`do_message_loop_work`]。
    #[cfg(target_os = "windows")]
    unsafe extern "system" fn modal_pump_subclass_proc(
        hwnd: windows_sys::Win32::Foundation::HWND,
        msg: u32,
        wparam: windows_sys::Win32::Foundation::WPARAM,
        lparam: windows_sys::Win32::Foundation::LPARAM,
        _subclass_id: usize,
        _ref_data: usize,
    ) -> windows_sys::Win32::Foundation::LRESULT {
        use windows_sys::Win32::UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass},
            WindowsAndMessaging::{
                KillTimer, SetTimer, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP,
                WM_EXITSIZEMOVE, WM_NCDESTROY, WM_TIMER,
            },
        };

        match msg {
            // 进入模态循环：到松手为止，主循环的 `DispatchMessageW` 都不会返回。
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                SetTimer(hwnd, MODAL_PUMP_ID, MODAL_PUMP_INTERVAL_MS, None);
            }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                KillTimer(hwnd, MODAL_PUMP_ID);
            }
            // 我们自己的定时器：给 CEF 一次时间片后消费掉，不往下传。
            WM_TIMER if wparam == MODAL_PUMP_ID => {
                do_message_loop_work();
                return 0;
            }
            // 窗口没了就把定时器与子类一起摘掉（Windows 要求在这条消息里 remove）。
            WM_NCDESTROY => {
                KillTimer(hwnd, MODAL_PUMP_ID);
                RemoveWindowSubclass(hwnd, Some(modal_pump_subclass_proc), MODAL_PUMP_ID);
                crate::taskbar::win::forget(hwnd as isize);
            }
            // 任务栏按钮重建了（窗口隐藏后再显示、Explorer 重启）：把这个窗口的任务栏进度补设上去。
            _ if msg == crate::taskbar::win::taskbar_button_created_message() => {
                crate::taskbar::win::reapply(hwnd as isize);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    /// 给顶层窗口挂上模态循环的泵（三种窗口都挂：畅游、爬虫窗口拖边缩放时一样会卡）。
    ///
    /// 拖标题栏、拖边缩放、弹系统菜单时，Windows 在 `DefWindowProc` 里跑自己的模态循环，
    /// `run_loop` 卡在 `DispatchMessageW` 里出不来，期间
    /// [`do_message_loop_work`] 一次都不执行：CEF 的 UI 线程停摆，窗口尺寸被系统改了
    /// （Aero Snap、从最大化拖下来）页面也不会重新布局，直到松手才一次性重绘。
    /// 子类在模态循环开始时起一个定时器，用 `WM_TIMER` 把这段时间补上，同 cefclient 的
    /// `root_window_win.cc`。CEF Views 的窗口过程在 CEF 里，我们只能子类化、不能替换。
    #[cfg(target_os = "windows")]
    fn install_modal_pump_subclass(window: &cef::Window) {
        use windows_sys::Win32::{Foundation::HWND, UI::Shell::SetWindowSubclass};

        let hwnd = window.window_handle().0 as HWND;
        if hwnd == 0 as HWND {
            return;
        }
        unsafe {
            SetWindowSubclass(hwnd, Some(modal_pump_subclass_proc), MODAL_PUMP_ID, 0);
        }
    }

    /// 把 runtime 的窗口命令映射到 CEF Views API。
    fn apply_window_set(kind: &mut CefWindowKind, set: WindowSet) {
        match kind {
            CefWindowKind::Windowed(window) => apply_windowed_window_set(window, set),
            CefWindowKind::Offscreen(window) => apply_offscreen_window_set(window, set),
        }
    }

    /// 离屏窗口只认显示 / 隐藏、尺寸、标题与关闭；其余对没有原生窗口的 browser 没有意义，忽略。
    fn apply_offscreen_window_set(window: &mut OffscreenWindowState, set: WindowSet) {
        let host = window.browser.browser.host();
        match set {
            WindowSet::Title(v) => window.title = v,
            WindowSet::Show => {
                if let Some(host) = &host {
                    host.was_hidden(0);
                }
                window.visible = true;
            }
            WindowSet::Hide => {
                if let Some(host) = &host {
                    host.was_hidden(1);
                }
                window.visible = false;
            }
            WindowSet::Close | WindowSet::Destroy => {
                if let Some(host) = &host {
                    host.close_browser(1);
                }
                window.visible = false;
            }
            WindowSet::Size(v) => {
                let mut geometry = window.browser.view.geometry();
                let scale = geometry.scale_factor.max(0.01);
                let (width, height) = match v {
                    Size::Logical(s) => (s.width, s.height),
                    Size::Physical(s) => (s.width as f64 / scale, s.height as f64 / scale),
                };
                geometry.width = width.round().max(1.0) as u32;
                geometry.height = height.round().max(1.0) as u32;
                window.browser.view.set_geometry(geometry);
                if let Some(host) = &host {
                    host.was_resized();
                }
            }
            _ => {}
        }
    }

    /// 离屏窗口的 getter：几何取视图，位置恒为原点，显示器取主屏。
    fn offscreen_window_get<T: UserEvent>(
        window: &OffscreenWindowState,
        kind: WindowGetterKind,
        target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
    ) -> Result<Box<dyn Any + Send>> {
        let geometry = window.browser.view.geometry();
        let (width, height) = geometry.physical_size();
        let value: Box<dyn Any + Send> = match kind {
            WindowGetterKind::ScaleFactor => Box::new(geometry.scale_factor),
            WindowGetterKind::InnerPosition | WindowGetterKind::OuterPosition => {
                Box::new(PhysicalPosition::new(0, 0))
            }
            WindowGetterKind::InnerSize | WindowGetterKind::OuterSize => {
                Box::new(PhysicalSize::new(width, height))
            }
            WindowGetterKind::IsFullscreen
            | WindowGetterKind::IsMinimized
            | WindowGetterKind::IsMaximized
            | WindowGetterKind::IsFocused
            | WindowGetterKind::IsDecorated
            | WindowGetterKind::IsResizable
            | WindowGetterKind::IsMaximizable
            | WindowGetterKind::IsMinimizable
            | WindowGetterKind::IsAlwaysOnTop => Box::new(false),
            WindowGetterKind::IsClosable | WindowGetterKind::IsEnabled => Box::new(true),
            WindowGetterKind::IsVisible => Box::new(window.visible),
            WindowGetterKind::Title => Box::new(window.title.clone()),
            WindowGetterKind::CurrentMonitor | WindowGetterKind::PrimaryMonitor => {
                Box::new(target.primary_monitor())
            }
            WindowGetterKind::AvailableMonitors => {
                Box::new(target.available_monitors().collect::<Vec<_>>())
            }
            #[cfg(target_os = "linux")]
            WindowGetterKind::GtkWindow | WindowGetterKind::GtkBox => {
                return Err(Error::CreateWindow);
            }
            WindowGetterKind::RawWindowHandle => Box::new(Err::<
                SendRawWindowHandle,
                raw_window_handle::HandleError,
            >(
                raw_window_handle::HandleError::Unavailable
            )),
            WindowGetterKind::Theme => Box::new(Theme::Light),
        };
        Ok(value)
    }

    fn apply_windowed_window_set(window: &mut WindowedWindowState, set: WindowSet) {
        // 取出 owned `cef::Window`(引用计数 clone)后**立即释放 `shared` 锁**:
        // 后续所有 CEF 窗口操作(hide/show/maximize/close…)都不持锁调用,避免它们
        // 同步回调(如 on_window_bounds_changed / on_window_destroyed,均要 shared.lock())
        // 时在同一线程对非可重入 Mutex 二次加锁而死锁。需要写 shared 的分支(Destroy)
        // 在分支内用一次性短锁。
        let cef_window = {
            let shared = window.shared.lock().expect("windowed state mutex poisoned");
            shared.window.as_ref().map(|w| w.inner.clone())
        };
        match set {
            WindowSet::Resizable(v) => window.resizable = v,
            WindowSet::Enabled(_) => {}
            WindowSet::Maximizable(v) => window.maximizable = v,
            WindowSet::Minimizable(v) => window.minimizable = v,
            WindowSet::Closable(v) => window.closable = v,
            WindowSet::Title(v) => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.set_title(Some(&CefString::from(v.as_str())));
                }
                window.title = v;
            }
            WindowSet::Maximize => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.maximize();
                }
                window.maximized = true;
                window.minimized = false;
            }
            WindowSet::Unmaximize => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.restore();
                }
                window.maximized = false;
            }
            WindowSet::Minimize => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.minimize();
                }
                window.minimized = true;
            }
            WindowSet::Unminimize => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.restore();
                }
                window.minimized = false;
            }
            WindowSet::Show => {
                // 退出全屏的过渡还没结束时又要显示:撤销那次待办的隐藏(窗口仍会退出全屏)
                #[cfg(target_os = "macos")]
                {
                    window
                        .shared
                        .lock()
                        .expect("windowed state mutex poisoned")
                        .hide_after_fullscreen_exit = false;
                }
                if let Some(ref cef_window) = cef_window {
                    cef_window.show();
                }
                window.visible = true;
            }
            WindowSet::Hide => {
                if let Some(ref cef_window) = cef_window {
                    // macOS 原生全屏的窗口独占一个 Space;Chromium 隐藏窗口只做 `orderOut:`、不管全屏,
                    // 窗口没了 Space 却留着,整块屏变黑。先退出全屏,过渡结束后在
                    // `on_window_fullscreen_transition` 里再隐藏。
                    #[cfg(target_os = "macos")]
                    if cef_window.is_fullscreen() != 0 {
                        window
                            .shared
                            .lock()
                            .expect("windowed state mutex poisoned")
                            .hide_after_fullscreen_exit = true;
                        cef_window.set_fullscreen(0);
                        window.fullscreen = false;
                        window.visible = false;
                        return;
                    }
                    cef_window.hide();
                }
                window.visible = false;
            }
            WindowSet::Close => {
                // 可拦截关闭:不强制设 close_confirmed,走 CloseRequested 门。
                // 锁已在上方释放,close() 不持锁调用。
                if let Some(cef_window) = cef_window {
                    cef_window.close();
                }
                window.visible = false;
            }
            WindowSet::Destroy => {
                // 强制销毁(不可拦截):用一次性短锁置 close_confirmed 跳过
                // CloseRequested,随后不持锁调用 close()。
                window
                    .shared
                    .lock()
                    .expect("windowed state mutex poisoned")
                    .close_confirmed = true;
                if let Some(cef_window) = cef_window {
                    cef_window.close();
                }
                window.visible = false;
            }
            WindowSet::Decorations(v) => window.decorated = v,
            WindowSet::AlwaysOnBottom(_) => {}
            WindowSet::AlwaysOnTop(v) => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.set_always_on_top(i32::from(v));
                }
                window.always_on_top = v;
            }
            WindowSet::VisibleOnAllWorkspaces(_) => {}
            WindowSet::ContentProtected(_) => {}
            WindowSet::Size(v) => {
                let size = runtime_size_to_physical(v);
                if let Some(ref cef_window) = cef_window {
                    // Tauri 的 `set_size` 设的是客户区，窗口 bounds 还要加上阴影边距。
                    let insets = client_frame_insets(cef_window);
                    cef_window.set_bounds(Some(&cef::Rect {
                        x: window.position.map(|p| p.x).unwrap_or(0),
                        y: window.position.map(|p| p.y).unwrap_or(0),
                        width: size.width as i32 + insets.width(),
                        height: size.height as i32 + insets.height(),
                    }));
                }
                window.size = size;
            }
            WindowSet::MinSize(size) => {
                let mut constraints = window
                    .size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned");
                (constraints.inner.min_width, constraints.inner.min_height) = size
                    .map(runtime_size_to_pixel_units)
                    .map(|(width, height)| (Some(width), Some(height)))
                    .unwrap_or((None, None));
                drop(constraints);
                if let Some(ref cef_window) = cef_window {
                    refresh_cef_window_size_constraints(cef_window);
                }
            }
            WindowSet::MaxSize(size) => {
                let mut constraints = window
                    .size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned");
                (constraints.inner.max_width, constraints.inner.max_height) = size
                    .map(runtime_size_to_pixel_units)
                    .map(|(width, height)| (Some(width), Some(height)))
                    .unwrap_or((None, None));
                drop(constraints);
                if let Some(ref cef_window) = cef_window {
                    refresh_cef_window_size_constraints(cef_window);
                }
            }
            WindowSet::SizeConstraints(constraints) => {
                window
                    .size_constraints
                    .lock()
                    .expect("window size constraints mutex poisoned")
                    .inner = runtime_constraints_to_tao(constraints);
                if let Some(ref cef_window) = cef_window {
                    refresh_cef_window_size_constraints(cef_window);
                }
            }
            WindowSet::Position(v) => {
                let position = runtime_position_to_physical(v);
                if let Some(ref cef_window) = cef_window {
                    // 只挪位置，尺寸保持窗口当前的 bounds：`window.size` 记的是 `set_size` 给的客户区尺寸，
                    // 带客户端装饰的窗口 bounds 比它大一圈阴影边距，拿它设 bounds 会把窗口缩小。
                    cef_window.set_position(Some(&cef::Point {
                        x: position.x,
                        y: position.y,
                    }));
                }
                window.position = Some(position);
            }
            WindowSet::Fullscreen(v) => {
                // 又要进全屏:之前因隐藏发起的退出全屏不再接着隐藏
                #[cfg(target_os = "macos")]
                if v {
                    window
                        .shared
                        .lock()
                        .expect("windowed state mutex poisoned")
                        .hide_after_fullscreen_exit = false;
                }
                if let Some(ref cef_window) = cef_window {
                    cef_window.set_fullscreen(i32::from(v));
                }
                window.fullscreen = v;
            }
            WindowSet::Focus => {
                if let Some(ref cef_window) = cef_window {
                    cef_window.activate();
                }
                window.focused = true;
            }
            WindowSet::Focusable(_) => {}
            WindowSet::Icon(rgba, width, height) => {
                if let Some(ref cef_window) = cef_window {
                    apply_window_icon(cef_window, &rgba, width, height);
                }
            }
            WindowSet::SkipTaskbar(_) => {}
            WindowSet::CursorGrab(_) => {}
            WindowSet::CursorVisible(_) => {}
            WindowSet::CursorIcon(_) => {}
            WindowSet::CursorPosition(_) => {}
            WindowSet::IgnoreCursorEvents(_) => {}
            WindowSet::StartDragging => {}
            WindowSet::StartResizeDragging(_) => {}
            WindowSet::Theme(_) => {}
            // 在 `handle_window_message` 里处理（要事件循环目标），不会走到这里。
            WindowSet::Taskbar(_) => {}
        }
    }

    /// 任务栏进度与角标（见 [`crate::taskbar`]）。Windows 按这个窗口的 HWND 设进度，离屏窗口没有任务栏按钮；
    /// macOS 设 Dock 图标，应用级、与窗口无关。Linux 在 dispatcher 里直接发信号，不会走到这里。
    #[allow(unused_variables)]
    fn apply_taskbar<T: UserEvent>(
        kind: &CefWindowKind,
        target: &tao::event_loop::EventLoopWindowTarget<Message<T>>,
        update: crate::taskbar::TaskbarUpdate,
    ) {
        #[cfg(target_os = "windows")]
        if let (CefWindowKind::Windowed(window), crate::taskbar::TaskbarUpdate::Progress(progress)) =
            (kind, update)
        {
            // 先取出 HWND、放掉 `shared` 锁再调 COM：STA 上的跨进程调用等待期间会派发窗口消息，
            // 回调里再锁 `shared` 就是同线程二次加锁。
            if let Some(hwnd) = window.with_cef_window(|w| w.window_handle().0 as isize) {
                crate::taskbar::win::set_progress(hwnd, progress);
            }
        }
        #[cfg(target_os = "macos")]
        crate::taskbar::apply_dock(target, update);
    }
}

pub use imp::*;
