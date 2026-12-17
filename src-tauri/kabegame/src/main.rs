// Prevents additional console window on Windows in release (local/Tauri GUI only).
// Web mode is a console server — keep the default console subsystem so stdout/stderr are visible.
#![cfg_attr(
    all(not(debug_assertions), not(feature = "web")),
    windows_subsystem = "windows"
)]

fn main() {
    // Linux 桌面的代理设置写进环境变量；要在起任何线程、建任何 HTTP 客户端之前。
    kabegame_core::crawler::proxy::export_desktop_proxy_env();

    // 命令行模式：早于单实例转发与 CEF，所以不弹窗、不唤起已在运行的主窗口、不起 CEF 子进程。
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--cli") {
        std::process::exit(kabegame::cli_main());
    }

    // Linux：Chromium GPU 进程里的 Vulkan 设备对齐合成器的主显示设备（写 MESA_VK_DEVICE_SELECT）。
    // 写环境变量，必须在单实例转发（会起多线程 tokio Runtime）与 CEF 之前。
    #[cfg(all(feature = "standard", target_os = "linux"))]
    kabegame::linux_gpu::align_vulkan_device_with_compositor();

    #[cfg(all(feature = "standard", not(target_os = "android"),))]
    {
        // 单例检测：若已有实例在运行则转发请求并退出（必须在 init_shortcut 之前，避免第二实例注册快捷键失败导致 panic）
        kabegame::startup::try_forward_to_existing_instance_and_exit();

        tauri_runtime_kbcef::dispatch_cef_subprocess();
    }

    kabegame::run();
}
