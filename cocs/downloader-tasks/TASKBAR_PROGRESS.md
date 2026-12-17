# 任务栏进度与角标

桌面三个平台在主窗口的任务栏按钮（Windows）、启动器图标（Linux）、Dock 图标（macOS）上显示任务进度，效果同 Chrome 下载文件时的任务栏进度。

## 显示什么

- **进度条**：已开始、还没结束的任务里**开始时间最早**的那个的进度（开始时间相同按任务 id 定先后）。「已开始、未结束」是 `running` 与 `waiting_downloads`：脚本跑完、在等下载落盘也还没结束；排队中的 `pending` 不算。它结束后换成下一个开始最早的。
- **还没报过进度**（进度是 0，插件不报进度时一直是 0）：Windows 显示走马灯；Linux / macOS 不显示进度条，因为它们没有走马灯，「不确定」只是按当前值画的普通进度条，一条 0% 的空条看着像卡住了。
- **角标数字**（只有 Linux / macOS）：已开始、还没结束的任务数，只有一个时不显示。Windows 没有角标数字（Tauri 的 `set_badge_count` 在 Windows 上不支持，那里对应的是 overlay icon）。
- 没有在跑的任务时都去掉。

## 数据从哪来

应用侧服务 `src-tauri/kabegame/src/taskbar_progress.rs`（桌面、非 web）只吃全局事件广播器的任务事件（`AppEventKind::TasksChange`：`TaskAdded` / `TaskChanged` / `TaskDeleted`），自己维护一张「任务 id → 开始时间、进度」的小表，**不碰任务调度器**：

- 状态差量（`emit_task_status_from_storage`）总带 `status`、`progress`、`startTime`：变成已开始的状态就进表、变成别的就出表；只有进度的差量只更新已在表里的任务；删除出表。
- 直接用 `EventBroadcaster::subscribe` 拿 broadcast 接收端（不用 `subscribe_filtered_stream`，它会把积压吞掉），积压（`Lagged`）时从库里重建整张表（`get_all_tasks` 过滤已开始的，放 `spawn_blocking`）。启动时同样先订阅、再从库里重建：两者之间的变化会作为事件再吃一遍，按顺序重放最终落在每个任务最后一条事件上。
- 在 `init_post` 里、`start_task_scheduler()` 之前启动，调度器跑任务之前就已订阅。
- 表变了之后节流 500 ms 算一次，和上次推给主窗口的不同才推（进度按整数百分比比）。主窗口还没建（`--minimized` 启动）时隔 2 s 再看，建好后整份重推。

## 平台实现

在 runtime（`src-tauri/tauri-runtime-kbcef/src/taskbar.rs`，见其 README「Tauri 适配边界」的「任务栏进度与角标」一行）。应用侧只调 Tauri 的 `WebviewWindow::set_progress_bar` / `set_badge_count`：

| 平台 | 接口 | 范围 | 要点 |
| --- | --- | --- | --- |
| Windows | `ITaskbarList3` | 这个窗口的任务栏按钮 | 主线程；按 HWND 缓存，`TaskbarButtonCreated`（隐藏后再显示、Explorer 重启）时补设 |
| Linux | Unity LauncherEntry 的 D-Bus `Update` 信号 | 应用级，按 `Kabegame.desktop` 寻址 | 专用线程发；KDE Plasma、Ubuntu Dock / Dash to Dock 显示，GNOME 原生 Shell 不显示；进程退出后接收方自己清掉 |
| macOS | tao 的 Dock 进度条与 `setBadgeLabel` | 应用级，Dock 图标 | 主线程，要 tao 的事件循环目标 |

Linux 上 `.desktop` 文件名来自 Tauri（`{productName}.desktop` = `Kabegame.desktop`，和打包装的文件同名）；任务管理器靠窗口的 app_id / `WM_CLASS`（可执行文件名 `kabegame`）与 desktop 文件的 `StartupWMClass` 把窗口归到这个条目。dev 版的窗口也叫 `kabegame`，装了正式版时同样归到 `Kabegame.desktop`，没装时没有条目可挂、看不到。

## 涉及文件

- `src-tauri/kabegame/src/taskbar_progress.rs`：事件 → 小表 → 指示器，节流推送；单测覆盖选任务、换任务、只有进度的差量、`waiting_downloads`。
- `src-tauri/tauri-runtime-kbcef/src/taskbar.rs`：三个平台的实现。
- `src-tauri/tauri-runtime-kbcef/src/window.rs`：`set_progress_bar` / `set_badge_count` / `set_badge_label` 分派。
- `src-tauri/tauri-runtime-kbcef/src/runtime.rs`：`WindowSet::Taskbar` 与 `apply_taskbar`；Windows 窗口子类里的 `TaskbarButtonCreated` 与 `WM_NCDESTROY`。
