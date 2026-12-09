// 窗口管理相关命令

/// 隐藏主窗口。关闭按钮（`CloseRequested`，有托盘时）、托盘「隐藏窗口」与没有托盘时选「在后台运行」
/// （[`hide_main_window_to_background`]）共用同一条路径：应用常驻后台，壁纸照常工作。
/// 有托盘时退出走托盘菜单「退出」/ macOS Cmd+Q / `exit_app`；没有托盘时关闭主窗口由页面问要不要退出
/// （见 `tray::main_window_close_action`）。
#[cfg(not(target_os = "android"))]
pub(crate) fn hide_main_window<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<(), String> {
    use tauri::Manager;
    // 明确获取主窗口，而不是使用 values().next()（可能获取到壁纸窗口）
    let Some(window) = app.get_webview_window("main") else {
        return Err("找不到主窗口".to_string());
    };

    // 不保存 window_state：用户要求每次居中弹出
    window.hide().map_err(|e| format!("隐藏窗口失败: {}", e))?;
    // 托盘的切换项改成「显示窗口」（macOS 全屏时要先退出全屏、过一会儿才真正隐藏，不现查）
    #[cfg(all(not(feature = "web"), not(mobile)))]
    crate::tray::sync_window_item(&app, Some(false));

    Ok(())
}

/// 这台桌面有没有地方显示托盘（`tray::tray_available`）：前端 `stores/app.ts` 启动时读一次，之后随
/// `tray-available-change` 更新。Android 没有托盘。
#[tauri::command]
pub fn get_tray_available() -> bool {
    #[cfg(all(not(feature = "web"), not(mobile)))]
    return crate::tray::tray_available();
    #[cfg(any(feature = "web", mobile))]
    false
}

/// 没有托盘时关闭主窗口，页面问要不要退出、用户选了「在后台运行」：隐藏主窗口，壁纸照常工作，
/// 从应用列表再打开 Kabegame 就回到窗口（第二个实例经 IPC 叫出已有的窗口）。
#[tauri::command]
pub fn hide_main_window_to_background<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    return hide_main_window(app);
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err("Android 没有可以隐藏到后台的主窗口".to_string())
    }
}

/// 修复壁纸窗口 Z-order（供前端在最小化等事件时调用）：池里每个现存的壁纸窗口都重新挂一次桌面层属性，
/// 各自留在自己所在的屏上。
#[tauri::command]
#[cfg(target_os = "macos")]
pub async fn fix_wallpaper_zorder<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    {
        use tauri::Manager;
        for label in crate::wallpaper::WALLPAPER_LABELS {
            if let Some(window) = app.get_webview_window(label) {
                let _ = tauri_plugin_wemt::mount_to_desktop(&window, None);
            }
        }
    }
}

/// 壁纸窗口前端 ready 后调用：按调用方 label 标记该窗口已完全初始化，后端等到它才挂载并显示这个窗口
/// （每个壁纸窗口各握各的手）。不是壁纸窗口的调用方不作数。
#[tauri::command]
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub fn wallpaper_window_ready<R: tauri::Runtime>(webview: tauri::Webview<R>) -> Result<(), String> {
    let label = webview.label();
    if !crate::wallpaper::is_wallpaper_label(label) {
        return Err(format!("not a wallpaper window: {label}"));
    }
    tracing::debug!("壁纸窗口 {label} 已就绪");
    crate::wallpaper::WallpaperWindow::<R>::mark_ready(label);
    Ok(())
}

/// 页面把自己收到的鼠标交给应用（Linux 读不到全局光标）。`x` / `y` 是窗口视图坐标（CSS 像素），`width` / `height` 是视口宽高，
/// `present` 为假是光标离开了窗口。只认主 frame。同步命令：在主线程上按调用顺序执行，按下与抬起不会乱序。
/// - 主窗口：应用照壁纸鼠标回传的协议发到那个 socket，和 Plasma 壁纸插件的消息在同一条线程里处理（`wallpaper::manager::pointer_socket`），
///   图库预览里的网页 / 场景壁纸经它注入（同 Windows / macOS 的全局光标）；
/// - 壁纸窗口（GNOME 下是普通窗口）：只用来报页面的视口宽高（`present` 为假、位置不看）。桌面上的鼠标由 Kabegame 的 GNOME Shell
///   扩展发来，是壁纸窗口框架里的归一化坐标，乘这个视口才是页面坐标。壁纸窗口自己不报位置：桌面图标的窗口叠在它上面，
///   鼠标进不来。Plasma 下壁纸窗口是离屏的，视口取离屏视图的尺寸，报上来的不用。
#[tauri::command]
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
pub fn push_window_pointer<R: tauri::Runtime>(
    webview: tauri::Webview<R>,
    frame: tauri::ipc::CallerFrame,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    left_down: bool,
    present: bool,
) -> Result<(), String> {
    let label = webview.label();
    if !matches!(frame, tauri::ipc::CallerFrame::Main) {
        return Err("push_window_pointer 只给主 frame".into());
    }
    if label == "main" {
        crate::wallpaper::manager::pointer_socket::send_window_pointer((x, y), (width, height), left_down, present);
    } else if let Some(slot) = crate::wallpaper::WALLPAPER_LABELS
        .iter()
        .position(|pooled| *pooled == label)
    {
        crate::wallpaper::manager::pointer_socket::send_wallpaper_viewport(slot as u32, (width, height));
    } else {
        return Err("push_window_pointer 只给主窗口与壁纸窗口".into());
    }
    Ok(())
}

/// 壁纸窗口对 `wallpaper-ping` 的应答；应用页与网页壁纸垫片共用。
/// label 取调用方 webview，页面替不了别的窗口应答。只发 opt-in 的 pong，不进窗口 / SSE。
#[tauri::command]
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub async fn wallpaper_pong<R: tauri::Runtime>(webview: tauri::Webview<R>, seq: u64) {
    kabegame_core::emitter::GlobalEmitter::global().emit_wallpaper_pong(webview.label(), seq);
}

/// 切换主窗口全屏状态
#[tauri::command]
#[cfg(not(target_os = "android"))]
pub async fn toggle_fullscreen<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<(), String> {
    use tauri::Manager;

    let window = app
        .get_webview_window("main")
        .ok_or("Main window not found")?;

    let is_fullscreen = window.is_fullscreen().map_err(|e| e.to_string())?;

    window
        .set_fullscreen(!is_fullscreen)
        .map_err(|e| e.to_string())?;

    Ok(())
}

// // Windows：将文件列表写入剪贴板为 CF_HDROP，便于原生应用粘贴/拖拽识别
// #[tauri::command]
// #[cfg(target_os = "windows")]
// pub fn copy_files_to_clipboard(paths: Vec<String>) -> Result<(), String> {
//     use windows_sys::Win32::System::{
//         DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
//         Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
//     };
//     use windows_sys::Win32::UI::Shell::DROPFILES;
//     use windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics;

//     const CF_HDROP_FORMAT: u32 = 15; // Clipboard format for file drop

//     if paths.is_empty() {
//         return Err("paths is empty".into());
//     }

//     // 构造双零结尾的 UTF-16 路径列表（以 '\0' 分隔，末尾再加 '\0'）
//     let mut path_list = String::new();
//     for (idx, p) in paths.iter().enumerate() {
//         if idx > 0 {
//             path_list.push('\0');
//         }
//         // 去掉 Windows 长路径前缀 \\?\
//         let cleaned = p.trim_start_matches(r"\\?\");
//         path_list.push_str(cleaned);
//     }
//     path_list.push('\0'); // 额外终止符

//     let wide: Vec<u16> = path_list.encode_utf16().collect();
//     let bytes_len = wide.len() * 2;
//     let dropfiles_size = std::mem::size_of::<DROPFILES>();
//     let total_size = dropfiles_size + bytes_len;

//     unsafe {
//         // 分配全局内存
//         let h_mem = GlobalAlloc(GMEM_MOVEABLE, total_size);
//         if h_mem == std::ptr::null_mut() {
//             return Err("GlobalAlloc failed".into());
//         }

//         let p_mem = GlobalLock(h_mem);
//         if p_mem.is_null() {
//             return Err("GlobalLock failed".into());
//         }

//         // 写入 DROPFILES 结构
//         let dropfiles = DROPFILES {
//             pFiles: dropfiles_size as u32,
//             pt: std::mem::zeroed(),
//             fNC: 0,
//             fWide: 1, // 使用 Unicode
//         };
//         std::ptr::copy_nonoverlapping(
//             &dropfiles as *const _ as *const u8,
//             p_mem as *mut u8,
//             dropfiles_size,
//         );

//         // 写入路径列表
//         let paths_ptr = p_mem.add(dropfiles_size);
//         std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, paths_ptr as *mut u8, bytes_len);

//         GlobalUnlock(h_mem);

//         // 打开剪贴板并设置数据
//         if OpenClipboard(0) == 0 {
//             return Err("OpenClipboard failed".into());
//         }

//         if EmptyClipboard() == 0 {
//             CloseClipboard();
//             return Err("EmptyClipboard failed".into());
//         }

//         if SetClipboardData(CF_HDROP_FORMAT, h_mem as isize) == 0 {
//             CloseClipboard();
//             return Err("SetClipboardData failed".into());
//         }

//         CloseClipboard();
//     }

//     Ok(())
// }

// #[cfg(not(target_os = "windows"))]
// #[tauri::command]
// pub fn copy_files_to_clipboard(_paths: Vec<String>) -> Result<(), String> {
//     Err("copy_files_to_clipboard is only supported on Windows".into())
// }
