//! 开发期的 Wallpaper Engine 对照工具（只在 debug 构建里编译，发布版没有这些命令）。
//!
//! 用途：把同一张壁纸同时放在 Kabegame 的预览和 WPE 的桌面上，逐像素比两边渲染。预览里的
//! 「对齐到桌面」负责空间对齐（画布缩放到与屏幕重合），这里负责时间对齐的那一半——让 WPE 从头开始放，
//! 并尽量准地知道它**哪一刻画出第一帧**，好让我们这边同时解冻。
//!
//! 两条路：
//! - **Frida**（准，误差约一帧）：`.claude/mcps/wpe-renderdoc/frida_input/sync.py` 挂两个钩子——渲染器构造
//!   （`wallpaper64.exe+0x17D6BC`）与每帧必调的 `user32!GetCursorPos`，构造命中后那条线程的下一帧就是新场景
//!   的第一帧。
//! - **固定延时**（兜底）：Frida 起不来时只发命令，由调用方自己等一个补偿延时。
//!
//! 实测（2026-11-23 / 24，`3465215190`）：发 `-control openWallpaper` 之后 0.06～0.09 s 出窗口；
//! 渲染器构造 → 第一帧 206～271 ms（冷热与场景大小都会影响，所以才要用真实信号而不是定值）。
//! Kabegame 这侧同一张要 1864 ms（编译 WGSL 占 1274 ms），比 WPE 慢得多，所以顺序是
//! 「我们先加载好、暂停在首帧，再让 WPE 出发」。另记：`-control pause` 对 WPE 无效（实测暂停期间画面照常在动）。

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kabegame_core::media::image_type::is_wpe_type;
use kabegame_core::storage::Storage;
use kabegame_core::wpe::discover;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;

/// 等 Frida 挂好钩子的上限。
const ARM_TIMEOUT: Duration = Duration::from_secs(20);
/// 发命令之后等 WPE 画出第一帧的上限（冷加载的大场景会久一些）。
const FRAME_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WpeSyncResult {
    /// `frida` = 返回时 WPE 已经画出第一帧，调用方立刻解冻即可；`delay` = 只发了命令，调用方自己补偿延时
    pub mode: &'static str,
    /// 发给 WPE 的工程路径
    pub project: String,
    /// Frida 路径：渲染器构造到第一帧的毫秒数（实测 206～271 ms）
    pub after_renderer_ms: Option<i64>,
    /// 退回固定延时的原因
    pub reason: Option<String>,
}

/// WPE 主实例的 pid；那个不可见的顶层窗口 `WPEEventWindow` 找得到就说明它在跑。
///
/// **发 `-control` 之前必须先判**：WPE 没在跑时，控制进程自己会变成主实例并弹出 WPE 的界面，
/// 相当于替用户启动了一个带窗口的 Wallpaper Engine。
#[cfg(target_os = "windows")]
fn wpe_pid() -> Option<u32> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

    let hwnd = unsafe { FindWindowW(w!("WPEEventWindow"), PCWSTR::null()) };
    if hwnd.0 == 0 {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

#[cfg(not(target_os = "windows"))]
fn wpe_pid() -> Option<u32> {
    None
}

/// 仓库根：dev 工具可以这么推，发布版里这个模块根本不编译。
fn repo_root() -> PathBuf {
    // <repo>/src-tauri/kabegame/Cargo.toml 所在目录往上两级
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// 这张壁纸的 `project.json` 与 WPE 的 exe。
fn resolve_targets(dir: &str) -> Result<(String, PathBuf), String> {
    let project = Path::new(dir).join("project.json");
    if !project.is_file() {
        return Err(format!("壁纸目录里没有 project.json：{dir}"));
    }
    let engine = discover::engine_dir()
        .ok_or_else(|| "找不到 Wallpaper Engine 安装目录，先在壁纸设置里指定".to_string())?;
    let exe = ["wallpaper64.exe", "wallpaper32.exe"]
        .iter()
        .map(|name| engine.join(name))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("{} 里没有 wallpaper64.exe", engine.display()))?;
    Ok((project.to_string_lossy().into_owned(), exe))
}

/// 让 WPE 把这张设成桌面壁纸。
fn send_open(exe: &Path, project: &str) -> Result<(), String> {
    std::process::Command::new(exe)
        .args(["-control", "openWallpaper", "-file", project])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("启动 {} 失败：{e}", exe.display()))
}

/// 取图片行里的壁纸目录，顺便校验类型。
fn wallpaper_dir(image_id: &str) -> Result<String, String> {
    let Some(info) = Storage::find_image_by_id(image_id).map_err(|e| e.to_string())? else {
        return Err(format!("找不到图片 {image_id}"));
    };
    if !is_wpe_type(info.media_type.as_deref()) {
        return Err("这张不是 Wallpaper Engine 壁纸".to_string());
    }
    Ok(info.local_path)
}

/// 让正在跑的 Wallpaper Engine 把这张壁纸设成桌面壁纸（`-control openWallpaper`），用于同步起跑对照。
///
/// **会真的改掉用户当前的桌面壁纸**，只在 debug 构建里存在。返回发给 WPE 的工程路径。
#[tauri::command]
pub async fn wpe_dev_open_in_wpe(image_id: String) -> Result<String, String> {
    if !cfg!(target_os = "windows") {
        return Err("只有 Windows 上有 Wallpaper Engine".to_string());
    }
    let dir = wallpaper_dir(&image_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (project, exe) = resolve_targets(&dir)?;
        if wpe_pid().is_none() {
            return Err(
                "Wallpaper Engine 没在运行（这时发控制命令会弹出它的主界面），先启动它".to_string(),
            );
        }
        send_open(&exe, &project)?;
        tracing::info!("开发期对照：让 WPE 打开 {project}");
        Ok(project)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 同步起跑：挂上 Frida 钩子 → 让 WPE 换这张壁纸 → **等到它画出第一帧才返回**，调用方收到返回就解冻自己这边。
///
/// Frida 起不来（没装 uv、脚本缺失、attach 失败、WPE 版本变了钩子字节对不上）时不报错，照样把命令发出去，
/// 用 `mode: "delay"` 告诉调用方「自己按固定延时补偿」。
#[tauri::command]
pub async fn wpe_dev_sync_start(image_id: String) -> Result<WpeSyncResult, String> {
    if !cfg!(target_os = "windows") {
        return Err("只有 Windows 上有 Wallpaper Engine".to_string());
    }
    let dir = wallpaper_dir(&image_id)?;
    let (project, exe) = tauri::async_runtime::spawn_blocking(move || resolve_targets(&dir))
        .await
        .map_err(|e| e.to_string())??;
    let Some(pid) = wpe_pid() else {
        return Err("Wallpaper Engine 没在运行（这时发控制命令会弹出它的主界面），先启动它".to_string());
    };

    match sync_with_frida(pid, &exe, &project).await {
        Ok(after_renderer_ms) => {
            tracing::info!("开发期对照：WPE 画出第一帧（构造后 {after_renderer_ms:?} ms）{project}");
            Ok(WpeSyncResult {
                mode: "frida",
                project,
                after_renderer_ms,
                reason: None,
            })
        }
        Err(SyncFailure { reason, sent }) => {
            // 钩子那条路没走通也要保证命令发出去，否则调用方解冻了而 WPE 还没换壁纸
            if !sent {
                send_open(&exe, &project)?;
            }
            tracing::warn!("开发期对照：退回固定延时（{reason}）{project}");
            Ok(WpeSyncResult {
                mode: "delay",
                project,
                after_renderer_ms: None,
                reason: Some(reason),
            })
        }
    }
}

/// Frida 这条路没走通；`sent` 说明命令发出去没有，没发的由调用方补发。
struct SyncFailure {
    reason: String,
    sent: bool,
}

impl SyncFailure {
    fn new(reason: impl Into<String>, sent: bool) -> Self {
        Self {
            reason: reason.into(),
            sent,
        }
    }
}

/// 挂钩 → 发命令 → 等第一帧。返回「构造到第一帧」的毫秒数（探针给不出时为 None）。
async fn sync_with_frida(pid: u32, exe: &Path, project: &str) -> Result<Option<i64>, SyncFailure> {
    let script_dir = repo_root().join(".claude/mcps/wpe-renderdoc/frida_input");
    if !script_dir.join("sync.py").is_file() {
        return Err(SyncFailure::new("找不到 sync.py", false));
    }
    let args = vec![
        "--directory".to_string(),
        script_dir.to_string_lossy().into_owned(),
        "run".to_string(),
        "python".to_string(),
        "-X".to_string(),
        "utf8".to_string(),
        "sync.py".to_string(),
        "--pid".to_string(),
        pid.to_string(),
    ];
    let mut command = Command::new("uv");
    command
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // CREATE_NO_WINDOW：不闪控制台（tokio 的 Command 在 Windows 上自带这个方法）
    #[cfg(target_os = "windows")]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .spawn()
        .map_err(|e| SyncFailure::new(format!("起不来 uv：{e}"), false))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| SyncFailure::new("探针没有 stdout", false))?;
    let mut lines = BufReader::new(stdout).lines();

    let armed = timeout(ARM_TIMEOUT, wait_event(&mut lines, "armed")).await;
    match armed {
        Ok(Ok(_)) => {}
        Ok(Err(reason)) => return Err(SyncFailure::new(reason, false)),
        Err(_) => return Err(SyncFailure::new("等挂钩超时", false)),
    }

    send_open(exe, project).map_err(|e| SyncFailure::new(e, false))?;

    match timeout(FRAME_TIMEOUT, wait_event(&mut lines, "firstframe")).await {
        Ok(Ok(value)) => Ok(value
            .get("after_renderer_ms")
            .and_then(serde_json::Value::as_i64)),
        Ok(Err(reason)) => Err(SyncFailure::new(reason, true)),
        Err(_) => Err(SyncFailure::new("等 WPE 第一帧超时", true)),
    }
}

/// 读探针的 JSONL 直到某个事件；读到 `error` 或流结束就失败。
async fn wait_event<R>(
    lines: &mut tokio::io::Lines<BufReader<R>>,
    want: &str,
) -> Result<serde_json::Value, String>
where
    R: tokio::io::AsyncRead + Unpin,
{
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| format!("读探针输出失败：{e}"))?
    {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue; // uv 自己的提示行
        };
        match value.get("event").and_then(serde_json::Value::as_str) {
            Some(event) if event == want => return Ok(value),
            Some("error") => {
                let message = value
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("探针报错");
                return Err(message.to_string());
            }
            _ => {}
        }
    }
    Err("探针提前退出".to_string())
}
