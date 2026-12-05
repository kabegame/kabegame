# 本地文件夹同步

本地文件夹同步由两条彼此解耦的管道组成：`fs_listener` 负责把操作系统文件事件收敛成
路径集合，`synchronizer` 负责分类、排队和执行。监听层不解释 Create/Delete/Modify，也不直接
访问图片库；执行层收到一批路径后再读取磁盘现状，因此重复事件、乱序事件和
Create→Delete 抵消都归结为同一次 `stat`。

## 事件管道

Linux inotify、Windows `ReadDirectoryChangesW` 与 macOS FSEvents 都上报完整路径和可选的
文件/目录提示。listener 按路径做集合并集，提示冲突时降为 `Unknown`；尾随静默 1500ms 后
发车，连续写入最多等待 5000ms。内核事件队列溢出只记日志，不触发全量扫描。

listener 同时订阅画册增删改事件并维护直接目录监听。新子画册建立后，同步器会调用带 ack 的
`reconcile_now()`，确认监听已就位才投递首次全量任务，避免监听建立窗口内的文件变化丢失。

## 执行管道

每个画册有一个串行 slot，slot 可同时积累一条全量请求和一组 diff 路径。worker 取任务与置空闲
状态都在同一把锁内完成，在飞期间到来的路径会排到下一趟，不会因 `try_lock` 或有限重试被丢弃。
所有画册共用 `available_parallelism()` 个许可；扫描、SQLite 与 `stat` 所在任务统一通过
`spawn_blocking(handle.block_on(..))` 执行，不占用 Tokio worker。

非派生全量请求（Manual、System、Event）会抢占同画册的在飞任务；请求需要向下同步时，也会
取消子树内的在飞任务并清空旧待办。Startup 与 Spawned 只合并排队。被抢占任务仍发 finished
事件，但带 `preempted: true`，前端不显示取消提示。

## 全量与 diff

一个全量任务只扫描一个目录。目录 mtime 没有越过 `lastSyncedAtMs` 时不登记运行卡片、不读取
本层文件，只列出直接子目录并按 `descend` 派生任务。需要扫描时，文件进度按本层条目数计算；
子目录分别投递新任务，最大深度沿用 `DEFAULT_MAX_DEPTH`。

| 触发来源 | 任务 | 向下策略 |
| --- | --- | --- |
| 应用启动 | Full | shallow=`none`，recursive=`createMissing` |
| 右键同步 | Full | 菜单分别对应 `none` / `existing` / `createMissing` |
| Albums 刷新 | Full | 只同步当前画册一层（`none`） |
| 新建画册、切换同步模式 | Full | 按所选模式 |
| 事件中新目录 | Full | 新画册首次扫描，`createMissing` |
| 普通文件事件 | Diff | 只处理本批路径 |

diff 对存在的媒体文件复用 `import_one`（WPE 壁纸子目录走 `sync_wpe_dir`，见下「WPE 壁纸子目录」），对消失文件调用
`delete_images_with_events(ids, false)`。若文件父目录也已不存在，则认为它属于整目录删除事件，
跳过图片删除并交给目录规则处理。

## WPE 壁纸子目录

桌面构建（`wpe` feature）里，同步目录下的 Wallpaper Engine 壁纸目录按「文件」对待：整个目录是父目录画册里的一行
`x-wpe/*`，不建子画册。判定是 `sync::is_wpe_entry`：`project.json` 可读、类型受支持（`is_importable_wpe_dir`），并且
**没有以它为 `sync_folder` 的画册**——旧版本已经为它建了子画册的目录保持原样，照常按子画册同步里面的文件，不做迁移。

- **全量**：`FullDirHook::on_subdir` 对壁纸目录调 `sync_wpe_dir`，不放进待建子画册的列表。已入库的行只保证成员关系并从
  待删候选里拿掉；未入库的调四个入口共用的 `ingest_wpe_dir`（`dedup_by_hash = false`：磁盘上有几个目录就有几行，
  见 [WPE_IMPORT.md](../wpe/WPE_IMPORT.md) 第四节）。处理失败时本轮跳过 finalize（与文件导入失败一样），
  免得把还在磁盘上的目录解除关联。
- **快速路径**（目录 mtime 未变）不读本层，只列子目录派生任务：`handle_subdirs` 在补建缺失子画册时同样跳过壁纸目录。
  也因此，**存量同步目录里的壁纸子目录要等该目录下一次变化才会被识别**，不为此强制全量重扫。
- **监听批次**（`fs_batch::process_batch`）：新目录是壁纸目录时不建子画册；送进 diff 的路径从「媒体文件」放宽到
  「媒体文件 / 壁纸目录 / 已消失但库里有 WPE 行的路径」。`run_diff` 对壁纸目录调 `sync_wpe_dir`，对消失的路径照旧按路径
  查行并删除（只删记录）。
- **目录内部的变化忽略**：监听只上报同步目录的直接子项，壁纸目录自己不是被监听的目录；它的 mtime 变化最多让 diff 再看
  一眼这个目录，行已存在即无事发生。目录内容变了不会重算哈希。
- **整个目录消失**：监听批次按路径删行；全量同步的 finalize 发现行的 `local_path` 不存在同样删行。只删记录。
- 本地导入把壁纸目录复制进同步目录时（拖入文件夹画册），复制先落在隐藏的 `.kabegame-part-<uuid>`（`project.json` 最后
  复制），改名后才是一个壁纸目录；同步与导入谁先入库都可以，后到的一方按路径命中已有行。

## 删除语义

- 文件消失：删除 `images` 行，但绝不删除磁盘文件。
- 文件夹消失：删除对应画册及其子树，只解除 `album_images` 关联，保留全部图片行；根画册同样
  删除。`rm -r` 产生的逐文件事件不会改变这条规则。按「文件」对待的 WPE 壁纸子目录没有画册，
  它消失时走上一条：删除它那一行。
- 拔盘或临时卸载会表现为根目录 `NotFound`，因此也会删除画册。图片仍留在图库，但原本的画册
  结构不会自动恢复；这是选择“磁盘现状为画册关系真源”的明确风险。
- `Denied`、`NotADir` 和其他 IO 错误不删画册，仍写入 `folder_status`。

## 手动增删

文件夹画册的成员关系仍以磁盘目录为唯一真源，但 UI 提供两条作用于磁盘的手动路径：

- 在网格中按 `Delete` 会把 album adapter 的 `remove` 命令委托给 `deleteFile`，经
  `batch_delete_images` 把源文件移入回收站；右键菜单继续隐藏“从画册移除”，只显示“删除文件”。
  无确认框的上划手势不会删除磁盘文件，仍提示改用 `Delete` 或右键操作。
- 向文件夹画册拖入文件或文件夹会打开本地导入弹窗，预填输出画册为该画册、勾选递归，并带上复制进同步目录的参数
  （已在 `sync_folder` 直接下级的项去掉，见 [文件拖入](../ui/FILE_DROP_ZONES.md)）。确认提交后创建一个
  `local-import` 任务：`outputAlbumId` 指向该画册，任务级 `outputDir` 设为 `sync_folder`，并传入 `recursive`、
  `copy_to_dir: true`；提交前改了输出画册就不再复制，按普通导入处理。文件夹
  递归展开后扁平复制进同步目录，导入结果立即入库并挂到画册，不必等待下一轮同步。拖入的文件夹
  本身（或它里面的某个子目录）是 WPE 壁纸目录时，整个目录原样复制进同步目录并作为一行入库。

复制进同步目录的文件（以及下载目录与 `sync_folder` 重叠时下载器新建的文件）从创建起就带着
下载占用标记（Unix `flock`、Windows share mode，见
[下载流程](../downloader-tasks/DOWNLOADER_FLOW.md)「目标文件占坑与占用标记」），守卫持有到图片行
写入完成。`import_one` 只在新文件分支（`find_image_by_path` 未命中）调用
`is_occupied_for_download` 探测：命中就放弃本次导入（返回未写入），由下载器入库后按直接父目录
补挂进对应文件夹画册；未命中时再按路径查一次（标记在入库之后才解除，探测时已无标记说明
下载器若有已经入库），避免与刚结束的下载抢同一个 `local_path`。之后的监听或全量同步按路径命中
已有图片，`add_images_to_album_silent` 不会重复挂载。数据库层的写守卫没有放开：普通“加入画册 /
从画册移除”对 `local_folder` 仍然只读，只有上述删除磁盘文件、local-import 复制入同步目录与下载器
补挂新建文件的专用流程能够改变成员。

## 运行态与提示

任务开始后满 1500ms 才进入 `FolderSyncService` 的可见快照并显示卡片，卡片展示本目录真实
百分比。finished/toast 以单个任务为单位：错误、用户取消、目录删除、手动快速跳过和实际变化
分别提示；抢占静默。Manual 即使在卡片出现前因目录未变化而跳过，也会收到 finished 反馈。

`make_visible` 只把任务标为可见并发送一次 `busy-tasks-change` 唤醒事件；后续 `update` 只修改
`FolderSyncTaskState`，不再维护 200ms 事件节流，也不发送逐任务进度事件。前端的通用 busy
轮询器每 500ms 读取 `get_busy_tasks_snapshot.folderSync` 并整表替换，任务从快照消失即收尾；
`folder-sync-finished` 只承担 toast、取消/错误信息与抢占静默。
