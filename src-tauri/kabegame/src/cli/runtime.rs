//! 本地模式：在命令行自己的进程里初始化数据库、插件与任务运行时。

use super::backend::LocalNeeds;
use crate::core_init::init_headless_paths;
use kabegame_core::plugin::PluginManager;

pub(super) fn init_standalone_globals() -> Result<(), String> {
    init_headless_paths()?;
    init_local_globals()
}

fn init_local_globals() -> Result<(), String> {
    use kabegame_core::{emitter::GlobalEmitter, settings::Settings, storage::Storage};

    // 必须早于 GlobalEmitter：emit_* 会取 EventBroadcaster 的全局单例，没初始化就 panic。
    init_event_runtime()?;
    Settings::init_global()?;
    Storage::init_global()?;
    GlobalEmitter::init_global()?;
    Ok(())
}

/// 事件运行时。由本地后端初始化在最前面调用，不要在外面再调一次
/// （`init_global` 对重复初始化返回 Err）。
///
/// 顺序与主程序的 `core_init` 一致：
/// EventBroadcaster → SubscriptionManager → GlobalEmitter → DownloadQueue → TaskScheduler。
fn init_event_runtime() -> Result<(), String> {
    use kabegame_core::ipc::server::{EventBroadcaster, SubscriptionManager};
    EventBroadcaster::init_global(1000).map_err(|e| format!("EventBroadcaster: {e}"))?;
    SubscriptionManager::init_global().map_err(|e| format!("SubscriptionManager: {e}"))?;
    Ok(())
}

fn init_task_runtime() -> Result<(), String> {
    use kabegame_core::crawler::{DownloadQueue, TaskScheduler};
    use std::sync::Arc;
    let download_queue = Arc::new(DownloadQueue::new());
    TaskScheduler::init_global(download_queue).map_err(|e| format!("TaskScheduler: {e}"))?;
    Ok(())
}

pub(super) async fn init_local_runtime(needs: LocalNeeds) -> Result<(), String> {
    use kabegame_core::crawler::{TaskScheduler, MAX_TASK_WORKER_LOOPS};
    use kabegame_core::ipc::server::EventBroadcaster;

    init_local_globals()?;
    if needs.plugin {
        PluginManager::init_global_without_metadata_migrations()?;
    }
    if needs.tasks {
        init_task_runtime()?;
        tokio::spawn(async { EventBroadcaster::start_forward_task().await });
        let scheduler = TaskScheduler::global();
        scheduler.start_workers(MAX_TASK_WORKER_LOOPS).await;
        scheduler.start_download_workers_async().await;
    }
    Ok(())
}
