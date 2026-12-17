//! Android content:// URI IO 抽象，由 kabegame 通过 PickerPlugin 实现并注册。

#[cfg(target_os = "android")]
use std::sync::OnceLock;

/// Android content:// 下的子项（来自 listContentChildren）。
#[derive(Debug, Clone)]
pub struct ContentEntry {
    pub uri: String,
    pub name: String,
    pub is_directory: bool,
}

/// Android 复制到系统图库后的结果项。
#[derive(Debug, Clone)]
pub struct CopiedImageEntry {
    pub content_uri: String,
    pub display_name: String,
}

/// Android content:// IO 操作抽象。由 kabegame 用 PluginHandle 实现并注册。异步 trait，避免在调度器 runtime 上 block_on 导致死锁。
#[cfg(target_os = "android")]
#[async_trait::async_trait]
pub trait ContentIoProvider: Send + Sync {
    async fn is_directory(&self, uri: &str) -> Result<bool, String>;
    async fn get_mime_type(&self, uri: &str) -> Result<Option<String>, String>;
    async fn list_children(&self, uri: &str) -> Result<Vec<ContentEntry>, String>;
    async fn read_file_bytes(&self, uri: &str) -> Result<Vec<u8>, String>;
    /// 逐个打开一批 content:// URI，读开头最多 `length` 字节，与 `uris` 同序；打不开或读不出的
    /// （已删除、没有权限等）为 `None`，`length` 为 0 时只看能不能打开。查询本身失败返回 `Err`，不代表文件没了。
    async fn read_heads(
        &self,
        uris: &[String],
        length: usize,
    ) -> Result<Vec<Option<Vec<u8>>>, String>;
    /// 打开 content:// URI 返回 detach 的原始 fd。调用方拥有该 fd 并负责关闭；
    /// 用于让进程内 FFmpeg 经 `/proc/self/fd/N` 读取视频（取代慢速 Kotlin 编码）。
    async fn open_fd(&self, uri: &str) -> Result<i32, String>;
    async fn take_persistable_permission(&self, uri: &str) -> Result<(), String>;
    async fn get_image_dimensions(&self, uri: &str) -> Result<(u32, u32), String>;
    async fn get_video_dimensions(&self, uri: &str) -> Result<(u32, u32), String>;
    /// content:// 文档的字节大小（通过 ContentResolver / OpenableColumns 等解析）。
    async fn get_content_size(&self, uri: &str) -> Result<u64, String>;
    async fn get_display_name(&self, uri: &str) -> Result<String, String>;
    /// 用 SHA-256 计算 content URI 指向文件的哈希，由 Kotlin 端通过 ContentResolver 流式读取。
    async fn compute_hash(&self, uri: &str) -> Result<String, String>;
    /// 获取系统已计算好的图片缩略图，写入 output_path（JPEG）。
    async fn get_image_thumbnail(&self, uri: &str, output_path: &str) -> Result<(), String>;
    async fn copy_image_to_pictures(
        &self,
        source_path: &str,
        mime_type: &str,
        display_name: &str,
    ) -> Result<String, String>;
    /// 删除一批 MediaStore URI，返回 `(deleted, skipped)`。
    async fn delete_media_uris(&self, uris: &[String]) -> Result<(usize, usize), String>;
    async fn copy_extracted_images_to_pictures(
        &self,
        source_dir: &str,
    ) -> Result<Vec<CopiedImageEntry>, String>;
}

#[cfg(target_os = "android")]
static CONTENT_IO_PROVIDER: OnceLock<Box<dyn ContentIoProvider>> = OnceLock::new();

/// 注册 ContentIoProvider（仅 Android，由 kabegame 在 setup 时调用）。
#[cfg(target_os = "android")]
pub fn set_content_io_provider(provider: Box<dyn ContentIoProvider>) {
    let _ = CONTENT_IO_PROVIDER.set(provider);
}

/// 获取已注册的 ContentIoProvider。
#[cfg(target_os = "android")]
pub fn get_content_io_provider() -> &'static dyn ContentIoProvider {
    CONTENT_IO_PROVIDER.get().map(|b| b.as_ref()).unwrap()
}
