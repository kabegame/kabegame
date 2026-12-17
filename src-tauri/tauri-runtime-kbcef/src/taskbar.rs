//! 任务栏进度与角标：Tauri 的 `set_progress_bar` / `set_badge_count` / `set_badge_label`。
//!
//! - **Windows**：`ITaskbarList3`，按窗口（HWND）设，在主线程调。设过的状态按 HWND 缓存：任务栏按钮被重建时
//!   （窗口隐藏后再显示、Explorer 重启）系统会给窗口发 `TaskbarButtonCreated`，由 `runtime.rs` 的窗口子类调
//!   [`win::reapply`] 补设，否则重建出来的按钮上没有进度。角标不支持（同 tao：Windows 上对应的是 overlay icon）。
//! - **Linux**：在会话总线上广播 Unity LauncherEntry 的 `Update` 信号（`com.canonical.Unity.LauncherEntry`），
//!   应用级、与窗口无关，按 `.desktop` 文件名寻址。KDE Plasma 的任务管理器、Ubuntu Dock / Dash to Dock 都认，
//!   GNOME 原生的 Shell 不显示。tao 走的是 dlopen libunity，且只在检测到 Unity 在跑时才发，KDE 上不生效、
//!   发行版也未必有这个库，所以这里直接发信号。发信号的进程退出后，任务管理器会按总线名字自己清掉进度与角标。
//! - **macOS**：Dock 图标，应用级。进度条与角标交给 tao 的 `EventLoopWindowTarget`（要在主线程、拿事件循环目标）。

/// 进度条状态，取自 Tauri 的 `ProgressBarState`，两项都是「`None` = 不改」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Progress {
    pub status: Option<ProgressStatus>,
    /// 0–100。
    pub progress: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProgressStatus {
    None,
    Normal,
    Indeterminate,
    Paused,
    Error,
}

impl From<&tauri_runtime::ProgressBarState> for Progress {
    fn from(state: &tauri_runtime::ProgressBarState) -> Self {
        use tauri_runtime::ProgressBarStatus as S;
        Self {
            status: state.status.map(|status| match status {
                S::None => ProgressStatus::None,
                S::Normal => ProgressStatus::Normal,
                S::Indeterminate => ProgressStatus::Indeterminate,
                S::Paused => ProgressStatus::Paused,
                S::Error => ProgressStatus::Error,
            }),
            progress: state.progress.map(|p| p.min(100)),
        }
    }
}

impl Progress {
    /// 在上一次的状态上叠一次更新（两项各自「`None` = 不改」）。
    fn merged_over(self, previous: Progress) -> Progress {
        Progress {
            status: self.status.or(previous.status),
            progress: self.progress.or(previous.progress),
        }
    }
}

/// 要在主线程做的任务栏更新（经 `WindowSet::Taskbar` 送过去）。Linux 的更新与窗口、线程都无关，不走这里。
#[derive(Debug, Clone)]
pub(crate) enum TaskbarUpdate {
    /// Windows：这个窗口的任务栏按钮；macOS：Dock 图标。
    Progress(Progress),
    /// macOS：Dock 图标的角标文字，`None` 去掉。
    BadgeLabel(Option<String>),
}

#[cfg(target_os = "windows")]
pub(crate) mod win {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TaskbarList, TBPFLAG, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS,
        TBPF_NORMAL, TBPF_PAUSED,
    };

    use super::{Progress, ProgressStatus};

    thread_local! {
        /// 主线程上的 `ITaskbarList3`，第一次用时建；建不出来记 `Some(None)`，之后不再试。
        static TASKBAR: RefCell<Option<Option<ITaskbarList3>>> = const { RefCell::new(None) };
        /// 每个窗口最后一次设的状态（叠加后的完整状态），按钮重建时补设。窗口销毁时删。
        static STATES: RefCell<HashMap<isize, Progress>> = RefCell::new(HashMap::new());
    }

    /// `TaskbarButtonCreated` 的消息号（`RegisterWindowMessageW` 运行时分配，同一会话内不变）。
    pub(crate) fn taskbar_button_created_message() -> u32 {
        static MESSAGE: OnceLock<u32> = OnceLock::new();
        *MESSAGE.get_or_init(|| {
            let name: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(name.as_ptr())
            }
        })
    }

    fn taskbar_list() -> Option<ITaskbarList3> {
        TASKBAR.with(|cell| {
            cell.borrow_mut()
                .get_or_insert_with(|| unsafe {
                    // Chromium 已在 UI 线程上 `OleInitialize`，这里多半只是 S_FALSE；保险起见照 tao 调一次。
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let created: windows::core::Result<ITaskbarList3> =
                        CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);
                    match created.and_then(|list| list.HrInit().map(|()| list)) {
                        Ok(list) => Some(list),
                        Err(e) => {
                            tracing::warn!("ITaskbarList3 不可用，任务栏进度不显示: {e}");
                            None
                        }
                    }
                })
                .clone()
        })
    }

    /// 设这个窗口的任务栏进度（主线程）。
    pub(crate) fn set_progress(hwnd: isize, update: Progress) {
        let state = STATES.with(|states| {
            let mut states = states.borrow_mut();
            let previous = states.get(&hwnd).copied().unwrap_or_default();
            let state = update.merged_over(previous);
            states.insert(hwnd, state);
            state
        });
        apply(hwnd, state);
    }

    /// 任务栏按钮重建了（`TaskbarButtonCreated`）：把缓存的状态再设一遍。
    pub(crate) fn reapply(hwnd: isize) {
        if let Some(state) = STATES.with(|states| states.borrow().get(&hwnd).copied()) {
            apply(hwnd, state);
        }
    }

    /// 窗口销毁（`WM_NCDESTROY`）：删掉缓存。
    pub(crate) fn forget(hwnd: isize) {
        STATES.with(|states| {
            states.borrow_mut().remove(&hwnd);
        });
    }

    fn apply(hwnd: isize, state: Progress) {
        let Some(list) = taskbar_list() else {
            return;
        };
        let handle = HWND(hwnd as *mut core::ffi::c_void);
        let flag: TBPFLAG = match state.status.unwrap_or(ProgressStatus::Normal) {
            ProgressStatus::None => TBPF_NOPROGRESS,
            ProgressStatus::Normal => TBPF_NORMAL,
            ProgressStatus::Indeterminate => TBPF_INDETERMINATE,
            ProgressStatus::Paused => TBPF_PAUSED,
            ProgressStatus::Error => TBPF_ERROR,
        };
        // `SetProgressValue` 会把 NOPROGRESS / INDETERMINATE 隐式切成 NORMAL：这两种状态不设值；
        // 其余先设值、后设状态，暂停 / 出错的颜色才留得住。
        // 窗口隐藏时没有任务栏按钮，两个调用都会失败，等 `TaskbarButtonCreated` 补设。
        unsafe {
            if flag != TBPF_NOPROGRESS && flag != TBPF_INDETERMINATE {
                if let Some(value) = state.progress {
                    let _ = list.SetProgressValue(handle, value, 100);
                }
            }
            let _ = list.SetProgressState(handle, flag);
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod launcher_entry {
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, OnceLock};

    use zbus::zvariant::Value;

    use super::{Progress, ProgressStatus};

    const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";

    enum Update {
        Progress { desktop_file: String, progress: Progress },
        Count { desktop_file: String, count: Option<i64> },
    }

    /// 发信号的线程：连会话总线、按序发，调用方（任意线程、包括异步运行时）只往通道里塞，不等总线。
    fn sender() -> Option<&'static Mutex<Sender<Update>>> {
        static SENDER: OnceLock<Option<Mutex<Sender<Update>>>> = OnceLock::new();
        SENDER
            .get_or_init(|| {
                let (tx, rx) = channel();
                std::thread::Builder::new()
                    .name("kbcef-launcher-entry".into())
                    .spawn(move || run(rx))
                    .map_err(|e| tracing::warn!("LauncherEntry 线程起不来，任务栏进度不显示: {e}"))
                    .ok()
                    .map(|_| Mutex::new(tx))
            })
            .as_ref()
    }

    fn send(update: Update) {
        if let Some(tx) = sender() {
            if let Ok(tx) = tx.lock() {
                // 线程已退出（连不上会话总线）时发送失败，不再提示。
                let _ = tx.send(update);
            }
        }
    }

    /// 设进度条（应用级）。`desktop_file` 是 `.desktop` 文件名，任务管理器按它找到图标；Tauri 总会传。
    pub(crate) fn set_progress(desktop_file: Option<String>, progress: Progress) {
        let Some(desktop_file) = desktop_file else {
            return;
        };
        if progress.status.is_none() && progress.progress.is_none() {
            return;
        }
        send(Update::Progress {
            desktop_file,
            progress,
        });
    }

    /// 设角标数字（应用级），`None` 或 0 去掉。
    pub(crate) fn set_count(desktop_file: Option<String>, count: Option<i64>) {
        let Some(desktop_file) = desktop_file else {
            return;
        };
        send(Update::Count {
            desktop_file,
            count: count.filter(|n| *n != 0),
        });
    }

    fn run(rx: Receiver<Update>) {
        let connection = match zbus::blocking::Connection::session() {
            Ok(connection) => connection,
            Err(e) => {
                tracing::warn!("连不上会话总线，任务栏进度与角标不显示: {e}");
                return;
            }
        };
        for update in rx {
            // 每个信号只带这次改的属性：接收方按键合并，没带的保持原样（Plasma、Dash to Dock 都这样）。
            let (desktop_file, properties): (String, HashMap<&str, Value<'_>>) = match update {
                Update::Progress {
                    desktop_file,
                    progress,
                } => {
                    let mut properties = HashMap::new();
                    if let Some(value) = progress.progress {
                        properties.insert("progress", Value::from(value as f64 / 100.0));
                    }
                    if let Some(status) = progress.status {
                        properties.insert(
                            "progress-visible",
                            Value::from(status != ProgressStatus::None),
                        );
                    }
                    (desktop_file, properties)
                }
                Update::Count {
                    desktop_file,
                    count,
                } => {
                    let mut properties = HashMap::new();
                    properties.insert("count", Value::from(count.unwrap_or(0)));
                    properties.insert("count-visible", Value::from(count.is_some()));
                    (desktop_file, properties)
                }
            };
            let app_uri = format!("application://{desktop_file}");
            // 路径接收方不看，只要合法；照 libunity 按 app_uri 的哈希取一个。
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            app_uri.hash(&mut hasher);
            let path = format!("/com/canonical/unity/launcherentry/{}", hasher.finish());
            if let Err(e) = connection.emit_signal(
                None::<&str>,
                path.as_str(),
                INTERFACE,
                "Update",
                &(app_uri.as_str(), properties),
            ) {
                tracing::debug!("LauncherEntry 信号发送失败: {e}");
            }
        }
    }
}

/// macOS：Dock 图标的进度条与角标，交给 tao（主线程）。
#[cfg(target_os = "macos")]
pub(crate) fn apply_dock<T: 'static>(
    target: &tao::event_loop::EventLoopWindowTarget<T>,
    update: TaskbarUpdate,
) {
    use tao::platform::macos::EventLoopWindowTargetExtMacOS;
    use tao::window::{ProgressBarState, ProgressState};

    match update {
        TaskbarUpdate::Progress(progress) => target.set_progress_bar(ProgressBarState {
            state: progress.status.map(|status| match status {
                ProgressStatus::None => ProgressState::None,
                ProgressStatus::Normal => ProgressState::Normal,
                ProgressStatus::Indeterminate => ProgressState::Indeterminate,
                ProgressStatus::Paused => ProgressState::Paused,
                ProgressStatus::Error => ProgressState::Error,
            }),
            progress: progress.progress,
            desktop_filename: None,
        }),
        TaskbarUpdate::BadgeLabel(label) => target.set_badge_label(label),
    }
}
