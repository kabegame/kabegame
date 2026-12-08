// 启动步骤函数

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
use async_trait::async_trait;
#[cfg(not(feature = "web"))]
use kabegame_core::crawler::downloader::DownloadState;
#[cfg(not(feature = "web"))]
use kabegame_core::crawler::webview::set_webview_handler;
#[cfg(all(not(target_os = "android"), not(feature = "web")))]
use kabegame_core::crawler::webview::{crawler_window_label, CrawlerWebViewHandler};
use kabegame_core::crawler::TaskScheduler;
use kabegame_i18n::t;
// 事件转发到前端（桌面与 Android 均需要，用于 tasks-change 等）
#[cfg(not(feature = "web"))]
use crate::wallpaper::manager::WallpaperController;
#[cfg(not(feature = "web"))]
use crate::wallpaper::WallpaperRotator;
#[cfg(any(feature = "web", not(target_os = "android")))]
use crate::web::server::{event_bus, SseMessage};
use kabegame_core::ipc::events::AppEventKind;
use kabegame_core::ipc::{AppEvent, EventBroadcaster};
use kabegame_core::plugin::PluginManager;
use kabegame_core::settings::Settings;
use kabegame_core::storage::Storage;
#[cfg(all(target_os = "android", not(feature = "web")))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(not(feature = "web"))]
use tauri::{AppHandle, Emitter, Listener, Manager, Runtime};

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
use tauri::webview::DownloadEvent;

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
struct AppCrawlerWebViewHandler<R: Runtime> {
    app: AppHandle<R>,
}

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
#[async_trait]
impl<R: Runtime> CrawlerWebViewHandler for AppCrawlerWebViewHandler<R> {
    async fn create_task_window(&self, task_id: &str, base_url: &str) -> Result<(), String> {
        let run = TaskScheduler::global()
            .get_run(task_id)
            .ok_or_else(|| format!("Crawler task not found for task {task_id}"))?;
        let scripts = crawler_initialization_scripts(&run)?;
        let task_id = task_id.to_string();
        let base_url = base_url.to_string();
        run_on_main_thread_sync(&self.app, move |app| {
            create_crawler_window(app, &task_id, &base_url, &scripts)
        })
    }

    async fn destroy_task_window(&self, task_id: &str) -> Result<(), String> {
        let label = crawler_window_label(task_id);
        let result = run_on_main_thread_sync(&self.app, move |app| {
            if let Some(window) = app.get_webview_window(&label) {
                window
                    .destroy()
                    .map_err(|e| format!("Failed to destroy crawler window: {}", e))?;
            }
            Ok(())
        });
        TaskScheduler::global()
            .download_queue()
            .abort_native_waits_for_task(task_id);
        result
    }

    async fn start_native_download(
        &self,
        task_id: &str,
        surf_record_id: Option<&str>,
        url: &str,
    ) -> Result<(), String> {
        let label = if let Some(surf_record_id) = surf_record_id {
            let record = Storage::global()
                .get_surf_record(surf_record_id)?
                .ok_or_else(|| format!("Surf record not found: {surf_record_id}"))?;
            crate::commands::surf::surf_label(&record.host)
        } else {
            crawler_window_label(task_id)
        };
        let url = url.to_string();
        // CEF 内部会同步等待 UI 线程投递结果，必须放到 blocking 线程。
        // 若等待超时但 Requested 迟到，worker 已取走 completion；回调会拒绝该请求。
        tauri::async_runtime::spawn_blocking(move || {
            tauri_runtime_kbcef::start_download(&label, &url).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Native download dispatch task failed: {error}"))?
    }
}

#[cfg(not(feature = "web"))]
pub(crate) fn run_on_main_thread_sync<R, F>(app: &AppHandle<R>, f: F) -> Result<(), String>
where
    R: Runtime,
    F: FnOnce(AppHandle<R>) -> Result<(), String> + Send + 'static,
{
    let app_handle = app.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f(app_handle));
    })
    .map_err(|e| format!("Failed to dispatch to main thread: {}", e))?;
    rx.recv()
        .map_err(|e| format!("Failed to receive main thread result: {}", e))?
}

pub fn init_kgpg_plugin(
    #[cfg(target_os = "android")] app_handle: tauri::AppHandle<crate::AppRuntime>,
) {
    let task_future = async move {
        let pm = PluginManager::global();
        // 把预置在 resources/plugins/ 下的 .kgpg 插件放进用户插件目录：
        // 桌面/web 从安装目录"移动"过去；Android 的 resources 在 APK assets 里只读，
        // 改为按安装包版本标记决定是否复制（见 tauri_plugin_pathes::seed_bundled_plugins）。
        #[cfg(not(target_os = "android"))]
        pm.seed_bundled_plugins().await;
        #[cfg(target_os = "android")]
        {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                tauri_plugin_pathes::seed_bundled_plugins(&app_handle)
            })
            .await;
        }
        // 初始化已安装插件缓存（仅用户 data 目录下的 .kgpg）
        if let Err(e) = pm.ensure_installed_cache_initialized().await {
            tracing::warn!("Failed to initialize plugin cache: {}", e);
        }
        // 初始化商店插件缓存（已下载到本地的 .kgpg）
        if let Err(e) = pm.init_store_plugin_cache().await {
            tracing::warn!("Failed to initialize store plugin cache: {}", e);
        }
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

/// 主窗口自绘标题栏的高度（DIP）。与前端 `apps/kabegame/src/utils/windowFrame.ts` 的 `TITLEBAR_HEIGHT` 成对，改一处要改另一处。
#[cfg(all(not(target_os = "android"), not(feature = "web")))]
const MAIN_TITLEBAR_HEIGHT: f32 = 36.0;

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
pub fn create_main_window<R: tauri::Runtime>(app_handle: &AppHandle<R>) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    let (width, height) = (1200.0, 800.0);
    let (min_w, min_h) = (800.0, 600.0);

    let (x, y) = match app_handle.primary_monitor() {
        Ok(Some(monitor)) => {
            let size = monitor.size();
            let scale = monitor.scale_factor();
            let mon_w = size.width as f64 / scale;
            let mon_h = size.height as f64 / scale;
            ((mon_w - width) / 2.0, (mon_h - height) / 2.0)
        }
        _ => (0.0, 0.0),
    };

    // 主窗口的两类本地文件用途，都由 CEF 补丁按 browser 开启、运行时按发起 frame 分档拦截：
    // - 图库媒体走 file://（补丁 05 + 0006）：应用页主 frame 的 <img> / <video> / CSS url() 子资源
    //   免检，三个桌面平台都开（本函数已按非 Android、非 web 门控）；应用页 fetch `file:` 还需 0006 私有 CORS 列表与运行时跨源白名单；
    // - WPE 网页壁纸预览（补丁 04 + 0005）：`file:` iframe 及其子资源由运行时闸门按
    //   网页壁纸目录索引裁决（`wallpaper::wpe_web_dir_index`）：iframe 导航须落进库里某个网页壁纸目录，
    //   壁纸文档只能访问它自己的目录与它的用户选择。
    tauri_runtime_kbcef::allow_app_local_resources("main"); // 0005：应用页加载 file:（0006 补子资源工厂）
    tauri_runtime_kbcef::allow_file_documents("main"); // 0004：iframe 里的 file 文档 fetch 同目录

    // 补丁 10：iframe 上的 Ctrl+滚轮不缩放整个应用（主文档的由 App.vue 拦，子 frame 的它收不到）
    tauri_runtime_kbcef::disable_wheel_zoom("main");

    // 主窗口由应用页自己画标题栏：页面的拖动区（`app-region`）交给窗口，移动、缩放、双击最大化、
    // 右键窗口菜单都由系统处理。三个桌面平台都无边框，窗口按钮的来源各不相同：
    // - Linux：CEF 补丁 15 的客户端装饰框架给阴影、圆角与原生窗口按钮（经 Window Controls Overlay 报位置）；
    // - macOS：保留系统的红绿灯，垂直居中在这条标题栏里（页面在左端留位）；
    // - Windows：CEF 的无边框框架视图（`CaptionlessFrameView`，建窗时 `remove_standard_frame`）没有按钮，
    //   阴影、圆角与贴靠由 DWM / Chromium 给，三个按钮由页面自己画。
    tauri_runtime_kbcef::custom_titlebar("main", MAIN_TITLEBAR_HEIGHT);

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
            .devtools(true)
            // WPE 网页壁纸垫片：只在网页壁纸的 `file:` 直接子 iframe 里启用（预览与桌面同一份），
            // 应用页与其它 iframe 里第一行就返回。
            .initialization_script_for_all_frames(crate::commands::wpe_web::WPE_SHIM_JS);

    // 无边框：标题栏由前端绘制（见上面的 custom_titlebar）。
    let builder = builder.decorations(false);

    // #[cfg(not(target_os = "macos"))]
    // let builder = builder.transparent(true);

    // // Windows 11/macOS: 添加窗口效果（Windows 7/8/10 下 Acrylic 渲染异常，不应用毛玻璃特效）
    #[cfg(not(target_os = "linux"))]
    let builder = {
        #[cfg(target_os = "windows")]
        let should_apply_effects = {
            let version = winver::WindowsVersion::detect();
            version
                .map(|v| v.major == 10 && v.minor == 0 && v.build >= 22000)
                .unwrap_or(false)
        };
        #[cfg(not(target_os = "windows"))]
        let should_apply_effects = true;

        if should_apply_effects {
            use tauri::window::{Effect, EffectState, EffectsBuilder};
            builder.effects(
                EffectsBuilder::new()
                    .effect(Effect::Sidebar)
                    .effect(Effect::Acrylic)
                    .state(EffectState::FollowsWindowActiveState)
                    .build(),
            )
        } else {
            builder
        }
    };

    builder
        .build()
        .map_err(|e| format!("创建 main 窗口失败: {}", e))?;
    Ok(())
}
/// 检测是否是开机启动（带 --minimized 时不创建/不显示主窗口）
/// 判断逻辑：检查命令行参数中是否有 --minimized 参数
#[cfg(all(not(target_os = "android"), not(feature = "web")))]
pub fn is_auto_startup() -> bool {
    std::env::args().any(|arg| arg == "--minimized")
}

/// 若主窗口不存在则创建，然后显示并聚焦。用于托盘点击、IPC AppShowWindow 等“显示窗口”场景。
#[cfg(all(not(target_os = "android"), not(feature = "web")))]
pub fn ensure_main_window<R: Runtime>(app_handle: AppHandle<R>) -> Result<(), String> {
    use tauri::Manager;
    if let Some(w) = app_handle.get_webview_window("main") {
        if w.is_minimized().unwrap_or(false) {
            let _ = w.unminimize();
        }
        w.show().map_err(|e| format!("显示主窗口失败: {}", e))?;
        let _ = w.set_focus();
        #[cfg(target_os = "macos")]
        activate_macos_window(&w, &app_handle);
        crate::tray::sync_window_item(&app_handle, Some(true));
        return Ok(());
    }
    create_main_window(&app_handle)?;
    if let Some(w) = app_handle.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        #[cfg(target_os = "macos")]
        activate_macos_window(&w, &app_handle);
        crate::tray::sync_window_item(&app_handle, Some(true));
    }
    Ok(())
}

#[cfg(all(target_os = "macos", not(feature = "web")))]
fn activate_macos_window<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    app_handle: &AppHandle<R>,
) {
    let _ = app_handle.set_activation_policy(tauri::ActivationPolicy::Regular);

    let Ok(ns_window_ptr) = window.ns_window() else {
        return;
    };
    if ns_window_ptr.is_null() {
        return;
    }

    let ptr_as_usize = ns_window_ptr as usize;
    dispatch2::run_on_main(move |_| {
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        unsafe {
            let ns_window: &objc2_app_kit::NSWindow =
                &*(ptr_as_usize as *mut std::ffi::c_void).cast();
            ns_window.makeKeyAndOrderFront(None);
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            app.activateIgnoringOtherApps(true);
        }
    });
}

// 壁纸组件，壁纸设置、轮播等功能
#[cfg(not(feature = "web"))]
pub fn init_wallpaper_controller(app_handle: &AppHandle<crate::AppRuntime>) {
    // 先读一次在线显示器并启动 watcher：控制器初始化时就要按在线屏算布局、补种目标。
    // 本函数在主线程执行（init_post），首次枚举因此是同步的。
    crate::wallpaper::screens::start_watcher();

    // 初始化全局壁纸控制器（基础 manager）
    // 使用全局单例（不再使用 manage）
    if let Err(e) = WallpaperController::init_global(app_handle.clone()) {
        tracing::warn!("Failed to initialize WallpaperController: {}", e);
        return;
    }

    // 初始化壁纸轮播器
    // 使用全局单例（不再使用 manage）
    if let Err(e) = WallpaperRotator::init_global(app_handle.clone()) {
        tracing::warn!("Failed to initialize WallpaperRotator: {}", e);
        return;
    }

    // 壁纸窗口不在此创建：它与 `wallpaperMode == "window"` 同寿命，由
    // `WindowWallpaperManager::init()` 在进入 window 模式时创建并挂到桌面层，
    // 由 `cleanup()` 在离开时销毁。下面的 `WallpaperController::init()` 只会
    // 初始化当前活动后端。

    // 创建系统托盘（使用 Tauri 2.0 内置 API）：桌面有地方显示托盘才建（`init_pre` 里检测过），
    // Linux 上没有时等托盘登记服务出现再建
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        crate::tray::setup_tray_if_available(app_handle.clone());
    }

    tauri::async_runtime::spawn(async move {
        // GNOME 的插件模式要 Kabegame 的 Shell 扩展在线：开机自启时等它上线，等不到就退回原生模式（再往下按原生模式初始化）
        #[cfg(target_os = "linux")]
        crate::wallpaper::manager::gnome::settle_on_startup().await;

        // 初始化壁纸控制器（如创建窗口等）
        if let Err(e) = WallpaperController::global().init() {
            tracing::warn!("Failed to initialize wallpaper controller: {}", e);
        }

        if let Err(e) = init_wallpaper_on_startup().await {
            tracing::warn!("init_wallpaper_on_startup failed: {}", e);
        } else {
            tracing::debug!("init finished");
        }
    });
    tauri::async_runtime::spawn(async {
        if let Err(e) = WallpaperRotator::global().ensure_running().await {
            tracing::warn!("Failed to ensure wallpaper rotator running: {}", e);
        }
    });
}

/// 启动事件转发任务（将同步广播和异步广播都收拢到一个接口处）
pub fn start_event_forward_task() {
    let task_future = async {
        EventBroadcaster::start_forward_task().await;
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

/// 启动本地事件转发循环（将 Broadcaster 事件转发给 Tauri 前端，桌面与 Android 均需）
/// 从 URL/插件 ID 推导子通知标题（取 URL 末段文件名,回退插件 ID）。
#[cfg(all(target_os = "android", not(feature = "web")))]
fn download_notification_title(url: &str, plugin_id: &str) -> String {
    url.rsplit('/')
        .next()
        .map(|s| s.split(['?', '#']).next().unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| plugin_id.to_string())
}

/// 镜像 TaskDrawer「正在下载」面板,把当前活跃下载 + 运行任务数同步到通知栏。
/// 数据全部现读自 `DownloadQueue::get_active_downloads()`,startup 不维护任何集合。
#[cfg(all(target_os = "android", not(feature = "web")))]
async fn refresh_notifications<R: Runtime>(app: &AppHandle<R>) {
    use tauri_plugin_task_notification::{DownloadNotificationItem, TaskNotificationExt};

    let downloads = TaskScheduler::global()
        .download_queue()
        .get_active_downloads()
        .await
        .unwrap_or_default();
    let items: Vec<DownloadNotificationItem> = downloads
        .iter()
        .filter(|d| !d.state.is_terminal())
        .map(|d| {
            let (indeterminate, progress) = match d.total_bytes {
                Some(total) if total > 0 => (
                    false,
                    (d.received_bytes.saturating_mul(100) / total).min(100) as u8,
                ),
                _ => (true, 0u8),
            };
            DownloadNotificationItem {
                id: d.id,
                title: download_notification_title(&d.url, &d.plugin_id),
                indeterminate,
                progress,
            }
        })
        .collect();
    let running = TaskScheduler::global().running_worker_count() as u32;
    let _ = app
        .task_notification()
        .update_notifications(running, items)
        .await;
}

#[cfg(all(target_os = "android", not(feature = "web")))]
static DOWNLOAD_NOTIFICATION_TICKER_RUNNING: AtomicBool = AtomicBool::new(false);

/// 下载进度不再依赖高频事件；首个状态事件启动单例 ticker，空闲后自行退出。
#[cfg(all(target_os = "android", not(feature = "web")))]
fn ensure_notification_ticker<R: Runtime>(app: AppHandle<R>) {
    if DOWNLOAD_NOTIFICATION_TICKER_RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            refresh_notifications(&app).await;
            let has_active = TaskScheduler::global()
                .download_queue()
                .get_active_downloads()
                .await
                .unwrap_or_default()
                .into_iter()
                .any(|download| !download.state.is_terminal());
            if !has_active {
                DOWNLOAD_NOTIFICATION_TICKER_RUNNING.store(false, Ordering::Release);

                // 与状态事件并发退出时再确认一次：若事件已启动新 ticker，则当前任务退出；
                // 若尚无人接手但队列又出现活动项，则当前任务重新取得所有权并继续。
                let became_active = TaskScheduler::global()
                    .download_queue()
                    .get_active_downloads()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .any(|download| !download.state.is_terminal());
                if !became_active
                    || DOWNLOAD_NOTIFICATION_TICKER_RUNNING
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_err()
                {
                    break;
                }
            }
        }
    });
}

pub fn start_event_loop<#[cfg(not(feature = "web"))] R: Runtime>(
    #[cfg(not(feature = "web"))] app: AppHandle<R>,
) {
    #[cfg(any(feature = "web", not(target_os = "android")))]
    let bus = event_bus().clone();
    #[cfg(any(feature = "web", not(target_os = "android")))]
    let mut counter = 0u64;

    let broadcaster = EventBroadcaster::global();
    let event_loop_future = async move {
        let mut rx = broadcaster.subscribe_filtered_stream(&AppEventKind::default_kinds());
        tracing::debug!("ready for receive event");
        while let Some((_, event)) = rx.recv().await {
            let kind = event.kind();

            #[cfg(any(feature = "web", not(target_os = "android")))]
            if bus.receiver_count() > 0 {
                counter += 1;
                let _ = bus.send(SseMessage {
                    event: kind.as_event_name(),
                    data: serde_json::to_string(&*event).unwrap_or_else(|_| "null".into()),
                    id: counter,
                });
            }

            // 事件名与 payload：Generic 自带，其余按 kind 名发全量事件。算完只 emit 一次，
            // 副作用另行 match —— 不要把副作用写成 emit 的分支，那样会抢占 emit
            // （Android 的 TaskChanged 曾因此完全收不到事件）。
            #[cfg(not(feature = "web"))]
            {
                let (name, payload) = if let AppEvent::Generic { event, payload } = &*event {
                    (event.clone(), payload.clone())
                } else {
                    (
                        kind.as_event_name(),
                        serde_json::to_value(&event).unwrap_or(serde_json::Value::Null),
                    )
                };
                let _ = app.emit(name.as_str(), payload);
            }

            match &*event {
                // 落盘是所有设置写入方的公共收口（命令、爬虫、壁纸轮播……都会改设置），
                // 只能留在事件循环里；语言与并发等按 key 的副作用已下沉到各自 command。
                AppEvent::SettingChange { changes } => {
                    if let Err(e) = Settings::trigger_debounce_save() {
                        tracing::warn!("保存设置失败 {}", e);
                    }
                    // 托盘的壁纸段跟着设置走（设置页、托盘自己、CLI、GNOME 扩展掉线退回原生……任何入口改的都算）
                    #[cfg(all(not(feature = "web"), not(mobile)))]
                    if crate::tray::WALLPAPER_SECTION_KEYS
                        .iter()
                        .any(|key| changes.get(*key).is_some())
                    {
                        crate::tray::sync_wallpaper_section(&app);
                    }
                    #[cfg(any(feature = "web", mobile))]
                    let _ = changes;
                }
                // surf 的所有导入路径最终都会广播 DownloadState，在这里统一反馈终态。
                // 安卓上畅游下载也走 reqwest + 图库导入，同样在这里弹页内 toast。
                #[cfg(not(feature = "web"))]
                AppEvent::DownloadState {
                    id, state, error, ..
                } if matches!(state, DownloadState::Completed | DownloadState::Failed) => {
                    let dq = TaskScheduler::global().download_queue();
                    if let Some(info) = dq.get_active_download(*id) {
                        if info.surf_record_id.is_some() {
                            match state {
                                DownloadState::Completed => {
                                    crate::commands::surf_common::surf_toast_for_host(
                                        &app,
                                        &info.plugin_id,
                                        &t!("webview.toast.succeeded"),
                                        "success",
                                    );
                                }
                                _ => {
                                    crate::commands::surf_common::surf_toast_for_host(
                                        &app,
                                        &info.plugin_id,
                                        error
                                            .clone()
                                            .unwrap_or_else(|| t!("webview.toast.failed"))
                                            .as_str(),
                                        "failed",
                                    );
                                }
                            }
                        }
                    }
                }
                #[cfg(target_os = "android")]
                AppEvent::TaskChanged { diff, .. } => {
                    // 任务状态变化时刷新汇总(运行数 + 下载快照);完成态由命令内「无下载+无运行」自动转「全部完成」。
                    if diff.get("status").is_some() {
                        refresh_notifications(&app).await;
                    }
                }
                _ => {}
            }

            // Android：状态变更立即刷新；非终态进度由后端 1s ticker 读取快照。
            #[cfg(all(target_os = "android", not(feature = "web")))]
            match &*event {
                AppEvent::DownloadState { .. } => {
                    refresh_notifications(&app).await;
                    ensure_notification_ticker(app.clone());
                }
                AppEvent::DownloadRemoved { .. } => refresh_notifications(&app).await,
                _ => {}
            }
        }
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(event_loop_future);
    #[cfg(feature = "web")]
    tokio::spawn(event_loop_future);
}

/// 单例检测：若已有实例在运行则通过 IPC 转发请求并退出，仅在桌面端、在 setup 最早阶段调用（早于 init_shortcut）。
#[cfg(not(target_os = "android"))]
pub fn try_forward_to_existing_instance_and_exit() {
    use kabegame_core::ipc::ipc::{request, IpcRequest};

    let rt = match tokio::runtime::Runtime::new() {
        Ok(r) => r,
        Err(_) => return,
    };
    let another = rt.block_on(kabegame_core::ipc::server::check_existing_app_instance());
    if !another {
        return;
    }
    println!("[IPC] 检测到已有实例在运行，转发请求并退出...");
    let _ = rt.block_on(request(IpcRequest::AppShowWindow));
    if let Some(path) = extract_kgpg_file_from_args() {
        let _ = rt.block_on(request(IpcRequest::AppImportPlugin { kgpg_path: path }));
    }
    std::process::exit(0);
}

/// 启动 IPC 服务（仅需 app_handle，DedupeService 等由全局单例提供）
#[cfg(not(target_os = "android"))]
pub fn start_ipc_server<#[cfg(not(feature = "web"))] R: Runtime>(
    #[cfg(not(feature = "web"))] app_handle: AppHandle<R>,
) {
    tracing::info!("Starting IPC server...");

    let task_future = async move {
        // 启动服务器（app_handle 直接传入 dispatch_request）
        let res = kabegame_core::ipc::server::serve_with_events(move |req| {
            #[cfg(not(feature = "web"))]
            let app_handle = app_handle.clone();
            async move {
                use crate::ipc::dispatch_request;
                dispatch_request(
                    req,
                    #[cfg(not(feature = "web"))]
                    app_handle,
                )
                .await
            }
        })
        .await;

        if let Err(e) = res {
            tracing::warn!("服务器退出: {}", e);
        }
    };

    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

pub fn extract_kgpg_file_from_args() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    // 简单启发式：找第一个以 .kgpg 结尾的参数
    for arg in args.iter().skip(1) {
        if arg.ends_with(".kgpg") {
            return Some(arg.clone());
        }
    }
    None
}

pub fn init_download_workers() {
    let task_future = async {
        TaskScheduler::global().set_download_concurrency().await;
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

pub fn start_download_workers() {
    let task_future = async {
        TaskScheduler::global()
            .start_workers(kabegame_core::crawler::MAX_TASK_WORKER_LOOPS)
            .await;
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

/// 网页收集 WebView 任务注入到 bootstrap crawl_js 槽位的脚本：发现（core builtin 载荷）+
/// HTML+CSS 快照 + 两后端公共编排 + WebView 入口（滚动 / 发现 / 冻结 / 下载 / exit）。
fn webpage_webview_crawl_js() -> String {
    [
        kabegame_core::plugin::webpage::PAGE_DISCOVER_JS,
        "\n",
        include_str!("webview_js/page_snapshot.js"),
        "\n",
        kabegame_core::plugin::webpage::WEBPAGE_COLLECT_JS,
        "\n",
        include_str!("webview_js/webpage_webview_collect.js"),
    ]
    .concat()
}

/// 一个 WebView 爬虫任务要注入的初始化脚本（桌面 CEF 窗口与安卓宿主 WebView 共用）。
///
/// 顺序固定：i18n → media_capture → media_download → 该任务的 bootstrap（vars + crawl.js
/// 烘焙进去的一次性脚本）。安卓调用方负责再套一层「只注入主框架」的守卫。
#[cfg(not(feature = "web"))]
pub(crate) fn crawler_initialization_scripts(
    run: &Arc<kabegame_core::crawler::task_scheduler::Task>,
) -> Result<Vec<String>, String> {
    let plugin = &run.params.plugin;
    let (crawl_js, vars) =
        if kabegame_core::crawler::webpage::is_webview_task(&plugin.id, &run.params.config) {
            // 网页收集 WebView：builtin 发现脚本 + 快照 + 公共编排 + WebView 入口，
            // vars 额外带上宿主参数（冻结开关、扩展名）
            let mut vars = serde_json::Map::from_iter(run.params.config.clone());
            if let serde_json::Value::Object(extra) =
                kabegame_core::crawler::webpage::collect_params(run)
            {
                vars.extend(extra);
            }
            (webpage_webview_crawl_js(), serde_json::Value::Object(vars))
        } else {
            let js = plugin
                .script
                .js_source()
                .ok_or_else(|| format!("Plugin {} missing webview crawl script", plugin.id))?
                .to_string();
            (
                js,
                serde_json::to_value(&run.params.config).unwrap_or_default(),
            )
        };
    let vars_json = serde_json::to_string(&vars)
        .map_err(|e| format!("Failed to serialize crawler vars: {e}"))?;
    let common_json = serde_json::to_string(&serde_json::json!({
        "baseUrl": if plugin.base_url.trim().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::Value::String(plugin.base_url.trim().to_string())
        },
        "isDryRun": run.params.is_dry_run,
    }))
    .map_err(|e| format!("Failed to serialize crawler common config: {e}"))?;
    // bootstrap.js 是模板：把该任务的 merged_config（vars）与插件 crawl.js 烘焙进去，
    // 得到该任务专属的一次性注入脚本（每页 document-start 自执行，无乒乓）。
    let bootstrap = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/webview_js/bootstrap.js"
    ))
    .replace("__KB_COMMON_JSON__", &common_json)
    .replace("__KB_VARS_JSON__", &vars_json)
    .replace(
        "__KB_LANG__",
        &serde_json::to_string(&Settings::global().get_resolved_language())
            .map_err(|error| format!("Failed to serialize crawler language: {error}"))?,
    )
    .replace("/*__KB_CRAWL_JS__*/", &crawl_js);
    Ok(vec![
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/webview_js/webview_i18n.js"
        ))
        .to_string(),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/webview_js/media_capture.js"
        ))
        .to_string(),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/webview_js/media_download.js"
        ))
        .to_string(),
        bootstrap,
    ])
}

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
pub fn create_crawler_window<R: Runtime>(
    app_handle: AppHandle<R>,
    task_id: &str,
    base_url: &str,
    scripts: &[String],
) -> Result<(), String> {
    let label = crawler_window_label(task_id);
    if let Some(window) = app_handle.get_webview_window(&label) {
        let target = if base_url.trim().is_empty() {
            "about:blank"
        } else {
            base_url
        };
        let parsed = url::Url::parse(target)
            .map_err(|e| format!("Invalid crawler URL '{}': {}", target, e))?;
        window
            .navigate(parsed)
            .map_err(|e| format!("Failed to navigate crawler window: {}", e))?;
        return Ok(());
    }

    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let target = if base_url.trim().is_empty() {
        "about:blank"
    } else {
        base_url
    };
    let target_url =
        url::Url::parse(target).map_err(|e| format!("Invalid crawler URL '{}': {}", target, e))?;
    let task_id_for_download = task_id.to_string();
    let title_kind = crate::window_title::WebPageWindow::Crawler {
        task_id: task_id.to_string(),
    };
    let mut builder =
        WebviewWindowBuilder::new(&app_handle, &label, WebviewUrl::External(target_url))
            .title(crate::window_title::initial_title(&title_kind))
            .on_document_title_changed(move |window, title| {
                crate::window_title::on_page_title(&window, title_kind.clone(), title);
            })
            .visible(false)
            .skip_taskbar(true)
            .resizable(false)
            .inner_size(1920.0, 1080.0);
    for script in scripts {
        builder = builder.initialization_script(script);
    }
    builder
        .on_page_load(move |_webview, _payload| {})
        .on_download(move |webview, event| match event {
            DownloadEvent::Requested { url, destination } => {
                let suggested_name = destination
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(ToOwned::to_owned);
                if crate::commands::crawler::claim_native_download_destination(
                    Some(&task_id_for_download),
                    None,
                    &url,
                    destination,
                ) {
                    return true;
                }

                let dq = TaskScheduler::global().download_queue();
                // start_download 超时后同一 active 条目仍会短暂存在；拒绝迟到请求，
                // 不把它误判成页面自发下载再次入队。
                if dq.has_active_native_owner_url(Some(&task_id_for_download), None, url.as_str()) {
                    return false;
                }

                let Some(run) = TaskScheduler::global().get_run(&task_id_for_download) else {
                    return false;
                };
                if let Err(error) = crate::commands::crawler::assign_page_download_destination(
                    &run.vfs,
                    run.fs_handle,
                    &url,
                    suggested_name.as_deref(),
                    destination,
                ) {
                    crate::commands::crawler::notify_page_download(
                        &webview,
                        serde_json::json!({
                            "url": url.as_str(),
                            "success": false,
                            "error": error,
                        }),
                    );
                    return false;
                }
                true
            }
            DownloadEvent::Finished { url, path, success } => {
                match path
                    .as_deref()
                    .and_then(crate::commands::crawler::native_download_id_from_path)
                {
                    Some(_) => crate::commands::crawler::finish_native_download(
                        Some(&task_id_for_download),
                        None,
                        &url,
                        path,
                        success,
                    ),
                    None => match (path, TaskScheduler::global().get_run(&task_id_for_download)) {
                        (Some(path), Some(run)) => {
                            crate::commands::crawler::finish_page_download(
                                &webview,
                                &run.vfs,
                                run.fs_handle,
                                &url,
                                &path,
                                success,
                            );
                        }
                        (Some(path), None) => {
                            let _ = std::fs::remove_file(path);
                        }
                        (None, _) => crate::commands::crawler::finish_native_download(
                            Some(&task_id_for_download),
                            None,
                            &url,
                            None,
                            success,
                        ),
                    },
                }
                true
            }
            _ => true,
        })
        .build()
        .map_err(|e| format!("创建 crawler 窗口失败: {}", e))?;

    Ok(())
}

#[cfg(all(not(target_os = "android"), not(feature = "web")))]
pub fn init_crawler_webview_handler<R: Runtime>(app_handle: AppHandle<R>) -> Result<(), String> {
    let handler = Arc::new(AppCrawlerWebViewHandler { app: app_handle });
    set_webview_handler(handler)
}

/// 安卓宿主 Activity 的建窗：Activity 只当 wry 的宿主，页面随后由 `CrawlerHost` 停靠到主界面下。
///
/// tao 用 `getLocalClassName()` 登记 Activity 名：dev 包 applicationId = app.kabegame.dev，
/// 类是全限定名 `app.kabegame.MainActivity`，写死 "MainActivity" 会匹配不到，故从主窗口读实际登记名。
/// 每段初始化脚本套 `android_init_script` 守卫：只在主框架、且每个文档只执行一次。
#[cfg(all(target_os = "android", not(feature = "web")))]
pub(crate) fn create_crawler_activity<R: Runtime>(
    app: AppHandle<R>,
    label: &str,
    base_url: &str,
    scripts: &[String],
    user_agent: Option<&str>,
) -> Result<(), String> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let target = if base_url.trim().is_empty() {
        "about:blank"
    } else {
        base_url
    };
    let target_url =
        url::Url::parse(target).map_err(|e| format!("Invalid crawler URL '{}': {}", target, e))?;
    let creator_activity = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?
        .activity_name()
        .map_err(|e| format!("读取主窗口 Activity 名失败: {e}"))?;
    let mut builder = WebviewWindowBuilder::new(&app, label, WebviewUrl::External(target_url))
        .activity_name("CrawlerActivity")
        .created_by_activity_name(creator_activity)
        // 超过阈值（JSON 8 KiB / raw 1 KiB）的 invoke 响应与 Channel 消息要靠 fetch
        // `<scheme>://ipc.localhost` 取。安卓默认 http，在 https 页面里属于混合内容，改用 https。
        .use_https_scheme(true);
    // 非 None 时是目标站畅游记录的桌面 UA（见 crawler_android::create_task_window）；
    // Client Hints 与视口由 CrawlerActivity 按 UA 是否被改过补齐。
    if let Some(user_agent) = user_agent {
        builder = builder.user_agent(user_agent);
    }
    for (index, script) in scripts.iter().enumerate() {
        builder = builder.initialization_script(crate::commands::surf_common::android_init_script(
            script.clone(),
            &format!("crawler-{index}"),
        ));
    }
    builder
        .build()
        .map_err(|e| format!("创建 crawler 宿主 Activity 失败: {e}"))?;
    Ok(())
}

#[cfg(all(target_os = "android", not(feature = "web")))]
pub fn init_crawler_webview_handler<R: Runtime>(app_handle: AppHandle<R>) -> Result<(), String> {
    set_webview_handler(Arc::new(
        crate::commands::crawler_android::AndroidCrawlerWebViewHandler::new(app_handle),
    ))
}

/// 启动 TaskScheduler（启动 DownloadQueue 的 worker）
pub fn start_task_scheduler() {
    let task_future = async {
        TaskScheduler::global().start_download_workers_async().await;
        TaskScheduler::global().set_task_concurrency();
    };
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(task_future);
    #[cfg(feature = "web")]
    tokio::spawn(task_future);
}

/// 启动时逐个活跃目标恢复"当前壁纸"
///
/// 每个目标只"尝试还原自己的当前壁纸"：图片行或文件已不存在、设置失败都清空该目标的当前壁纸；
/// 选图与回退由 rotator 负责。
#[cfg(not(feature = "web"))]
pub async fn init_wallpaper_on_startup() -> Result<(), String> {
    use std::path::Path;

    // 壁纸功能已关闭：启动时不恢复壁纸。
    if !Settings::global().get_wallpaper_enabled() {
        return Ok(());
    }

    // Linux Plasma + 插件模式：若当前系统壁纸插件不是 Kabegame，自动切到 Kabegame（与 Windows/macOS 窗口模式启动时对齐）
    #[cfg(target_os = "linux")]
    {
        use crate::linux_desktop::{linux_desktop, LinuxDesktop};
        use crate::wallpaper::manager::plasma::ensure_plasma_plugin_aligned;
        let mode = Settings::global().get_wallpaper_mode();
        if linux_desktop() == LinuxDesktop::Plasma && mode == "plasma-plugin" {
            if let Err(e) = ensure_plasma_plugin_aligned() {
                tracing::warn!("ensure_plasma_plugin_aligned failed: {}", e);
            }
        }
    }

    let controller = WallpaperController::global();
    // 启动时只"尝试还原各目标的当前壁纸"，不在这里做大规模选图/回退，
    // 回退与轮播逻辑由 rotator 负责。
    let settings = Settings::global();
    let clear_current = |target_id: &str| {
        let _ = settings.update_wallpaper_target(target_id, Default::default, |config| {
            config.set_current_image_id(None)
        });
    };
    let manager = controller.active_manager().await?;
    for (target_id, placement) in controller.layout().targets {
        let config = settings
            .get_wallpaper_target(&target_id)
            .unwrap_or_default();
        let Some(id) = config.current_image_id.as_deref() else {
            continue;
        };

        let img_v = Storage::find_image_by_id(id).map_err(|e| format!("Storage error: {}", e))?;

        let Some(img_info) = img_v else {
            clear_current(&target_id);
            continue;
        };
        let path = img_info.local_path;

        if !Path::new(&path).exists() {
            clear_current(&target_id);
            continue;
        }
        // 当前模式显示不了（WPE 壁纸 / 视频在原生模式）：不设、保留记录，同切换壁纸模式
        if let Err(reason) = crate::wallpaper::manager::displayable_in_mode(
            &settings.get_wallpaper_mode(),
            img_info.media_type.as_deref(),
            &path,
        ) {
            tracing::debug!("启动恢复壁纸：目标 {target_id} 的当前壁纸{reason}，不设置: {path}");
            continue;
        }

        // 恢复不带过渡。设置失败（后端一时不可用，如 GNOME 扩展掉线正在退回原生模式）只记日志、保留记录：文件不在的情况上面已经清了
        let style = controller.effective_style(&config);
        if let Err(e) = manager
            .set_wallpaper(&path, &style, "none", &placement)
            .await
        {
            tracing::warn!("启动恢复壁纸：目标 {target_id} 设置失败: {e}");
        }
    }

    Ok(())
}
