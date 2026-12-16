# 下载器流程与任务计数

本文档描述下载队列、scheme downloader、DownloadSink 溢写、worker 后处理、失败重试与任务图片计数事件的流程。

---

## 1. 总览

```
任务/脚本发起 download_image
    -> 写入 metadata 表，DownloadRequest 只携带 metadata_id 与 display_name
    -> DownloadQueue::download 等待下载池容量并入队
    -> download_worker_loop 取 job，发送 Preparing -> Downloading
    -> URL 前置去重：命中已有图片时跳过读取，只补画册/计数/事件
    -> download_with_retry 按 URL scheme 读取，写入 DownloadSink（内存 ≤5 MiB，超阈溢写到临时文件）
    -> 后处理：postprocess_downloaded_image 统一入口，按 PostprocessSource 处理 Bytes/Path
    -> 成功、失败、取消或去重终态后，等待 downloadIntervalMs 并释放下载池槽位
```

下载阶段通过 `DownloadSink` 管理内存/磁盘缓冲，下载结果为 `DownloadOutcome`（`Bytes` 或 `Path`）。后处理由统一的 `postprocess_downloaded_image` 函数完成，根据 `PostprocessSource` 枚举（`Bytes` 或 `Path`）自适应处理路径。桌面 WebView/CEF 下载同样先生成 `DownloadRequest` 入队并占用 worker；worker 按 `surf_record_id` 或任务插件 backend 分派到所属 CEF WebView。Android 本地 `content://` 导入不走网络读取，直接走 content URI 入库。

JS 爬虫与畅游窗口对 `data:`、普通 `blob:` 和 MSE `blob:` 使用通用 VFS 原语：页面 JS 读取/捕获字节，在当前任务或畅游会话的 `PluginVfs` 中分块落盘；MSE 多 SourceBuffer 再显式调用 `crawl_ffmpeg_mux` 做 stream-copy 合流。crawler 把最终虚拟路径交给 `crawl_download_image`，由 `task-vfs://` scheme 流式读入下载管线；surf 则调用 `surf_import_media`，以 `PostprocessSource::Path` 直通后处理。浏览器侧写盘进度仍通过 toast 展示，不再存在专用媒体上传会话或 base64 IPC。

分块落盘的 raw 二进制 IPC 统一走标准 invoke：`crawl_fs_fwrite` / `crawl_fs_write_file` 等 raw body 命令以 `invoke(cmd, Uint8Array, { headers })` 发出，CEF 桌面三平台（包括 Windows）由 `fetch(ipc://localhost/<cmd>)` 主通道携带二进制 body（`InvokeBody::Raw`），`ipc` scheme 带 `CSP_BYPASSING`，第三方页面的严格 CSP 也拦不住；请求与响应在 DevTools Network 面板可见。fetch 失败时上游回退的 postMessage 只能传 JSON，会让二进制退化成数字数组。见 `src-tauri/tauri-runtime-kbcef/src/ipc.rs`。

---

## 2. 代码位置

| 文件 | 责任 |
|------|------|
| `src-tauri/kabegame-core/src/crawler/downloader/mod.rs` | downloader 模块门面；scheme downloader trait/注册表；`download_with_retry`；下载间隔 helper；统一 `postprocess_downloaded_image`；`DownloadSink` / `DownloadOutcome` / `PostprocessSource` 定义；最终目标路径与 Android Pictures copy / content URI 入库 |
| `src-tauri/kabegame-core/src/crawler/downloader/queue.rs` | `DownloadQueue`、下载池、统一 active download 状态机、CEF worker 分派与完成 oneshot、worker loop、URL 前置去重、失败记录 upsert、任务图片计数快照 |
| `src-tauri/kabegame-core/src/crawler/downloader/http.rs` | HTTP/HTTPS scheme downloader；响应流读取写入 `DownloadSink`、Range 续传、进度快照、请求头处理 |
| `src-tauri/kabegame-core/src/crawler/downloader/task_vfs.rs` | `task-vfs://` scheme downloader；校验当前任务 handle 后从 `PluginVfs` 分块读取并写入 `DownloadSink`；`resolve_relocate_source` 为 `relocate` 下载把 VFS 路径解析成宿主路径 |
| `src-tauri/kabegame-core/src/crawler/downloader/content.rs` | Android-only `content://` scheme downloader；从 ContentResolver 读取 bytes 写入 `DownloadSink` |
| `src-tauri/kabegame-core/src/crawler/downloader/compress.rs` | 图片缩略图、视频缩略图（桌面首帧 / Android GIF）、缩略图尺寸策略 |
| `src-tauri/kabegame-core/src/crawler/downloader/util.rs` | 安全文件名、唯一下载路径、hash、MIME/文件名辅助；整目录搬运 `move_dir_unique` / `copy_dir_unique` |
| `src-tauri/kabegame-core/src/crawler/wpe_import.rs`、`src-tauri/kabegame-core/src/wpe/dir_hash.rs` | 后处理目录分支的实际入库函数 `ingest_wpe_dir`（`wpe` feature）；目录哈希 |
| `src-tauri/kabegame-core/src/storage/source_purge.rs`、`safe_delete.rs` | 图库源文件清除唯一入口；桌面回收站护栏、分块与逐条降级；Android MediaStore / 普通路径分流 |
| `src-tauri/kabegame-core/src/storage/hidden_cleanup.rs` | 隐藏画册分批清理服务、运行状态快照、取消与完成事件 |
| `src-tauri/kabegame-core/src/plugin/vfs.rs`、`src-tauri/kabegame-core/src/plugin/ffmpeg.rs` | 任务/会话虚拟路径安全边界；虚拟路径上的显式媒体合流与探测 |
| `src-tauri/kabegame/src/webview_js/media_capture.js`、`src-tauri/kabegame/src/webview_js/media_download.js` | 捕获 Blob/MSE；以 Raw IPC 分块写入会话 VFS、显式合流并提交 |
| `src-tauri/kabegame/src/startup.rs`、`src-tauri/kabegame/src/commands/surf.rs`、`src-tauri/kabegame/src/commands/crawler.rs`、`src-tauri/kabegame/src/commands/surf_session.rs` | 桌面 WebView/CEF 下载投递与回传；fs/ffmpeg 命令按窗口 label 选择 VFS；surf 会话 VFS 与 Path 直通导入 |
| `src-tauri/kabegame/src/commands/page_fs.rs`、`src-tauri/kabegame/src/commands/surf_receive.rs` | 全平台的 `crawl_fs_*` / `crawl_ffmpeg_*` 与畅游下载入队（含安卓 Cookie / UA / Referer 补头、raw body JSON 兼容） |
| `src-tauri/kabegame/src/commands/surf_collect.rs`、`src-tauri/kabegame/src/webview_js/{page_snapshot,surf_collect,surf_download_name}.js`、`src-tauri/kabegame-core/src/plugin/webpage/page_discover.js`、`apps/kabegame/src/surf-navbar.ts` | 畅游一键下载：Rust 权威的 run 状态机、Channel 通信、页面媒体发现（builtin `webpage` 载荷）与 HTML+CSS 快照 |
| `src-tauri/kabegame-core/src/storage/page_snapshot.rs` | 冻结网页快照 metadata 的统一规则：`kind`、32MB 上限、搜索索引只含标题与来源 URL 两个片段 |
| `src-tauri/kabegame-core/src/crawler/task_scheduler/mod.rs`、`src-tauri/kabegame-core/src/crawler/task_scheduler/task.rs` | crawl task 调度；运行中 `Task` 注册表；任务级 header/display_name/metadata 快照回放；失败图片重试入口 |
| `src-tauri/kabegame/src/commands/task.rs` | 失败项重试、取消重试、删除失败项等命令入口 |
| `apps/kabegame/src/stores/failedImages.ts` | 前端失败图片事件增量同步 |
| `apps/kabegame/src/views/TaskDetail.vue`、`apps/kabegame/src/components/FailedImagesDialog.vue`、`apps/kabegame/src/components/common/FailedImagesHeaderButton.vue` | 任务详情、Header 失败图片入口与失败图片弹窗展示 |

额外涉及：
| `src-tauri/kabegame-core/src/app_paths.rs` | `downloads_temp_dir()` 提供溢写临时目录；`temp_dir` 提供通用临时目录；启动时临时文件清理逻辑 |

---

## 3. Scheme Downloader

### 下载器选择

`download_with_retry` 解析 URL 后从静态 registry 选择 downloader：

- 桌面：`http` / `https`
- Android：`content` / `http` / `https`

### DownloadSink：内存溢写磁盘

下载不再简单返回 `Vec<u8>`。`download_with_retry` 内部创建 `DownloadSink`：

- **阈值**：5 MiB（`DOWNLOAD_SINK_MEMORY_THRESHOLD`）。
- 接收到的 chunk 先写入内存缓冲区。
- 当内存缓冲超过 5 MiB 时，自动将已缓冲数据写入临时文件（`downloads_temp_dir()` 下以 `download_id` 命名的文件），后续 chunk 直接追加到临时文件。
- 下载完成后，`DownloadSink` 产出 `DownloadOutcome`：
  - `DownloadOutcome::Bytes(Vec<u8>)` — 数据未超过阈值，全部在内存。
  - `DownloadOutcome::Path(PathBuf)` — 数据已溢写到临时文件。

Scheme downloader trait 签名也有所调整：`download` 方法不再接收 `&mut Vec<u8>`，而是接收 `&mut DownloadSink`。这样：

- HTTP/HTTPS downloader 流式写入 sink，读流中断时利用 sink 中已缓冲的字节数（`sink.received()`）发送 `Range` 续传请求。
- `content://` downloader 一次性读取全部 bytes 写入 sink；失败按 fatal 返回，不做 HTTP 式重试。

重试时 `DownloadSink` 的状态得以保留：若前次尝试已将部分数据溢写到磁盘，`received` 计数仍准确，允许 HTTP downloader 从断点续传。

### 错误分类：Fatal / Retriable / Resumable

`DownloadAttemptError` 提供三种错误构建方式，对应三类重试策略：

| 种类 | 方法 | 语义 | 示例 |
|------|------|------|------|
| **Fatal** | `fatal(msg)` | 不可重试，直接向上传播为最终失败 | 过多重定向、任务取消、不支持的 MIME |
| **Retriable** | `retryable_request(msg)` / `retryable_status(status)` | 从头重试（清空 sink，重新请求） | 连接被拒、503/429、DNS 解析失败 |
| **Resumable** | `retryable_read_body(msg)` | 续传重试（保留 sink 已有数据，Range 从 received 继续） | 流读取超时、连接中断、body error |

重试循环逻辑：

1. Fatal 错误立即返回。
2. Retriable 错误：清空 sink，退避后重新发起请求（最多 `networkRetryCount + 1` 次）。
3. Resumable 错误：保留 sink 内容，退避后以 `Range: bytes={received}-` 续传；若服务端不支持 Range（返回 200 而非 206），则回退为 Retriable 从头重试。

### DownloadOutcome 与后处理衔接

`download_with_retry` 成功后返回 `DownloadOutcome`。worker 随后调用统一的 `postprocess_downloaded_image`，传入 `PostprocessSource`：

```rust
pub enum PostprocessSource<'a> {
    Bytes(&'a [u8]),
    Path(&'a Path),
}
```

- `DownloadOutcome::Bytes` → `PostprocessSource::Bytes`
- `DownloadOutcome::Path` → `PostprocessSource::Path`

后处理内部根据 source 类型决定如何计算 hash、推断 MIME 和落盘：
- `Bytes` 路径：直接从内存计算 hash/MIME，未去重时原子占坑目标文件并经占坑句柄写入（见 §6「目标文件占坑与占用标记」）。
- `Path` 路径：从临时文件读取计算 hash/MIME，未去重时占坑目标名并把临时文件搬过去（Unix 同设备硬链接零拷贝，Windows / 跨设备复制进占坑句柄；Android 上复制到 MediaStore），完成后删除临时文件。
- `Path` 且 `path` 是**目录**：按 Wallpaper Engine 壁纸目录处理，一个目录写成一行 `x-wpe/*`，不走文件流程（见 §6「目录来源：Wallpaper Engine 壁纸目录」）。

---

## 4. 队列与并发

`DownloadQueue::download` 做三件事：

- 若任务已取消，直接返回 `Task canceled`。
- 若这是失败图片重试且相同 `failed_image_id` 已在 active downloads 中，跳过重复入队。
- 等待下载池容量。全局容量由 `Settings::get_max_concurrent_downloads()` 动态决定；任务可另设
  `max_concurrent_downloads`，实际容量为两者较小值。满载时等待 `capacity_notify`，被取消时退出等待。

worker 数量由 `start_download_workers` 与设置缩容逻辑维护。worker loop 同时监听：

- `job_notify`：取下一个 `DownloadRequest`
- `exit_notify`：当当前 worker 数量大于设置并发时退出

每个 job 进入 active downloads 后按状态机发送：

`Preparing -> Downloading -> Processing -> Completed/Failed/Canceled`

终态后调用 `wait_then_finish_download`：先按 `downloadIntervalMs` 等待，再 `in_flight--`、发送 `download-removed`、唤醒等待容量的入队者。

`active_downloads` 是所有进行中下载的唯一列表。WebView/CEF HTTP(S) job 与 reqwest job 都由 worker 从 pending 队列取出；pop 时持 pending 锁同步 push active，任务排空按“先 pending、后 active”的顺序计数时不会漏掉迁移中的 job。因为 WebView `on_download` 回调是同步闭包，`active_downloads` 使用 `std::sync::Mutex`。CEF 路径通过条目内的 oneshot 协调：

- worker 挂 `native_completion` tx 后反调 app 的 `start_native_download`。
- 注册下载的 `Requested` 按窗口身份 + URL 原子认领 `Preparing` 条目，设置 `native-<id>.part` 并切到 `Downloading`；未认领的页面自发下载不使用这套 waiter，改走窗口 VFS 与页面事件出口（见“页面自发原生下载”）。
- `Finished` 从 `.part` 文件名解析 id，取 tx 发送 `(path, success)`；worker 收到后统一执行 `Processing`、后处理和终态。
- crawler/surf 窗口销毁会 take 并丢弃对应 tx，使等待中的 worker 立即以窗口销毁错误收尾。

全局容量门控统计全部 active 条目，因此 CEF 与 reqwest 下载共享 `maxConcurrentDownloads`。任务级门控统计该任务的 pending + active；判断与 `push_front` 在同一把 pending 锁内完成，并按 pending → active 的固定顺序取锁，避免插件以 `Promise.all` 并发提交时超发，也不会漏算 worker 正在迁移的 job。阻塞入队每轮都重读任务上限；运行中调大后通过 `capacity_notify` 立即唤醒，调小不打断已在途下载，只阻止新 job 入队直到数量降到上限以下。失败重试沿用非阻塞入队，不受任务级闸门约束。

任务取消以 `Task.cancel: CancellationToken` 为权威；`TaskScheduler::cancel_task` 先打 token，再调用 `DownloadQueue::cancel_task_downloads`，最后用 `Err(TaskError::Canceled)` 完成 WebView completion。worker 在持 pending 锁迁移前检查 token，加入 active 后再复查一次；CEF worker 额外 select 任务 token 与完成 rx。任务 worker收到 `TaskError::Canceled` 时统一把 DB error 写为 `"Task canceled"`；`TaskError::Other` 在 token 已取消时仍按取消终态保留原始错误文案。

---

## 5. 去重流程

去重受 `Settings::get_auto_deduplicate()` 控制。

### URL 前置去重

worker 在读取 bytes 前先查 `Storage::find_image_by_url(job.url)`。命中时：

- 记录 `taskLogDedupByUrl`
- 如果指定了输出画册，把已存在图片加入该画册；只有成员实际插入时才发送按单画册拆分的
  `album-images-added` / `album-images-deleted` / `album-images-change`
- `dedupUpdateMetadata` 开启且本次带 metadata 时，按下载来源改挂新 metadata：插件下载同时把 `plugin_id` 改为当前插件；畅游下载只更新无 `plugin_id` 的畅游旧图，不覆盖插件来源。本次带非空 `post_url` 时一并覆盖帖子地址（未带则保留旧值）。改挂后 GC 无引用旧行，发单图 `image-changed { patch: { id, metadataId, pluginId?, postUrl? } }`；`task_id` / `surf_record_id` 均不变
- `dedupUpdateMetadata` 开启且本次带插件标签（`DownloadRequest.labels`）时，给已有图片补挂标签（见 §6「插件标签」）
- 增加 `tasks.dedup_count` 并通过 `tasks-change` / `TaskChanged` 发送新的 `dedupCount`
- 发送 Completed，清理对应失败记录，跳过下载读取

### Hash 后置去重

未被 URL 去重命中时，worker 下载完成获得 `DownloadOutcome`，调用统一后处理 `postprocess_downloaded_image`，内部先推断 MIME 并计算 hash，再查 `Storage::find_image_by_hash`。命中时：

- 记录 `taskLogDedupByHash`
- 按需加入输出画册
- `dedupUpdateMetadata` 开启且本次带 metadata 时，按下载来源改挂新 metadata：插件下载同时把 `plugin_id` 改为当前插件；畅游下载只更新无 `plugin_id` 的畅游旧图，不覆盖插件来源。本次带非空 `post_url` 时一并覆盖帖子地址（未带则保留旧值）。改挂后 GC 无引用旧行，发单图 `image-changed { patch: { id, metadataId, pluginId?, postUrl? } }`；`task_id` / `surf_record_id` 均不变
- `dedupUpdateMetadata` 开启时同样给已有图片补挂插件标签
- 后处理最终分支收到 `imported = false` 后增加 `tasks.dedup_count`
- 发送 Completed，清理对应失败记录

Hash 去重现在覆盖 Android `content://`，不再由 content 分支绕过。

**命中的已有行是 WPE 行（`x-wpe/*`）时不改挂 metadata**（URL 前置去重与 Hash 后置去重都是 `rebind_deduped_metadata`，
开头按类型直接返回）：WPE 行的 metadata 是 `project.json` 原文、`plugin_id` 恒为 `wpe-import`，属性面板、垫片和详情模板
都依赖它。v051 之前 WPE 视频行的 `hash` 是入口视频的文件哈希，普通下载可能按哈希命中它；现在只补画册、标签与去重计数。

---

## 6. 入库与落盘

### 统一后处理入口

下载池 worker 调用统一的 `postprocess_downloaded_image`，不区分 `_bytes` / `_path` 变体。该函数接收 `PostprocessSource`，内部按 source 分发：

1. 推断格式键（`Bytes` 用 `mime_type_from_bytes`；`Path` 用 `mime_type_from_path`）。
2. 计算 hash（同 source 分发）。
3. 查 `Storage::find_image_by_hash` 做 hash 去重。
4. 未命中去重时，根据格式键计算最终目标路径/文件名，落盘（或映射回标准 MIME 后执行 Android MediaStore copy）。
5. 生成缩略图/预览与兼容副本；随后**尽力算色盘**：`media::palette::compute_for_row(格式键, local_path, thumbnail_path, compatible_path, None)`
   在阻塞线程里按类型取来源（图片读刚生成的缩略图，GIF 读原文件抽帧，视频从原视频均匀抽 8 帧、解不了退到预览），
   算不出来（文件读不了、解码失败、全透明）就是 `None`，不阻断入库。结果以 JSON 文本放进 `ImageInfo.palette`，再写入
   `images` 表：`Storage::add_image` 在同一个事务里写图片行、`palette` 列与它对全部色桶的距离行，所以 `images-added`
   发出时行里带着色盘、按颜色排序的视图也已经能查到这张图。色盘之后不再重算。这一步必须排在缩略图与兼容副本
   都定下之后；新增入库入口同样要算（见 [COLOR_PALETTE.md](../gallery/COLOR_PALETTE.md)）。
6. `add_image` 成功后 best-effort 计算**原生元数据**（JPEG EXIF / PNG chunk，`media::native_metadata`）：仅对 `image/jpg`、`image/png`，逐张解析（优先内存 `bytes`，桌面 `Path` 读文件；Android 无 bytes 的 content:// 溢写场景跳过，留给 `get_image_native_metadata` 查看时懒计算），经 `replace_image_native_metadata(image_id, parser_version, json)` 存为一图一行，不按 hash 共享。任何失败仅 log，不阻断入库；将挂上的 id 写回新图 `ImageInfo.imageMetadataId` 后发 `images-added { images }`，不另发挂载事件。查看与整理先读解析器版本，版本不符才解析并替换为新行，通过逐图字段补丁（`imageMetadataId`）按图片数量分流为 `image-changed` / `images-change`，更新缓存和搜索成员。换版本或删图时直接删除本图旧行；历史共享行仍有其它图片引用时，忽略外键拒绝、留给最后一张图替换或删除时清理，不做历史数据迁移。注意 `image_metadata` 表指原生元数据（v024 起），插件业务元数据表已改名 `metadata`。

### 图片事件（过滤走查 Phase A）

- 新图与本地导入发 `images-added { seq, images: ImageInfo[] }`；删除统一发 `images-deleted { seq, imageIds }`。
- 字段变化按 id 合并为 `{ id, ...camelCase字段绝对值 }`：一张发 `image-changed { seq, patch }`，多张发
  `images-change { seq, patches }`，空字段不发；不再成对发粗失效事件，不带 reason 或归属 id 列表。
- 隐藏与取消隐藏仅发隐藏画册的 `album-images-added` / `album-images-deleted`（不带其它画册与图片行，删图带 imagesDeleted）；前端从隐藏画册直接成员推导 `isHidden`。
  删除任务仅发任务删除事件。整理与 metadata 迁移本阶段只更换发送函数，不调整循环。
- 前端本阶段保留宽刷新；任务与畅游视图的新增依据行归属，删除与字段变化仍刷新。
  事件完整协议见 [图库分页与事件](../gallery/GALLERY_PAGINATION_AND_IMAGE_LOAD.md)。

### 插件标签

插件在 `downloadImage` 的 `labels` 里声明标签（V8 经 `parse_download_opts`，WebView 经 `crawl_download_image`，两处都调用 `storage::labels::validate_label_values`）。入口**只校验、不建画册**——下载可能失败；校验后的 `Vec<LabelSpec>` 随 `DownloadRequest` / `ActiveDownloadInfo` 搬运，失败时序列化进 `task_failed_images.labels`，重试时还原。

入库成功那一刻（`postprocess_downloaded_image` 新图分支）才调用 `apply_download_labels` → `Storage::apply_labels_to_images`：沿 `category` 逐级按 key 找或建 `label_dir`，末端找或建 `label`，只在叶子上挂图，随后批量发一条 `albums-added { seq, albums }`（本次新建的画册），并为每个实际新增成员的标签叶子分别发送 `album-images-added`。某项撞到相反类型时只跳过该标签并写任务 warn，同批其它标签继续；去重命中（URL / hash 两处）仅在 `dedupUpdateMetadata` 开启时补挂。挂标签是附加信息，不影响图片入库结果。标签画册的数据模型见 [../gallery/LABEL_ALBUMS.md](../gallery/LABEL_ALBUMS.md)。

`images.plugin_id` 仅表示爬虫插件来源，可为空；畅游来源图片不再把 host 写入 `plugin_id`，而是写入 `surf_record_id`，详情页再通过 Surf 记录解析 host。普通爬虫任务仍写入 `plugin_id`。

### 桌面

桌面后处理（`PostprocessSource::Bytes` 或 `Path`）：

- 从 source 推断格式键，并在函数内计算最终文件名和扩展名
- 桌面端若脚本指定了展示名（`custom_display_name`），`Bytes` 与 `Path { relocate_to: Some }` 都按 `custom_display_name + inferred_ext` 生成最终文件名
- `images.type` 写入格式键，落盘采用该格式的规范后缀；桌面本地导入选择复制到目标目录时，也会在复制前按文件头 infer 并用规范后缀起名
- 未重复时原子占坑最终文件并写入（见下一小节）
- 生成缩略图或视频预览
- 写入 `images`，其中 `local_path` 是磁盘路径，`thumbnail_path` 是缩略图路径或回退本地路径
- 按需写入目标画册并广播事件；新建文件若落在某个文件夹画册的 `sync_folder` 里，再补挂进该画册

### 目标文件占坑与占用标记

`images.local_path` 有唯一索引，旧实现用 `exists()` 判重选文件名，「查路径 → 处理 → 插入」不是原子的：同一帖子多张同名图并发下载会算出同一个 `name.jpg`，后写者覆盖前者内容、再撞 `UNIQUE constraint failed: images.local_path`，失败分支还会删掉前者的文件；下载目录与文件夹画册的 `sync_folder` 重叠时，监听器防抖后也会抢着给同一个文件建行。现在不改 SQL（唯一索引继续当「应用层仍有并发 bug」的报警器），只在应用层把「选文件名」从查询改成抢占：

- `util.rs` 的 `occupy_unique_path(dir, filename, move_from)` 原子创建目标文件，`AlreadyExists` 就换下一个候选名（`stem(1).ext`、`stem(2).ext`……）；`occupy_unique_download_path[_with_name]` 在其上套用 URL / 展示名的命名规则。三者都返回 `OccupiedFile` 守卫，不再提供「只算路径不创建」的接口。
- 文件出现在目标名的那一刻就带着**原生占用标记**：Unix 是 `flock` 排他锁（建议锁，不影响缩略图、尺寸读取等其它句柄）。为了让锁在文件出现前就生效，先建 `dir/.kabegame-occupy-<uuid>` 临时文件上锁，再 `hard_link` 到候选名（`EEXIST` 判重），成功后删临时名；不支持硬链接的文件系统退回 `create_new` + 上锁（中间有极短窗口，上锁失败只记日志、按无标记继续）。Windows 是只共享读的 share mode（`FILE_SHARE_READ`），创建即生效。
- `move_from`（下载溢写文件、畅游 / CEF 原生下载的 `.part`）在 Unix 上「锁源文件 → 硬链接到候选名 → 删源名」，零拷贝，保留原 `rename` 的性能（`is_moved() == true`）；Windows、跨设备或不支持硬链接时得到空的占坑文件，由 `copy_from` 经句柄复制，再删源文件。
- **Windows 上所有写入必须经占坑句柄**（`write_all` / `copy_from`），因为 share mode 不共享写；删除该文件前也必须先 drop 守卫（不共享删除）。其它句柄照常可读。
- 守卫生命周期：`postprocess_downloaded_image` 全程持有 `Option<OccupiedFile>`，`add_image` 成功或失败后立刻 drop；「去重兜底」（按路径命中已有图片）删新建文件前、外层失败分支删文件前都先 drop。写入或复制失败时删掉不完整的目标文件。Android 的 `Bytes` 分支仍是 uuid 临时名 + `tokio::fs::write`，随后复制进 MediaStore，不占坑。
- 本地导入的「复制到目标目录」（拖入文件夹画册）同样经 `occupy_unique_path` + `copy_from` 复制，`LocalImportHook` 持有守卫到后处理返回。
- 文件夹同步给**新文件**建行前调用 `is_occupied_for_download` 探测（Unix `try_lock` 得 `WouldBlock`；Windows 以写方式打开得 `ERROR_SHARING_VIOLATION`），命中就放弃本次导入；未命中时再按路径查一次，因为标记在图片行写入之后才解除。
- 补挂文件夹画册：本次新建并占坑的文件（下载器自己建的 `file_created`，或调用方建好并仍持有守卫的本地导入复制，后者在后处理里用同进程探测识别）`add_image` 成功、守卫 drop 后，经 `local_folder::album_for_file` 按**直接父目录**匹配 `sync_folder`（与监听批次归属一致，`sync_mode = none` 不收），命中就 `add_images_to_album_silent` + `emit_membership_added`，与输出画册的挂载并列、同一画册不重复写。这补上了同步被放弃的那一步；hash / 路径去重命中的链路没有新建文件，不做这个判断。

桌面 WebView/CEF 下载完成后也复用同一后处理入口。`DownloadRequest`/`ActiveDownloadInfo` 携带 `task_id` / `surf_record_id`、`plugin_id`、输出画册、header 快照、脚本指定展示名和 `metadata_id`；敏感后端字段使用 `#[serde(skip)]`。CEF 只负责把字节落到 `downloads_temp_dir()/native-<id>.part` 并回传终态，worker 再以 `PostprocessSource::Path { relocate_to: Some(images_dir) }` 进入后处理。CEF 与 reqwest 下载发送相同 lifecycle，前端不再区分 `native` 字段。

### 安卓畅游下载（没有 CEF 通道）

安卓没有 CEF 原生下载 handler：`is_native_job` 只在桌面把 `surf_record_id` 当作 native
（`surf_uses_native`），安卓上一律由 reqwest 下载并直接入图库。浏览器会话靠入队前补齐的三个头
复现，平台补的头覆盖页面给的：

| 头 | 来源 |
| --- | --- |
| `Cookie` | SurfPlugin `getCookie` 读 `CookieManager.getCookie(媒体 URL)`，含 HttpOnly，空则不加头；不用 wry `cookies_for_url`（其生成的 Kotlin 对无 Cookie 的 URL 抛 NPE 崩溃） |
| `User-Agent` | 系统 WebView 默认 UA（`kabegame_core::plugin::v8::android_webview_user_agent()`，即 Cookie 的签发 UA） |
| `Referer` | `webview.url()`（内容页当前地址） |

脚本下载（`surf_download_image`）与页面自发下载（`SurfActivity.setDownloadListener` → `pageDownload`
事件）都组装 `surf_receive::SurfDownloadRequest` 后走同一个 `enqueue_surf_download`，因此
`collect_run_id` 取消、metadata 归属、终态 toast 的口径完全一致。页面自发下载只提前拒绝明确的压缩包
（`surf_common::is_archive_download`，看扩展名或 MIME），只 toast、不发起下载；解压属于各爬虫插件自己
（`Kabegame.archive`），畅游只收媒体。文件名与 MIME 都认不出的（如 `application/octet-stream` 且 URL
无扩展名）照样入队，由 `postprocess_downloaded_image` 的 `mime_type_from_bytes` 按字节判定。
`data:` / `blob:` 在页面外取不到字节，转回页内 `__kb_media_download__`，与桌面同一份
`media_download.js`。

安卓的 Tauri 没有自定义协议 IPC，invoke body 一律经 `JSON.stringify` 变成 `InvokeBody::Json`。
`media_download.js` 在安卓上把写块编码成 `{ base64 }` 再发（数字数组约 3.6 倍体积，1 MiB 一块往返实测
1 s 左右；base64 约 50 ms），`page_fs::raw_body_bytes` 同时接受 `Raw`、`{ base64 }` 与 0–255 的数字数组
（页面直接传 `Uint8Array` 时的兼容形态）。详见 [ANDROID_SURF.md](../surf/ANDROID_SURF.md) 的「raw body 的安卓形态」。

### 浏览器媒体捕获、会话 VFS 与提交

`Kabegame.downloadImage(url)` 在 bootstrap 中按 scheme 分流；畅游 `surf-{host}` 窗口的右键下载对 `data:` / `blob:` 也复用同一份 `media_download.js`：

- `http:` / `https:` 等普通 URL：先统一入队；桌面 webview 爬虫或 surf job 由 worker 分派回对应 CEF WebView，安卓 surf job 由 reqwest 下载（见上一节）。
- `data:`：页面内 `fetch(url).blob()` 后按块写入 VFS（桌面 8 MiB；安卓经 postMessage IPC、整块编码进一条 base64 字符串消息，故 1 MiB），不把大 Blob 一次性读入内存。
- 普通 `blob:`：优先从 `media_capture.js` 维护的 `URL.createObjectURL` 注册表取 Blob；未命中时兜底 `fetch(blobUrl)`。
- MSE `blob:`：`media_capture.js` 早期 hook `MediaSource.addSourceBuffer` 与 `SourceBuffer.appendBuffer`，只保存页面实际 append 过的媒体片段，并在每次 append 时就地解析：fMP4/CMAF 遇到 init（`moov`）按 `tkhd` 宽高 + `stsd` 指纹开启或归回一个**清晰度组**，分片按 `tfdt` 在组内去重，用 `tfdt` + `trun` 时长（`mdhd` timescale，加 `timestampOffset`）累计该组的覆盖区间；跨 append 的半截盒子（YouTube 把一个分片切成多块边下边追加）留到下一次拼接；页面调用 `SourceBuffer.abort()` 时同步丢弃残留，新数据以新段开头（`ftyp/styp/moov/moof/sidx/emsg/prft`）而残留不是「完整 moof 正等 mdat」时也丢弃重同步，解析失败则跳到下一个段开头继续——已解析成功过的流绝不整体降级为 raw；`aborts / resyncs / droppedBytes / pendingBytes` 诊断计数随 `coverage()` 返回并显示在面板分组标题上。768 MB 上限只计去重后的字节。MPEG-TS 保留原始序列、`resolve()` 时按首个 PES PTS 排序；其它容器（如 WebM）保留 append 顺序并标记 `unordered`，二者的覆盖区间取 `SourceBuffer.buffered` 的历史并集。`__kb_media__.coverage(url)` 只返回各清晰度的宽高 / 码率 / 覆盖区间，不复制字节；`resolve(url, selection)` 按每路选中的清晰度取 init + 有序分片，同一路绝不混用不同清晰度。
- 完整性只看捕获覆盖，不看 `video.buffered`：X 等播放器只往前缓冲十几秒并回收已播部分，`video.buffered` 永远凑不出 `[0, 时长]`。下载前 `media_download.js` 先等 `loadedmetadata`（时长为 `NaN` 时最多 10s，`Infinity` 才判直播），再静音、**正常倍速**把 `currentTime` 跳到目标清晰度的第一个缺口让播放器补拉（16 倍速会让自适应码率因缓冲耗尽而降档，并在结尾回卷重放），`loop=true` 只用来阻止 `ended` 触发站点自动连播。只有播放器缓冲区**没有**缺口处数据、且播放位置不在缺口附近时才跳转；缺口已在 `video.buffered` 里（播放器正边下边追加这一片）就不打扰它——反复跳转会让播放器中止当前分片重下，这一片永远下不完（YouTube 上「视频还在播、补拉却停滞超时」即此）。缺口在播放器缓冲区里却 6s 未进捕获时视为捕获丢片，经 `__kb_media__.evict()` 从页面 SourceBuffer 移除该段再跳过去迫使重下，最多 3 次。每路目标取已出现的最高清晰度；目标在缺口处 8s 无增长（播放器坚持给别的档）就改用覆盖最完整的一档，总覆盖 20s 无增长报停滞。全程在页面右下角的 shadow DOM 面板上逐档画覆盖条、标出目标与播放位置，并显示补拉 / 写入 / 合并 / 导入阶段；终态停留 3s（失败 8s）后移除，MSE 路径不再另弹进度 toast。面板、右键菜单与页内 toast 的文案都不写死在脚本里：`webview_i18n.js` 作为畅游 / 爬虫窗口的第一个 initialization script，页面加载时调 `get_webview_i18n`（`kabegame-i18n` 的 `webview.*`，键表在 `WEBVIEW_KEYS`，单测保证五种语言齐全）取当前应用语言的整张表，脚本经 `__kb_i18n__.t(key, { name })` 取文案并替换 `{name}`；切换语言后新加载的页面才用新语言。Rust 侧的畅游终态 toast（`startup.rs` 的 `DownloadState`）直接用 `t!("webview.toast.*")`。
- DRM/EME 只做检测和拒绝：检测到 `setMediaKeys` 或 `encrypted` 事件后抛出清晰错误，不尝试解密，也不生成坏文件。

落盘与提交顺序：

1. `crawl_fs_get_root` 取得 `/{handle}`，在 `${root}/tmp/media-<timestamp>-<random>` 建本次下载子目录。
2. 每个流写入 `stream-<index>.<ext>`：`crawl_fs_create` 创建句柄，`crawl_fs_fwrite` 通过 Raw IPC（安卓为 postMessage 的 `{ base64 }`）发送原始字节；MSE 的小分片先合并到写块大小再发，避免逐片往返。Rust 返回本次实际写入数，JS 对短写循环推进，直至当前块完整写入，最后 `crawl_fs_close`。
3. 单流直接使用该流路径；多流显式调用 `crawl_ffmpeg_mux({ inputs, output })`。全部流 MIME 都含 `webm` 时才输出 WebM，否则输出 MP4（混合如 H.264 + Opus 封 WebM 会写头失败）；`inputs` / `output` 始终是当前 VFS 的虚拟绝对路径。Android 的 FFmpeg 桥返回可读的不支持错误。
4. crawler 的 `window.__kb_media_submit__` 调用 `crawl_download_image({ url: vfsPath, ... })`。宿主包装成内部 `task-vfs://`，`task_vfs.rs` 以固定缓冲区流式读 VFS 文件，`DownloadSink` 超过 5 MiB 后继续溢写磁盘，再进入统一后处理。
5. surf 的提交回调调用 `surf_import_media({ path: vfsPath, ... })`。宿主解析出受会话 VFS 约束的真实路径，以 `PostprocessSource::Path { relocate_to: Some(images_dir) }` 直通后处理；成功后源文件所有权交给 Rust。
6. 无论捕获、写盘、合流或提交成功与否，JS 都在 `finally` 递归删除本次下载子目录。surf 窗口销毁还会删除整棵会话目录，启动期清理提供兜底。

写 VFS 阶段尚未登记为 `ActiveDownloadInfo`，百分比由页面 toast 直接展示；crawler 提交入队、surf 开始 Path 后处理后，才进入各自既有下载状态/事件流程。

单个 MediaSource 捕获上限仍为 768 MiB。该机制不做 HLS/DASH manifest 解析，也不主动抓分片；它只处理播放器已经通过 `appendBuffer` 喂给 MSE 的字节。

### 页面自发原生下载

页面自身触发、且未被注册下载 claim 命中的 CEF 下载不再取消后重新入队。`Requested` 直接把目标改到当前 crawler 任务或 surf 会话 VFS 的 `tmp/Downloads/<sha256(url) 前 16 位 hex>-<安全文件名>`；路径由 `(url, suggested_name)` 纯函数计算，同一 URL 与建议文件名会覆盖写入同一路径，Rust 不保存 URL 对应关系或额外 waiter。若 `Requested` 阶段无法解析 VFS 目标或创建父目录，会取消本次下载并立即向页面派发失败事件。

`Finished` 按目标文件名分流：`native-<id>.part` 继续走注册下载 oneshot；其余路径经当前窗口 VFS 反向核对后，由 Rust 使用 `serde_json` 序列化载荷并 eval：

```js
window.__kb_native_download_finished__?.({
  url,
  success,
  path,  // 仅成功时存在：当前窗口 VFS 虚拟路径
  name,  // 可选
  error, // 失败时存在
});
```

成功与失败都会派发；CEF 下载失败或取消时使用可读错误，`Requested` 分配失败也走同一出口。crawler 的 `bootstrap.js` 将事件分发给当前页通过 `Kabegame.onNativeDownload(callback)` 注册的监听器，由插件决定是否把 `payload.path` 传给 `Kabegame.downloadImage` 进入统一下载/后处理；页面导航会重建 JS 上下文，因此插件必须在每页顶层重新注册。surf 的 `surf_bootstrap.js` 自动接管成功事件：普通文件直接调用 `surf_import_media`，ZIP、TAR 系列和 7z 先尝试解压、递归枚举文件并逐项导入，解压不可用或失败时退回普通文件导入。

surf 导入开始后会注册带 `surf_record_id` 的 `ActiveDownloadInfo`。`startup.rs` 事件循环统一监听其 `DownloadState::Completed` / `DownloadState::Failed`，经 `surf_common::surf_toast_for_host`（桌面按 `surf-<host>`、安卓按当前会话 label）向内容 webview eval toast，因此右键 HTTP 下载、blob/data 导入和页面自发下载共用同一个成功/失败反馈出口——安卓也没有例外。

桌面的 `file://` 或其他本地导入路径也通过 `PostprocessSource::Path` 走统一后处理。`file://` 指向 WPE 壁纸目录时
（`wpe-import` / `local-import` 的失败项重试）同样进目录分支。

### 目录来源：Wallpaper Engine 壁纸目录

`PostprocessSource::Path { path, relocate_to }` 的 `path` 是目录时，在推断 MIME 之前分流到 `postprocess_wpe_dir`
（`wpe` feature；非 `wpe` 构建直接报「此版本不支持」）。它只是薄包装，入库由 `wpe-import`、local-import、文件夹同步与
下载四个入口共用的 `crawler::wpe_import::ingest_wpe_dir` 完成，步骤、命名与目录哈希见
[WPE_IMPORT.md](../wpe/WPE_IMPORT.md) 第四节。与文件流程的对应关系：

| | 文件 | 目录（WPE 壁纸） |
|---|---|---|
| 类型判定 | `infer` 推断 MIME | `project.json` 的 `type`，不受支持即报错、源不动 |
| hash / size | 文件 SHA-256 / 文件大小 | 目录哈希 / 目录内全部文件总字节数 |
| 去重 | 「自动去重」开启时按 hash | 同左；原地入库另按 `local_path` 幂等 |
| `relocate_to: Some` | 占坑目标名后搬运文件 | `delete_source` 时整目录移动（`move_dir_unique`），否则整目录复制；重名换 `名(1)` |
| 去重命中且 `relocate_to: Some` + `delete_source` | 删源文件 | 删源目录（下载产物）；`relocate_to: None` 时不删任何东西 |
| `plugin_id` / metadata | 调用方传入 | 恒为 `wpe-import` + `project.json` 原文，调用方的 `metadata_id` 忽略 |
| 缩略图 / 兼容副本 | 生成 | 缩略图直接引用作者的 `preview.*`；只有视频行有 `compatible_path` |
| 色盘 | 缩略图（GIF、视频读原文件抽帧） | 视频行从 `compatible_path` 抽帧；网页 / 场景取 `schemecolor` 的作者值，没有则预览图 |

返回值与文件同义（`Ok(true)` 新增、`Ok(false)` 命中已有行），任务计数、下载状态切换、失败记录仍由
`postprocess_downloaded_image` 的外层统一处理。

### `relocate`：把任务 VFS 里的文件或目录移走

`Kabegame.downloadImage(vfsPath, { relocate: true })`（V8 的 `parse_download_opts` 与 WebView 的 `crawl_download_image`
都读这个选项）只在 URL 解析为 `task-vfs` 时保留，其余来源忽略；`DownloadRequest.relocate` 把它带到 worker。

worker 在 `file://` 分支之后处理：`task-vfs` + `relocate` 时**不下载**，`task_vfs::resolve_relocate_source` 经
`get_run_by_handle` → `vfs.host_path_for_write` 解析出宿主路径，直接以
`PostprocessSource::Path { path, relocate_to: Some(images_dir) }` + `delete_source = true` 进后处理：文件走原有的搬运
（Unix 同设备硬链接零拷贝），目录走上一小节的目录分支。去重命中时源被删除，所以调用返回后这个 VFS 路径不再存在。

- 要求写权限：只读的 `input` 挂载移不走；挂载根本身（`/{handle}/tmp` 等）、带 `.` / `..` 的路径也拒绝。
- 源自身或目录里任何一层有符号链接时拒绝：移出 VFS 之后就没有 VFS 的越界校验了。
- 解析失败按下载失败处理（任务日志 + 失败记录 + `Failed`）。失败记录不保存 `relocate`，重试按普通 `task-vfs` 下载处理
  （任务结束后 handle 已失效，会直接失败）。
- 不带 `relocate` 的 `task-vfs` 照旧整份读进下载缓冲再后处理，源文件留在 VFS；此时路径是目录会因打不开而失败。
- Android 没有输出目录：文件照溢写文件的路径处理（`relocate_to: None`，复制进系统媒体库后删除临时文件），目录不支持。

### 畅游一键下载与页面快照

导航栏右侧的“一键下载”按钮扫描当前页媒体并逐个入队；转圈期间再点一次即取消。安卓的原生工具栏
按钮不发命令，而是经 `events` Channel 发 `collectToggle`，Rust 用当前会话 label 调同一个
`surf_collect::toggle`；运行态经 `SurfPlugin.setCollectRunning` 回推给原生控件。

**Rust 是运行状态的唯一权威，内容页不暴露新的 window 全局。** `page_discover.js`（core `plugin::webpage::PAGE_DISCOVER_JS`，builtin `webpage` 的载荷）、`page_snapshot.js`、`surf_collect.js` 与共享的 `surf_download_name.js` 由 `surf_common::surf_initialization_scripts()` 运行时拼接进同一个封闭 IIFE（桌面与安卓共用），彼此只做局部函数调用（`surf_bootstrap.js` 同样与 `surf_download_name.js` 拼接）。页面加载时脚本用 `__TAURI_INTERNALS__.transformCallback` 拼出 `"__CHANNEL__:<id>"`，经 `surf_collect_attach` 交给 Rust 一条 Tauri `Channel`；Rust 只经它发 `start` / `cancel`，JS 端按 `index` 保序。**不给内容 capability 开 `core:event:*`**：内容页是任意 remote 站点，开放事件监听等于让站点收听应用全局广播。

`surf_collect.rs` 按内容 label 维护 `{ channel, active_run }`：

| 触发 | Rust 行为 |
| --- | --- |
| `surf_collect_toggle`（桌面导航栏）/ `collectToggle`（安卓原生工具栏）（空闲） | 无 channel 报“页面尚未就绪”；否则新建 run_id，发 `start{runId, freeze, imageExtensions, videoExtensions, texts}`，桌面向 `<label>-navbar` emit `surf-collect-state {running:true}`，安卓调 `SurfPlugin.setCollectRunning` |
| 同上（运行中） | 先 take run 并回报 `running:false`（点击后立即停止转圈），再发 `cancel{runId}` |
| 内容页 `surf_collect_finished` | run 匹配才清除并回报 `running:false`；`queued == 0` 时回收本站点快照行（`gc_metadata`） |
| `on_page_load(Started)` | 整页导航销毁脚本：清 run 并回报 `running:false`（不清 channel，新页 attach 可能先到） |
| 窗口 `Destroyed`（桌面）/ Activity `closed`（安卓） | 移除 slot |

内容页收到 `start` 后：toast“正在检测媒体资源” → `discoverMedia` → toast 检测结果（总数 / 图片 / 视频），或“未检测到” → **检查取消** → `freeze` 时 `snapshotPage` + `surf_save_page_snapshot` → 逐个 `surf_download_image`，**每项之前检查取消**，取消时 toast“已取消” → 结束 toast“已加入 x/N” → `finally` 调 `surf_collect_finished`。文案由 Rust 按当前语言（`surf.collect.*`）随 `start` 下发。

`surf_download_image` 带 `collectRunId` 时 Rust 先校验 run 仍活跃（取消后拒绝，Channel 消息迟到也不会多下），并以 `blocking=true` 入队（等下载池有空位），让取消能拦下尚未入队的候选；已入队的项照常下载。右键下载不传此参数，行为不变。

**发现**（`page_discover.js`，参考 yt-dlp GenericIE，但取并集而非命中即返回）：文档本身是媒体则只返回它；`video[src]`/`source`/`poster`（跳过 `blob:`）；`img` 的 srcset 最大项或 `currentSrc`、懒加载属性（已加载且任一边 < 64px 的小图跳过当前地址，但照收懒加载属性——占位图常是 1x1）；`picture source[srcset]`；og/twitter meta（og:video 仅在 og:video:type 为视频时采纳）；JSON-LD `contentUrl`/`image`；扩展名命中的 `a[href]`；内联脚本里 `file/src/video_url/contentUrl` 的直链。只收 http(s)，去 fragment 去重，丢弃 m3u8/mpd 等流清单（下载器不支持）。扩展名表由 Rust 从 `MEDIA_FORMATS` 下发，不在 JS 硬编码。脚本不依赖任务、不下载；可传 `document / documentUrl / baseUrl` 扫描非全局文档，网页收集的 WebView（实时 DOM）与 V8（deno_dom 静态文档）后端复用同一份（见 [CRAWLER_JS_FLOW.md](../crawler/CRAWLER_JS_FLOW.md) 3.1.1）。

**快照**（开关 `surfFreezePage`，设置文案「冻结网页」，位于设置「下载」分区，默认开；同时作用于网页收集任务，故 Android 也显示）：`page_snapshot.js` 克隆 DOM，按顺序回填 `img.currentSrc`，删除 script/iframe/object/样式节点/`on*`/`javascript:` 与 Kabegame toast；遍历 `styleSheets` + `adoptedStyleSheets` 读 `cssRules`（可拿到 CSS-in-JS 规则），跨域不可读时 `fetch(href, {credentials:"omit"})`，`url()`/`@import` 按表 href 绝对化后合成一个 `<style>`；head 前置 `<meta charset>` 与 `<base href>`。样式必须内联：回看的 srcdoc 继承应用 CSP（`style-src 'self' 'unsafe-inline'`）。

快照以 `{ kind: "kabegame.surfPageSnapshot", schemaVersion: 1, sourceUrl, documentUrl, title, pageHtml, capturedAt, backend? }` 写入 **metadata 表**一次，同批下载共享该 id。畅游行的 `plugin_id` = host、`plugin_version = 1`（`storage::page_snapshot::SURF_METADATA_VERSION`），`surf_download_image(metadataId)` 校验该行 `plugin_id` 等于当前 host 才允许引用；网页收集行由 `Task::insert_metadata` 盖 `plugin_id = webpage` 与内建插件版本，`backend` 为 `v8` / `webview`，`sourceUrl` 恒为用户初始 URL（与 `images.post_url` 一致）。**规则统一在 core `storage::page_snapshot`**：`insert_metadata_row` 写入前 `validate`（空 / 超 32MB 报错），`search_terms_from_json_str` 遇到该 `kind` 只返回标题与来源 URL 两个片段，整页 HTML 不进搜索索引。`kind` 名沿用畅游首发叫法，已有数据仍按它做写入校验与搜索索引识别，勿改。

网页收集的冻结差异：V8 后端只能拿到服务端响应 HTML（前置 charset 与 base，**无 CSS**，子资源仍远程加载）；WebView 后端走同一个 `page_snapshot.js`，保存 HTML+CSS。超限时跳过快照并写 warn，媒体照常下载（无 metadata）。

图片详情的 `ImagePluginDescriptionPanel` 按图片来源识别快照：`plugin_id` 为空且有 `surf_record_id` 的畅游图片，或保留 id `webpage` 的内建网页收集图片，优先于 EJS / 原始字段展示；普通插件即使写入相同 `kind` 也仍走 EJS。快照顶部为标题 + 刷新按钮（递增 iframe `key` 重新挂载子页面，重载远程子资源）+ “打开原网页”（`openExternalLink`，仅 http/https），下方 `sandbox=""` 的 iframe，srcdoc 前置内层 CSP（只放行远程图片/媒体与内联样式）。`pageHtml` 仍须是字符串才渲染。

已知限制：快照只含 HTML 与 CSS，图片仍为远程地址（原站删图或防盗链会缺图），远程字体被 CSP 拦截，canvas、shadow DOM、表单状态不保留。

### Android

Android 下载池也走 `postprocess_downloaded_image`：

- 未命中去重时（`Bytes`/`Path` 源，非 `ContentUri`）：
  - 先把数据落到内部临时文件（`Bytes` 源写入 `cache_dir/image-download`；`Path` 源即溢写文件），再调用 `copy_image_to_pictures(temp_path, mime, name)` 复制进系统媒体库，得到最终 content URI，随后删除临时文件。
  - **复制目标按 MIME 分流**（Kotlin `copyFileToPictures` 内部）：图片 → `MediaStore.Images`（`Pictures/Kabegame/`），视频 → `MediaStore.Video`（`Movies/Kabegame/`）。视频必须写入 Video 集合，否则插入 Images 会触发 MIME 校验失败。
  - 复制后 `local_path` 被改写为该 content URI；之后的尺寸 / 大小 / 预览 / 展示名解析全部基于该 URI。
- 库内的最终命名与冲突处理交给 Android 系统；`get_display_name(uri)` 取回系统去重后的真实名。
- hash 去重发生在复制（写临时文件）之前，避免给系统媒体库制造重复项。
- 图片缩略图：`Bytes` 源直接从内存字节生成（最可靠）；`Path` 源（溢写文件已删除）改用 `get_image_thumbnail(content_uri)` 取系统缩略图，失败回退 `None`。
- 视频缩略图（10fps GIF）：必须在复制进库**之后**，用 content URI 调 `generate_video_thumbnail(uri)`（Android 版只接受 content URI，内部经 `open_fd` → `/proc/self/fd/N` 交给 FFmpeg）。
- 宽高：图片/视频均通过 content URI 由 `get_image_dimensions` / `get_video_dimensions` 解析（图片侧有 `BitmapFactory` 兜底，刚插入即可解码）。大小优先用 `Bytes` 长度，否则 `get_content_size(uri)`。
- 入库后 `images.local_path` 存最终 content URI，`images.url` 仍存原始下载 URL（`url.scheme()=="content"` 的本地导入才置空），缩略图仍是本地路径。
- `ContentUri` 源（本地 `content://` 导入）跳过复制：`local_path` 即原 URI。

本地 `content://` 导入走独立路径：`local_import.rs` 提前解析/传入 `display_name`，直接调用 `process_downloaded_content_image_to_storage`，不经过下载池的统一后处理。

---

## 7. 源文件清除与隐藏图片清理

### 统一源文件清除

删除图片时，`Storage::delete_image` / `batch_delete_images` 只在 DB 锁内删除记录、缩略图和应用拥有的兼容副本，并返回待清除的 `local_path`。`image_events::delete_images_with_events` 在 DB 事务提交和 `images-deleted` / `album-images-deleted`（imagesDeleted: true）发射完成后，统一异步调用 `storage::source_purge::purge_source_files`；调用方不能自行绕过该入口。

- 桌面：进入 `safe_delete::trash_source_files_batch`，保留软链接、网络盘、虚拟盘与未知文件系统护栏。安全路径按 256 条分块调用 `trash::delete_all`；任一块失败后只对该块逐条降级到 `trash_source_file`，避免 macOS Finder AppleScript 触发 `ARG_MAX` / 超时，也避免单条路径竞态消失拖垮整批。
- 目录型 WPE 壁纸（`x-wpe/*`，`local_path` 是整个壁纸目录）在 `batch_delete_images` 里先经 `wpe::WpeDeleteGuard` 按来源分流：创意工坊订阅与 WPE 自带工程只删记录、目录留在磁盘，`myprojects` 与用户手选的目录照常进回收站（规则与理由见 [WPE 导入文档](../wpe/WPE_IMPORT.md)）。`safe_delete` 因此也收目录，并拒绝卷根。
- Android：`content://` URI 交给 picker 插件的 `deleteMediaUris`。先逐条 `ContentResolver.delete`，app 自己写入 MediaStore 的媒体通常无需弹窗即可直接删除；权限异常项在 API 30+ 合并成一次 `MediaStore.createDeleteRequest` 系统授权。API 26–29 没有批量授权 API，权限异常项保留并计入 `skipped`。非 `content://` 值按普通文件路径执行 `remove_file`，覆盖旧系统 `copyFileToPicturesLegacy` 写入的真实文件。
- iOS：项目不支持，仅保留空 cfg 分支保证条件编译完整。

`PurgeReport { purged, kept }` 让上层区分实际清除和保留源文件；数据库记录无论源文件能否清除都已按请求移出图库。

### 清理隐藏图片

固定隐藏画册 `HIDDEN_ALBUM_ID` 的一键清理由 `HiddenCleanupService` 管理，命令契约为：

- `start_hidden_cleanup { deleteFiles }`：不可重入，启动时固定记录隐藏图片总数，之后每批从画册头部读取 200 个 id 并删除。`deleteFiles` 决定这一趟是否连源文件一起回收（走上面那条统一清除链路，WPE 目录仍按来源分流）；**默认不删**——界面的确认框里是一个默认不勾的「同时把源文件移到回收站」，web RPC 省略该字段时同样按 false，只删库记录。
- `get_busy_tasks_snapshot`：聚合返回隐藏清理 `{ running, total, processed, removed, keptFiles }`；未运行时为全零默认值。
- `cancel_hidden_cleanup`：设置批次间检查的取消标志，返回是否确实存在运行任务。

启动时写好运行态并发送 `busy-tasks-change` 唤醒事件；每批只更新内存快照，前端通过
`get_busy_tasks_snapshot` 每 500ms 读取进度。正常完成、取消或失败仍发一次
`hidden-cleanup-finished`（`removed / keptFiles / canceled / error`），只负责 toast 与错误记录；快照中的
`running=false` 才是卡片收尾的权威。事件总在状态清掉之后才发，panic 也按失败收尾（写法同整理，见
[storage/ORGANIZE.md](../storage/ORGANIZE.md)「运行状态」）。由于删除会同时移除 `album_images` 行，循环无需游标；连续两次
读到相同 id 集合时会按错误停止，防止异常数据导致死循环。

---

## 8. 失败记录与重试

失败记录写入 `task_failed_images`，核心字段包括：

- `url`
- `plugin_id`
- `task_id`
- `order`，下载时沿用 `download_start_time`
- `last_error`
- `header_snapshot`
- `display_name`
- `metadata_id`
- `labels`：已校验的插件标签 JSON 数组，重试时还原

失败时 `upsert_failed_image_on_failure`：

- 普通失败新增失败记录并发送 `failed-images-change` added
- 重试失败更新原失败记录的 attempt/error/header snapshot，并发送 updated
- 同步通过 `tasks-change` / `TaskChanged` 发送 `failedCount`，让前端与任务表保持一致

重试入口在 `TaskScheduler::retry_failed_image`。它读取失败记录与任务：

- header 优先使用失败记录的 `header_snapshot`，为空时回退任务级 headers
- display name、metadata_id 与 labels 从失败记录回放
- 每个 failed image id 维护一个 `download_handles` 句柄，防止重复重试并支持等待入队时取消
- 重试成功后清理失败记录并发送 removed/count 事件

批量重试、取消重试、删除失败项都通过命令层按 failed image id 操作；删除前会先取消对应重试句柄。

---

## 9. 事件

### 下载状态事件

`download-state` 记录单个 active download 的阶段：

- `preparing`
- `downloading`
- `processing`
- `completed`
- `canceled`
- `failed`

writer 把 `receivedBytes / totalBytes` 直接写入 `DownloadQueue.active_downloads`。前端收到
`download-state` 后唤醒 `get_active_downloads` 快照轮询，活跃期间每 500ms 对齐整表；不再发送
逐项下载进度事件。`TaskDrawerContent` 与失败重试进度共用 `downloadState` store，不维护第二份镜像。

`download-removed` 在终态等待下载间隔后发送并提前移除前端条目；快照整表对齐仍是生命周期兜底。
Android 通知不依赖前端轮询：首个 `download-state` 启动后端单例 1s ticker，从
`active_downloads` 刷新通知，检测不到非终态下载后退出；`download-state` / `download-removed` 仍立即刷新一次。

### 图片与画册事件

下载器入库时按表拆分事件：

- 新增 `images` 发 `images-added { images }`，字段更新按图片数量发 `image-changed { patch }` / `images-change { patches }`，删除发 `images-deleted { imageIds }`
- 输出画册、标签或去重补画册影响 `album_images`：统一走 `emit_membership_added`，只对实际插入的 id
  发送单画册 `album-images-added`。payload 带 `seq`、`albumId`、`imageIds` 与该画册的 `ancestorPath`，不带 `directCounts`；
  前端树观察方按祖先路径刷新已加载目录，计数由目录页 `~~/children`、`~~/images` 的 `GROUP BY` 计数行与 `album-tree` entry 组合得到。

画廊分页、任务与畅游视图依据图片增删 / 字段补丁及画册成员事件刷新。详情见 [gallery/GALLERY_PAGINATION_AND_IMAGE_LOAD.md](../gallery/GALLERY_PAGINATION_AND_IMAGE_LOAD.md)。

### 任务图片计数

任务图片计数通过 `GlobalEmitter::emit_task_image_counts` 发送 `tasks-change` / `TaskChanged`，`diff` 按需携带当前绝对值：

- `successCount`
- `deletedCount`
- `failedCount`
- `dedupCount`

典型发送时机：

- 成功入库后，后处理最终分支收到 `imported = true` 并同步任务 success/failed 状态快照
- URL 前置去重命中或后处理最终分支收到 `imported = false` 后发送新的 `dedupCount`；`imported = false` 只表示后置 hash/path 去重
- 失败记录新增、更新、删除后刷新 `failedCount`
- 图片删除、整理删除后刷新 `deletedCount` 或相关计数

---

## 10. 设置

### 下载并发

全局 `maxConcurrentDownloads` 控制下载池总 in-flight 上限。任务还可保存可空的
`max_concurrent_downloads`：`null` 表示跟随全局，显式值的生效上限为
`min(任务上限, 全局上限)`。该值冻结到运行中 `Task` 的原子字段，并可从任务抽屉、Tauri/web
命令或 app IPC 实时修改；先写库，再更新内存并发送 `TaskChanged.maxConcurrentDownloads`。
worker 缩容通过 `exit_notify` 唤醒，多余 worker 在下一轮退出。

### 下载间隔

`downloadIntervalMs`：

- 范围：100 到 10000 ms
- 默认：500 ms
- 语义：每个下载 job 到达终态后，释放槽位前等待该时长
- 中断：等待期间监听 `exit_notify`，缩容时可提前结束等待

CEF/surf 下载已由 worker 统一执行，终态后同样通过 `wait_then_finish_download` 遵守下载间隔；本地导入按自身任务流程处理。

### 自动去重

`autoDeduplicate` 打开时启用 URL 前置去重和 hash 后置去重；关闭时仍会受 `local_path` 唯一约束保护，避免同一磁盘路径或同一 content URI 重复入库。

`dedupUpdateMetadata` 默认关闭。开启后，两级去重命中且本次下载带 metadata 时会改挂已有图片：插件下载可覆盖任意来源并同步 `plugin_id`；畅游下载只更新无插件来源的旧图。本次带非空 `post_url` 时同步覆盖，未带则保留旧值。两类都保留原 `task_id` / `surf_record_id`，并清理无人引用的旧 metadata 行。

---

## 11. 启动临时文件清理

应用启动时执行临时文件清理，防止溢写残留占用磁盘：

- **清理范围**：`downloads_temp_dir()`（溢写目录 `cache_dir/downloads`）和通用 `temp_dir` 下的 `kabegame-*` 前缀文件。
- **清理时机**：`AppPaths::init()` 之后、下载池启动之前，由启动流程中专门的清理步骤完成。
- **清理策略**：删除目录内所有文件及子目录（不递归到系统其他路径）。
- **容错**：清理失败（权限不足、文件被占用）记录 warn 日志，不阻塞启动。

这确保上次异常退出（崩溃、强杀）遗留的溢写临时文件不会无限堆积。

## 任务级 dry-run 写入边界

`isDryRun` 在任务冻结后只在三个单点阻断持久化，其余插件逻辑照常执行：

- `DownloadQueue::download_image` 在入队前记录 `taskLogDryRunSkipDownload` 并返回成功，覆盖 V8、WebView
  （含 blob/data/MSE 提交）和内建 webpage；畅游直接调用 `download`，不受影响。
- `Task::insert_metadata` 返回 `0`，覆盖 V8/WebView 的 metadata 入口，避免孤儿 metadata 行。
- 内建 `local-import` 的 `on_file` 记录 `taskLogDryRunSkipImport` 后返回，不复制文件、不写 Android
  Pictures，也不进入 postprocess。

两个跳过点都调用 `Task::record_dry_run_skip`：**复用 `tasks.dedup_count`** 累加跳过次数，并经
`emit_task_image_counts` 推送计数 diff，所以不新增列、事件或前端计数通路。空跑任务的成功 / 失败 /
删除计数恒为 0，`dedup_count` 在空跑下语义为「跳过」：任务卡片、任务详情（`TaskCountsInline`）与运行参数
只显示这一个数字并用「空跑跳过」文案（`tasks.dryRunSkippedCount` 等），CLI 进度条显示「<插件> · 空跑跳过 N」，结束行为「完成 空跑跳过 N 个」。
下载排空会立即结束，任务仍正常进入 Completed。
