use serde::de::DeserializeOwned;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

use crate::models::{
    ComputeHashArgs, ComputeHashResponse, CopyExtractedImagesToPicturesArgs,
    CopyExtractedImagesToPicturesResponse, CopyImageToPicturesArgs, CopyImageToPicturesResponse,
    DeleteMediaUrisArgs, DeleteMediaUrisResponse, GetContentSizeArgs, GetContentSizeResponse,
    GetDisplayNameArgs, GetDisplayNameResponse, GetHttpServerBaseResponse, GetImageDimensionsArgs,
    GetImageDimensionsResponse, GetImageThumbnailArgs, GetMimeTypeArgs, GetMimeTypeResponse,
    GetVideoDimensionsArgs, GetVideoDimensionsResponse, IsDirectoryArgs, IsDirectoryResponse,
    ListContentChildrenArgs, ListContentChildrenResponse, OpenFdArgs, OpenFdResponse,
    ReadContentHeadsArgs, ReadContentHeadsResponse, ReadFileBytesArgs, ReadFileBytesResponse,
    TakePersistablePermissionArgs,
};

// initializes the Kotlin or Swift plugin classes
pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Picker<R>> {
    let handle = api.register_android_plugin("app.kabegame.plugin", "PickerPlugin")?;
    Ok(Picker(handle))
}

/// Access to the picker APIs.
pub struct Picker<R: Runtime>(pub(crate) PluginHandle<R>);

impl<R: Runtime> Picker<R> {
    pub async fn get_http_server_base(
        &self,
        plugin_file_upstream_port: u16,
    ) -> crate::Result<GetHttpServerBaseResponse> {
        let result: GetHttpServerBaseResponse = self
            .0
            .run_mobile_plugin_async(
                "getHttpServerBase",
                crate::models::GetHttpServerBaseArgs {
                    plugin_file_upstream_port,
                },
            )
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn is_directory(&self, uri: String) -> crate::Result<IsDirectoryResponse> {
        let result: IsDirectoryResponse = self
            .0
            .run_mobile_plugin_async("isDirectory", IsDirectoryArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn get_mime_type(&self, uri: String) -> crate::Result<GetMimeTypeResponse> {
        let result: GetMimeTypeResponse = self
            .0
            .run_mobile_plugin_async("getMimeType", GetMimeTypeArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn get_image_dimensions(
        &self,
        uri: String,
    ) -> crate::Result<GetImageDimensionsResponse> {
        let result: GetImageDimensionsResponse = self
            .0
            .run_mobile_plugin_async("getImageDimensions", GetImageDimensionsArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn get_video_dimensions(
        &self,
        uri: String,
    ) -> crate::Result<GetVideoDimensionsResponse> {
        let result: GetVideoDimensionsResponse = self
            .0
            .run_mobile_plugin_async("getVideoDimensions", GetVideoDimensionsArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn get_content_size(&self, uri: String) -> crate::Result<GetContentSizeResponse> {
        let result: GetContentSizeResponse = self
            .0
            .run_mobile_plugin_async("getContentSize", GetContentSizeArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    /// 打开 `content://` URI，返回 detach 的原始 fd（供 FFmpeg 经 `/proc/self/fd/N` 读取）。
    pub async fn open_fd(&self, uri: String) -> crate::Result<OpenFdResponse> {
        let result: OpenFdResponse = self
            .0
            .run_mobile_plugin_async("openFd", OpenFdArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn list_content_children(
        &self,
        uri: String,
    ) -> crate::Result<ListContentChildrenResponse> {
        let result: ListContentChildrenResponse = self
            .0
            .run_mobile_plugin_async("listContentChildren", ListContentChildrenArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn read_file_bytes(&self, uri: String) -> crate::Result<ReadFileBytesResponse> {
        let result: ReadFileBytesResponse = self
            .0
            .run_mobile_plugin_async("readFileBytes", ReadFileBytesArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn take_persistable_permission(&self, uri: String) -> crate::Result<()> {
        self.0
            .run_mobile_plugin_async::<()>(
                "takePersistablePermission",
                TakePersistablePermissionArgs { uri },
            )
            .await
            .map_err(crate::Error::from)?;
        Ok(())
    }

    pub async fn get_display_name(&self, uri: String) -> crate::Result<GetDisplayNameResponse> {
        let result: GetDisplayNameResponse = self
            .0
            .run_mobile_plugin_async("getDisplayName", GetDisplayNameArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn copy_image_to_pictures(
        &self,
        source_path: String,
        mime_type: String,
        display_name: String,
    ) -> crate::Result<CopyImageToPicturesResponse> {
        let result: CopyImageToPicturesResponse = self
            .0
            .run_mobile_plugin_async(
                "copyImageToPictures",
                CopyImageToPicturesArgs {
                    source_path,
                    mime_type,
                    display_name,
                },
            )
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    /// 逐个打开一批 `content://`，读开头最多 `length` 字节（0 = 只看能不能打开）。
    pub async fn read_content_heads(
        &self,
        uris: Vec<String>,
        length: usize,
    ) -> crate::Result<ReadContentHeadsResponse> {
        let result: ReadContentHeadsResponse = self
            .0
            .run_mobile_plugin_async("readContentHeads", ReadContentHeadsArgs { uris, length })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn delete_media_uris(
        &self,
        uris: Vec<String>,
    ) -> crate::Result<DeleteMediaUrisResponse> {
        let result: DeleteMediaUrisResponse = self
            .0
            .run_mobile_plugin_async("deleteMediaUris", DeleteMediaUrisArgs { uris })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn compute_hash(&self, uri: String) -> crate::Result<ComputeHashResponse> {
        let result: ComputeHashResponse = self
            .0
            .run_mobile_plugin_async("computeHash", ComputeHashArgs { uri })
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    pub async fn get_image_thumbnail(&self, uri: String, output_path: String) -> crate::Result<()> {
        self.0
            .run_mobile_plugin_async::<()>(
                "getImageThumbnail",
                GetImageThumbnailArgs { uri, output_path },
            )
            .await
            .map_err(crate::Error::from)?;
        Ok(())
    }

    pub async fn copy_extracted_images_to_pictures(
        &self,
        source_dir: String,
    ) -> crate::Result<CopyExtractedImagesToPicturesResponse> {
        let result: CopyExtractedImagesToPicturesResponse = self
            .0
            .run_mobile_plugin_async(
                "copyExtractedImagesToPictures",
                CopyExtractedImagesToPicturesArgs { source_dir },
            )
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }
}
