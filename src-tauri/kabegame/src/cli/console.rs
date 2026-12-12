//! Windows 发布版的终端。release 主程序是图形程序（`main.rs` 的 `windows_subsystem`），启动时没有终端。

use std::fs::OpenOptions;
use std::os::windows::io::IntoRawHandle;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
use windows_sys::Win32::System::Console::{
    AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_HANDLE,
    STD_OUTPUT_HANDLE,
};

/// 接上启动本进程的那个终端，不接上就没有输出，也收不到 Ctrl+C。
/// 不是从终端启动的（资源管理器、计划任务）没有终端可接，什么都不做。
pub fn attach_parent() {
    // 接上终端会把标准句柄都换成终端的，重定向到文件、管道的也不例外，所以先记下来。
    // 不管 stdin：没有命令读它。
    let streams = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| (id, usable_handle(id)));

    // SAFETY: 参数只是一个进程号常量，不涉及内存。
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        return;
    }

    for (id, original) in streams {
        if let Some(handle) = original.or_else(open_console) {
            // SAFETY: 句柄来自本进程且有效，之后没有人关它，进程退出前一直能用。
            unsafe { SetStdHandle(id, handle) };
        }
    }
}

/// 标准流现在的句柄，没有接到任何东西时为 `None`。
/// 图形程序的句柄里可能是个无意义的数，所以按文件类型判断，不只看是不是空。
fn usable_handle(id: STD_HANDLE) -> Option<HANDLE> {
    // SAFETY: 两个函数都只收数值，句柄无效时 `GetFileType` 返回 `FILE_TYPE_UNKNOWN`。
    unsafe {
        let handle = GetStdHandle(id);
        (GetFileType(handle) != FILE_TYPE_UNKNOWN).then_some(handle)
    }
}

/// 终端的输出。读写都要：查终端的模式和宽度（进度条、颜色）要读权限。
fn open_console() -> Option<HANDLE> {
    let console = OpenOptions::new()
        .read(true)
        .write(true)
        .open("CONOUT$")
        .ok()?;
    Some(console.into_raw_handle() as HANDLE)
}
