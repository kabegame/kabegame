use kabegame_core::storage::hidden_cleanup::HiddenCleanupService;
#[cfg(not(target_os = "android"))]
use kabegame_core::storage::organize::OrganizeService;
use kabegame_core::storage::startup_state::{self, StartupPhase};
use kabegame_core::{
    crawler::{DownloadQueue, TaskScheduler},
    plugin::PluginManager,
    scheduler::Scheduler,
    settings::Settings,
    storage::Storage,
};
use std::sync::Arc;

/// Feature-gated async spawn helper.
/// In local (Tauri) mode tauri::async_runtime::spawn must be used — tokio::spawn
/// does not work from the synchronous setup() callback context.
/// In web mode we run inside our own tokio::Runtime::block_on, so tokio::spawn is fine.
fn spawn_bg<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    #[cfg(not(feature = "web"))]
    tauri::async_runtime::spawn(fut);
    #[cfg(feature = "web")]
    tokio::spawn(fut);
}

/// 毫秒级初始化：Settings、i18n 与事件广播。桌面端在主线程、主窗口创建之前调用
/// （窗口与 `start_event_loop` 依赖它们）；local 与 web 共用。
pub fn init_fast_globals() -> Result<(), String> {
    tracing::info!("Kabegame v{} bootstrap...", env!("CARGO_PKG_VERSION"));
    tracing::debug!("Initializing Globals...");
    startup_state::set(StartupPhase::Settings);

    Settings::init_global().map_err(|e| format!("Failed to initialize settings: {}", e))?;
    tracing::info!("Settings initialized");
    // main 里对齐 Vulkan 设备时日志系统还没起来，这里补打决定
    #[cfg(all(feature = "standard", target_os = "linux"))]
    crate::linux_gpu::log_alignment();

    // 同步后端 i18n 语言（从配置恢复）
    {
        let lang = Settings::global().get_language();
        kabegame_i18n::sync_locale(lang.as_deref());
    }

    // 事件广播只依赖自身，提前到这里让事件循环在重型初始化之前就绪。
    kabegame_core::ipc::server::EventBroadcaster::init_global(1000)
        .map_err(|e| format!("EventBroadcaster: {}", e))?;
    kabegame_core::ipc::server::SubscriptionManager::init_global()
        .map_err(|e| format!("SubscriptionManager: {}", e))?;
    kabegame_core::emitter::GlobalEmitter::init_global()
        .map_err(|e| format!("GlobalEmitter: {}", e))?;
    tracing::info!("Event broadcaster and emitter initialized");
    Ok(())
}

/// 重型初始化：PluginManager、Storage（schema 迁移 + 被依赖的回填 + 统计刷新）、调度器与各 Service。
/// 桌面端与 Android 在独立线程里调用（期间启动页经 `startup_state` 显示进度），web 顺序调用。
/// 不得包含必须在主线程执行的调用（托盘、壁纸控制器等放在 app 层的 `init_post`）。
pub fn init_heavy_globals() -> Result<(), String> {
    startup_state::set(StartupPhase::Plugins);
    PluginManager::init_global()
        .map_err(|e| format!("Failed to initialize plugin manager: {}", e))?;
    tracing::info!("Plugin manager initialized");

    // 迁移、阻塞回填与统计刷新的进度由 Storage 直接写进 startup_state。
    Storage::init_global_for_app().map_err(|e| format!("Failed to initialize storage: {}", e))?;
    // 网页壁纸目录索引（file: 闸门与网页壁纸拉取的数据源，也记着场景壁纸目录）：必须先于任何网页壁纸 /
    // 场景宿主 iframe 就绪。主窗口要等启动页 Ready 才会打开预览、壁纸窗口在 init_post 才建，所以放在这里而不是
    // init_post。场景宿主的范围（宿主目录、WPE 安装目录）先算好，索引注册的解析器里宿主目录优先。
    #[cfg(feature = "wpe")]
    {
        crate::wallpaper::wpe_scene_host::refresh_scene_host();
        crate::wallpaper::wpe_web_dir_index::init_wpe_web_dir_index();
    }
    startup_state::set(StartupPhase::Services);
    let failed_count = Storage::global()
        .mark_pending_running_tasks_as_failed()
        .unwrap_or(0);
    if failed_count > 0 {
        tracing::info!("Marked {failed_count} pending/running task(s) as failed");
    }
    tracing::info!("Storage initialized");
    // 收藏画册使用当前 locale 的 i18n 名称（与语言切换时 set_favorite_album_name 一致）
    let raw = kabegame_i18n::t!("albums.favorite");
    let name = if raw == "albums.favorite" {
        "收藏"
    } else {
        raw.as_str()
    };
    let _ = Storage::global().set_favorite_album_name(name);
    // 官方插件源使用当前 locale 的 i18n 名称（与语言切换时 set_official_source_name 一致）
    let raw_source_name = kabegame_i18n::t!("plugins.officialGithubReleaseSourceName");
    let source_name = if raw_source_name == "plugins.officialGithubReleaseSourceName" {
        kabegame_core::storage::plugin_sources::OFFICIAL_PLUGIN_SOURCE_DEFAULT_DB_NAME
    } else {
        raw_source_name.as_str()
    };
    let _ = Storage::global()
        .plugin_sources()
        .set_official_source_name(source_name);

    tracing::info!("Runtime initialized");

    let download_queue = Arc::new(DownloadQueue::new());
    tracing::info!("DownloadQueue initialized");

    TaskScheduler::init_global(download_queue.clone())
        .map_err(|e| format!("Failed to initialize task scheduler: {}", e))?;
    tracing::info!("TaskScheduler initialized");
    Scheduler::init_global().map_err(|e| format!("Failed to initialize scheduler: {}", e))?;
    spawn_bg(async {
        if let Err(e) = Scheduler::global().start().await {
            tracing::warn!("Failed to start scheduler: {}", e);
        }
    });
    tracing::info!("Auto scheduler initialized");

    tracing::info!("ProviderRuntime deferred until kgpg plugin init");

    // OrganizeService 在 local 和 web 模式下均需要（非 Android）
    #[cfg(not(target_os = "android"))]
    OrganizeService::init_global(Arc::new(OrganizeService::new()))?;
    HiddenCleanupService::init_global(Arc::new(HiddenCleanupService::new()))?;

    #[cfg(any(feature = "web", not(target_os = "android")))]
    crate::web::init_registry();

    Ok(())
}

/// 不经 Tauri 初始化 `AppPaths`（Web 版与命令行共用），路径全部由 `dirs` 与可执行文件的位置推出。
///
/// 数据目录由编译期的 `kabegame_data` cfg 决定（构建系统的 `--data dev|prod`）：
/// dev = 仓库内 `.kabegame/debug/{data,cache,tmp}`，prod = 系统用户数据目录。
/// dev 找不到仓库根时报错，不退到系统用户数据目录，那里是已安装版的真实数据。
#[cfg(any(feature = "web", feature = "cli"))]
pub fn init_headless_paths() -> Result<(), String> {
    use kabegame_core::app_paths::{is_dev, repo_root_dir, AppPaths};

    let dev_debug_dir = if is_dev() {
        let root = repo_root_dir().ok_or_else(|| {
            "dev 数据模式需要在 Kabegame 仓库内运行（要能定位到包含 package.json 与 src-tauri/ 的目录）"
                .to_string()
        })?;
        Some(root.join(".kabegame").join("debug"))
    } else {
        None
    };
    let data_dir = dev_debug_dir
        .as_ref()
        .map(|dir| dir.join("data"))
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .or_else(dirs::data_dir)
                .expect("cannot determine data dir")
                .join("Kabegame")
        });
    let cache_dir = dev_debug_dir
        .as_ref()
        .map(|dir| dir.join("cache"))
        .unwrap_or_else(|| {
            dirs::cache_dir()
                .expect("cannot determine cache dir")
                .join("Kabegame")
        });
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
    let resource_dir = exe_dir
        .as_deref()
        .map(|dir| dir.join("resources"))
        .unwrap_or_else(|| std::env::temp_dir().join("Kabegame").join("resources"));

    let compatibles_dir_path = data_dir.join("compatibles");
    AppPaths::init(AppPaths {
        data_dir,
        cache_dir,
        temp_dir: dev_debug_dir
            .as_ref()
            .map(|dir| dir.join("tmp"))
            .unwrap_or_else(|| std::env::temp_dir().join("Kabegame")),
        resource_dir,
        exe_dir,
        external_data_dir: None,
        pictures_dir: dirs::picture_dir(),
        compatibles_dir_path,
    })
}
