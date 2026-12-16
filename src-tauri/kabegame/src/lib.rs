// Shared modules (local + web)
pub(crate) mod core_init;

#[cfg(any(feature = "web", not(target_os = "android")))]
pub(crate) mod web;

// Web mode entry
#[cfg(feature = "web")]
mod web_assets;

// Local (Tauri native) modules
#[cfg(not(feature = "web"))]
mod commands;

/// 构建变体上报（web/android/standard）。web 与桌面路径共用，故不随 web/not-web 门控。
mod build_mode;
/// 命令行（`kabegame --cli …`），只有桌面版编进来。
#[cfg(feature = "cli")]
mod cli;
mod debug_ingest;
pub mod logging_setup;
mod plugin_file_server;

#[cfg(target_os = "android")]
mod android_window_host;
#[cfg(all(not(feature = "web"), target_os = "android"))]
mod content_io_provider;
#[cfg(not(target_os = "android"))]
mod drag_export;
#[cfg(any(not(target_os = "android"), not(feature = "web")))]
mod http_server;
mod ipc;
#[cfg(all(not(feature = "web"), target_os = "linux"))]
mod linux_desktop;
/// Linux：合成器的主显示设备，与按它对齐 Vulkan 设备（`main` 里调用）。
#[cfg(all(feature = "standard", target_os = "linux"))]
pub mod linux_gpu;
#[cfg(not(target_os = "android"))]
mod mcp_capabilities;
#[cfg(not(target_os = "android"))]
mod mcp_server;
pub mod startup;
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
mod taskbar_progress;
#[cfg(all(not(feature = "web"), not(mobile)))]
mod tray;
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
mod updater;
#[cfg(not(feature = "web"))]
mod utils;
#[cfg(not(feature = "web"))]
mod wallpaper;
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
mod web_server_service;
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
mod window_title;
#[cfg(feature = "wpe")]
mod wpe_media;

// ---- local-only imports ----
#[cfg(not(feature = "web"))]
use commands::*;

/// 本次构建实际使用的 Tauri `Runtime` 具体类型。
///
/// 用于**不能带自由泛型 `<R>` 的场景**(全局单例 `static`、长期持有 `AppHandle`
/// 的结构体)。命令/函数仍优先用 `<R: Runtime>` 泛型;只有像 `WallpaperRotator`
/// 这种存进全局 `OnceLock` 的才用本别名。
///
/// 桌面 standard/light → CEF;Android → Wry。两条 run 路径分别用
/// `Builder::<Cef<EventLoopMessage>>` / `Builder::default()`,与此别名一致。
#[cfg(all(
    not(feature = "web"),
    any(target_os = "linux", target_os = "windows", target_os = "macos"),
    feature = "standard"
))]
pub(crate) type AppRuntime = tauri_runtime_kbcef::Cef<tauri::EventLoopMessage>;
#[cfg(all(
    not(feature = "web"),
    not(all(
        any(target_os = "linux", target_os = "windows", target_os = "macos"),
        feature = "standard"
    ))
))]
pub(crate) type AppRuntime = tauri::Wry;
#[cfg(not(feature = "web"))]
use core::fmt;
#[cfg(target_os = "android")]
use http_server::get_http_server_base_url;
use startup::*;
use std::process;
#[cfg(not(feature = "web"))]
use tauri::{AppHandle, Emitter, Listener, Manager};
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
use tauri_plugin_global_shortcut::GlobalShortcutExt;

#[cfg(all(not(feature = "web"), not(target_os = "android")))]
use crate::ipc::handlers::dispatch_request;
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
use kabegame_core::ipc::events::{AppEvent, AppEventKind};
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
use kabegame_core::ipc::server::{EventBroadcaster, SubscriptionManager};
#[cfg(all(not(feature = "web"), not(target_os = "android")))]
use kabegame_core::storage::organize::OrganizeService;

use std::net::SocketAddr;

/// 启动分三段（见 `cocs/storage/DB_MIGRATIONS_AND_BACKFILLS.md`）：
///
/// 1. [`init_pre`]（主线程、毫秒级）：Settings / i18n / 事件广播、事件循环、启动进度转发与主窗口。
///    主窗口先显示前端的启动页（Init app），它只读 `get_startup_state` / `startup-progress`。
/// 2. `core_init::init_heavy_globals`（桌面与 Android 在独立线程）：插件、Storage（迁移 + 阻塞回填）、
///    调度器与各 Service。
/// 3. [`init_post`]（经 `run_on_main_thread` 回主线程）：托盘、壁纸、下载 worker、IPC / Web 服务等；
///    随后启动后台回填并置 `Ready`，启动页卸载、挂载主界面。任一步失败置 `Failed`，启动页显示错误。
#[cfg(not(feature = "web"))]
fn init(
    app: &mut tauri::App<crate::AppRuntime>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let app_handle = app.app_handle().clone();
    init_pre(&app_handle)?;
    std::thread::Builder::new()
        .name("kabegame-init".to_string())
        .spawn(move || run_heavy_init(app_handle))
        .map_err(|e| format!("Failed to spawn init thread: {e}"))?;
    Ok(())
}

#[cfg(feature = "web")]
fn init() -> std::result::Result<(), Box<dyn std::error::Error>> {
    crate::core_init::init_headless_paths()?;
    init_pre()?;
    crate::core_init::init_heavy_globals()?;
    init_post()?;
    // web 的服务端在监听前已初始化完；后台回填照常启动（这里在 tokio runtime 上下文内）。
    if let Err(e) = kabegame_core::storage::backfill_service::BackfillService::global()
        .start_pending(kabegame_core::storage::Storage::global())
    {
        tracing::warn!("启动后台回填失败: {e}");
    }
    kabegame_core::storage::startup_state::set(
        kabegame_core::storage::startup_state::StartupPhase::Ready,
    );
    Ok(())
}

/// 重型初始化线程：heavy → 回主线程 init_post → 后台回填 → Ready；失败置 Failed。
#[cfg(not(feature = "web"))]
fn run_heavy_init(app_handle: AppHandle<crate::AppRuntime>) {
    use kabegame_core::storage::startup_state::{self, StartupPhase};

    // 重型初始化里的 panic 不能让线程静默退出（启动页会一直转圈），统一转成 Failed。
    let heavy =
        std::panic::catch_unwind(crate::core_init::init_heavy_globals).unwrap_or_else(|panic| {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic");
            Err(format!("初始化线程 panic: {detail}"))
        });
    let result = heavy.and_then(|()| {
        startup::run_on_main_thread_sync(&app_handle, |app| {
            init_post(&app).map_err(|e| e.to_string())
        })
    });
    match result {
        Ok(()) => {
            // start_pending 需要 tokio 上下文；它只读一次待办列表就返回，作业在 blocking 线程池里跑。
            let started = tauri::async_runtime::block_on(async {
                kabegame_core::storage::backfill_service::BackfillService::global()
                    .start_pending(kabegame_core::storage::Storage::global())
            });
            if let Err(e) = started {
                tracing::warn!("启动后台回填失败: {e}");
            }
            startup_state::set(StartupPhase::Ready);
            tracing::info!("Startup ready");
        }
        Err(error) => {
            tracing::error!("应用初始化过程中出现了错误！:{}", error);
            startup_state::set(StartupPhase::Failed {
                message: error.clone(),
            });
            // 没有主窗口（--minimized 自启动）时看不到启动页的错误，回落原生对话框。
            if app_handle.get_webview_window("main").is_none() {
                utils::show_error(
                    &app_handle,
                    kabegame_i18n::t!("dialog.initFatalError", detail = error),
                );
            }
        }
    }
}

/// 主线程、毫秒级：重型初始化之前必须就绪的部分。
fn init_pre(
    #[cfg(not(feature = "web"))] app_handle: &AppHandle<crate::AppRuntime>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    // AppPaths 此时已就绪（桌面 / Android 由 pathes 插件 setup 初始化，web 在 init 里先初始化）。
    crate::logging_setup::attach_log_dir();
    if let Some(note) = kabegame_core::crawler::proxy::desktop_proxy_note() {
        tracing::info!("没有代理环境变量，按桌面的代理设置走代理（{note}）");
    }
    crate::core_init::init_fast_globals()?;
    kabegame_core::kb_debug!(
        std::env::var("KABEGAME_DEBUG_SESSION_ID").unwrap_or_else(|_| "backend".to_string()),
        "backend_started",
        serde_json::json!({
            "pid": process::id(),
            "feature_web": cfg!(feature = "web"),
            "debug_assertions": cfg!(debug_assertions),
        }),
    );

    // 事件管线只依赖 EventBroadcaster，提前启动。
    start_event_loop(
        #[cfg(not(feature = "web"))]
        app_handle.clone(),
    );
    start_event_forward_task();
    #[cfg(not(feature = "web"))]
    start_startup_progress_forwarder(app_handle.clone());

    // 场景宿主（apps/wpe-scene 的 file: iframe）的 capability：按宿主 index.html 的确切地址注册，
    // 要先于任何宿主 iframe 调 IPC。
    #[cfg(feature = "wpe")]
    if let Err(e) = crate::wallpaper::wpe_scene_host::register_capability(app_handle) {
        tracing::warn!("场景宿主 capability 注册失败: {e}");
    }

    // 托盘有没有地方显示：托盘本身到 init_post 才建，但启动页阶段关闭主窗口就要按它判断（隐藏还是退出）
    #[cfg(all(not(target_os = "android"), not(feature = "web")))]
    tray::detect_tray_host();

    // 命令行带 --minimized 时不创建主窗口，避免窗口闪现；托盘/IPC 显示时由 ensure_main_window 再创建
    #[cfg(all(not(target_os = "android"), not(feature = "web")))]
    if !startup::is_auto_startup() {
        if let Err(e) = create_main_window(app_handle) {
            return Err(Box::new(std::io::Error::other(e)));
        }
    }
    // CEF Chrome ProcessSingleton：并发双开（如开机自启竞态，IPC 单例守卫因 socket
    // 未就绪而双双放行）时，第二个实例的启动会被转交到本进程（runtime 已拦截 Chrome
    // 默认的「弹一个浏览器窗口」）。这里把它转成与 IPC AppShowWindow / AppImportPlugin
    // 相同的应用语义（见 ipc/handlers/mod.rs）。只碰窗口，不依赖重型全局单例，随主窗口一起尽早安装。
    #[cfg(all(
        not(feature = "web"),
        any(target_os = "linux", target_os = "windows", target_os = "macos"),
        feature = "standard"
    ))]
    {
        let app_handle = app_handle.clone();
        tauri_runtime_kbcef::set_already_running_app_relaunch_handler(move |argv| {
            let app_handle = app_handle.clone();
            // 回调在 CEF UI 线程（主线程）上；窗口操作转投异步上下文，与 IPC 处理器一致。
            tauri::async_runtime::spawn(async move {
                // 发起方带 --minimized（开机自启）时尊重其静默意图，不弹主窗口；
                // 用户手动再次启动（无该参数）才与 IPC AppShowWindow 一致地显示主窗口。
                if !argv.iter().any(|arg| arg == "--minimized") {
                    if let Err(e) = startup::ensure_main_window(app_handle.clone()) {
                        tracing::warn!("显示主窗口失败: {}", e);
                    }
                }
                if let Some(path) = argv.iter().skip(1).find(|arg| arg.ends_with(".kgpg")) {
                    let _ = app_handle
                        .emit("app-import-plugin", serde_json::json!({ "kgpgPath": path }));
                }
            });
        });
    }
    Ok(())
}

/// 把启动进度 watch 转发成 `startup-progress` 事件，直到 Ready / Failed。
#[cfg(not(feature = "web"))]
fn start_startup_progress_forwarder(app_handle: AppHandle<crate::AppRuntime>) {
    tauri::async_runtime::spawn(async move {
        let mut rx = kabegame_core::storage::startup_state::subscribe();
        loop {
            let phase = rx.borrow_and_update().clone();
            let _ = app_handle.emit("startup-progress", &phase);
            if phase.is_terminal() || rx.changed().await.is_err() {
                break;
            }
        }
    });
}

/// 全局单例就绪之后的启动步骤（原 `init()` 中 `init_globals` 之后、建窗之外的全部步骤）。
/// 桌面与 Android 在主线程执行。
fn init_post(
    #[cfg(not(feature = "web"))] app_handle: &AppHandle<crate::AppRuntime>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(feature = "web"))]
    commands::surf_session::clear_stale_sessions();
    // 在初始化全局状态后、初始化壁纸控制器前，检测并缓存 Linux 桌面环境
    #[cfg(all(target_os = "linux", not(feature = "web")))]
    {
        crate::linux_desktop::init_linux_desktop();
    }

    // Linux 读不到全局光标：壁纸鼠标回传 socket 在启动时就起（不只插件模式），主窗口登记成外部光标来源。插件模式下 Plasma
    // 壁纸插件把桌面上的鼠标发进来，主窗口的页面也经 `push_window_pointer` 发进来，图库预览里的网页 / 场景壁纸靠它注入。
    #[cfg(all(target_os = "linux", feature = "standard"))]
    {
        let app = app_handle.clone();
        crate::wallpaper::manager::pointer_socket::ensure_started(move || {
            crate::wallpaper::manager::pointer_socket::main_window_probe(app)
        });
    }

    // 三个桌面平台(Windows / macOS / Linux)的 CEF standard 模式都安装 resolver:不安装
    // 即关闭真实文件注入。平台启用门控集中在此处一次完成;CEF API 与三份 cef-rs
    // bindings 保持相同 struct 布局,避免按平台分叉 ABI 并成倍增加维护成本。
    // `standard` feature 本身不按 target 限制,而 `tauri-runtime-kbcef` 与 `drag_export`
    // 只在桌面存在,故显式排除 Android。
    //
    // label 使用白名单而不是黑名单:漏加白名单只会造成拖拽不可用这一可见 bug;
    // 黑名单漏加则会让第三方页面静默获得图库文件导出能力。目前只有 main 渲染图库。
    #[cfg(all(not(target_os = "android"), feature = "standard"))]
    tauri_runtime_kbcef::set_drag_file_resolver(|label, image_id| {
        if label != "main" {
            return None;
        }
        crate::drag_export::authorize_drag_image(image_id)
    });
    #[cfg(not(feature = "web"))]
    if let Err(e) = init_crawler_webview_handler(app_handle.clone()) {
        tracing::warn!("Failed to init crawler webview handler: {}", e);
    }
    // 初始化壁纸控制器
    #[cfg(not(feature = "web"))]
    init_wallpaper_controller(app_handle);
    // 任务栏进度要在调度器跑任务之前订阅任务事件
    #[cfg(all(not(feature = "web"), not(target_os = "android")))]
    taskbar_progress::start(app_handle.clone());
    // 启动 TaskScheduler（启动 DownloadQueue 的 worker）
    start_task_scheduler();
    // 初始化download worker
    init_download_workers();
    // 初始化任务阻塞worker线程池
    start_download_workers();

    // 首次启动：处理打开kgpg文件启动参数（仅local）
    #[cfg(all(not(target_os = "android"), not(feature = "web")))]
    if let Some(path) = startup::extract_kgpg_file_from_args() {
        let app_handle_clone = app_handle.clone();
        // 等待前端准备好
        app_handle.once("app-ready", move |_| {
            let _ = app_handle_clone.emit(
                "app-import-plugin",
                serde_json::json!({
                    "kgpgPath": path
                }),
            );
        });
    }

    #[cfg(not(target_os = "android"))]
    {
        startup::start_ipc_server(
            #[cfg(not(feature = "web"))]
            app_handle.clone(),
        );
    }
    #[cfg(all(target_os = "android", not(feature = "web")))]
    {
        let provider = content_io_provider::PickerContentIoProvider::new(app_handle.clone());
        let proxy = content_io_provider::ChannelContentIoProvider::new(provider);
        // 设置内容IO提供者
        kabegame_core::crawler::content_io::set_content_io_provider(Box::new(proxy));
    }

    // 桌面端 watcher 无条件常驻；是否监听与同步由各本地文件夹画册的 sync_mode 决定。
    // 存量画册均为 none 时不会建立目录监听，也不会自动扫盘。
    spawn_local_folder_sync();

    // 桌面端 Web 服务器与自动更新：初始化后端权威单例
    #[cfg(all(not(feature = "web"), not(target_os = "android")))]
    {
        let _ = web_server_service::WebServerService::init_global(std::sync::Arc::new(
            web_server_service::WebServerService::new(),
        ));
        let _ = updater::UpdaterService::init_global(std::sync::Arc::new(
            updater::UpdaterService::new(),
        ));

        tauri::async_runtime::spawn(async {
            if kabegame_core::settings::Settings::global().get_web_server_enabled() {
                let port: u16 = kabegame_core::settings::Settings::global()
                    .get_web_server_port()
                    .try_into()
                    .unwrap_or(web_server_service::DEFAULT_SERVER_PORT);
                let lan = kabegame_core::settings::Settings::global().get_web_server_lan_access();
                if let Err(e) = web_server_service::WebServerService::global()
                    .start(port, lan)
                    .await
                {
                    tracing::warn!("启动失败，已降级关闭: {e}");
                    let _ =
                        kabegame_core::settings::Settings::global().set_web_server_enabled(false);
                    web_server_service::WebServerService::global().stop().await;
                }
            }
        });

        updater::spawn_schedule();
    }

    // 初始化插件缓存
    init_kgpg_plugin(
        #[cfg(target_os = "android")]
        app_handle.clone(),
    );

    Ok(())
}

#[cfg(all(not(feature = "web"), not(target_os = "android")))]
fn spawn_local_folder_sync() {
    tauri::async_runtime::spawn(async {
        kabegame_core::local_folder::start().await;
    });
}

#[cfg(not(all(not(feature = "web"), not(target_os = "android"))))]
fn spawn_local_folder_sync() {}

// ---- 命令行入口 ----

/// 命令行模式（第一个参数是 `--cli`）的入口，返回进程退出码。
pub fn cli_main() -> i32 {
    #[cfg(feature = "cli")]
    return cli::main();
    #[cfg(not(feature = "cli"))]
    {
        eprintln!("此构建不包含命令行");
        2
    }
}

// ---- web entry point ----
#[cfg(feature = "web")]
pub fn run() {
    use axum::{routing::get, Router};

    logging_setup::init();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to build tokio runtime");

    rt.block_on(async move {
        if let Err(e) = init() {
            tracing::error!("服务器初始化失败: {}", e);
            process::exit(1);
        }
        crate::web::track::init();

        // web 无前端弹窗确认：启动时自动触发所有漏跑的定时任务
        tokio::spawn(async {
            match kabegame_core::scheduler::collect_missed_runs_now() {
                Ok(items) if !items.is_empty() => {
                    let ids: Vec<String> = items.iter().map(|i| i.config_id.clone()).collect();
                    tracing::info!("Auto-running {} missed schedule(s)", ids.len());
                    kabegame_core::scheduler::run_missed_configs(&ids);
                    let _ = kabegame_core::scheduler::Scheduler::global()
                        .reload_config("")
                        .await;
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("Failed to collect missed runs: {e}"),
            }
        });

        let router = Router::new()
            .route("/__ping", get(|| async { "ok" }))
            .merge(crate::http_server::file_routes_web())
            .merge(crate::mcp_server::mcp_nest(false))
            .merge(crate::web::web_routes())
            .fallback_service(crate::web_assets::static_assets_router());

        let addr: SocketAddr = "0.0.0.0:7490".parse().unwrap();
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .expect("Failed to bind 0.0.0.0:7490");
        tracing::info!("Web server listening on {addr}");
        axum::serve(listener, router)
            .await
            .expect("Web server exited unexpectedly");
    });
}

// ---- local (Tauri) entry point ----

#[cfg(all(
    not(feature = "web"),
    any(target_os = "linux", target_os = "windows", target_os = "macos"),
    feature = "standard"
))]
pub fn run() {
    logging_setup::init();
    // 不再手动 push "main" 窗口:base config `windows: []`,主窗口由 setup 的
    // `startup::create_main_window` 统一创建(与 Wry 路径完全一致)。Phase 3 minimal
    // 时没挂 setup 才需要那个临时 window push;4.2 挂上 configure_app 后,push 会和
    // create_main_window 撞 "main" label 导致窗口创建失败 → 黑屏。
    let ctx = tauri::generate_context!();
    let app = configure_app(tauri::Builder::<crate::AppRuntime>::new())
        .build(ctx)
        .expect("error while building tauri CEF application");

    app.run(|app_handle, event| {
        // 正常退出（托盘「退出」、关主窗口时确认退出）：Plasma 插件模式下把桌面换回系统壁纸插件，否则推流一断桌面就黑了
        #[cfg(target_os = "linux")]
        if matches!(event, tauri::RunEvent::Exit) {
            crate::wallpaper::manager::plasma::restore_system_plugin_on_exit();
        }
        #[cfg(target_os = "macos")]
        handle_macos_run_event(app_handle, event);
    });
}

#[cfg(all(not(feature = "web"), target_os = "macos"))]
fn handle_macos_run_event(app_handle: &tauri::AppHandle<AppRuntime>, event: tauri::RunEvent) {
    match event {
        tauri::RunEvent::Reopen { .. } => {
            if let Err(e) = startup::ensure_main_window(app_handle.clone()) {
                tracing::warn!("Dock 点击显示主窗口失败: {e}");
            }
        }
        tauri::RunEvent::Opened { urls } => {
            for url in urls {
                if let Ok(path) = url.to_file_path() {
                    use std::ffi::OsStr;

                    if path.extension() == Some(OsStr::new("kgpg")) {
                        let _ = app_handle.emit(
                            "app-import-plugin",
                            serde_json::json!({ "kgpgPath": path.to_string_lossy() }),
                        );
                    } else {
                        tracing::warn!("[macOS] 无法将路径转换为字符串: {:?}", path);
                    }
                } else {
                    tracing::warn!("[macOS] 无法从 URL 提取文件路径: {url}");
                }
            }
        }
        _ => {}
    }
}

/// 把全套插件 / setup / invoke_handler 装进 builder。Wry(Android) 与 CEF 两条 run
/// 路径共用它,保证 CEF 下后端能力与 Wry 完全一致。`crate::AppRuntime` 按 cfg 解析为
/// `Wry` 或 `Cef`,因此本函数在每个具体 build 里是单态的。
#[cfg(not(feature = "web"))]
pub(crate) fn configure_app(
    builder: tauri::Builder<crate::AppRuntime>,
) -> tauri::Builder<crate::AppRuntime> {
    // 先注册 pathes，在 .setup() 前完成 AppPaths 初始化，供 Settings/Storage 等使用
    let mut builder = builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_pathes::init())
        // 只用它的 `log` 命令让前端日志进入 tracing；订阅器由 logging_setup 装配，不开 default subscriber。
        .plugin(tauri_plugin_tracing::Builder::new().build());

    #[cfg(all(target_os = "windows", feature = "standard"))]
    {
        builder = builder.plugin(tauri_plugin_wemt::init());
    }

    // 系统「正在播放」：WPE 网页壁纸 / 场景的媒体集成经它读数据（`wpe_media`）
    #[cfg(feature = "wpe")]
    {
        builder = builder.plugin(tauri_plugin_sysmedia::init());
    }

    // 网页壁纸 / 场景宿主 iframe 的原生鼠标（图库预览与桌面壁纸窗口同一条路）：iframe 自己登记
    // （`plugin:cursor|attach_frame`），插件轮询全局光标，这里经 CEF 补丁 11 把事件直接注入那个 frame（钳进
    // frame），父页面盖在 iframe 上的覆盖层挡不住。壁纸窗口的点击只认落在桌面上的，其它窗口只认落在本窗口上的。
    // Linux 读不到全局光标：壁纸窗口与主窗口登记成外部来源，鼠标由 Plasma 壁纸插件（Plasma 的离屏壁纸窗口）或窗口自己的页面
    // （主窗口、GNOME 的普通壁纸窗口）交给应用，经 `wallpaper::manager::pointer_socket` 推进来；没登记的窗口登记 frame 返回 false。
    #[cfg(feature = "standard")]
    {
        tauri_plugin_cursor::set_frame_injector(|label, frame, input| {
            use tauri_plugin_cursor::FrameInput;
            use tauri_runtime_kbcef::FrameMouse;
            let input = match input {
                FrameInput::Move { x, y } => FrameMouse::Move { x, y },
                FrameInput::Down { x, y } => FrameMouse::Down { x, y },
                FrameInput::Up { x, y } => FrameMouse::Up { x, y },
                // 离开（Linux 外部来源）与收尾在注入侧相同：补抬起与离开、清状态，之后的移动照常注入
                FrameInput::Leave | FrameInput::Release => FrameMouse::Release,
            };
            // 只在 CEF 已退出时失败（退出时轮询线程可能还剩一两轮）
            if let Err(error) = tauri_runtime_kbcef::frame_mouse(label, frame, input) {
                tracing::debug!("注入 frame 鼠标事件失败: {error}");
            }
        });
        for label in crate::wallpaper::WALLPAPER_LABELS {
            tauri_plugin_cursor::set_click_rule(label, tauri_plugin_cursor::ClickRule::OverDesktop);
        }
        builder = builder.plugin(tauri_plugin_cursor::init());
    }

    #[cfg(target_os = "android")]
    {
        builder = builder.plugin(tauri_plugin_picker::init());
        builder = builder.plugin(tauri_plugin_share::init());
        builder = builder.plugin(tauri_plugin_wallpaper::init());
        builder = builder.plugin(tauri_plugin_task_notification::init());
        builder = builder.plugin(tauri_plugin_android_battery_optimization::init());
        builder = builder.plugin(commands::surf_android::plugin());
        builder = builder.plugin(commands::crawler_android::plugin());
        // 安卓的 main 窗口由主界面请求建出（tauri.conf 不配窗口），畅游页自己当入口时同样来这里请求。
        builder = builder.plugin(android_window_host::plugin());
    }

    #[cfg(not(target_os = "android"))]
    {
        // builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
        // 爬虫窗口关闭时仅隐藏不销毁，便于设置中再次打开；遨游窗口关闭时清除会话状态并通知前端
        builder = builder.on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if window.label().starts_with("crawler-") {
                    let _ = window.hide();
                    api.prevent_close();
                }
                // 主窗口关闭：有托盘就只隐藏、保活在托盘（退出走托盘菜单「退出」/ macOS Cmd+Q / `exit_app`）。
                // 没有托盘（Linux 原版 GNOME 等）时隐藏了就退不出去：主界面起来了交给页面问要不要退出，
                // 还在启动页（问不了）就直接退出。见 `tray::main_window_close_action`。
                if window.label() == "main" {
                    api.prevent_close();
                    let app = window.app_handle().clone();
                    let ready = matches!(
                        kabegame_core::storage::startup_state::snapshot(),
                        kabegame_core::storage::startup_state::StartupPhase::Ready
                    );
                    match tray::main_window_close_action(tray::tray_available(), ready) {
                        tray::MainWindowClose::Hide => {
                            if let Err(e) = commands::window::hide_main_window(app) {
                                tracing::warn!("关闭主窗口时隐藏失败: {e}");
                            }
                        }
                        tray::MainWindowClose::Ask => {
                            if let Err(e) =
                                app.emit_to("main", tray::MAIN_WINDOW_CLOSE_REQUESTED_EVENT, ())
                            {
                                tracing::warn!("没有托盘，通知主窗口问要不要退出失败: {e}");
                            }
                        }
                        tray::MainWindowClose::Exit => commands::exit_app(app),
                    }
                }
            }
            // 主窗口得失焦点时把托盘切换项的文字对一遍（最小化、还原等没有专门的事件）
            #[cfg(not(feature = "web"))]
            tauri::WindowEvent::Focused(_) if window.label() == "main" => {
                tray::sync_window_item(window.app_handle(), None);
            }
            tauri::WindowEvent::Destroyed => {
                // 窗口没了：它的网页壁纸音频 / 媒体订阅随之作废（frame 级的释放见 on_webview_event）
                if let Some(hub) = wpe_media::WpeMediaHub::existing() {
                    hub.release_label(window.label());
                }
                if window.label().starts_with("surf-") {
                    if let Some(host) = commands::surf::host_from_surf_label(window.label()) {
                        if let Ok(Some(record)) =
                            kabegame_core::storage::Storage::global().get_surf_record_by_host(&host)
                        {
                            kabegame_core::crawler::TaskScheduler::global()
                                .download_queue()
                                .abort_native_waits_for_surf(&record.id);
                        }
                        commands::surf_session::drop_session(&host);
                    }
                    commands::surf_collect::drop_slot(window.label());
                    commands::surf::notify_surf_session_closed(
                        &window.app_handle(),
                        Some(window.label()),
                    );
                }
            }
            _ => {}
        });
        // 网页壁纸的音频 / 媒体订阅归属 iframe，frame 销毁即释放：Channel 发往已销毁的 frame 会被静默丢弃、
        // 发送不会失败，大消息还会留在 Tauri 的 Channel 数据队列里。主窗口刷新、看门狗重载、关预览、
        // 网页壁纸之间切换都会销毁旧 iframe。
        builder = builder.on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::SubframeDestroyed(frame) = event {
                if let Some(hub) = wpe_media::WpeMediaHub::existing() {
                    hub.release_frame(webview.label(), frame);
                }
            }
        });
    }

    // 主窗口与壁纸窗口的应用页免 ACL（tauri 补丁 17）：只认本地来源的主 frame，导航到外部 /
    // `file:` 页面或请求来自子 frame 时照常按 capability 判定。应用命令因此不再逐条登记权限；
    // 插件权限仍留在 main-capability，插件命令的作用域靠它们传下去。
    // 壁纸窗口每屏一个，label 取自固定的池 `wallpaper::WALLPAPER_LABELS`，整池都登记（特赦只能在 Builder 期
    // 登记，所以池是固定的）；没有壁纸窗口的平台多登记几个 label 没有影响。
    let builder = std::iter::once("main")
        .chain(crate::wallpaper::WALLPAPER_LABELS)
        .fold(builder, |builder, label| builder.acl_exempt_webview(label));

    builder
        .setup(|app| {
            if let Err(e) = init(app) {
                #[cfg(not(feature = "web"))]
                utils::show_error(
                    app.app_handle(),
                    kabegame_i18n::t!("dialog.initFatalError", detail = e.to_string()),
                );
                tracing::error!("应用初始化过程中出现了错误！:{}", e);
            }
            // dev-only：把 CEF 的随机 CDP 端口寄存到 vite dev server，
            // 供 .claude/skills/kabegame-chromium 只凭 1420 就能发现它。
            crate::debug_ingest::spawn_cdp_register();
            Ok(())
        })
        // 主窗口 / 壁纸窗口免 ACL，新增命令只需注册在这里；畅游、爬虫、网页壁纸要调用的命令另需写进
        // 对应的 permissions/*.toml（见 cocs/tauri/TAURI_ACL_PERMISSION_SYSTEM.md）
        .invoke_handler(tauri::generate_handler![
            // --- Albums ---
            get_albums,
            get_image_album_ids,
            add_album,
            add_label_album,
            delete_album,
            rename_album,
            set_label_key,
            move_album,
            get_album_preview,
            add_images_to_album,
            add_task_images_to_album,
            remove_images_from_album,
            update_album_images_order,
            get_favorite_album_id,
            #[cfg(all(not(target_os = "android"), not(feature = "web")))]
            add_local_folder_album,
            sync_local_folder_album,
            set_album_sync_mode,
            convert_local_folder_album_to_normal,
            cancel_folder_sync,
            // --- Images ---
            get_image_metadata,
            get_image_metadata_full,
            get_image_native_metadata,
            get_gallery_image,
            copy_image_to_clipboard,
            #[cfg(not(target_os = "android"))]
            set_video_cover,
            delete_image,
            remove_image,
            batch_delete_images,
            batch_remove_images,
            get_images_count,
            add_color_bucket,
            delete_color_bucket,
            get_gallery_plugin_groups,
            get_gallery_media_type_counts,
            get_album_media_type_counts,
            get_gallery_time_filter_data,
            pathql_entry,
            pathql_list,
            pathql_fetch,
            pathql_count,
            pathql_all,
            toggle_image_favorite,
            // --- Tasks ---
            get_all_tasks,
            get_tasks_page,
            get_task,
            delete_task,
            start_task,
            cancel_task,
            set_task_max_concurrent_downloads,
            clear_finished_tasks,
            get_task_failed_images,
            get_all_failed_images,
            get_task_logs,
            retry_task_failed_image,
            retry_failed_images,
            cancel_retry_failed_image,
            cancel_retry_failed_images,
            delete_failed_images,
            delete_task_failed_image,
            get_active_downloads,
            surf_start_session,
            surf_open_record,
            surf_close_session,
            surf_get_session_status,
            #[cfg(target_os = "android")]
            surf_pin_shortcut,
            surf_list_records,
            surf_get_all_records,
            surf_get_records_by_ids,
            surf_get_record,
            surf_update_root_url,
            surf_update_name,
            surf_delete_record,
            #[cfg(not(target_os = "android"))]
            surf_get_cookies,
            #[cfg(not(target_os = "android"))]
            surf_open_devtools,
            surf_open_in_browser,
            #[cfg(not(target_os = "android"))]
            surf_go_back,
            #[cfg(not(target_os = "android"))]
            surf_go_forward,
            #[cfg(not(target_os = "android"))]
            surf_reload,
            #[cfg(not(target_os = "android"))]
            surf_navigate,
            #[cfg(not(target_os = "android"))]
            surf_report_url,
            surf_collect_attach,
            #[cfg(not(target_os = "android"))]
            surf_collect_toggle,
            surf_collect_finished,
            surf_save_page_snapshot,
            // --- Run Configs ---
            get_run_configs,
            get_run_config,
            add_run_config,
            update_run_config,
            delete_run_config,
            copy_run_config,
            get_missed_runs,
            run_missed_configs,
            dismiss_missed_configs,
            // --- Plugins ---
            get_plugins,
            refresh_plugins,
            get_plugin_detail,
            delete_plugin,
            install_from_store,
            get_plugin_sources,
            get_plugin_data,
            add_plugin_source,
            update_plugin_source,
            delete_plugin_source,
            validate_plugin_source,
            get_store_plugins,
            preview_import_plugin,
            preview_store_install,
            import_plugin_from_zip,
            get_remote_plugin_icon,
            get_plugin_default_config,
            ensure_plugin_default_config,
            save_plugin_default_config,
            reset_plugin_default_config,
            get_build_mode,
            // --- Settings ---
            get_settings,
            get_language,
            set_language,
            get_auto_launch,
            set_auto_launch,
            get_import_recommended_schedule_enabled,
            set_import_recommended_schedule_enabled,
            get_max_concurrent_downloads,
            set_max_concurrent_downloads,
            get_max_concurrent_tasks,
            set_max_concurrent_tasks,
            get_download_interval_ms,
            set_download_interval_ms,
            get_network_retry_count,
            set_network_retry_count,
            get_gallery_image_aspect_ratio,
            set_gallery_image_aspect_ratio,
            get_gallery_image_object_position,
            set_gallery_image_object_position,
            get_auto_deduplicate,
            set_auto_deduplicate,
            get_dedup_update_metadata,
            set_dedup_update_metadata,
            get_fast_folder_sync,
            set_fast_folder_sync,
            get_surf_freeze_page,
            set_surf_freeze_page,
            get_wallpaper_paused,
            set_wallpaper_paused,
            get_wallpaper_muted,
            set_wallpaper_muted,
            get_wpe_media_integration,
            set_wpe_media_integration,
            get_wpe_scene_force_render,
            set_wpe_scene_force_render,
            get_wpe_scene_postprocess,
            set_wpe_scene_postprocess,
            get_wpe_scene_reflection,
            set_wpe_scene_reflection,
            get_wpe_scene_shadows,
            set_wpe_scene_shadows,
            get_wpe_scene_volumetrics,
            set_wpe_scene_volumetrics,
            get_wpe_fps,
            set_wpe_fps,
            #[cfg(not(target_os = "android"))]
            get_web_server_enabled,
            #[cfg(not(target_os = "android"))]
            get_web_server_port,
            #[cfg(not(target_os = "android"))]
            get_web_server_lan_access,
            #[cfg(not(target_os = "android"))]
            get_web_server_lan_ip,
            #[cfg(not(target_os = "android"))]
            get_mcp_disabled_capabilities,
            #[cfg(not(target_os = "android"))]
            set_web_server_enabled,
            #[cfg(not(target_os = "android"))]
            set_web_server_port,
            #[cfg(not(target_os = "android"))]
            set_web_server_lan_access,
            #[cfg(not(target_os = "android"))]
            set_mcp_disabled_capabilities,
            #[cfg(not(target_os = "android"))]
            get_mcp_capabilities,
            get_default_download_dir,
            set_default_download_dir,
            get_default_images_dir,
            get_desktop_resolution,
            // --- Wallpaper ---
            // set_wallpaper,
            set_wallpaper_mode,
            #[cfg(target_os = "linux")]
            get_plugin_mode_readiness,
            #[cfg(target_os = "linux")]
            install_gnome_shell_extension,
            set_wallpaper_by_image_id,
            get_current_wallpaper_image_id,
            clear_current_wallpaper_image_id,
            get_wallpaper_capabilities,
            get_current_wallpaper_path,
            get_current_wallpaper_target,
            get_wallpaper_target_for_image,
            get_wallpaper_targets,
            get_wallpaper_window_assignment,
            list_wallpaper_screens,
            get_wallpaper_display_mode,
            set_wallpaper_display_mode,
            get_wallpaper_default_screen,
            set_wallpaper_default_screen,
            forget_wallpaper_target,
            set_wallpaper_rotation_enabled,
            get_wallpaper_rotation_enabled,
            set_wallpaper_rotation_path,
            start_wallpaper_rotation,
            set_wallpaper_rotation_interval_minutes,
            get_wallpaper_rotation_interval_minutes,
            set_wallpaper_style,
            set_wallpaper_rotation_transition,
            get_wallpaper_mode,
            get_wallpaper_volume,
            set_wallpaper_volume,
            get_wallpaper_video_playback_rate,
            set_wallpaper_video_playback_rate,
            get_wallpaper_enabled,
            set_wallpaper_enabled,
            #[cfg(target_os = "macos")]
            fix_wallpaper_zorder,
            // --- Window ---
            #[cfg(not(target_os = "android"))]
            toggle_fullscreen,
            #[cfg(not(target_os = "android"))]
            wallpaper_window_ready,
            #[cfg(not(target_os = "android"))]
            wallpaper_pong,
            #[cfg(target_os = "linux")]
            push_window_pointer,
            // --- Filesystem ---
            open_path,
            // --- App logs ---
            get_app_logs,
            start_app_log_stream,
            stop_app_log_stream,
            #[cfg(not(target_os = "android"))]
            open_logs_dir,
            open_file_folder,
            // --- Misc ---
            exit_app,
            get_tray_available,
            hide_main_window_to_background,
            get_startup_state,
            #[cfg(not(target_os = "android"))]
            check_for_updates,
            #[cfg(not(target_os = "android"))]
            get_updater_state,
            #[cfg(not(target_os = "android"))]
            download_update,
            #[cfg(not(target_os = "android"))]
            cancel_download,
            #[cfg(not(target_os = "android"))]
            apply_update_and_restart,
            crawl_fs_open,
            crawl_fs_create,
            crawl_fs_fread,
            crawl_fs_fwrite,
            crawl_fs_fseek,
            crawl_fs_fstat,
            crawl_fs_ftruncate,
            crawl_fs_close,
            crawl_fs_read_file,
            crawl_fs_read_text_file,
            crawl_fs_write_file,
            crawl_fs_write_text_file,
            crawl_fs_mkdir,
            crawl_fs_read_dir,
            crawl_fs_remove,
            crawl_fs_stat,
            crawl_fs_lstat,
            crawl_fs_rename,
            crawl_fs_copy_file,
            crawl_fs_exists,
            crawl_fs_truncate,
            crawl_fs_size,
            crawl_fs_get_root,
            crawl_ffmpeg_mux,
            crawl_ffmpeg_probe,
            #[cfg(not(target_os = "android"))]
            crawl_archive_zip,
            #[cfg(not(target_os = "android"))]
            crawl_archive_tar,
            #[cfg(not(target_os = "android"))]
            crawl_archive_7z,
            crawl_get_page_label,
            crawl_get_page_state,
            crawl_get_state,
            crawl_heartbeat,
            crawl_exit,
            crawl_error,
            crawl_task_log,
            crawl_add_progress,
            crawl_create_image_metadata,
            crawl_plugin_data,
            crawl_set_plugin_data,
            crawl_download_image,
            surf_download_image,
            surf_import_media,
            crawl_to,
            crawl_back,
            crawl_update_page_state,
            crawl_update_state,
            crawl_clear_site_data,
            show_crawler_window,
            get_file_drop_supported_types,
            get_file_drop_kinds,
            get_webview_i18n,
            proxy_fetch,
            get_supported_image_types,
            #[cfg(feature = "wpe")]
            wpe_scan,
            #[cfg(feature = "wpe")]
            wpe_recognize_dir,
            #[cfg(feature = "wpe")]
            get_wpe_engine_dir,
            #[cfg(feature = "wpe")]
            set_wpe_engine_dir,
            #[cfg(feature = "wpe")]
            wpe_steam_status,
            #[cfg(feature = "wpe")]
            wpe_steam_verify_session,
            #[cfg(feature = "wpe")]
            wpe_steam_forget_session,
            #[cfg(feature = "wpe")]
            wpe_steam_subscriptions,
            #[cfg(feature = "wpe")]
            wpe_steam_workshop_query,
            #[cfg(feature = "wpe")]
            wpe_steam_login_qr,
            #[cfg(feature = "wpe")]
            wpe_steam_login_credentials,
            #[cfg(feature = "wpe")]
            wpe_steam_login_submit_code,
            #[cfg(feature = "wpe")]
            wpe_steam_login_poll,
            #[cfg(feature = "wpe")]
            wpe_steam_login_cancel,
            #[cfg(feature = "wpe")]
            get_wpe_web_properties,
            #[cfg(feature = "wpe")]
            set_wpe_web_user_properties,
            #[cfg(feature = "wpe")]
            get_wpe_preview_settings,
            #[cfg(feature = "wpe")]
            set_wpe_preview_settings,
            #[cfg(feature = "wpe")]
            get_wpe_follow_available,
            // 开发期的 WPE 对照工具：让 WPE 从头放同一张壁纸，和预览同步起跑
            #[cfg(all(debug_assertions, feature = "wpe"))]
            wpe_dev_open_in_wpe,
            #[cfg(all(debug_assertions, feature = "wpe"))]
            wpe_dev_sync_start,
            #[cfg(feature = "wpe")]
            get_display_max_refresh_rate,
            #[cfg(feature = "wpe")]
            capture_wallpaper_cover,
            #[cfg(feature = "wpe")]
            restore_wallpaper_cover,
            #[cfg(feature = "wpe")]
            wpe_web_get_state,
            #[cfg(feature = "wpe")]
            wpe_web_media_subscribe,
            #[cfg(feature = "wpe")]
            get_wpe_scene_host_url,
            #[cfg(feature = "wpe")]
            wpe_scene_target,
            #[cfg(feature = "wpe")]
            wpe_scene_files,
            #[cfg(feature = "wpe")]
            wpe_scene_report,
            #[cfg(feature = "wpe")]
            wpe_scene_clear_storage,
            #[cfg(feature = "wpe")]
            wpe_scene_cursor,
            #[cfg(feature = "wpe")]
            wpe_scene_shortcut_icon,
            #[cfg(feature = "wpe")]
            wpe_open_user_shortcut,
            get_busy_tasks_snapshot,
            get_linux_desktop_env,
            #[cfg(target_os = "android")]
            get_http_server_base_url,
            commands::plugin::read_plugin_file,
            #[cfg(not(target_os = "android"))]
            start_organize,
            #[cfg(not(target_os = "android"))]
            get_organize_total_count,
            #[cfg(not(target_os = "android"))]
            cancel_organize,
            start_hidden_cleanup,
            cancel_hidden_cleanup,
            // --- Share (Android) ---
            #[cfg(target_os = "android")]
            share_file,
        ])
}

#[cfg(all(
    not(feature = "web"),
    not(all(
        any(target_os = "linux", target_os = "windows", target_os = "macos"),
        feature = "standard"
    ))
))]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging_setup::init();
    let app = configure_app(tauri::Builder::default())
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|_app_handle: &tauri::AppHandle, _event| {});
}
