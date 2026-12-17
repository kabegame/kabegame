use crate::crawler::task_scheduler::panic_message;
use crate::emitter::GlobalEmitter;
use crate::settings::Settings;
use crate::storage::image_events::delete_images_with_events;
use crate::storage::{Storage, HIDDEN_ALBUM_ID};
use serde::{Deserialize, Serialize};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};

const CLEANUP_BATCH_SIZE: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenCleanupRunState {
    pub running: bool,
    pub total: usize,
    pub processed: usize,
    pub removed: usize,
    pub kept_files: usize,
}

static GLOBAL_HIDDEN_CLEANUP: OnceLock<Arc<HiddenCleanupService>> = OnceLock::new();

#[derive(Default)]
pub struct HiddenCleanupService {
    cancel_flag: Mutex<Option<Arc<AtomicBool>>>,
    run_state: Mutex<HiddenCleanupRunState>,
}

impl HiddenCleanupService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn init_global(service: Arc<HiddenCleanupService>) -> Result<(), String> {
        GLOBAL_HIDDEN_CLEANUP
            .set(service)
            .map_err(|_| "HiddenCleanupService already initialized".to_string())
    }

    pub fn global() -> Arc<HiddenCleanupService> {
        GLOBAL_HIDDEN_CLEANUP
            .get()
            .expect("HiddenCleanupService not initialized")
            .clone()
    }

    /// `delete_files` 为真时把源文件一并移入回收站（目录型 WPE 壁纸按来源分流，
    /// 见 `wpe::WpeDeleteGuard`）；为假只删库记录，磁盘上的文件原样保留。
    /// 调用方必须显式给出，默认由界面决定（清空隐藏画册的勾选默认不勾）。
    pub async fn start(
        self: Arc<Self>,
        storage: Arc<Storage>,
        delete_files: bool,
    ) -> Result<(), String> {
        // 先统计再占位：统计失败时什么都没占住
        let total = storage.count_album_images(HIDDEN_ALBUM_ID)?;
        let cancel = self.begin(total)?;
        GlobalEmitter::global().emit_busy_tasks_change("hiddenCleanup");

        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            tracing::info!(
                "开始清理，共 {total} 条（源文件{}）",
                if delete_files {
                    "一并删除"
                } else {
                    "保留"
                }
            );
            // panic 也要走到下面的收尾，否则重启前再也不能清理
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                run_hidden_cleanup(&self, &handle, &storage, &cancel, delete_files)
            }))
            .unwrap_or_else(|payload| Err(format!("清理异常中断: {}", panic_message(&*payload))));
            let (canceled, error) = match outcome {
                Ok(canceled) => (canceled, None),
                Err(error) => {
                    tracing::warn!("清理失败: {error}");
                    (false, Some(error))
                }
            };
            let state = self.get_run_state();
            // 先清状态再通知：前端收到完成事件会立刻重新拉取快照，用户也可能马上再开始一次
            self.finish();
            GlobalEmitter::global().emit_hidden_cleanup_finished(
                state.removed,
                state.kept_files,
                canceled,
                error,
            );
        });

        Ok(())
    }

    pub fn cancel(&self) -> Result<bool, String> {
        let guard = self
            .cancel_flag
            .lock()
            .map_err(|e| format!("Lock error: {e}"))?;
        if let Some(flag) = guard.as_ref() {
            flag.store(true, Ordering::Relaxed);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// `running == false` 时返回全零默认状态。
    pub fn get_run_state(&self) -> HiddenCleanupRunState {
        self.run_state
            .lock()
            .ok()
            .map(|state| state.clone())
            .unwrap_or_default()
    }

    /// 占住「正在清理」并写好初始运行状态；已经在清理时返回错误。
    fn begin(&self, total: usize) -> Result<Arc<AtomicBool>, String> {
        let mut running = self
            .cancel_flag
            .lock()
            .map_err(|e| format!("Lock error: {e}"))?;
        if running.is_some() {
            return Err("清理正在进行中".to_string());
        }
        *self
            .run_state
            .lock()
            .map_err(|e| format!("Lock error: {e}"))? = HiddenCleanupRunState {
            running: true,
            total,
            ..HiddenCleanupRunState::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        *running = Some(cancel.clone());
        Ok(cancel)
    }

    /// 清掉运行状态。先重置快照、最后才放开「正在清理」，免得冲掉紧接着开始的下一次刚写好的状态。
    fn finish(&self) {
        if let Ok(mut state) = self.run_state.lock() {
            *state = HiddenCleanupRunState::default();
        }
        if let Ok(mut running) = self.cancel_flag.lock() {
            *running = None;
        }
    }

    fn update_run_state(&self, processed: usize, removed: usize, kept_files: usize) {
        if let Ok(mut state) = self.run_state.lock() {
            state.processed = processed;
            state.removed = removed;
            state.kept_files = kept_files;
        }
    }
}

/// 逐批删除，返回是否被取消。计数写在运行状态里，由调用方收尾时取。
fn run_hidden_cleanup(
    service: &HiddenCleanupService,
    handle: &tokio::runtime::Handle,
    storage: &Storage,
    cancel: &AtomicBool,
    delete_files: bool,
) -> Result<bool, String> {
    let mut processed = 0usize;
    let mut removed = 0usize;
    let mut kept_files = 0usize;
    let mut previous_batch: Option<Vec<String>> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(true);
        }

        let batch = storage.get_album_image_ids_batch(HIDDEN_ALBUM_ID, CLEANUP_BATCH_SIZE)?;
        if batch.is_empty() {
            break;
        }

        let mut signature = batch.clone();
        signature.sort_unstable();
        if previous_batch.as_ref() == Some(&signature) {
            return Err(format!(
                "连续两批得到相同的 {} 个隐藏图片 id，停止清理以避免死循环",
                signature.len()
            ));
        }
        previous_batch = Some(signature);

        let purge = handle.block_on(delete_images_with_events(&batch, delete_files))?;
        // 被移除的图若是某个壁纸目标的当前壁纸，清空该目标
        let _ = Settings::global().clear_wallpaper_targets_current_images(&batch);
        processed += batch.len();
        removed += batch.len();
        kept_files += purge.kept;

        service.update_run_state(processed, removed, kept_files);
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_state_is_released_for_the_next_run() {
        let service = HiddenCleanupService::new();
        service.begin(10).unwrap();
        service.update_run_state(5, 5, 1);
        assert!(service.begin(10).is_err(), "同时只能有一次");
        assert!(service.cancel().unwrap());

        service.finish();
        assert!(!service.get_run_state().running);
        assert!(!service.cancel().unwrap());

        let cancel = service.begin(20).unwrap();
        assert!(!cancel.load(Ordering::Relaxed), "上一次的取消不带到下一次");
        let state = service.get_run_state();
        assert_eq!((state.total, state.processed), (20, 0));
    }
}
