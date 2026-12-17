use crate::crawler::downloader::{
    get_default_images_dir, resolve_crawl_output_dir, ActiveDownloadInfo, DownloadQueue,
};
use crate::crawler::task_log_i18n::task_log_i18n;
use crate::emitter::GlobalEmitter;
use crate::local_folder::import::LOCAL_FOLDER_PLUGIN_ID;
use crate::plugin::webpage::WEBPAGE_PLUGIN_ID;
use crate::plugin::{check_min_app_version, PluginManager, VarDefinition, VarOption};
use crate::schedule_sync::on_crawl_task_reached_terminal;
use crate::settings::Settings;
use crate::storage::tasks::TaskStatus;
use crate::storage::{Storage, TaskInfo};
#[cfg(feature = "wpe")]
use crate::wpe::WPE_IMPORT_PLUGIN_ID;
use futures_util::FutureExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock, RwLock as StdRwLock};
use std::time::Duration;
use tokio::sync::{mpsc, Mutex, Notify};
use url::Url;

#[cfg(all(not(target_os = "ios"), feature = "plugin-runtime"))]
pub mod input_mounts;
pub mod retry;
pub mod task;
pub use task::{Task, TaskError, TaskParams, TaskResult};

/// 任务 worker 协程数量上限（与设置「同时运行任务数」1~10 一致；实际并发由 `wait_for_task_slot` 与设置共同限制）。
pub const MAX_TASK_WORKER_LOOPS: usize = 10;

/// 首次进入 WebView 爬虫时的 page_label（Kabegame.pageLabel() 的初始值）。
const INITIAL_PAGE_LABEL: &str = "initial";

/// WebView 会话心跳超时：bootstrap.js 每 60s 上报一次（crawl_heartbeat），
/// 超过该时长未收到即判定窗口无响应，结束任务。
const WEBVIEW_HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(120);

use crate::crawler::webview::get_webview_handler;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrawlTaskRequest {
    /// 数据库任务记录 id；run_task 通过它从 Storage 读取完整 TaskInfo
    pub task_id: String,
    /// 可选：直接从指定 .kgpg 文件运行（用于插件编辑器/临时插件）
    #[serde(default)]
    pub plugin_file_path: Option<String>,
    /// CLI `--freeze-template`：冻结插件描述模板进本任务 metadata；只在内存中，不入任务记录
    #[serde(default)]
    pub freeze_template: bool,
}

/// 一次状态跳转附带的元数据（时间戳、错误信息）。
pub struct TaskTransition {
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct TaskScheduler {
    // 下载队列
    download_queue: Arc<DownloadQueue>,
    queue_tx: mpsc::UnboundedSender<String>,
    queue_rx: Arc<Mutex<mpsc::UnboundedReceiver<String>>>,
    running_workers: Arc<AtomicUsize>,
    task_registry: Arc<StdRwLock<TaskRegistry<Task>>>,
    /// 有任务结束或「同时运行任务数」设置变更时唤醒，避免等待槽位时忙等。
    task_slot_notify: Arc<Notify>,
}

trait RegistryTask {
    fn fs_handle(&self) -> u64;
}

impl RegistryTask for Task {
    fn fs_handle(&self) -> u64 {
        self.fs_handle
    }
}

struct TaskRegistry<T: RegistryTask> {
    tasks: HashMap<String, Arc<T>>,
    task_ids_by_handle: HashMap<u64, String>,
}

impl<T: RegistryTask> Default for TaskRegistry<T> {
    fn default() -> Self {
        Self {
            tasks: HashMap::new(),
            task_ids_by_handle: HashMap::new(),
        }
    }
}

impl<T: RegistryTask> TaskRegistry<T> {
    fn get(&self, task_id: &str) -> Option<Arc<T>> {
        self.tasks.get(task_id).cloned()
    }

    fn get_by_handle(&self, handle: u64) -> Option<Arc<T>> {
        let task_id = self.task_ids_by_handle.get(&handle)?;
        self.get(task_id)
    }

    fn insert(&mut self, task_id: String, task: Arc<T>) -> Result<(), String> {
        if self.tasks.contains_key(&task_id) {
            return Err(format!("Task already registered: {task_id}"));
        }
        let fs_handle = task.fs_handle();
        if let Some(existing_task_id) = self.task_ids_by_handle.get(&fs_handle) {
            return Err(format!(
                "Task VFS handle already registered: {fs_handle} (task {existing_task_id})"
            ));
        }
        self.task_ids_by_handle.insert(fs_handle, task_id.clone());
        self.tasks.insert(task_id, task);
        Ok(())
    }

    fn remove(&mut self, task_id: &str) -> Option<Arc<T>> {
        let task = self.tasks.remove(task_id)?;
        let indexed_task_id = self.task_ids_by_handle.remove(&task.fs_handle());
        debug_assert_eq!(indexed_task_id.as_deref(), Some(task_id));
        Some(task)
    }
}

#[derive(Debug, Clone)]
pub struct PageStackEntry {
    pub url: String,
    pub html: String,
    /// 最后一次成功 HTTP 响应头（小写名；同名多值用 `, ` 拼接），V8 `Kabegame.currentHeaders()` 读取。
    pub headers: HashMap<String, String>,
    pub page_label: String,
    pub page_state: serde_json::Value,
}

pub type PageStack = Arc<StdMutex<Vec<PageStackEntry>>>;

// 全局 TaskScheduler 单例
static TASK_SCHEDULER: OnceLock<TaskScheduler> = OnceLock::new();

impl TaskScheduler {
    pub fn new(download_queue: Arc<DownloadQueue>) -> Self {
        let (queue_tx, queue_rx) = mpsc::unbounded_channel();
        let s = Self {
            download_queue,
            queue_tx,
            queue_rx: Arc::new(Mutex::new(queue_rx)),
            running_workers: Arc::new(AtomicUsize::new(0)),
            task_registry: Arc::new(StdRwLock::new(TaskRegistry::default())),
            task_slot_notify: Arc::new(Notify::new()),
        };
        s
    }

    pub async fn start_workers(&self, count: usize) {
        for _ in 0..count {
            let download_queue = Arc::clone(&self.download_queue);
            let queue_rx = Arc::clone(&self.queue_rx);
            let running = Arc::clone(&self.running_workers);
            let scheduler = self.clone();
            tokio::spawn(async move {
                worker_loop(scheduler, download_queue, queue_rx, running).await;
            });
        }
    }

    /// 入队一个任务：
    /// - 提交时冻结运行参数，避免 worker 启动后再次解析插件/配置
    /// - 若有空闲 task worker，会很快被取走并进入 running
    /// - 若当前 10 个 worker 都忙，则任务保持 pending 并排队等待
    pub async fn enqueue(&self, req: CrawlTaskRequest) -> Result<(), String> {
        let task_id = req.task_id.clone();
        let result = self.freeze_task(req).await.and_then(|run| {
            self.register_run(run)?;
            let storage = Storage::global();
            let _ = persist_task_status(storage, &task_id, TaskStatus::Pending, None, None, None);
            GlobalEmitter::global().emit_task_changed(&task_id, json!({ "status": "pending" }));
            self.queue_tx
                .send(task_id.clone())
                .map_err(|e| format!("Failed to enqueue task: {}", e))
                .inspect_err(|_| {
                    self.remove_run(&task_id);
                })
        });

        if let Err(ref e) = result {
            self.transition(
                &task_id,
                TaskStatus::Failed,
                TaskTransition {
                    start_time: None,
                    end_time: Some(now_ms()),
                    error: Some(e.clone()),
                },
            );
        }
        result
    }

    /// 获取当前正在下载的任务列表
    pub async fn get_active_downloads(&self) -> Result<Vec<ActiveDownloadInfo>, String> {
        self.download_queue.get_active_downloads().await
    }

    /// 提交新任务
    pub async fn submit_task(&self, req: CrawlTaskRequest) -> Result<String, String> {
        self.enqueue(req.clone()).await?;
        Ok(req.task_id)
    }

    /// 新任务入库 → 广播 `TaskAdded` → 提交。手动入口 `start_task`、定时触发与失败重试共用。
    /// `plugin_file_path` / `freeze_template` 只在内存中随请求传递，不入任务记录。
    pub async fn add_and_submit(
        &self,
        task: TaskInfo,
        plugin_file_path: Option<String>,
        freeze_template: bool,
    ) -> Result<String, String> {
        let task_id = task.id.clone();
        let payload = serde_json::to_value(&task).map_err(|e| e.to_string())?;
        Storage::global().add_task(task)?;
        // 入库即广播：前端分页列表只认 TaskAdded 插入新行
        GlobalEmitter::global().emit_task_added(&payload);
        self.submit_task(CrawlTaskRequest {
            task_id,
            plugin_file_path,
            freeze_template,
        })
        .await
    }

    async fn freeze_task(&self, req: CrawlTaskRequest) -> Result<Arc<Task>, String> {
        let storage = Storage::global();
        let task = storage
            .get_task(&req.task_id)?
            .ok_or_else(|| format!("任务记录不存在: {}", req.task_id))?;
        let images_dir = resolve_crawl_output_dir(task.output_dir.as_deref());

        let plugin_manager = PluginManager::global();
        let (plugin, _plugin_file_path) = plugin_manager
            .resolve_plugin_for_task_request(&task.plugin_id, req.plugin_file_path.as_deref())
            .await?;
        if let Some(ref min_ver) = plugin.min_app_version {
            check_min_app_version(env!("CARGO_PKG_VERSION"), min_ver)?;
        }
        let user_cfg = task.user_config.clone().unwrap_or_default();
        let config = build_effective_user_config_from_var_defs(&plugin.var_defs, user_cfg, None)
            .map_err(|error| format!("配置不合法：{error}"))?;
        // 路径类变量在冻结时解析成只读 VFS 挂载；内建插件直接消费宿主路径，返回空。
        #[cfg(all(not(target_os = "ios"), feature = "plugin-runtime"))]
        let inputs = input_mounts::resolve_input_mounts(&plugin, &config)
            .await
            .map_err(|error| format!("配置不合法：{error}"))?;
        // 只在请求开启时读一次包内模板；读包失败让任务失败，不静默降级。内建插件无包文件得 None。
        let frozen_template = if req.freeze_template {
            crate::plugin::package_file::read_manifest_text(&plugin, "kbDescriptionTemplate", None)?
                .filter(|template| !template.trim().is_empty())
                .map(Arc::<str>::from)
        } else {
            None
        };
        let params = TaskParams {
            plugin: Arc::new(plugin),
            images_dir,
            output_album_id: task.output_album_id.clone(),
            config,
            is_dry_run: task.is_dry_run,
            frozen_template,
            #[cfg(all(not(target_os = "ios"), feature = "plugin-runtime"))]
            inputs,
        };

        Task::try_new(req.task_id, params, task.http_headers.clone())
            .map(|run| run.with_max_concurrent_downloads(task.max_concurrent_downloads))
            .map(Arc::new)
    }

    /// 取消任务（标记取消 + 唤醒等待中的下载）
    pub async fn cancel_task(&self, task_id: &str) {
        let Some(run) = self.get_run(task_id) else {
            return;
        };
        // 取消顺序不变量：先打 token，再取消下载队列，避免取出 job 后加入 active 的竞态漏过取消。
        run.cancel.cancel();
        self.download_queue.cancel_task_downloads(task_id).await;
        run.complete_webview(Err(TaskError::Canceled));
        self.download_queue.capacity_notify.notify_waiters(); // 唤醒被阻塞的 download() 调用，让它们检查取消状态
    }

    pub fn is_task_canceled(&self, task_id: &str) -> bool {
        self.get_run(task_id)
            .map(|run| run.cancel.is_cancelled())
            .unwrap_or(false)
    }

    pub fn get_run(&self, task_id: &str) -> Option<Arc<Task>> {
        self.task_registry.read().unwrap().get(task_id)
    }

    pub fn task_max_concurrent_downloads(&self, task_id: &str) -> Option<usize> {
        self.get_run(task_id)
            .and_then(|run| run.max_concurrent_downloads())
            .map(|limit| limit as usize)
    }

    pub fn set_task_max_concurrent_downloads(
        &self,
        task_id: &str,
        limit: Option<u32>,
    ) -> Result<(), String> {
        let run = self
            .get_run(task_id)
            .ok_or_else(|| "任务不在运行中".to_string())?;
        run.set_max_concurrent_downloads(limit)?;
        self.download_queue.capacity_notify.notify_waiters();
        Ok(())
    }

    pub fn get_run_by_handle(&self, handle: u64) -> Option<Arc<Task>> {
        self.task_registry.read().unwrap().get_by_handle(handle)
    }

    /// handle 是 64 位随机数，碰撞概率可忽略（生日界约需 2^32 个并发任务）。
    /// 因此碰撞按错误处理即可，不值得为其引入重生成机制。
    pub(crate) fn register_run(&self, run: Arc<Task>) -> Result<(), String> {
        let mut registry = self.task_registry.write().unwrap();
        registry.insert(run.task_id.clone(), run)
    }

    pub fn remove_run(&self, task_id: &str) -> Option<Arc<Task>> {
        self.task_registry.write().unwrap().remove(task_id)
    }

    pub fn add_task_progress(&self, task_id: &str, delta: f64) -> Result<f64, String> {
        let run = self
            .get_run(task_id)
            .ok_or_else(|| format!("Task not found: {task_id}"))?;
        Ok(run.add_progress(delta))
    }

    pub fn merge_task_headers(
        &self,
        task_id: &str,
        extra: Option<HashMap<String, String>>,
        cookie: Option<String>,
    ) -> Result<HashMap<String, String>, String> {
        let run = self
            .get_run(task_id)
            .ok_or_else(|| format!("Task not found: {task_id}"))?;
        run.merge_headers(extra, cookie)
    }

    pub fn page_stack(&self, task_id: &str) -> Option<PageStack> {
        self.get_run(task_id).map(|run| Arc::clone(&run.page_stack))
    }

    pub async fn complete_webview_task(&self, task_id: &str, result: TaskResult) -> bool {
        let Some(run) = self.get_run(task_id) else {
            return false;
        };
        if matches!(result, Err(TaskError::Canceled)) {
            run.cancel.cancel();
            self.download_queue.cancel_task_downloads(task_id).await;
        }
        run.complete_webview(result)
    }

    #[allow(dead_code)]
    pub fn running_worker_count(&self) -> usize {
        self.running_workers.load(Ordering::Relaxed)
    }

    /// 失败图片重试：spawn 异步任务入队，立即返回；可在等待容量期间 `cancel_retry_failed_image` abort。
    pub async fn retry_failed_image(&self, failed_id: i64) -> Result<(), String> {
        let storage = Storage::global();
        let item = Storage::get_task_failed_image_by_id(failed_id)?
            .ok_or_else(|| "失败图片记录不存在".to_string())?;

        let task_opt = storage.get_task(&item.task_id)?;

        let images_dir = task_opt
            .clone()
            .and_then(|t| t.output_dir.as_deref().map(std::path::PathBuf::from))
            .unwrap_or_else(|| get_default_images_dir());

        let start_time = if item.order > 0 {
            item.order as u64
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64
        };

        let url = Url::parse(&item.url).map_err(|e| format!("Invalid URL: {}", e))?;
        let task_opt_for_headers = task_opt.clone();
        let retry_headers = item
            .header_snapshot
            .filter(|headers| !headers.is_empty())
            .unwrap_or_else(|| {
                task_opt_for_headers
                    .and_then(|t| t.http_headers.clone())
                    .unwrap_or_default()
            });

        let output_album_id = task_opt.clone().and_then(|t| t.output_album_id.clone());

        self.download_queue
            .download_image_retry(
                failed_id,
                url,
                images_dir,
                item.plugin_id,
                item.task_id,
                start_time,
                output_album_id,
                retry_headers,
                item.metadata_id,
                item.display_name,
                None,
                item.labels,
            )
            .await
    }

    /// 批量重试（前端已按插件筛选）；跳过已有 handle 的 id。
    pub async fn retry_failed_images(&self, failed_ids: &[i64]) -> Result<Vec<i64>, String> {
        let mut retried = Vec::new();
        for &id in failed_ids {
            if self.retry_failed_image(id).await.is_ok() {
                retried.push(id);
            }
        }
        Ok(retried)
    }

    // 取消重试图片
    pub async fn cancel_retry_failed_image(&self, failed_id: i64) -> bool {
        self.download_queue.cancel_retried_download(failed_id).await
    }

    pub async fn cancel_retry_failed_images(&self, failed_ids: &[i64]) {
        for &id in failed_ids {
            self.download_queue.cancel_retried_download(id).await;
        }
    }

    pub async fn set_download_concurrency(&self) {
        self.download_queue
            .set_desired_concurrency_from_settings()
            .await;
        self.download_queue.notify_all_waiting();
    }

    /// 写入「同时运行任务数」设置后调用即可（不阻塞）。缩容由运行中任务结束自然释放槽位；增大会唤醒等待中的 worker。
    pub fn set_task_concurrency(&self) {
        self.task_slot_notify.notify_waiters();
    }

    /// 初始化全局 TaskScheduler（必须在首次使用前调用）
    pub fn init_global(download_queue: Arc<DownloadQueue>) -> Result<(), String> {
        let scheduler = Self::new(download_queue);
        TASK_SCHEDULER
            .set(scheduler)
            .map_err(|_| "TaskScheduler already initialized".to_string())?;
        Ok(())
    }

    /// 获取全局 TaskScheduler 引用
    pub fn global() -> &'static TaskScheduler {
        TASK_SCHEDULER
            .get()
            .expect("TaskScheduler not initialized. Call TaskScheduler::init_global() first.")
    }

    /// 获取 DownloadQueue（用于需要 DownloadQueue 的地方）
    pub fn download_queue(&self) -> Arc<DownloadQueue> {
        Arc::clone(&self.download_queue)
    }

    /// 启动下载 worker（先根据设置设置并发数并 spawn 对应数量，避免 total_workers 仍为 0 时 spawn 0 个 worker）
    pub async fn start_download_workers_async(&self) {
        // 启动时清理上次残留下的溢写临时文件
        crate::crawler::downloader::clear_downloads_temp_dir().await;
        let dq = self.download_queue();
        dq.set_desired_concurrency_from_settings().await;
        dq.notify_all_waiting();
    }

    /// 校验并执行一次任务状态跳转：FSM 合法才持久化 + 终态钩子 + 发事件。
    /// 非法跳转：warn 记录 `current -> next`，不改不发，返回 false。
    pub fn transition(&self, task_id: &str, next: TaskStatus, t: TaskTransition) -> bool {
        let storage = Storage::global();
        let Ok(Some(mut task)) = storage.get_task(task_id) else {
            return false;
        };
        let current = task.status;
        if !current.can_transition_to(next) {
            tracing::debug!("reject {task_id}: {current:?} -> {next:?}");
            return false;
        }
        task.status = next;
        if t.start_time.is_some() {
            task.start_time = t.start_time;
        }
        if t.end_time.is_some() {
            task.end_time = t.end_time;
        }
        if t.error.is_some() {
            task.error = t.error;
        }
        if next == TaskStatus::Completed {
            task.progress = 100.0;
        }
        if storage.update_task(task).is_err() {
            return false;
        }
        if next.is_terminal() {
            on_crawl_task_reached_terminal(task_id);
        }
        GlobalEmitter::global().emit_task_status_from_storage(task_id);
        true
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn persist_task_status(
    storage: &Storage,
    task_id: &str,
    status: TaskStatus,
    start_time: Option<u64>,
    end_time: Option<u64>,
    error: Option<String>,
) -> Result<(), String> {
    let Some(mut task) = storage.get_task(task_id)? else {
        return Ok(());
    };

    task.status = status;
    if start_time.is_some() {
        task.start_time = start_time;
    }
    if end_time.is_some() {
        task.end_time = end_time;
    }
    if error.is_some() {
        task.error = error;
    }
    storage.update_task(task)?;
    if status.is_terminal() {
        on_crawl_task_reached_terminal(task_id);
    }
    Ok(())
}

/// 按当前「同时运行任务数」设置占用槽位（`running` +1）；若已满则等待直至有任务结束或设置增大。
async fn wait_for_task_slot(running: &Arc<AtomicUsize>, notify: &Arc<Notify>) {
    loop {
        let max = Settings::global().get_max_concurrent_tasks().clamp(1, 10) as usize;
        let r = running.load(Ordering::Acquire);
        if r < max {
            if running
                .compare_exchange_weak(r, r + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
            continue;
        }
        let notified = notify.notified();
        tokio::pin!(notified);
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(Duration::from_millis(1000)) => {}
        }
    }
}

async fn worker_loop(
    scheduler: TaskScheduler,
    download_queue: Arc<DownloadQueue>,
    queue_rx: Arc<Mutex<mpsc::UnboundedReceiver<String>>>,
    running: Arc<AtomicUsize>,
) {
    loop {
        let task_id = {
            let mut rx = queue_rx.lock().await;
            rx.recv().await
        };

        let Some(task_id) = task_id else {
            continue;
        };

        let Some(run) = scheduler.get_run(&task_id) else {
            continue;
        };

        if run.cancel.is_cancelled() {
            let end = now_ms();
            scheduler.transition(
                &task_id,
                TaskStatus::Canceled,
                TaskTransition {
                    start_time: None,
                    end_time: Some(end),
                    error: Some("Task canceled".to_string()),
                },
            );
            scheduler.remove_run(&task_id);
            continue;
        }

        wait_for_task_slot(&running, &scheduler.task_slot_notify).await;
        if run.cancel.is_cancelled() {
            let end = now_ms();
            scheduler.transition(
                &task_id,
                TaskStatus::Canceled,
                TaskTransition {
                    start_time: None,
                    end_time: Some(end),
                    error: Some("Task canceled".to_string()),
                },
            );
            scheduler.remove_run(&task_id);
            running.fetch_sub(1, Ordering::Relaxed);
            scheduler.task_slot_notify.notify_one();
            continue;
        }

        // running
        let start = now_ms();
        scheduler.transition(
            &task_id,
            TaskStatus::Running,
            TaskTransition {
                start_time: Some(start),
                end_time: None,
                error: None,
            },
        );

        // panic 兜底：执行体 panic 不能带走 worker，否则任务永远停在 Running、
        // 注册表项与运行名额都不释放，取消也无人处理。按失败收尾并清掉该任务残留的下载。
        let res = match AssertUnwindSafe(run_task(Arc::clone(&download_queue), Arc::clone(&run)))
            .catch_unwind()
            .await
        {
            Ok(res) => res,
            Err(payload) => {
                let detail = panic_message(&*payload);
                let message = format!("任务执行时发生内部错误（panic）：{detail}");
                tracing::error!("task {task_id} {message}");
                GlobalEmitter::global().emit_task_log(
                    &task_id,
                    "error",
                    &task_log_i18n("taskLogTaskPanic", json!({ "detail": detail })),
                );
                download_queue.cancel_task_downloads(&task_id).await;
                Err(TaskError::Other(message))
            }
        };

        match res {
            Ok(()) => {
                let end = now_ms();
                if run.cancel.is_cancelled() {
                    scheduler.transition(
                        &task_id,
                        TaskStatus::Canceled,
                        TaskTransition {
                            start_time: None,
                            end_time: Some(end),
                            error: Some("Task canceled".to_string()),
                        },
                    );
                } else {
                    scheduler.transition(
                        &task_id,
                        TaskStatus::Completed,
                        TaskTransition {
                            start_time: None,
                            end_time: Some(end),
                            error: None,
                        },
                    );
                }
            }
            Err(TaskError::Canceled) => {
                let end = now_ms();
                scheduler
                    .download_queue
                    .cancel_task_downloads(&task_id)
                    .await;
                scheduler.transition(
                    &task_id,
                    TaskStatus::Canceled,
                    TaskTransition {
                        start_time: None,
                        end_time: Some(end),
                        error: Some("Task canceled".to_string()),
                    },
                );
            }
            Err(TaskError::Other(e)) => {
                let end = now_ms();
                let next = if run.cancel.is_cancelled() {
                    TaskStatus::Canceled
                } else {
                    TaskStatus::Failed
                };
                let moved = scheduler.transition(
                    &task_id,
                    next,
                    TaskTransition {
                        start_time: None,
                        end_time: Some(end),
                        error: Some(e),
                    },
                );
                // 只对运行期失败按任务的失败重试配置再提交新任务；运行前失败与取消不重试
                if moved && next == TaskStatus::Failed {
                    retry::resubmit_after_failure(&task_id);
                }
            }
        }
        scheduler.remove_run(&task_id);

        running.fetch_sub(1, Ordering::Relaxed);
        scheduler.task_slot_notify.notify_one();
    }
}

pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "未知 panic".to_string())
}

/// 任务脚本结束前等待该任务全部排队及活跃下载落盘。
/// 每次数量下降重置 120 秒无进展期限；用户取消可立即打断等待。
async fn wait_task_downloads_drained(download_queue: &DownloadQueue, run: &Arc<Task>) {
    let task_id = run.task_id.as_str();
    if download_queue.count_task_downloads(task_id).await == 0 {
        return;
    }
    TaskScheduler::global().transition(
        task_id,
        TaskStatus::WaitingDownloads,
        TaskTransition {
            start_time: None,
            end_time: None,
            error: None,
        },
    );

    let mut last_n = usize::MAX;
    let mut deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        let notified = download_queue.capacity_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let n = download_queue.count_task_downloads(task_id).await;
        if n == 0 {
            break;
        }
        if n < last_n {
            deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        }
        last_n = n;
        GlobalEmitter::global().emit_task_log(
            task_id,
            "print",
            &task_log_i18n("taskLogWaitDownloads", json!({ "count": n })),
        );
        tokio::select! {
            biased;
            _ = run.cancel.cancelled() => {
                GlobalEmitter::global().emit_task_log(
                    task_id,
                    "print",
                    &task_log_i18n("taskLogWaitDownloadsCanceled", json!({})),
                );
                break;
            }
            _ = &mut notified => {}
            _ = tokio::time::sleep_until(deadline) => {
                GlobalEmitter::global().emit_task_log(
                    task_id,
                    "warn",
                    &task_log_i18n("taskLogWaitDownloadsTimeout", json!({ "count": n })),
                );
                break;
            }
        }
    }
}

async fn run_task(download_queue: Arc<DownloadQueue>, run: Arc<Task>) -> TaskResult {
    GlobalEmitter::global().emit_task_log(
        &run.task_id,
        "info",
        &task_log_i18n(
            "taskLogSchedulerStart",
            json!({ "pluginId": run.params.plugin.id, "taskId": run.task_id }),
        ),
    );
    if run.params.is_dry_run {
        GlobalEmitter::global().emit_task_log(
            &run.task_id,
            "print",
            &task_log_i18n("taskLogDryRun", json!({})),
        );
    }

    let plugin = &run.params.plugin;

    if plugin.script.is_builtin() {
        return match plugin.id.as_str() {
            LOCAL_FOLDER_PLUGIN_ID => {
                crate::crawler::local_import::run_builtin_local_import(Arc::clone(&run))
                    .await
                    .map_err(TaskError::Other)
            }
            // 网页收集会向异步下载队列提交候选，必须经下载排空收尾（在各后端路径内完成）
            WEBPAGE_PLUGIN_ID => {
                crate::crawler::webpage::run_builtin_webpage(download_queue, Arc::clone(&run)).await
            }
            #[cfg(feature = "wpe")]
            WPE_IMPORT_PLUGIN_ID => {
                crate::crawler::wpe_import::run_builtin_wpe_import(Arc::clone(&run))
                    .await
                    .map_err(TaskError::Other)
            }
            other => Err(TaskError::Other(format!("未知内建插件: {other}"))),
        };
    }

    // WebView 后端：桌面是隐藏的 CEF 窗口，安卓是停靠在主界面下的宿主 WebView。
    if plugin.script.js_source().is_some() {
        let start_url = if run.params.base_url().trim().is_empty() {
            "about:blank".to_string()
        } else {
            run.params.base_url().to_string()
        };
        return run_webview_session(&download_queue, &run, start_url).await;
    }

    // V8 后端：桌面 + Android 均可用。
    #[cfg(feature = "plugin-runtime")]
    if plugin.script.v8_source().is_some() {
        return run_v8_and_drain(
            &download_queue,
            &run,
            crate::plugin::v8::execute_crawler_script_v8,
        )
        .await;
    }

    #[cfg(not(feature = "plugin-runtime"))]
    let _ = &download_queue;

    // Rhai 后端已移除：走到这里说明插件没有可执行的 v8/webview 脚本。
    Err(TaskError::Other(format!(
        "插件 {} 没有提供可执行的爬虫脚本（需要 v8 或 webview 后端）",
        plugin.id
    )))
}

/// 在隐藏的爬虫 WebView 窗口里跑一次任务会话：建窗 → 心跳看门狗等完成 → 排空下载 → 销毁窗口。
/// 窗口注入的脚本由 app crate 的 `CrawlerWebViewHandler` 按任务决定（JS 插件 / 网页收集）。
pub(crate) async fn run_webview_session(
    download_queue: &DownloadQueue,
    run: &Arc<Task>,
    start_url: String,
) -> TaskResult {
    {
        let mut stack = run.page_stack.lock().unwrap();
        stack.push(PageStackEntry {
            url: start_url.clone(),
            html: String::new(),
            headers: HashMap::new(),
            page_label: INITIAL_PAGE_LABEL.to_string(),
            page_state: serde_json::Value::Object(serde_json::Map::new()),
        });
    }
    let (mut completion_rx, mut heartbeat_rx) =
        run.begin_webview_session().map_err(TaskError::Other)?;
    let Some(handler) = get_webview_handler() else {
        return Err(TaskError::Other(
            "Crawler webview handler is not initialized".to_string(),
        ));
    };

    if let Err(e) = handler.create_task_window(&run.task_id, &start_url).await {
        let _ = handler.destroy_task_window(&run.task_id).await;
        return Err(TaskError::Other(e));
    }

    // 心跳看门狗:每轮 select 重建 sleep,收到心跳即重置超时;
    // 超时(渲染进程卡死/崩溃后心跳停止)则以「窗口无响应」结束任务,
    // 不刷新窗口(刷新会导致任务状态不稳定),走既有失败收尾路径。
    //
    // 安卓宿主停靠在主界面下:app 退后台后页面被 Chromium 冻结,心跳必然停,
    // 那段时间不计时;回到前台再从新的期限重新计时,避免把「后台挂起」误判成无响应。
    let mut host_visibility = crate::crawler::webview::host_visibility();
    let completion = loop {
        // 每轮重读:前后台切换分支会让循环重新进入,此时按最新可见性决定是否计时。
        let host_visible = *host_visibility.borrow();
        tokio::select! {
            r = &mut completion_rx => {
                break r.map_err(|_| {
                    TaskError::Other("Crawler task completion channel closed".to_string())
                });
            }
            // 通道关闭时模式不匹配 → 本轮内禁用该分支,继续等 completion/超时。
            Some(()) = heartbeat_rx.recv() => {}
            // 前后台切换都重新进入循环:切到不可见时禁用超时分支,切回可见时重置期限。
            // 发送端是进程级 static,不会关闭,故无需处理返回的 Err。
            _ = host_visibility.changed() => {}
            _ = tokio::time::sleep(WEBVIEW_HEARTBEAT_TIMEOUT), if host_visible => {
                GlobalEmitter::global().emit_task_log(
                    &run.task_id,
                    "error",
                    &task_log_i18n(
                        "taskLogWebviewHeartbeatTimeout",
                        json!({ "seconds": WEBVIEW_HEARTBEAT_TIMEOUT.as_secs() }),
                    ),
                );
                break Err(TaskError::Other("WebView 窗口无响应".to_string()));
            }
        }
    };
    let mut result = match completion {
        Ok(result) => result,
        Err(error) => Err(error),
    };
    if !matches!(result, Err(TaskError::Canceled)) {
        wait_task_downloads_drained(download_queue, run).await;
        if run.cancel.is_cancelled() && result.is_ok() {
            result = Err(TaskError::Canceled);
        }
    }
    let destroy_result = handler.destroy_task_window(&run.task_id).await;
    if let Err(e) = destroy_result {
        tracing::warn!(
            "Failed to destroy crawler task window {}: {}",
            run.task_id,
            e
        );
    }
    result
}

/// 在阻塞线程上执行一次 V8 入口，结束后排空该任务的下载。
#[cfg(feature = "plugin-runtime")]
pub(crate) async fn run_v8_and_drain<F>(
    download_queue: &DownloadQueue,
    run: &Arc<Task>,
    exec: F,
) -> TaskResult
where
    F: FnOnce(Arc<Task>) -> TaskResult + Send + 'static,
{
    let run_for_exec = Arc::clone(run);
    let mut result = tokio::task::spawn_blocking(move || exec(run_for_exec))
        .await
        .map_err(|e| TaskError::Other(format!("V8 task worker join error: {}", e)))?;

    if !matches!(result, Err(TaskError::Canceled)) {
        wait_task_downloads_drained(download_queue, run).await;
        if run.cancel.is_cancelled() && result.is_ok() {
            result = Err(TaskError::Canceled);
        }
    }
    result
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CrawlResult {
    pub total: usize,
    pub downloaded: usize,
    pub images: Vec<ImageData>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageData {
    pub url: String,
    #[serde(rename = "localPath")]
    pub local_path: String,
    pub metadata: Option<HashMap<String, String>>,
    #[serde(rename = "thumbnailPath")]
    #[serde(default)]
    pub thumbnail_path: String,
}

/// 读取插件变量定义，合并默认值与用户配置，并对部分类型进行规范化（尤其是 checkbox）。
// fn build_effective_user_config(
//     plugin_id: &str,
//     user_config: Option<HashMap<String, serde_json::Value>>,
// ) -> Result<HashMap<String, serde_json::Value>, String> {
//     let plugin_manager = crate::plugin::PluginManager::global();
//     let user_cfg = user_config.unwrap_or_default();

//     // 读取插件变量定义（config.json 的 var）
//     let var_defs: Vec<VarDefinition> = Handle::current().block_on(plugin_manager
//         .get_plugin_vars(plugin_id))?
//         .unwrap_or_default();

//     Ok(build_effective_user_config_from_var_defs(
//         &var_defs, user_cfg,
//     ))
// }

/// 合并插件变量配置、按链式 `when` 裁剪不可见字段，并严格校验规范值。
pub fn build_effective_user_config_from_var_defs(
    var_defs: &[VarDefinition],
    user_cfg: HashMap<String, serde_json::Value>,
    user_default: Option<&HashMap<String, serde_json::Value>>,
) -> Result<HashMap<String, serde_json::Value>, String> {
    let mut merged: HashMap<String, serde_json::Value> = HashMap::new();
    for def in var_defs {
        let value = user_cfg
            .get(&def.key)
            .cloned()
            .or_else(|| user_default.and_then(|values| values.get(&def.key).cloned()))
            .or_else(|| def.default.clone())
            .unwrap_or_else(|| {
                if def.var_type == "boolean" {
                    serde_json::Value::Bool(false)
                } else {
                    serde_json::Value::Null
                }
            });
        merged.insert(def.key.clone(), value);
    }

    // 从「全部可见」开始只做删除，直到依赖链稳定；被隐藏字段不能继续满足下游 when。
    let mut visible_keys = var_defs
        .iter()
        .map(|def| def.key.as_str())
        .collect::<std::collections::HashSet<_>>();
    loop {
        let visible_values = merged
            .iter()
            .filter(|(key, _)| visible_keys.contains(key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<HashMap<_, _>>();
        let hidden = var_defs
            .iter()
            .filter(|def| visible_keys.contains(def.key.as_str()))
            .filter(|def| !matches_when(def.when.as_ref(), &visible_values))
            .map(|def| def.key.as_str())
            .collect::<Vec<_>>();
        if hidden.is_empty() {
            break;
        }
        for key in hidden {
            visible_keys.remove(key);
        }
    }

    merged.retain(|key, _| visible_keys.contains(key.as_str()));

    let mut errors = Vec::new();
    for def in var_defs
        .iter()
        .filter(|def| visible_keys.contains(def.key.as_str()))
    {
        if let Some(value) = merged.get(&def.key) {
            if let Err(error) = validate_var_value(def, value, &merged) {
                errors.push(format!("{}: {error}", def.key));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("；"));
    }

    // 未声明扩展键保持兼容并原样透传；它们不参与 when 依赖计算。
    let declared = var_defs
        .iter()
        .map(|def| def.key.as_str())
        .collect::<std::collections::HashSet<_>>();
    for (key, value) in user_cfg {
        if !declared.contains(key.as_str()) {
            merged.insert(key, value);
        }
    }
    Ok(merged)
}

fn extract_option_variables(options: &Option<Vec<VarOption>>) -> Vec<String> {
    match options {
        None => Vec::new(),
        Some(opts) => opts
            .iter()
            .filter_map(|o| match o {
                VarOption::String(s) => Some(s.clone()),
                VarOption::Item { variable, .. } => Some(variable.clone()),
            })
            .collect(),
    }
}

fn when_value_string(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::Bool(value)) => value.to_string(),
        Some(serde_json::Value::Number(value)) => value.to_string(),
        Some(serde_json::Value::String(value)) => value.clone(),
        Some(value) => value.to_string(),
    }
}

fn matches_when(
    when: Option<&HashMap<String, Vec<serde_json::Value>>>,
    visible_values: &HashMap<String, serde_json::Value>,
) -> bool {
    when.map_or(true, |conditions| {
        conditions.iter().all(|(dep_key, accepted)| {
            let actual = when_value_string(visible_values.get(dep_key));
            accepted
                .iter()
                .any(|expected| when_value_string(Some(expected)) == actual)
        })
    })
}

fn validate_var_value(
    def: &VarDefinition,
    value: &serde_json::Value,
    visible_values: &HashMap<String, serde_json::Value>,
) -> Result<(), String> {
    if value.is_null() {
        if def.required {
            return Err("必填字段不能为空".to_string());
        }
        if def.var_type == "boolean" {
            return Err("boolean 不能为 null".to_string());
        }
        return Ok(());
    }

    let min = def.min.as_ref().and_then(serde_json::Value::as_f64);
    let max = def.max.as_ref().and_then(serde_json::Value::as_f64);
    match def.var_type.as_str() {
        "int" => {
            let number = value.as_i64().ok_or("必须是整数")?;
            if min.is_some_and(|bound| (number as f64) < bound) {
                return Err(format!("不能小于 {}", def.min.as_ref().unwrap()));
            }
            if max.is_some_and(|bound| number as f64 > bound) {
                return Err(format!("不能大于 {}", def.max.as_ref().unwrap()));
            }
        }
        "float" => {
            let number = value.as_f64().ok_or("必须是数字")?;
            if min.is_some_and(|bound| number < bound) {
                return Err(format!("不能小于 {}", def.min.as_ref().unwrap()));
            }
            if max.is_some_and(|bound| number > bound) {
                return Err(format!("不能大于 {}", def.max.as_ref().unwrap()));
            }
        }
        "boolean" => {
            if !value.is_boolean() {
                return Err("必须是 boolean".to_string());
            }
        }
        "string" | "date" | "path" | "file" | "folder" | "file_or_folder" => {
            if !value.as_str().is_some_and(|text| !text.trim().is_empty()) {
                return Err("必须是非空字符串".to_string());
            }
        }
        "options" => {
            let selected = value.as_str().ok_or("必须是字符串")?;
            let allowed = def
                .options
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter(|option| match option {
                    VarOption::String(_) => true,
                    VarOption::Item { when, .. } => matches_when(when.as_ref(), visible_values),
                })
                .any(|option| match option {
                    VarOption::String(variable) => variable == selected,
                    VarOption::Item { variable, .. } => variable == selected,
                });
            if !allowed {
                return Err(format!("不是当前可见选项: {selected:?}"));
            }
        }
        "list" => {
            if !value.as_array().is_some_and(|items| !items.is_empty()) {
                return Err("必须是非空数组".to_string());
            }
        }
        "checkbox" => {
            let object = value.as_object().ok_or("必须是对象")?;
            let variables = extract_option_variables(&def.options);
            let expected = variables
                .iter()
                .map(String::as_str)
                .collect::<std::collections::HashSet<_>>();
            let actual = object
                .keys()
                .map(String::as_str)
                .collect::<std::collections::HashSet<_>>();
            if actual != expected {
                return Err("键集合必须与声明的 option variable 完全一致".to_string());
            }
            if object.values().any(|item| !item.is_boolean()) {
                return Err("每个选项值都必须是 boolean".to_string());
            }
            if !object.values().any(|item| item.as_bool() == Some(true)) {
                return Err("至少选择一项".to_string());
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(value: serde_json::Value) -> VarDefinition {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn checkbox_array_default_is_canonicalized_at_definition_time() {
        let defs = vec![
            var(serde_json::json!({
                "key": "kinds", "type": "checkbox", "name": "Kinds",
                "options": ["a", "b", "c"], "default": ["a", "c"]
            })),
            var(serde_json::json!({
                "key": "none", "type": "checkbox", "name": "None",
                "options": ["x"], "default": []
            })),
        ];
        assert_eq!(defs[1].default, None);
        let effective =
            build_effective_user_config_from_var_defs(&defs, HashMap::new(), None).unwrap();
        assert_eq!(
            effective["kinds"],
            serde_json::json!({"a": true, "b": false, "c": true})
        );
        assert_eq!(effective["none"], serde_json::Value::Null);
    }

    #[test]
    fn effective_config_merges_layers_and_preserves_explicit_null() {
        let defs = vec![
            var(serde_json::json!({
                "key": "value", "type": "string", "name": "Value", "default": "plugin"
            })),
            var(serde_json::json!({
                "key": "cleared", "type": "string", "name": "Cleared", "default": "plugin"
            })),
        ];
        let user_default = HashMap::from([
            ("value".to_string(), serde_json::json!("user-default")),
            ("cleared".to_string(), serde_json::json!("user-default")),
        ]);
        let user_cfg = HashMap::from([
            ("value".to_string(), serde_json::json!("submitted")),
            ("cleared".to_string(), serde_json::Value::Null),
            ("extension".to_string(), serde_json::json!({"keep": true})),
        ]);
        let effective =
            build_effective_user_config_from_var_defs(&defs, user_cfg, Some(&user_default))
                .unwrap();
        assert_eq!(effective["value"], serde_json::json!("submitted"));
        assert_eq!(effective["cleared"], serde_json::Value::Null);
        assert_eq!(effective["extension"], serde_json::json!({"keep": true}));
    }

    #[test]
    fn effective_config_applies_chained_when_until_stable() {
        let defs = vec![
            var(serde_json::json!({
                "key": "gate", "type": "options", "name": "Gate", "default": "off",
                "options": ["on", "off"]
            })),
            var(serde_json::json!({
                "key": "middle", "type": "string", "name": "Middle", "default": "show",
                "when": {"gate": ["on"]}
            })),
            var(serde_json::json!({
                "key": "leaf", "type": "string", "name": "Leaf", "default": "kept",
                "when": {"middle": ["show"]}
            })),
        ];
        let effective =
            build_effective_user_config_from_var_defs(&defs, HashMap::new(), None).unwrap();
        assert_eq!(effective.get("gate"), Some(&serde_json::json!("off")));
        assert!(!effective.contains_key("middle"));
        assert!(!effective.contains_key("leaf"));
    }

    #[test]
    fn effective_config_accepts_declared_empty_option_and_implicit_boolean_false() {
        let defs = vec![
            var(serde_json::json!({
                "key": "option", "type": "options", "name": "Option", "options": [
                    {"name": "Any", "variable": ""},
                    {"name": "One", "variable": "one"}
                ]
            })),
            var(serde_json::json!({"key": "flag", "type": "boolean", "name": "Flag"})),
        ];
        let effective = build_effective_user_config_from_var_defs(
            &defs,
            HashMap::from([("option".to_string(), serde_json::json!(""))]),
            None,
        )
        .unwrap();
        assert_eq!(effective["option"], serde_json::json!(""));
        assert_eq!(effective["flag"], serde_json::json!(false));
    }

    #[test]
    fn effective_config_reports_all_invalid_empty_values_and_required_null() {
        let defs = vec![
            var(serde_json::json!({
                "key": "required", "type": "string", "name": "Required", "required": true
            })),
            var(serde_json::json!({"key": "text", "type": "string", "name": "Text"})),
            var(serde_json::json!({"key": "items", "type": "list", "name": "Items"})),
            var(serde_json::json!({
                "key": "checks", "type": "checkbox", "name": "Checks", "options": ["a", "b"]
            })),
        ];
        let error = build_effective_user_config_from_var_defs(
            &defs,
            HashMap::from([
                ("text".to_string(), serde_json::json!("")),
                ("items".to_string(), serde_json::json!([])),
                (
                    "checks".to_string(),
                    serde_json::json!({"a": false, "b": false}),
                ),
            ]),
            None,
        )
        .unwrap_err();
        assert!(error.contains("required: 必填字段不能为空"), "{error}");
        assert!(error.contains("text: 必须是非空字符串"), "{error}");
        assert!(error.contains("items: 必须是非空数组"), "{error}");
        assert!(error.contains("checks: 至少选择一项"), "{error}");
    }

    struct TestTask {
        fs_handle: u64,
    }

    impl RegistryTask for TestTask {
        fn fs_handle(&self) -> u64 {
            self.fs_handle
        }
    }

    #[test]
    fn handle_index_tracks_registration_and_removal() {
        let mut registry = TaskRegistry::default();
        let task = Arc::new(TestTask { fs_handle: 4242 });

        registry
            .insert("handle-index-task".to_string(), Arc::clone(&task))
            .expect("register test task in registry");
        assert!(Arc::ptr_eq(
            &registry.get("handle-index-task").unwrap(),
            &task
        ));
        assert!(Arc::ptr_eq(&registry.get_by_handle(4242).unwrap(), &task));

        let removed = registry.remove("handle-index-task").unwrap();
        assert!(Arc::ptr_eq(&removed, &task));
        assert!(registry.get("handle-index-task").is_none());
        assert!(registry.get_by_handle(4242).is_none());
    }

    #[test]
    fn handle_index_rejects_collisions_without_replacing_the_owner() {
        let mut registry = TaskRegistry::default();
        let first = Arc::new(TestTask { fs_handle: 4242 });
        registry
            .insert("first-handle-task".to_string(), Arc::clone(&first))
            .unwrap();

        let error = registry
            .insert(
                "second-handle-task".to_string(),
                Arc::new(TestTask { fs_handle: 4242 }),
            )
            .unwrap_err();

        assert!(error.contains("Task VFS handle already registered: 4242"));
        assert!(Arc::ptr_eq(&registry.get_by_handle(4242).unwrap(), &first));
        assert!(registry.get("second-handle-task").is_none());
    }

    struct WatchdogTestHandler;

    #[async_trait::async_trait]
    impl crate::crawler::webview::CrawlerWebViewHandler for WatchdogTestHandler {
        async fn create_task_window(&self, _task_id: &str, _base_url: &str) -> Result<(), String> {
            Ok(())
        }

        async fn destroy_task_window(&self, _task_id: &str) -> Result<(), String> {
            Ok(())
        }

        async fn start_native_download(
            &self,
            _task_id: &str,
            _surf_record_id: Option<&str>,
            _url: &str,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    fn watchdog_test_plugin() -> crate::plugin::Plugin {
        crate::plugin::Plugin {
            id: "watchdog-visibility-test".to_string(),
            name: serde_json::json!("Watchdog visibility test"),
            description: serde_json::json!("Watchdog visibility test"),
            version: "0.0.0".to_string(),
            base_url: "https://example.com".to_string(),
            size_bytes: 0,
            config: HashMap::new(),
            script_type: "js".to_string(),
            min_app_version: None,
            labels: Vec::new(),
            min_app_incompatible: false,
            file_path: None,

            icon_png_base64: None,

            var_defs: Vec::new(),
            script: crate::plugin::PluginScript::default(),

            providers: Vec::new(),
            metadata_migration_path: None,
            package_json: None,
            asset_keys: Vec::new(),
            file_origin: None,
            version_packed: 0,
        }
    }

    /// app 退后台期间看门狗不计时：虚拟时间推进 10 分钟也不能把任务判成「窗口无响应」。
    #[tokio::test(start_paused = true)]
    async fn webview_watchdog_suspends_while_host_hidden() {
        crate::app_paths::AppPaths::init_for_tests();
        let _ = Settings::init_global();
        let _ = Storage::init_global();

        let queue = Arc::new(DownloadQueue::new());
        let run = Arc::new(Task::new(
            "watchdog-visibility-test".to_string(),
            TaskParams {
                plugin: Arc::new(watchdog_test_plugin()),
                images_dir: std::path::PathBuf::new(),
                output_album_id: None,
                config: HashMap::new(),
                is_dry_run: false,
                frozen_template: None,
                #[cfg(all(not(target_os = "ios"), feature = "plugin-runtime"))]
                inputs: Vec::new(),
            },
            None,
        ));
        let handler: Arc<dyn crate::crawler::webview::CrawlerWebViewHandler> =
            Arc::new(WatchdogTestHandler);
        // 同一测试进程里只会设置一次；已被设置过时复用既有 handler（行为一致）。
        let _ = crate::crawler::webview::set_webview_handler(handler);

        crate::crawler::webview::set_host_visible(false);
        let run_for_session = Arc::clone(&run);
        let queue_for_session = Arc::clone(&queue);
        let session = tokio::spawn(async move {
            run_webview_session(
                &queue_for_session,
                &run_for_session,
                "https://example.com".to_string(),
            )
            .await
        });

        tokio::time::sleep(Duration::from_secs(600)).await;
        assert!(!session.is_finished(), "宿主不可见期间看门狗不应超时");

        crate::crawler::webview::set_host_visible(true);
        run.complete_webview(Ok(()));
        let result = session.await.unwrap();
        crate::crawler::webview::set_host_visible(true);
        assert!(result.is_ok(), "会话应正常结束: {result:?}");
    }
}
