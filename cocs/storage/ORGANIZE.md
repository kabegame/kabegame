# 图库整理（OrganizeService）

「整理画廊」逐批扫描 `images`，按用户勾选的项目删掉失效、无法识别与重复的记录，补缩略图、兼容副本、原生元数据，
重算代表色。桌面、Web、安卓共用一份实现，全进程同时只有一次。

## 流程

1. `start` 先统计总数，再 `begin` 占住「正在整理」并写好运行状态，然后在阻塞线程里跑 `run_organize`。
2. `run_batches` 按 **id 游标**翻页（不用 OFFSET：边扫边删会漏扫）。要读文件或解码时一批 10 行，否则 100 行。
3. 每批：检查源文件 → 挑去重留下的 → `plan_batch` 逐行定计划 → 删除 → 补缩略图 / 兼容副本 / 原生元数据 / 代表色 →
   发字段补丁、更新进度。
4. 结束、取消、出错或 panic 都回到 `start` 里同一处收尾。

处理范围（`offset` / `limit`）按全表序号算，所以删除只能随扫描一趟做完：先整表删无效、再整表去重的话，第二趟的序号就变了。

## 删哪些

每行先看源文件状态（`check_sources` → `SourceState`）：

| 状态 | 判定 | 何时删 |
| --- | --- | --- |
| `Missing` | 路径不存在；安卓的 `content://` 打不开（已删除、没有权限） | 勾了「清除失效图片」 |
| `Unrecognized` | 在，但按文件头认不出是支持的媒体；读不了的文件也算 | 勾了「移除无法识别的媒体」 |
| `Usable` | 其余 | 不因状态删除 |

读不了、所在的盘没挂载都照样算无效：图库里已经显示不了。

**先清无效，剩下的再去重**：`pick_dedupe_winners` 在整张表里取同哈希的一组，按「保留最新 / 最旧」的先后挑第一条源文件还能用的
留下，其余删掉。无效的记录不会被留下，也就不会为了它删掉还能用的那条；范围外、后面批次的记录同样先检查再算。整组都无效时留第一条
（勾了清除失效就全删）。没勾清除失效时也这样挑。

- 被删记录的收藏与画册归属不转给留下的那条。
- 目录型 WPE 壁纸不参与去重，也不做类型识别（`local_path` 是目录）。
- 勾了删除源文件时，只处理源文件还在的那些。桌面每批移入回收站；安卓直接永久删除，攒够 500 个或结束时一起处理，因为别的应用
  的媒体要弹系统授权框。

## 安卓

图库的 `local_path` 多是 `content://`，不能当路径用：

- **存在性与类型**：`ContentIoProvider.read_heads`（Kotlin `readContentHeads`）一次查一批，返回文件头，打不开的为 `None`。
  查询本身失败（内容提供方崩溃、插件不可用）返回 `Err`，整理中止，**不能当成文件没了**。
- **缩略图**：类型看 `images.type`。图片先问大小：小而且网页能显示的用原图，其余由系统生成；视频同入库，做 GIF。
  系统的 `loadThumbnail` 只把尺寸当参考，Kotlin 另外缩到 512 以内，否则整理会当成不合格、每次都重做。
- **相册回收站**：应用自己保存的图片被移进系统回收站后仍能打开、显示，不算失效；系统真正清掉以后才算。
- 不生成兼容副本，前端也不显示这一项。
- 读字节、做缩略图的插件命令在 IO 线程执行；插件命令默认在主线程被调用，逐张处理会卡住界面。
- 没有返回值的插件命令要 `invoke.resolve()`，不能 `resolve(JSObject())`：Rust 按 `()` 解析，收到 `{}` 会当成失败。

`OrganizeService` 必须在所有平台初始化：忙碌任务快照（`get_busy_tasks_snapshot`）会读它的状态，没初始化就 panic，前端那次
请求等不到结果，轮询停住，别的忙碌卡片也不出现。

## 运行状态

- **先 `finish` 再发 `organize-finished`**：前端收到事件会立刻重新拉快照，用户也可能马上再开始一次。
- `finish` 先重置快照、最后才放开「正在整理」，免得冲掉紧接着开始的下一次刚写好的状态。
- `run_organize` 外面包了 `catch_unwind`（发布构建不开 `panic = "abort"`）：panic 按失败处理，计数是 panic 之前已经完成的。

## 涉及文件

- `src-tauri/kabegame-core/src/storage/organize.rs`（服务、计划、执行、测试）
- `src-tauri/kabegame-core/src/commands/organize.rs`、`commands/busy_tasks.rs`
- `src-tauri/kabegame-core/src/crawler/content_io.rs`、`src-tauri/kabegame/src/content_io_provider.rs`、
  `src-tauri/tauri-plugin-picker/`（安卓读取）
- `src-tauri/kabegame-core/src/storage/source_purge.rs`（源文件删除）
- `apps/kabegame/src/components/OrganizeDialog.vue`、`stores/organize.ts`、`services/organize.ts`
