# 数据库迁移与可恢复回填

本文描述 Kabegame 数据库的两类迁移（同步 schema 迁移 / 可恢复的异步回填作业）、它们之间的依赖声明，
以及配套的启动统计刷新、三段式启动与前端启动页（Init app）。

## 涉及文件

| 层 | 文件 | 作用 |
|---|---|---|
| core | `src-tauri/kabegame-core/src/storage/migrations/mod.rs` | `MIGRATIONS` 注册表、`Migration.min_backfill_version`、`run_pending` 两阶段、`StartupProgress`、`BACKFILL_JOBS_DDL` |
| core | `src-tauri/kabegame-core/src/storage/migrations/backfill.rs` | `Backfill` / `BatchOutcome` / `BackfillCtx`、`BACKFILLS` 注册表、`enqueue_introduced_at`、`pending_jobs`、`run_to_completion`，以及框架测试 |
| core | `src-tauri/kabegame-core/src/storage/migrations/backfills/` | 作业实现目录（当前有 `wpe_dir_hash`、`image_palette`、`video_thumbnail_frame`） |
| core | `src-tauri/kabegame-core/src/storage/migrations/v051_wpe_dir_hash.rs` | 空迁移，只为登记 `wpe_dir_hash` |
| core | `src-tauri/kabegame-core/src/storage/migrations/v052_image_palette.rs` | 色盘列、色桶表与关系表；登记 `image_palette` |
| core | `src-tauri/kabegame-core/src/storage/migrations/v053_video_thumbnail_frame.rs` | 空迁移，只为登记 `video_thumbnail_frame` |
| core | `src-tauri/kabegame-core/src/storage/migrations/v048_backfill_jobs.rs` | 建 `backfill_jobs` 表（`init::create_all_tables` 共用同一 DDL） |
| core | `src-tauri/kabegame-core/src/storage/backfill_service.rs` | `BackfillService`：后台按序跑剩余作业，忙碌快照 + `backfill-finished` |
| core | `src-tauri/kabegame-core/src/storage/mod.rs` | `Storage::init_global_for_app`、`refresh_query_stats`（启动统计刷新） |
| core | `src-tauri/kabegame-core/src/storage/startup_state.rs` | `StartupPhase` watch 单例（不依赖 Tauri / `GlobalEmitter` / `Storage::global()`） |
| core | `src-tauri/kabegame-core/src/commands/busy_tasks.rs` | `BusyTasksSnapshot.backfills` |
| app | `src-tauri/kabegame/src/core_init.rs` | `init_fast_globals` / `init_heavy_globals` |
| app | `src-tauri/kabegame/src/lib.rs` | `init_pre` → 线程内 heavy → 主线程 `init_post` → `start_pending` → `Ready`；`startup-progress` 转发 |
| app | `src-tauri/kabegame/src/commands/misc.rs` | `get_startup_state` 命令 |
| app | `src-tauri/kabegame/src/ipc/handlers/mod.rs` | IPC `status` 的 `backfillPending` |
| 前端 | `apps/kabegame/src/bootstrap/initScreen.ts`、`views/InitScreen.vue` | 启动页 mount / unmount |
| 前端 | `apps/kabegame/src/bootstrap/app.ts` | 非 web 先 `runInitScreen()` 再挂主界面 |
| 前端 | `stores/backfill.ts`、`services/backfill.ts`、`components/busy/BusyBackfillCard.vue`、`utils/backfillName.ts` | 后台回填忙碌卡片与失败 toast |

## 两类迁移

**schema 迁移**保持原状：按 `PRAGMA user_version` 顺序执行，改结构、短、必须在进入界面前完成。

**回填作业**是「按现有列补算数据」的长作业，不再写成迁移 `up` 里的循环，而是注册表里的 `Backfill`：

```rust
pub struct Backfill {
    pub id: &'static str,              // 全局唯一，也是 backfill_jobs.id
    pub introduced_at: u32,            // 登记它的迁移版本
    pub platforms: fn() -> bool,       // 平台门控
    pub batch_size: usize,
    pub count_remaining: fn(&Connection) -> Result<usize, String>,           // 登记时的进度分母
    pub run_batch: fn(&BackfillCtx, cursor: i64, limit: usize) -> Result<BatchOutcome, String>,
}
```

作业由某个 schema 迁移在跨过其版本时**登记**进 `backfill_jobs`（`INSERT OR IGNORE`，`total` 取当时的
`count_remaining`）。**新增回填不需要真的改 schema**：写一个 `up` 为空的迁移专门用来登记即可。作业代码是随应用
维护的活代码，不是冻结 SQL。**全新安装**走 `create_all_tables` 直接是最新 schema，不登记任何作业。
判断是不是新库（有没有 `images` 表）、建表与 `mark_as_latest` 在同一个 `BEGIN IMMEDIATE` 事务里
（`storage/mod.rs` 的 `create_schema_if_new`）：多条连接或多个进程同时首次打开同一个库时只有一个建表，其余按
busy_timeout 等它提交，再按已有库走 `run_pending`。之后 `Storage::init()` 补的收藏 / 隐藏画册与官方插件源三行
种子插入带 `ON CONFLICT(id) DO NOTHING`，并发时不撞唯一约束。

`backfill_jobs`：

```sql
CREATE TABLE IF NOT EXISTS backfill_jobs (
    id            TEXT    PRIMARY KEY,
    introduced_at INTEGER NOT NULL,
    cursor        INTEGER NOT NULL DEFAULT 0,   -- 已处理到的 rowid
    processed     INTEGER NOT NULL DEFAULT 0,
    total         INTEGER,
    done          INTEGER NOT NULL DEFAULT 0,
    attempts      INTEGER NOT NULL DEFAULT 0,
    last_error    TEXT,
    updated_at    INTEGER NOT NULL
);
```

## v049：媒体类型规范化与索引

v049 在同步迁移事务内创建 `idx_images_type`，并一次性修正 `images.type` 的空值、首尾空格、大小写和缺失主类 / 子类。
迁移规则自包含，不依赖运行时格式表，也不归并已合规别名（`image/jpeg` 保持原样）。之后所有生产写入经 Rust
`normalize_stored_media_type`；格式表外 ASCII 输入有 SQL / Rust 规则逐条比对测试，另有迁移幂等与执行计划回归。
发布态回填注册表没有作业读写该列，`min_backfill_version` 为 `None`；新库在 `init` 同步创建索引。
遗留 schema 默认值 `image` 保留，但生产写入必须显式提供规范化值。分页索引用法见 `../provider-dsl/RULES.md` §2.2。

## v051：WPE 行的目录哈希（回填作业 `wpe_dir_hash`）

v051 是空迁移，只为登记回填作业 `wpe_dir_hash`（`backfills/wpe_dir_hash.rs`）。WPE 壁纸行（`type` 以 `x-wpe/` 开头）的
`hash` / `size` 原来取入口文件，现在入库统一写**目录哈希**与目录总字节数（`wpe::dir_hash`，见
[`../wpe/WPE_IMPORT.md`](../wpe/WPE_IMPORT.md) 第四节），下载到本机已有的壁纸靠它判重；作业把存量行重算成同一口径。

- 候选：`id > 游标 AND type GLOB 'x-wpe/*'`（走 `idx_images_type`），每批 4 行——一行是一个目录，可能有几个 GB。
- 不持有连接读盘算 `digest_dir`，再在 `ctx.commit` 里 `UPDATE images SET hash, size WHERE id = ? AND local_path = ?`
  （读盘期间行被删或改指别处时不写）。`size` 变了的行带 `{ size }` 字段补丁。
- 目录缺失或读不了的行原样跳过并 `warn!`，不算失败。重算幂等：v051 之后入库的行算出来还是同一个值。
- `platforms: || true`：目录哈希不受 `wpe` feature 门控；Android / Web 没有 `x-wpe` 行，一批空跑即完成。
- 只读写 `hash` / `size`（v051 之前就存在的列），没有迁移依赖它（`min_backfill_version` 为 `None`），所以只在进入界面后由
  `BackfillService` 后台跑；CLI 本地模式不跑；全新安装不登记。
- **作业跑完之前，存量行按目录哈希查不到**：这段时间里下到本机已有的壁纸会多落一份（回归文档里有记）。

## v052：色盘、色桶与关系表（回填作业 `image_palette`）

v052 给按颜色排序建存储：列 `images.palette`（色盘 JSON 文本，`NULL` = 没有）、色桶表 `color_buckets`（主键是 rgb）、
关系表 `image_color_distances(image_id, bucket_rgb, distance)` 与排序索引 `idx_image_color_distances_bucket`。
表的含义、距离的算法与「每张图对每个色桶恒有一行」的不变量见 [`../gallery/COLOR_PALETTE.md`](../gallery/COLOR_PALETTE.md)，
这里只记迁移与作业本身。

迁移（`v052_image_palette.rs`）在一个 `IMMEDIATE` 事务里做五步，各步幂等：

1. `images` 没有 `palette` 列时 `ALTER TABLE … ADD COLUMN palette TEXT`（用 `pragma_table_xinfo` 判断）。
2. 执行 `COLOR_TABLES_DDL`（`IF NOT EXISTS`）。
3. 写 12 个基本色桶（`seed_builtin_color_buckets`，`INSERT OR IGNORE`）。
4. 给存量图铺行：`INSERT OR IGNORE … SELECT i.id, b.rgb, 65536 FROM images i CROSS JOIN color_buckets b ORDER BY i.id, b.rgb`。
   65536 是「没有色盘」的距离，所以升级后按颜色排序立刻可用，只是存量图全部排在最后。`OR IGNORE` 保证重跑不覆盖
   已经算出来的距离。
5. 建排序索引。放在铺行之后：关系表是 `WITHOUT ROWID`，按主键顺序追加最快，此时还没有二级索引要维护。

DDL、索引与种子放在 `migrations/mod.rs`，`init::create_all_tables` 共用；有测试核对「全新建库」与「旧库 + v052」的
列定义、表与索引、色桶行一致。全新安装没有存量图，不铺行、不登记作业。

作业 `image_palette`（`backfills/image_palette.rs`）把铺的 65536 改写成真实距离：

- 候选：`id > 游标 AND palette IS NULL`，每批 32 行。只处理没有色盘的行——v052 之后入库的图在 `Storage::add_image`
  里已经带着色盘。进度的总数同样是 `COUNT(*) WHERE palette IS NULL`。
- `with_conn` 取候选（`PaletteSourceRow::query`；`x-wpe/web`、`x-wpe/scene` 的行另读 `metadata.data` 里的
  `project.json` 原文取 `schemecolor`）→ `block_on` 里不持有连接逐行 `PaletteSourceRow::compute`（即
  `media::palette::compute_for_row`，来源规则与入库相同；Android 的 `content://` fd 处理只在它里面）→ `ctx.commit` 里
  逐行 `store_recomputed_palette`：`UPDATE images SET palette = ? WHERE id = ? AND local_path = ? AND palette IS NOT ?`，
  改到行了才 `write_color_distances`（读盘期间行被删或改指别处时不写）。这三步都在 `storage/images.rs`，整理的
  「重新计算代表色」调的是同一份（见 `../gallery/COLOR_PALETTE.md`）。
- 算出色盘且改到行的图各带一条 `{ id, palette }` 字段补丁；前端字段依赖表里 `palette` 只让按颜色排序的视图刷新，
  其它视图只打补丁（已打开的详情自己补上色带）。
- 算不出色盘的行（文件不在、格式解不了）保持 `NULL` / 65536，不算失败、**不重试**；一批全都算不出时本批没有写入，
  进度由 `run_to_completion` 提交。之后要补算由用户在整理里勾「重新计算代表色」。
- `platforms: || true`：图片用 `image` crate，视频用 FFmpeg（除 iOS 外都有）；`wpe::properties` 不随 `wpe` feature 门控。
- 只读写 v052 引入的列与表以及此前就存在的列，没有迁移依赖它（`min_backfill_version` 为 `None`），只在进入界面后由
  `BackfillService` 后台跑；CLI 本地模式不跑。忙碌卡片副标题是 `header.backfill.image_palette`。
- 以后若有迁移要改 `images.palette` 的格式或关系表的结构，必须用 `min_backfill_version: Some(52)` 先排干它。

## v053：视频缩略图换成首帧（回填作业 `video_thumbnail_frame`）

空迁移，只登记作业。桌面的视频缩略图从 2.5 s H.264 短片 / WPE 视频的作者 `preview.*` 改成首帧 JPEG
（`compress::generate_video_thumbnail`），作业把存量行换过来。Android 的缩略图仍是 10fps GIF，作业在那里对每行都跳过、一批批空跑完。

- 候选是 `type GLOB 'video/*' OR type = 'x-wpe/video'`（走 `idx_images_type`），每批 8 行；分母是全部视频行。
- 普通视频从原文件（Android 是 `content://`）解首帧，缩略图已是 `.jpg` 且不等于原文件的跳过；WPE 视频从 `compatible_path`
  解，缩略图已是 `thumbnails_dir` 里的 `.jpg` 的跳过。重跑幂等。
- 解码不持有连接；写回 `UPDATE … WHERE id = ? AND thumbnail_path = <旧值>`，期间被别处换过的不写、删掉刚生成的文件。
  提交后对写成功的行调 `remove_thumbnail_file_if_needed` 删旧文件（只删 `thumbnails_dir` 内的，作者 `preview.*` 不动），
  并发 `thumbnailPath` 字段补丁。
- 解不出首帧（原文件不在、缺解码器）的行保留旧缩略图、不重试；前端两种形态都能显示，要重做就用整理的「重新生成缩略图」。
- 只读写 `thumbnail_path`（引入前就存在的列）。

## 执行模型

作业按批推进。作业拿到的不是裸 `&Connection`，而是 `BackfillCtx`：

- `with_conn(|conn| …)`：按需短暂取连接（后台阶段锁 `storage.db`，闭包返回即释放），不开事务。
- `block_on(fut)`：在同步作业里跑异步（转码等），调用期间不持有连接。阻塞阶段在作用域线程里临时建
  current_thread runtime（调用方可能已在 runtime 里，如 CLI 的 `#[tokio::main]`、web 的 `block_on`）；
  后台阶段用 tokio `Handle`（与整理服务一致）。
- `commit(|conn| -> BatchOutcome)`：在一个 `BEGIN IMMEDIATE … COMMIT` 里执行本批写入，并在**同一事务**内把
  `cursor` / `processed`（以及 `next_cursor = None` 时的 `done = 1`）写回 `backfill_jobs`。每批至多一次；
  本批没有写入时由 `run_to_completion` 只提交进度。

由此：崩溃后从游标续跑、已提交的批不重做；批间释放写锁，用户写入可以穿插；重 IO 作业可以「取一批候选 →
释放锁做转码 → 再取锁提交」，而不是抱着写锁转码。提交失败时作业应自行清理本批产生的派生文件。

`run_batch` 返回 Err 视为基础设施错误：`attempts += 1`、记 `last_error`，进度停在最后一次提交，下次启动重试。
游标未推进（`next_cursor == Some(cursor)`）也按错误处理，防止死循环。逐行可恢复的问题（文件缺失、探测失败）
应在作业内跳过并记日志，不要返回 Err。

## 依赖：`min_backfill_version`

`Migration.min_backfill_version: Option<u32>` 表示「`introduced_at ≤ 该值` 的全部回填必须已完成，我才能执行」。
`run_pending` 的流程：

1. 按序走待执行的 schema 迁移；
2. 遇到带 `min_backfill_version` 的迁移，先**同步排干**它要求的未完成作业（阻塞集），进度经 `StartupProgress`
   上报给启动页；当前平台跑不了的被要求作业直接标记 `done = 1`（`last_error = 'skipped: …'`）——依赖它的迁移
   即将改动它读写的列，它之后不能再运行；
3. 执行迁移，**登记**它引入的作业，再推进 `user_version`（登记失败时下次启动重跑该迁移，迁移幂等、登记幂等）；
4. 全部跑完后 `user_version == LATEST`，剩余未完成作业交给 `BackfillService` 在后台按 `introduced_at, id` 顺序逐个跑。

**不变量**：回填只读写它引入时就已存在的列；之后任何想改动这些列的 schema 迁移必须用 `min_backfill_version`
先排干它（排干后它不再运行）。阻塞集只含被显式要求的作业，不是「所有更老的」，跨多版本升级不会无谓等待。

**调试**：`KABEGAME_BACKFILL_SYNC_THROUGH=<version>` 把阻塞集扩大到 `introduced_at ≤ version`（已是最新版本时
也会排干），用来真机验证阻塞 UI，不必给用户发一个假依赖。

## 平台门控

`platforms()` 在 `pending_jobs` 过滤时生效（阻塞与后台两阶段一致）。被门控跳过的作业保持 pending、不计 attempts，
等到能跑的平台再跑（例外见上：被依赖时标记跳过）。

## 进程边界

- **主程序（桌面 / Android）**：阻塞阶段在 `Storage::new()` 里（重型初始化线程），后台阶段由 `BackfillService`。
- **CLI 本地模式**：共用 `Storage::new()`，只跑阻塞阶段然后执行命令、退出；不启动后台服务，未完成作业留给下次主程序。
  `init_global_read_only`（`pathql query`）只看 `user_version`，不受影响。
- **web 服务进程**：监听前顺序初始化完，随后照常启动后台服务。

## 后台服务与忙碌卡片

`BackfillService::start_pending(storage)`（须在 tokio 上下文调用，进程内只启动一次）读一次待办列表，把全部作业放进
内存状态（排队中的 `running = false`），在 blocking 线程池里逐个 `run_to_completion`：

- 每个作业开始时 `emit_busy_tasks_change("backfill")` 唤醒前端快照轮询（遵循 `cocs/ui/BUSY_TASKS_POLLING.md`：
  进度只更新内存状态，不发高频事件）；
- 每批有图片字段补丁则 `emit_image_patches`（前端 `images-change` 补丁窗口合并）；
- 作业结束（成功或失败）从状态移除并发 `backfill-finished { id, processed, total, error }`；失败不阻塞后续作业。

前端 `get_busy_tasks_snapshot().backfills` → `useBackfillStore`，`BusyBackfillCard` 标题固定「更新数据库」，
副标题取 i18n `header.backfill.<id>`、缺省回落 id；排队中的作业显示「排队中」。`backfill-finished` 带 error 时 toast。
IPC `status` 附带 `backfillPending`（只增字段，不升 `IPC_PROTOCOL_VERSION`）。

## 启动统计刷新（`ANALYZE`）

主程序每次启动都在 schema 迁移之后、读连接打开之前跑一次完整 `ANALYZE`，有迁移、没迁移、新库走同一处；启动页显示 `analyze` 阶段。

- **只有主程序跑**：桌面、Android、Web 经 `Storage::init_global_for_app`。CLI 与测试用 `Storage::init_global`，不跑：CLI 每条命令是一个短进程，
  循环调用时不该每次付一遍全库分析。`pathql query` 的只读 Storage 直接读主程序写好的统计。
- **放在 Storage 打开流程里**：读连接在之后才打开，直接读到新统计，不用处理已打开连接的统计重载。
- **失败不致命**：只 `warn!`，启动继续。没有统计时规划器照常工作。
- **用完整 `ANALYZE`**：`PRAGMA optimize` 与 `analysis_limit` 只写 stat1，低选择性列估不准，还会清掉已有 STAT4。
- **新库**：空表写不出统计，第一次运行没有统计，下次启动才有。过滤形态在两种情况下都要能接受，见 [`../provider-dsl/RULES.md`](../provider-dsl/RULES.md) §2.2。
- **耗时**随库大小增长，每次启动都要付；日志有 `ANALYZE finished in N ms`。实测数字见 `versions/` 对应版本的回归文档。

## 三段式启动与启动页

```
setup (主线程)
 └─ init_pre：init_fast_globals（Settings / i18n / 事件广播）→ 事件循环与转发
              → startup-progress 转发 → 非 --minimized 时 create_main_window → CEF relaunch 处理器
 └─ spawn "kabegame-init" 线程，setup 立即返回
      ├─ init_heavy_globals：PluginManager → Storage（迁移 + 阻塞回填 + ANALYZE）→ 调度器 → 各 Service
      ├─ run_on_main_thread_sync(init_post)：托盘、壁纸控制器、下载 worker、IPC / Web 服务、插件缓存 …
      ├─ BackfillService::start_pending
      └─ startup_state = Ready（任一步 Err → Failed{message}）
```

- `startup_state` 是 core 里的 `tokio::sync::watch` 单例，进入 `Ready` / `Failed` 后不再变化。app 层把它转成
  `startup-progress` 事件，并提供 `get_startup_state` 命令（只读快照，不碰 `Storage::global()`）。
- 前端 `bootstrap/app.ts` 在样式与平台 class 处理之后，非 web 先 `runInitScreen()`：挂一个最小 Vue app
  （根组件 `InitScreen.vue`，只注册 `ElProgress`），**先监听 `startup-progress` 再取 `get_startup_state`**（避免中间
  到达的 ready 丢失）；收到 `ready` 后 `unmount()`，再按原方式创建并挂载主界面。主界面所有 store 在 mount 时的
  invoke 因而都发生在全局单例就绪之后，主界面代码不需要任何门控。
- 启动页**不** `app.use(i18n)`：vue-i18n 在 `app.unmount` 时会 dispose 全局 composer 的 effect scope，共用同一个
  i18n 实例的主界面会因此失去语言响应性。启动页直接用 `i18n.global.t`，语言由 `get_language` 设定。
- 不用模块顶层 await：构建 target（es2021 / safari13）不支持，改为 `runInitScreen().then(mountMainApp)`。
- `Failed`：启动页显示错误与「退出」按钮（`exit_app`，全局单例未就绪时也安全）；没有主窗口（`--minimized`）时
  回落原生错误对话框。`init_pre` 本身失败仍走 setup 里的致命错误对话框。
- Android 共用同一个 bootstrap：主 webview 若在 setup 返回前已创建就能看到进度，否则启动页一闪而过；
  web 服务端在监听前已初始化完，`IS_WEB` 直接跳过启动页。

## 新增一个回填的步骤

1. 在 `migrations/backfills/` 写作业模块，导出 `pub(crate) const JOB: Backfill`；候选查询带「仍需处理」条件，
   写入经 `ctx.commit`，有派生文件时提交失败要清理。
2. 在 `backfill.rs` 的 `BACKFILLS` 登记；`introduced_at` 指向一个迁移（可以新写一个 `up` 为空的迁移）。
3. 若后续迁移要改动它读写的列，给那个迁移声明 `min_backfill_version`。
4. 补 i18n `header.backfill.<id>`（五种语言）。
5. 注册表测试会检查：`introduced_at` 对应某个迁移且 ≥ 48、`min_backfill_version < version`、id 唯一。

## 历史验证

框架落地时用两个临时作业做过 dev 真机验证（之后已删除；发布态的第一个作业是 v051 的 `wpe_dir_hash`）：
`metadata_search_terms_rebuild`（v048 登记，为无映射的 metadata 按默认规则重建 `metadata_search_terms`；
已知取舍：插件曾用 `searchTexts` 自定义过的行会按默认规则重建，下次插件升级的 `provideSearchTextList` 再覆盖）
与 `image_compatible_path`（v049 空迁移登记，非 Android，复用整理的逐行兼容副本生成；每批遇到第一个真正生成的
副本就提交，强杀时最多留下一个未落库的副本文件）。`wallpaper_compatible_path` 是惰性生成的，不做回填。
