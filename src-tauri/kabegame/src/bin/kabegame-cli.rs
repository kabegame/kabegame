//! `kabegame-cli`：等同于 `kabegame --cli`，装在主程序旁边。
//!
//! 只在参数前面补上 `--cli` 交给主程序，没有自己的功能。Linux / macOS 上直接把自己替换成主程序；
//! Windows 上替换不了进程，就启动主程序、等它结束、返回它的退出码。Windows 的主程序是图形程序，
//! 终端不等它，而本程序是控制台程序，终端会等，提示符才不会提前回来。

use std::ffi::OsString;
use std::path::PathBuf;

fn main() {
    let app = match app_path() {
        Ok(app) => app,
        Err(e) => {
            eprintln!("找不到 Kabegame 主程序：{e}");
            std::process::exit(1);
        }
    };
    let args = std::iter::once(OsString::from("--cli")).chain(std::env::args_os().skip(1));
    let error = run(&app, args);
    eprintln!("无法启动 {}：{error}", app.display());
    std::process::exit(1);
}

/// 主程序就在本程序旁边。
fn app_path() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // 经符号链接调用时（例如软链到 /usr/local/bin），要找的是链接指向的那个目录。
    // Windows 上不解：结果带 `\\?\` 前缀，主程序拿到的自身路径也会跟着变。
    #[cfg(unix)]
    let exe = std::fs::canonicalize(&exe)?;
    Ok(exe.with_file_name(format!("kabegame{}", std::env::consts::EXE_SUFFIX)))
}

/// 把自己替换成主程序，只有失败才返回。
#[cfg(unix)]
fn run(app: &std::path::Path, args: impl Iterator<Item = OsString>) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(app).args(args).exec()
}

/// 启动主程序并等它结束，退出码原样返回；只有启动失败才返回。
#[cfg(windows)]
fn run(app: &std::path::Path, args: impl Iterator<Item = OsString>) -> std::io::Error {
    use windows_sys::Win32::Foundation::BOOL;
    use windows_sys::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT};

    /// Ctrl+C 会发给终端里的每一个进程。该处理它的是主程序（取消任务、等库写完），本程序接着等，
    /// 不然提示符会提前回来。关窗口、注销照默认处理。
    ///
    /// 不用 `SetConsoleCtrlHandler(None, 1)`：那个「忽略」状态会被子进程继承，主程序也会收不到 Ctrl+C。
    unsafe extern "system" fn ignore_interrupt(event: u32) -> BOOL {
        i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT))
    }

    // SAFETY: 处理函数不碰任何共享状态，在别的线程上随时被调都没问题。
    unsafe { SetConsoleCtrlHandler(Some(ignore_interrupt), 1) };
    match std::process::Command::new(app).args(args).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => e,
    }
}
