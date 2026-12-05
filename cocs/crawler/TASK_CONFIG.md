# 收集弹窗与三层配置（task config）

## 1. 三种配置的包含关系

```
plugin config（插件变量 JSON，后端格式）
  ⊂ task config（一次收集任务的全部参数）
      ⊂ 自动任务 config（= task config + 自动/定时配置，即 RunConfig）
```

- **plugin config**：插件脚本读到的 `userConfig`，键值由 `package.json.kbConfig` 决定。
  checkbox 在后端是完整对象 `{ a: true, b: false }`，表单内部用数组 `["a"]`（`normalizeVarsForUI` / `expandVarsForBackend`）。
- **task config**：`TaskConfig`（`apps/kabegame/src/stores/crawler.ts`）——
  `pluginId` / `userConfig` / `outputDir` / `httpHeaders` / `outputAlbumId` /
  `maxConcurrentDownloads` / `isDryRun` / `retryCount`。并发字段为 `null` 时跟随应用全局下载并发；`isDryRun`
  是本次任务的冻结参数，空跑时仍执行插件逻辑、请求、翻页、日志与进度，但不下载、不入库；
  `retryCount` 是失败重试次数（0 关闭，1–10），见 §8。
- **自动任务 config**：`RunConfig`，等于 task config 再加 `name` / `description` / `url` /
  `scheduleEnabled` / `scheduleSpec` / `schedulePlannedAt` / `scheduleLastRunAt`。
  用户保存的配置一律是这一层，「保存为配置」恒为 `scheduleEnabled: false`。

## 2. 插件变量的转换、合并与校验

职责边界是「入口转换，后端定语义」：主应用把控件的空表示转换为 `null`，CLI 把 `key=value` 字符串转换成声明类型；两者都不自行决定最终默认值。`build_effective_user_config_from_var_defs` 是唯一的合并、链式 `when` 过滤和校验入口。

合并顺序从高到低为：本次提交 config → `default-configs/<id>.json` 的 `userConfig` → 插件字段 `default` → 隐式空值。显式 `null` 算已提交，不继续回落。隐式空值中 boolean 为 `false`，其他类型为 `null`。未在 `kbConfig` 声明的扩展键继续原样透传，以兼容内建本地导入等调用方。

合并后按不动点计算 `when`：每轮只让当前仍可见的字段参与条件匹配，隐藏一个字段会使依赖它的下游字段继续隐藏。隐藏字段从最终对象中删除；依赖图成环在插件解析与安装阶段直接拒绝。剩余值只允许是声明类型的规范值或 `null`，`required: true` 和 boolean 不接受 `null`。options 的 `variable: ""` 是合法选项，不按空值处理。

`start_task` 在建任务前完成上述处理，并把最终快照写入 `TaskInfo.user_config`；因此用户之后修改默认配置不会让既有任务漂移。调度器运行前再次用当前插件定义校验该快照，插件升级使旧任务失配时任务直接失败。

### 路径类变量的冻结解析

`user_config` 里 `path` / `file` / `folder` / `file_or_folder` 的值是**用户选择的宿主路径（Android 为 `content://`）**，数据库永远保留这个原值。调度器 `freeze_task` 在配置合并 / 校验之后调用 `input_mounts::resolve_input_mounts`：

- 桌面：必须是绝对路径 → `canonicalize`（不存在即报「配置不合法」）→ 按声明类型检查 `is_file` / `is_dir`；`path` / `file_or_folder` 两者都接受。
- Android：只接受 `content://`；`folder` 类型或目录 URI 直接报错（「Android 暂不支持文件夹类型的插件变量」）；文件经 `ContentIoProvider.open_fd` 得到 fd，挂载 `/proc/self/fd/N`，文件名取 `get_display_name`。
- 内建插件（`local-import` / `webpage`）跳过，它们直接用宿主路径。
- 变量 key 不能含 `/`、`\` 或为 `.` / `..`；文件名不可用时退回 `file`。

解析结果作为 `TaskParams.inputs` 交给 `Task::try_new`，后者把它挂到 `PluginVfs` 的只读 `input` 挂载点，并**就地改写 `params.config[key]` 为虚拟路径**（文件 `/{handle}/input/<key>/<文件名>`、文件夹 `/{handle}/input/<key>`）。V8 的 `custom.<key>` 与 WebView bootstrap 烘焙的 vars 都读取这份 config，因此两端一致且都不接触宿主路径。改写只发生在运行时 `TaskParams`，不写回任务记录。

## 3. 全局唯一的 taskConfig 与「先写再打开」

core crawler store 只存一份：

```ts
const taskConfig = ref<TaskConfig | null>(null);
const taskConfigRevision = ref(0); // 仅外部写入递增
function setTaskConfig(cfg: TaskConfig | null) { taskConfig.value = cfg; taskConfigRevision.value++; }
```

插件表单（`CrawlerTaskForm`，挂在收集弹窗 `collect/CollectDialog`「网络」组的插件来源下）对来源无感：它不接收 props 配置、不读 lastRun、不区分入口，表单控件直接绑定
`crawlerStore.taskConfig` 的字段，用户编辑即就地修改全局对象——所以关闭再打开「自然就是上次的值」。

四条通路：

| 通路 | 入口 | 做法 |
| --- | --- | --- |
| 1 | 任务「再次执行」（抽屉右键 / 任务详情页 header） | `await writeTaskConfig(taskConfigFromTask(task))` 再 `collectDialogs.openNetwork("plugin")`；两处共用 `useTaskRerun` |
| 2 | 其他任何方式直接打开（「开始收集 → 网络」停在上次的来源） | 不写，直接 `openNetwork()` |
| 3 | 首次打开、无上次值 | 同 2（`taskConfig` 为 `null`，弹窗只显示插件选择器） |
| 4 | 自动配置卡片「以此配置运行」 | `await writeTaskConfig(taskConfigFromRunConfig(cfg))` 再 `openNetwork("plugin")` |

通路 4 **不写配置 id、任务不关联该配置、也不回存原配置**：它只是把该配置的 task 部分当作参数初值；
要改原配置走卡片「更多 → 编辑」。

## 4. 唯一写入口与优先级

app 侧 `apps/kabegame/src/composables/taskConfig.ts` 是唯一的写入口：

```ts
writeTaskConfig(input)  // 读插件定义 + fetchPluginUserDefault，整体替换 store 值并 revision++
```

`resolveTaskConfig(input, userDefault, defs)` 是**无副作用纯函数**，优先级：

- **vars 逐 key**：`入参有效值 > 用户默认有效值 > 插件声明 default`
  （复用 `validateVarValue`；入参无效值回落到用户默认；显式 `null` 抑制默认值填充）。
- **整字段**：`outputDir` / `httpHeaders` / `outputAlbumId` 直接 `input ?? userDefault ?? 空`，
  `""` 与 `{}` 也算显式值，不回落到用户默认。
- **任务并发**：`maxConcurrentDownloads` 只取本次入参，缺失或显式 `null` 都表示跟随全局；
  它不属于插件用户默认配置，不能从 `userDefault` 继承。
- **空跑**：`isDryRun` 同样只取本次入参，缺失为 `false`，不从 `userDefault` 继承；再次执行和
  `RunConfig` 回填原值，推荐配置导入/导出保留该字段，供定时站点结构检查使用。
- **失败重试**：`retryCount` 只取本次入参，缺失为 `0`，不从 `userDefault` 继承；再次执行回填任务配置的
  次数（不是第几次），`RunConfig` 回填原值。它和并发一样属本机偏好，推荐配置不导出、不参与「已导入」比较，导入时为 0。

弹窗内改选来源插件本身也是一次写入：`writeTaskConfig({ pluginId })`，
于是 vars / outputDir / headers 取「用户默认 > 插件默认」。

## 5. revision 重建与链式 `when`

`PluginConfigForm` 的 v-model 是**后端格式**的 plugin config，内部持有 UI 格式；
父级以 `:key="taskConfigRevision"` 重建它——**只有外部写入才重建**，用户编辑不触发循环。

`when`（字段级与选项级）按链式可见性控制显隐/可选，不改 store：

- 字段级 `when` 通过不动点迭代计算；上游隐藏后，下游即使值仍留在 store 也会继续隐藏。隐藏字段的原值留在 `tc.userConfig`，依赖项切回来时原值重新出现；
  只有切换插件（整体替换）才清掉。
- 选项级 `when` 只读取当前可见字段组成的值视图，并用派生只读的 `effectiveVars = withCoercedOptions(uiVars, defs)` 供展示：
  当前值不可选时界面显示回退值，但 store 里的原值不动；用户一旦手动选择才写回。
- **提交时裁剪**：`buildSubmitUserConfig` 按真实表单结构产出提交用 plugin config——
  选项回退 → 只保留当前可见字段 → 转后端格式，被隐藏的字段不传给插件脚本。

## 6. Dialog 交互

收集弹窗只有一个组件 `collect/CollectDialog`：按 `openGroup` 显示「本地」或「网络」一组，顶部分段切换来源，
每个来源一个面板；来源的标签、主按钮文字、面板与 props 登记在它的 `SOURCES` 表里，各平台可用的来源见
`stores/collectDialogs.ts` 的 `SOURCES_BY_GROUP`。桌面是 `Dialog`，紧凑档是 `AndroidDrawer`，两者经 VueUse
`createReusableTemplate` 共用正文与底部按钮（紧凑档的「本地」仍是 MediaPicker，不开这个弹窗）。面板只画正文，经
`defineExpose` 交出 `panel.ts` 的约定（`submit` / `canSubmit` / `submitting` / 可选的 `hint` 与左下角次要按钮
`secondary`），提交成功后 emit `done`；宿主不认识具体来源。

「本地」组的打开入口在 `stores/collectDialogs.ts`：`openLocal(来源?, 初始参数?)` 每次打开 `openSeq++`，宿主以它为 key
重挂面板，所以每次打开都从干净的草稿开始；「再次执行」的初始参数 `LocalImportInitialConfig`（`paths`、`recursive`、
`outputAlbumId`、`isDryRun`，文件夹画册另有 `copyToDir` + `outputDir`）只在那一次打开时生效。文件拖入走另一个入口
`dropLocal(初始参数)`：「本地」没开时等同于 `openLocal("folder", 初始参数)`；已经开着时不重挂面板，只把 `paths`
追加进待追加队列 `pendingLocalPaths`，停在别的来源时切到「文件夹」，其余字段不用，已填的草稿不动。`LocalFolderPanel`
挂载时与队列变化时调 `takePendingLocalPaths()` 取走并按路径去重追加；用队列是因为面板第一次切到那个来源才挂载，
挂没挂载都走同一条路。`openLocal` 开头清空队列。拖入的分类、画册预填与提交规则见
[../ui/FILE_DROP_ZONES.md](../ui/FILE_DROP_ZONES.md)。

每个面板的正文顺序固定为「详细配置 → 任务设置 → 高级设置」，后两段是共用组件 `crawler/TaskCommonSettings`：

1. **详细配置**（最上）：插件来源是选择源 + 插件变量；网页是地址 + 插件变量；文件夹是路径与递归；WPE / Steam 是来源与条目。
2. **任务设置**：输出目录（紧凑档一律不显示）、输出画册（含「新建画册」）、任务最大下载并发（`MaxDownloadsField`：「跟随全局」开关打开时存 `null`，关闭时以当前全局值为初值显示 `KbNumber`）、空跑开关与失败重试（`RetryCountField`：开关关闭存 `0`，打开默认 3，`KbNumber` 限 1–10）。
3. **高级设置**（最下）：HTTP 头；所有高级字段都隐藏时整段不显示。

`TaskCommonSettings` 不走 emit：`settings` 是调用方的 reactive 对象（类型 `TaskSettings`，即 `TaskConfig` 去掉
`pluginId` / `userConfig`，缺省值由 `defaultTaskSettings()` 补齐），组件就地写字段；插件表单直接传全局 `taskConfig`。
各来源用 `hide-*` 只露出有意义的字段，被隐藏的字段保持调用方给的值、提交时由面板决定传不传：

| 来源 | 输出目录 | 输出画册 | 并发 | 空跑 | 重试 | HTTP 头 |
| --- | --- | --- | --- | --- | --- | --- |
| 插件、自动配置编辑框 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| 网页 | ✓ | ✓ | `hide-max-downloads` | ✓ | ✓ | 只在 V8 后端（`:hide-http-headers="!isV8"`，说明换成网页专用的） |
| Steam | `hide-output-dir` | ✓ | `hide-max-downloads` | ✓ | ✓ | `hide-http-headers` |
| 文件夹、WPE 本机 | `hide-output-dir` | ✓ | `hide-max-downloads` | ✓ | `hide-retry` | `hide-http-headers` |

新建输出画册的名字与父画册由 `TaskCommonSettings` 持有，名字的必填校验注册进面板的 `useForm()`。面板提交时
先 `form.validate()`，再 `await settingsRef.ensureOutputAlbum()`：选了「新建画册」就现场建好并把 id 写回
`settings.outputAlbumId`，名字为空或创建失败返回 `false`（已提示），面板不创建任务；「保存为配置」与自动配置编辑框保存前同样调用。
名字框里回车会当场建好并选中（提示「画册已创建」），提交路径不提示。

**没有选源时三段都显示**：任务设置/高级设置编辑的是插件表单里的本地草稿 `draft`（`reactive(defaultTaskSettings())`），
`taskConfig` 仍为 `null`；传给 `TaskCommonSettings` 的是 `tc ?? draft`。
一旦选到源，草稿随 `writeTaskConfig({ pluginId, ...draft })` 一并并入 task config，
不会白填。（已经选过源之后再换插件不带草稿，避免把上一个任务的目录/头带给新插件。）

其余交互：

- **header 右侧「运行配置」**：插件来源显示（登记表的 `runConfigsLink`），关闭弹窗后跳自动配置页。
- **footer 左下「保存为配置」**：插件表单经 `secondary` 交给宿主；弹名称 + 描述小对话框，写入 `addRunConfig({ ...tc, scheduleEnabled: false })`；
  未选插件时禁用。保存的内容与提交一样按可见字段裁剪，选了「新建画册」时先建好画册。
- **无运行配置下拉、无定时表单**：定时只在自动配置页编辑。
- 「开始收集」发起的任务一律是手动任务，**不带 `runConfigId`**；成功后关闭且不重置 `taskConfig`。

## 7. 相关代码

| 位置 | 职责 |
| --- | --- |
| `apps/kabegame/src/components/collect/CollectDialog.vue` | 收集弹窗：「本地」「网络」两组共用，桌面 `Dialog` / 紧凑 `AndroidDrawer`、来源分段、来源登记表 `SOURCES`、header 链接、footer 按钮 |
| `apps/kabegame/src/components/collect/panel.ts` | 面板与宿主的约定（`submit` / `canSubmit` / `submitting` / `hint` / `secondary`） |
| `apps/kabegame/src/components/crawler/CrawlerTaskForm.vue` | 插件来源的表单：选源、插件变量、未选源时的草稿、保存为配置、提交 |
| `apps/kabegame/src/components/crawler/TaskCommonSettings.vue` | 任务设置 + 高级设置（`hide-*`）、新建输出画册与 `ensureOutputAlbum` |
| `apps/kabegame/src/components/crawler/PluginConfigForm.vue` | 插件变量区（UI 格式 ↔ 后端格式） |
| `apps/kabegame/src/composables/taskConfig.ts` | `writeTaskConfig` / 优先级纯函数 / 翻译函数 / `TaskSettings` 与 `defaultTaskSettings` |
| `apps/kabegame/src/stores/collectDialogs.ts` | 收集弹窗当前打开的组、各平台可用来源（`SOURCES_BY_GROUP`）、上次的来源（localStorage）、再次执行的初始参数、文件拖入入口 `dropLocal` 与待追加路径队列 |
| `apps/kabegame/src/stores/crawler.ts` | `taskConfig` / `taskConfigRevision` / `RunConfig` 任务参数与实时并发命令 |

## 8. 失败重试

失败重试是任务级冻结参数，与空跑同级：插件来源、网页收集、Steam 拉取与运行配置提供开关，本地导入、WPE 本机导入与 CLI 不提供
（这些入口提交的任务 `retryCount` 恒为 0）。重试的本质是**用相同参数提交一个新任务**，单个任务的运行逻辑不变。

**存储**（v050）：`tasks.retry_count`（配置次数，整条链相同）、`tasks.retry_attempt`（第几次重试，原任务 0）、
`tasks.retry_root_id`（重试链的原始任务 id），`run_configs.retry_count`。每个任务创建时 `retry_root_id`
都写自身 id，历史任务由迁移回填，所以每个任务都属于一条链，没开重试的任务就是只有自己的链；
索引 `idx_tasks_retry_root (retry_root_id, retry_attempt)` 支撑 `tasks://retry_root/<id>`。三列创建后不可变，
`retryAttempt` / `retryRootId` 不接受外部入口传入，只由调度器产生。

**触发**：只在 worker 的运行期失败收尾（`TaskError::Other` 且未取消，`transition` 确实落到 `Failed`）调用
`task_scheduler::retry::resubmit_after_failure`。它从库里读失败任务，`next_attempt` 复制出下一次：新 id、计数清零、
Pending、`retry_attempt + 1`，冻结的 `user_config` / `output_dir` / `http_headers` / `max_concurrent_downloads` /
`is_dry_run` 与 `run_config_id` / `trigger_source` / `retry_count` / `retry_root_id` 原样继承；然后给失败任务记一条日志
`taskLogRetrySubmitted`，后台 `TaskScheduler::add_and_submit`（与 `start_task`、定时触发共用的「入库 → 广播 → 提交」）。
**立即重发、不延迟**；次数用尽（`retry_attempt >= retry_count`）就停。

不触发的情况及原因：

- **取消**：落到 `Canceled`，链停止。
- **运行前失败**（`enqueue` 冻结阶段：找不到插件、配置不合法、版本不够、输入挂载失败）：这些是确定性失败，
  重试只会瞬间刷出 n 条失败记录；重试途中插件被卸载或升级失配时链也因此自然结束。
- **应用重启后的「任务已失效」**：启动期批量 SQL 不经 `transition`，不重试。
- **单张图片下载失败**：不让任务失败，不属于任务级重试（另有失败图片重试）。

重试任务**照搬数据库里的冻结快照，不重新合并用户默认配置**（§2 的「既有任务不随默认配置漂移」）。继承
`trigger_source` 与 `run_config_id` 使定时任务的重试仍算作这次定时运行（漏跑检测视其为活跃的定时任务），运行配置的
「最近结果」自然显示整条链最后一次的结果。前端「重试记录」弹出层见
[../downloader-tasks/TASK_DRAWER_LOAD.md](../downloader-tasks/TASK_DRAWER_LOAD.md)「重试链观察方」。

| 位置 | 职责 |
| --- | --- |
| `src-tauri/kabegame-core/src/crawler/task_scheduler/retry.rs` | 次数校验、`next_attempt`、`resubmit_after_failure` |
| `src-tauri/kabegame-core/src/crawler/task_scheduler/mod.rs` | worker 失败分支挂钩、`add_and_submit` |
| `src-tauri/kabegame-core/src/storage/migrations/v050_task_retry.rs` | 三列 + 运行配置列、历史回填、链索引 |
| `apps/kabegame/src/components/crawler/RetryCountField.vue` | 开关 + 次数输入 |
