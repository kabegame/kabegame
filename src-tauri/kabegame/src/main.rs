// Prevents additional console window on Windows in release (local/Tauri GUI only).
// Web mode is a console server — keep the default console subsystem so stdout/stderr are visible.
#![cfg_attr(
    all(not(debug_assertions), not(feature = "web")),
    windows_subsystem = "windows"
)]

fn main() {
    // Linux 桌面的代理设置写进环境变量；要在起任何线程、建任何 HTTP 客户端之前。
    kabegame_core::crawler::proxy::export_desktop_proxy_env();

    #[cfg(all(feature = "standard", not(target_os = "android"),))]
    {
        // 单例检测：若已有实例在运行则转发请求并退出（必须在 init_shortcut 之前，避免第二实例注册快捷键失败导致 panic）
        kabegame::startup::try_forward_to_existing_instance_and_exit();

        tauri_runtime_kbcef::dispatch_cef_subprocess();
    }

    kabegame::run();
}
