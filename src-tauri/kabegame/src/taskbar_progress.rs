//! 任务栏进度：主窗口的任务栏按钮（Windows）/ 启动器图标（Linux）/ Dock 图标（macOS）上显示
//! 开始最早、还没结束的那个任务的进度；Linux / macOS 另在图标上显示还没结束的任务数，只有一个时不显示。
//!
//! 数据只来自全局事件广播器的任务事件（`TasksChange`：`TaskAdded` / `TaskChanged` / `TaskDeleted`），这里自己维护
//! 一张「已开始、未结束的任务 → 开始时间、进度」的小表，不碰调度器。启动时、事件积压（lagged）后从库里重建一次。
//! 表变了之后节流 [`THROTTLE`] 再算一次，和上次推给窗口的不同才推。平台差异在 runtime（`tauri-runtime-kbcef` 的
//! `taskbar.rs`），这里只用 Tauri 的 `set_progress_bar` / `set_badge_count`。

use std::collections::HashMap;
use std::time::Duration;

use kabegame_core::ipc::events::AppEventKind;
use kabegame_core::ipc::{AppEvent, EventBroadcaster};
use kabegame_core::storage::{Storage, TaskStatus};
use serde_json::Value;
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

/// 表变了之后最多隔这么久推一次（任务进度事件可能每张图一条）。
const THROTTLE: Duration = Duration::from_millis(500);
/// 主窗口还没建（`--minimized` 启动）时，隔这么久再看一次。
const WINDOW_RETRY: Duration = Duration::from_secs(2);

/// 已开始、未结束：脚本跑完、在等下载落盘（`waiting_downloads`）也还没结束。
fn is_started(status: TaskStatus) -> bool {
    matches!(status, TaskStatus::Running | TaskStatus::WaitingDownloads)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Active {
    start_time: u64,
    /// 0–100；插件不报进度时一直是 0。
    progress: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bar {
    Hidden,
    /// 开始最早的任务还没报过进度。
    Indeterminate,
    Value(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Indicator {
    bar: Bar,
    /// 还没结束的任务数，只有一个（或没有）时为 `None`。
    badge: Option<i64>,
}

#[derive(Default)]
struct Tracker {
    tasks: HashMap<String, Active>,
}

impl Tracker {
    /// 吃一个任务事件，返回表有没有可能变了。
    fn on_event(&mut self, event: &AppEvent) -> bool {
        match event {
            AppEvent::TaskAdded { task } => match task.get("id").and_then(Value::as_str) {
                Some(id) => self.apply(id, task),
                None => false,
            },
            AppEvent::TaskChanged { task_id, diff } => self.apply(task_id, diff),
            AppEvent::TaskDeleted { task_id } => self.tasks.remove(task_id).is_some(),
            _ => false,
        }
    }

    /// 按任务 JSON（完整行或字段差量，camelCase）更新一项。状态变化的差量总带着 `progress` 与 `startTime`
    /// （`emit_task_status_from_storage`），只有进度的差量只更新已在表里的任务。
    fn apply(&mut self, id: &str, fields: &Value) -> bool {
        let progress = fields.get("progress").and_then(Value::as_f64);
        let status = fields
            .get("status")
            .and_then(|v| serde_json::from_value::<TaskStatus>(v.clone()).ok());
        match status {
            Some(status) if !is_started(status) => self.tasks.remove(id).is_some(),
            Some(_) => {
                let entry = self.tasks.entry(id.to_string()).or_insert(Active {
                    start_time: u64::MAX,
                    progress: 0.0,
                });
                if let Some(start_time) = fields.get("startTime").and_then(Value::as_u64) {
                    entry.start_time = start_time;
                }
                if let Some(progress) = progress {
                    entry.progress = progress;
                }
                true
            }
            None => match (self.tasks.get_mut(id), progress) {
                (Some(entry), Some(progress)) => {
                    entry.progress = progress;
                    true
                }
                _ => false,
            },
        }
    }

    /// 从库里重建整张表（启动、事件积压之后）。之后重放的旧事件按顺序吃，最终落在每个任务最后一条事件上。
    async fn resync(&mut self) {
        match tauri::async_runtime::spawn_blocking(load_started_tasks).await {
            Ok(Ok(tasks)) => self.tasks = tasks,
            Ok(Err(e)) => tracing::warn!("读取任务失败，任务栏进度可能不准: {e}"),
            Err(e) => tracing::warn!("读取任务失败，任务栏进度可能不准: {e}"),
        }
    }

    fn indicator(&self) -> Indicator {
        let earliest = self.tasks.iter().min_by(|(a_id, a), (b_id, b)| {
            a.start_time.cmp(&b.start_time).then_with(|| a_id.cmp(b_id))
        });
        let bar = match earliest {
            None => Bar::Hidden,
            Some((_, task)) if task.progress > 0.0 => {
                Bar::Value(task.progress.clamp(0.0, 100.0).round() as u64)
            }
            Some(_) => Bar::Indeterminate,
        };
        let count = self.tasks.len() as i64;
        Indicator {
            bar,
            badge: (count > 1).then_some(count),
        }
    }
}

fn load_started_tasks() -> Result<HashMap<String, Active>, String> {
    Ok(Storage::global()
        .get_all_tasks()?
        .into_iter()
        .filter(|task| is_started(task.status))
        .map(|task| {
            let active = Active {
                start_time: task.start_time.unwrap_or(u64::MAX),
                progress: task.progress,
            };
            (task.id, active)
        })
        .collect())
}

fn bar_state(bar: Bar) -> ProgressBarState {
    let (status, progress) = match bar {
        Bar::Hidden => (ProgressBarStatus::None, None),
        // Windows 有走马灯。Linux / macOS 的「不确定」只是按当前值画的普通进度条，挂一条 0% 的空条像卡住了，不显示。
        Bar::Indeterminate if cfg!(target_os = "windows") => {
            (ProgressBarStatus::Indeterminate, None)
        }
        Bar::Indeterminate => (ProgressBarStatus::None, None),
        Bar::Value(value) => (ProgressBarStatus::Normal, Some(value)),
    };
    ProgressBarState {
        status: Some(status),
        progress,
    }
}

struct Pusher<R: Runtime> {
    app: AppHandle<R>,
    /// 上次推给窗口的；主窗口不在时清掉，等它在了整份重推。
    last: Option<Indicator>,
}

impl<R: Runtime> Pusher<R> {
    /// 推到主窗口。主窗口还不在、又有东西要显示时返回 `false`，调用方过一会再推。
    fn push(&mut self, indicator: Indicator) -> bool {
        let Some(window) = self.app.get_webview_window("main") else {
            self.last = None;
            return indicator.bar == Bar::Hidden && indicator.badge.is_none();
        };
        let last = self.last;
        if last.map(|l| l.bar) != Some(indicator.bar) {
            if let Err(e) = window.set_progress_bar(bar_state(indicator.bar)) {
                tracing::debug!("设任务栏进度失败: {e}");
            }
        }
        // Windows 没有角标数字（Tauri 的 set_badge_count 在 Windows 上不支持）。
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if last.map(|l| l.badge) != Some(indicator.badge) {
            if let Err(e) = window.set_badge_count(indicator.badge) {
                tracing::debug!("设任务栏角标失败: {e}");
            }
        }
        self.last = Some(indicator);
        true
    }
}

/// 启动服务。要在任务调度器开始跑任务之前调（先订阅，事件不漏）。
pub fn start<R: Runtime>(app: AppHandle<R>) {
    // 先订阅再从库里重建：两者之间的变化会作为事件再吃一遍。直接用 broadcast 接收端才看得到积压（lagged）。
    let mut rx = EventBroadcaster::global().subscribe(AppEventKind::TasksChange);
    tauri::async_runtime::spawn(async move {
        let mut tracker = Tracker::default();
        tracker.resync().await;
        let mut pusher = Pusher { app, last: None };
        // 启动先推一次：清掉上次异常退出可能留下的进度（Linux 的启动器图标）。
        let mut deadline = Some(Instant::now());
        loop {
            let wait = deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
            tokio::select! {
                received = rx.recv() => match received {
                    Ok((_, event)) => {
                        if tracker.on_event(&event) {
                            deadline.get_or_insert_with(|| Instant::now() + THROTTLE);
                        }
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        tracing::debug!("任务事件积压、跳过 {skipped} 条，从库里重建在跑的任务");
                        tracker.resync().await;
                        deadline.get_or_insert_with(|| Instant::now() + THROTTLE);
                    }
                    Err(RecvError::Closed) => break,
                },
                _ = tokio::time::sleep_until(wait), if deadline.is_some() => {
                    deadline = None;
                    if !pusher.push(tracker.indicator()) {
                        deadline = Some(Instant::now() + WINDOW_RETRY);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn changed(tracker: &mut Tracker, id: &str, diff: Value) -> bool {
        tracker.on_event(&AppEvent::TaskChanged {
            task_id: id.to_string(),
            diff,
        })
    }

    #[test]
    fn earliest_started_task_drives_the_bar() {
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.indicator(),
            Indicator {
                bar: Bar::Hidden,
                badge: None
            }
        );

        // 新任务入库是 pending，不算
        assert!(!tracker.on_event(&AppEvent::TaskAdded {
            task: json!({ "id": "b", "status": "pending", "progress": 0.0 }),
        }));
        changed(
            &mut tracker,
            "b",
            json!({ "status": "running", "progress": 0.0, "startTime": 200 }),
        );
        assert_eq!(tracker.indicator().bar, Bar::Indeterminate);
        assert_eq!(tracker.indicator().badge, None);

        // 更早开始的任务后到表里，进度条换成它
        changed(
            &mut tracker,
            "a",
            json!({ "status": "running", "progress": 12.4, "startTime": 100 }),
        );
        assert_eq!(
            tracker.indicator(),
            Indicator {
                bar: Bar::Value(12),
                badge: Some(2)
            }
        );

        // 只有进度的差量
        assert!(changed(&mut tracker, "a", json!({ "progress": 57.6 })));
        assert_eq!(tracker.indicator().bar, Bar::Value(58));
        // 不在表里的任务的进度差量不算
        assert!(!changed(&mut tracker, "c", json!({ "progress": 30.0 })));

        // 在等下载落盘也还没结束
        changed(
            &mut tracker,
            "a",
            json!({ "status": "waiting_downloads", "progress": 99.9, "startTime": 100 }),
        );
        assert_eq!(tracker.indicator().bar, Bar::Value(100));

        // 结束了换下一个
        changed(
            &mut tracker,
            "a",
            json!({ "status": "completed", "progress": 100.0, "startTime": 100, "endTime": 300 }),
        );
        assert_eq!(
            tracker.indicator(),
            Indicator {
                bar: Bar::Indeterminate,
                badge: None
            }
        );

        assert!(tracker.on_event(&AppEvent::TaskDeleted {
            task_id: "b".to_string(),
        }));
        assert_eq!(tracker.indicator().bar, Bar::Hidden);
    }

    #[test]
    fn same_start_time_breaks_ties_by_id() {
        let mut tracker = Tracker::default();
        changed(
            &mut tracker,
            "y",
            json!({ "status": "running", "progress": 80.0, "startTime": 100 }),
        );
        changed(
            &mut tracker,
            "x",
            json!({ "status": "running", "progress": 20.0, "startTime": 100 }),
        );
        assert_eq!(tracker.indicator().bar, Bar::Value(20));
    }
}
