//! 打开媒体文件的统一入口，给 FFmpeg 与 `image` crate 用。
//!
//! 安卓的 `content://` 经 `ContentIoProvider.open_fd` 拿到系统开好的 fd，以 `/proc/self/fd/N` 在各处传递。按这个路径再开一次，
//! 内核会重新检查文件权限：应用自己存的媒体能开，从文件夹、别的应用选来的只有那个 fd 能读，重开报 `EACCES`。所以媒体文件一律
//! 经这里打开，不要自己 `File::open` / `AVFormatContextInput::open`。

use rsmpeg::avformat::AVFormatContextInput;
use std::ffi::CString;
use std::fs::File;
use std::io;
use std::path::Path;

/// 打开文件来读。重开 `/proc/self/fd/N` 被拒时改用那个 fd 本身（复制一份，从头读）。
///
/// 能重开就重开：复制出来的 fd 与原来的共用读写位置，同一个 fd 不能同时给两处读。
pub fn open_file(path: &Path) -> io::Result<File> {
    let opened = File::open(path);
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let (Err(error), Some(fd)) = (&opened, inherited_fd(path)) {
        if error.kind() == io::ErrorKind::PermissionDenied {
            use std::io::Seek;
            use std::os::fd::BorrowedFd;

            // 调用方在用完之前一直持有这个 fd（`OwnedFd`）
            let mut file = File::from(unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?);
            file.rewind()?;
            return Ok(file);
        }
    }
    opened
}

/// 用 FFmpeg 打开媒体文件。
pub fn open_input(path: &Path) -> Result<AVFormatContextInput, String> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if inherited_fd(path).is_some() {
        use rsmpeg::avutil::AVDictionary;
        use std::os::fd::AsRawFd;

        // `fd:` 协议自己复制一份 fd，`file` 打开完就可以关
        let file = open_file(path).map_err(|e| e.to_string())?;
        let mut options = Some(AVDictionary::new_int(c"fd", file.as_raw_fd().into(), 0));
        return AVFormatContextInput::builder()
            .url(c"fd:")
            .options(&mut options)
            .open()
            .map_err(|e| format!("{e:?}"));
    }
    let url =
        CString::new(path.to_string_lossy().as_ref()).map_err(|e| format!("路径含 NUL: {e}"))?;
    AVFormatContextInput::open(&url).map_err(|e| format!("{e:?}"))
}

/// `/proc/self/fd/N` 里的 N。
#[cfg(any(target_os = "linux", target_os = "android"))]
fn inherited_fd(path: &Path) -> Option<std::os::fd::RawFd> {
    let fd = path
        .strip_prefix("/proc/self/fd")
        .ok()?
        .to_str()?
        .parse()
        .ok()?;
    (fd >= 0).then_some(fd)
}
