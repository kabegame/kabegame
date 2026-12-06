# 文件拖入：冒泡热区与导入弹窗

外部文件拖进桌面窗口后，由**落点上的热区链**决定谁接下这次拖入：热区由内到外依次询问，
内层不接就冒到外层，最外层是登记在 `document.body` 上的应用层根热区。接下之后都先打开确认弹窗
（本地导入弹窗或插件包导入列表），在弹窗里确认才提交；弹窗已经开着时，新拖入的内容追加进去。
从应用自身网格拖出的媒体靠起手时间戳认领，全程静默。本文说明这套结构、命中与坐标的契约、
两个弹窗的复用规则，以及几个不写下来就会被重新踩的坑。

平台范围：**仅桌面**（Windows / macOS / Linux，CEF runtime 后端）。
`IS_ANDROID || IS_WEB` 时 `useFileDrop.init()` 直接 return，根热区（`useAppFileDrop`）也不登记；
Android 导入走 picker 插件，不是拖放。

## 结构

```
CEF content 层（Rust）
  TauriCefDragHandler                      src-tauri/tauri-runtime-kbcef/src/webview.rs
  └─ WindowEvent::DragDrop(Enter/Over/Drop/Leave)
       │  Enter 的 position 恒为 (0,0)（见下）；Over/Drop 带真实 client 坐标 × scale factor
       ▼
窗口级监听（路由层，全局唯一）
  useFileDrop.ts                           apps/kabegame/src/composables/useFileDrop.ts
  ├─ 会话开始（首个非 leave 事件）: claimInternalDrag() → sessionInternal
  ├─ enter : 外部拖拽才 get_file_drop_kinds(全量) → 存会话、setFocus
  ├─ over  : position → CSS 坐标 → hitTestDragZones → resolveDragDrop(链, items) → 浮层 show/hide
  ├─ drop  : 重新取链 → resolveDragDrop → await 接下的热区.onDrop(plan)；没人接 → 提示「此处不支持」
  └─ leave : hide + 清会话
       │
       ▼
热区链（语义层，由内到外）
  <DragFileZone :plan :on-drop [disabled] [block]>   apps/kabegame/src/components/common/DragFileZone.vue
  registerDragZone(el, props)                        apps/kabegame/src/utils/dragFileZones.ts（注册表、命中、冒泡）
  ├─ KbPath（block）                                 路径类变量：单个文件 / 文件夹写回变量
  ├─ 画册页 .albums-page                             可导入的画册：本地导入弹窗，预填输出画册
  └─ document.body：应用层根热区                     composables/useAppFileDrop.ts + utils/appFileDrop.ts
       ├─ 有图片 / 视频 / 文件夹 → collectDialogs.dropLocal(...)  → 本地导入弹窗（「本地 → 文件夹」）
       └─ 全是 .kgpg            → pluginImport.request(..., { skipImported: true }) → 插件包导入列表
```

浮层是全局单例，挂在 `App.vue`：`components/FileDropOverlay.vue`，`show({ rect, label, hint })` / `hide()`，
按**接下拖入的那个热区**的 `DOMRect` 做 `position: fixed` 定位。

### 为什么用注册表

原生 drag 事件到不了 DOM：CEF 在 content 层（`ChromeWebContentsViewDelegateCef::OnPerformingDrop`，见
`third-patches/cef/02-drag-drop-client-events.patch`）就把 drop 拦掉并 veto 了，渲染进程收不到任何拖放事件。
坐标命中是唯一可用的路由手段，热区因此只是一张注册表里的条目，不绑 `dragover` / `drop`。

`<DragFileZone>` 在 `onMounted` 把根元素和响应式 props 登记进模块级 Map，`onBeforeUnmount` 注销。注册表存的是
**响应式 props 本身**，命中时读到的 `disabled` / `plan` / `block` 永远是最新值，页面不需要另写 `computed`。
`tag` 默认 `div`；`class`、透传 attrs、`v-pull-to-refresh` 之类的指令都落在根元素上。
根热区没有可挂组件的 DOM，由 `useAppFileDrop` 直接 `registerDragZone(document.body, …)`。

### 为什么 `enter` 不做命中

`TauriCefDragHandler::on_drag_enter` 发的 `DragDropEvent::Enter` **position 恒为 `(0,0)`**。
CEF 的 `CanDragEnter` 回调本身不带落点坐标，要拿真实位置就得把 Enter 推迟到第一个 `PreHandleDragUpdate`，
那样 Enter 与 wry 的语义就对不上了，所以选择「Enter 立即发、坐标留空」。

拿 `(0,0)` 去命中会落到左上角的元素，浮层闪在错的地方。因此 `enter` 只做两件事：**全量类型探测**
（一次 `get_file_drop_kinds`，结果缓存到会话）和 **`setFocus()` 一次**（每个 `over` 都调会在拖动时每帧发一次 IPC）。
浮层推迟到第一个 `over`。Chromium 在拖入后必然至少发一次 drag update，实测延迟在毫秒级，观感上没有区别。

## 命中与冒泡

`hitTestDragZones(x, y)` 先 `document.elementsFromPoint(x, y)[0]` 取落点最上层的元素，再沿 `parentElement`
往上收集已注册的热区，返回**由内到外的整条链**；`disabled` 的与 `rect` 宽高为 0 的（被 `v-if` / `display:none`
卸掉）跳过。命中按 z 序：teleport 到 `body` 的弹窗与它的遮罩会挡住底下页面的热区，落在弹窗上时链里只剩
`body` 根热区。`pointer-events: none` 的浮层不参与命中；挂在热区内部的 `v-loading` 遮罩不影响父链。

`resolveDragDrop(chain, items)` 沿链冒泡：

- 第一个 `plan(items)` 返回非 null 的热区接下这次拖入，`plan` 的返回值既是浮层内容，也是 `onDrop` 的入参。
- `plan` 返回 `null` 表示本区域不接，继续问外层。
- 热区带 `block` 时，它不接就到此为止，不再问外层；整条链都不接也返回 null。

所以「不接」有三种写法，按意图选：

| 写法 | 效果 | 用在 |
| --- | --- | --- |
| `plan()` 返回 `null` | 交给外层，通常最后落到根热区 | 画册页选中收藏 / 隐藏 / 标签目录 / 无选中 |
| `:disabled` | 等同于热区不存在 | 按页面状态整体关闭 |
| `block` | 本区域不接时提示「此处不支持」，不冒到外层 | `KbPath`：路径控件上拖错了东西，用户的意图是填这个路径，不应该弹出导入弹窗 |

路由层在 `over` 阶段按链上最内层热区的元素缓存冒泡结果：落点还在同一个最内层热区里时不重复调 `plan()`。
浮层框住的是接下拖入的热区，不一定是最内层那个；根热区接下时浮层铺满整个窗口。
`drop` 时重新取链、重新冒泡（松手时的路径与会话里的不同才重新探测类型）；`resolveDragDrop` 为 null 时
提示 `import.dropUnsupportedHere`（「此处不支持拖入这些文件」）。拖入里一个文件都没有（拖文字、链接）时静默。

## 坐标契约

Tauri 的 `DragDropEvent` 沿用 wry 语义，`position` 是**物理像素**：

```
Rust 侧   physical = client_pt(DIP) × display_get_primary().device_scale_factor()
前端      css      = physical / window.devicePixelRatio
```

主显示器上两者相消，命中准确。**多显示器且缩放比不同时会偏**：Rust 侧取的是主显示器的 scale factor，
而窗口可能在副屏。`useFileDrop` 的 `resolveChain` 留了一层兜底：按 CSS 坐标取到的链为空时，再用原始物理值重试一次。
根热区登记在 `body` 之后，只要换算后的点还在视口里，链里至少有 `body`，这个兜底基本不会再触发；
换算偏了但仍落在视口内时，命中的是错的位置，不会重试。

## 应用层根热区

`App.vue` 在 `useFileDrop(...)` 旁调用 `useAppFileDrop()`，挂载时把根热区登记在 `document.body` 上。
弹窗都 teleport 到 `body`，父链到 `body` 为止，所以任何落点（页面、侧栏、打开着的对话框）在内层热区不接时最后都冒到这里。
根热区与其它热区是同一种东西，浮层、`plan` 缓存、冒泡规则都不用另写一套。

分类是纯函数 `classifyAppDrop(items)`（`utils/appFileDrop.ts`）：

1. 先去掉既不是文件夹、也不是图片 / 视频、也不是 `.kgpg` 的项。
2. 剩下的有图片、视频或文件夹 → 本地资源（`kind: "local"`）；混在里面的 `.kgpg` 记作被忽略。
3. 剩下的全是 `.kgpg` → 插件包（`kind: "plugins"`）。
4. 什么都不剩 → `null`，根热区不接，松手提示「此处不支持」。

`plan` 的产出：

- 本地资源：`buildDropPlan(媒体 + 文件夹, null)`，主文案是「导入 N 个文件 / N 个文件夹中的媒体 / N 个文件和 M 个文件夹到画廊」，
  副文案 `import.dropZone.confirmHint`（「松开后在弹窗里确认」）。本地导入弹窗已经开着（`openGroup === "local"`）时，
  主文案换成 `import.dropZone.appendPaths`（「添加 N 项到导入列表」）。被忽略的插件包放进计划的 `plugins` 字段，只用来松手后提示。
- 插件包：主文案 `import.dropZone.plugins`（「安装 N 个源插件包」），副文案同上，`media` / `folders` 为空。

`onDrop`：`media` 与 `folders` 都为空的计划只可能来自插件包，交给 `usePluginImportStore().request(paths, { skipImported: true })`；
否则 `dropConfigFor(plan, null)` 交给 `useCollectDialogsStore().dropLocal(...)`，有被忽略的插件包时看板娘提示
`import.dropIgnoredPlugins`（「已忽略混在其中的 N 个源插件包，插件包请单独拖入」）。

## 现有热区

| 热区 | 元素 | 接什么 | 不接时 | 松手 |
| --- | --- | --- | --- | --- |
| `KbPath.vue`（路径类变量，`block`） | 组件根 | 恰好 1 项（多项不收）：文件夹（`file` 类型不收），或扩展名匹配的文件 | 提示「此处不支持」，不外冒 | 写回变量；`file_or_folder` / `path` 的分段控件切到对应模式 |
| `Albums.vue`（普通画册、标签叶子、文件夹画册） | 根 `.albums-page` | 图片 / 视频 / 文件夹（混在里面的 `.kgpg` 不管、不提示） | 只有 `.kgpg` 或不支持的文件时 `buildDropPlan` 返回 null，冒到根热区 | 本地导入弹窗，预填当前画册（见下） |
| `Albums.vue`（收藏、隐藏、标签目录、无选中） | 根 `.albums-page` | 不接（`plan()` 返回 null） | 冒到根热区 | 按根热区处理：导入画廊、不预填画册 |
| 根热区 | `document.body` | 见上一节 | 什么都不剩时提示「此处不支持」 | 本地导入弹窗 / 插件包导入列表 |

画廊、插件页、任务详情、畅游、设置等页面不挂热区，拖到这些页面上都由根热区处理。
画册页的热区是整页，落在左侧画册树上也按当前选中的画册算。`KbPath` 用在插件变量（收集弹窗的插件表单、自动配置编辑框）
与 WPE 壁纸的路径类属性、快捷方式字段里，这些弹窗或面板上其它位置的拖入同样冒到根热区。

`Albums.vue` 的拒绝条件写在 `plan()` 开头，每次命中都读最新的选中画册。
`dropConfigFor(plan, target)`（`utils/dragFileImport.ts`）把计划换成本地导入弹窗的初始参数
`LocalImportInitialConfig`（与「再次执行」同一个类型）：

| 目标 | 初始参数 |
| --- | --- |
| 根热区（画廊） | `paths` |
| 普通画册、标签叶子 | `paths`、`outputAlbumId` |
| 文件夹画册 | `paths`（去掉已在 `sync_folder` 直接下级的项）、`outputAlbumId`、`recursive: true`、`copyToDir: true`、`outputDir = sync_folder` |

文件夹画册过滤后没有路径时返回 null，什么都不做（不提示）。去掉同步目录直接下级的项，是为了不复制出 `a (1).png`。
不带 `recursive` 时面板沿用上次的「递归扫描」选择（模块级记忆，初值为开）。

## 松手之后：本地导入弹窗

`dropLocal(config)`（`stores/collectDialogs.ts`）是拖入专用的打开入口：

- 「本地」没开：`openLocal("folder", config)`，带着初始参数打开并停在「文件夹」来源。
- 「本地」已经开着：只把 `config.paths` 追加进待追加队列 `pendingLocalPaths`，停在别的来源（WPE）时切到「文件夹」；
  输出画册、递归等已填的草稿不动，`config` 里除 `paths` 以外的字段不用。
- 「网络」开着：等同于改开「本地」（换组、面板重挂）。插件来源的参数在全局 `taskConfig` 里不受影响，网页来源的草稿会丢。
- 同时关掉「选择收集方式」层（`chooserOpen`）。

`LocalFolderPanel` 用 `watch(() => store.pendingLocalPaths, …, { immediate: true })` 调 `takePendingLocalPaths()` 取走队列，
按路径去重后追加进自己的列表。用 store 队列而不是让宿主拿面板 ref 调方法：`CollectDialog` 的面板是第一次切到那个来源才挂载的，
从 WPE 来源切回「文件夹」时面板可能还没挂载，队列让「已挂载」与「挂载时才取」走同一条路。`openLocal` 开头清空队列，
新的一次打开不带上一次没被取走的残留。`openLocal` 每次 `openSeq++`，`CollectDialog` 以它为 key 重挂面板，
所以追加不能再调 `openLocal`，否则草稿会丢。

提交走面板自己的逻辑：`enqueueTask` 提交 `local-import`，`userConfig` 为 `{ paths, recursive }`；
初始参数带 `copyToDir` 且提交时输出画册仍是初始的那个，才另带 `copy_to_dir: true` 与任务级 `outputDir`
（改了输出画册就按普通导入处理，与「再次执行」同一条规则）。文件与文件夹合并成一个任务，`recursive` 让文件夹递归展开，
导入结果保持扁平，不为拖入的目录创建同步画册或子画册。文件夹画册的 `copy_to_dir` 先把源文件扁平复制进同步目录，
再立即入库并挂到目标画册；后续监听或全量同步按路径命中已有行，不会重复导入。

## 松手之后：插件包导入列表

`.kgpg` 的所有入口都调 `usePluginImportStore().request(paths, options)`（`stores/pluginImport.ts`），界面是 `App.vue` 里
全局唯一的 `components/import/PluginImportDialog.vue`：

| 入口 | 调用 |
| --- | --- |
| 拖入（根热区） | `request(paths, { skipImported: true })` |
| 双击 `.kgpg`、已运行实例经 IPC 收到的导入（`app-import-plugin` 事件） | `request([path])` |
| Android 原生回调 `window.onKabegameImportPlugin` | `request([path])` |
| 插件页「导入源」按钮 | 桌面：`show()` 空着打开弹窗，弹窗里的「选择文件」调 `pickPluginPackages()`（`composables/pickPluginPackages.ts`：文件选择器可多选、过滤 `.kgpg` → `request(paths, { skipImported: true })`），也可以把包拖进弹窗；Android：直接 `pickPluginPackages()`（`pickKgpgFile` 一次一个），选好才进弹窗 |

`request` 的规则：

- 先对每个路径并行调 `preview_import_plugin` 解析，全部解析完才决定开不开弹窗，不会先弹再关。解析失败的条目记下原因、不可勾选。
  多次 `request` 经一条落地链按调用顺序依次落地，并发的两批不会互相覆盖。
- `skipImported`（拖入与「导入源」选文件用）：同 id、同版本的已安装包不进列表；全部如此时只提示 `import.allPluginsImported`
  （「这些源插件包都已导入」）、不开弹窗，有跳过时提示 `import.skippedImportedPlugins`。双击 / IPC 与 Android 回调打开的单个包不过滤，照常可以再次安装。
- 弹窗开着时按路径去重追加；否则换成这一批并打开。

列表每行是勾选框、图标、名称、`id` / `v版本` 标签、大小与状态：安装 / 更新 `v旧 → v新` / 再次安装 / 不兼容（悬停显示最低应用版本）/
解析失败 / 导入失败。默认勾选解析成功且兼容的条目，不兼容与解析失败的不可勾选。状态按 `pluginActionStateOf(已安装, 包)` 判断，
与插件详情的按钮态是同一个纯函数。

「导入（N）」先弹一次确认（1 个用 `plugins.installLocalConfirm`，标题按安装 / 更新 / 再次安装；多个用 `plugins.installLocalConfirmMany`），
再逐个 `import_plugin_from_zip`：成功的移出列表，失败的留在列表里并显示原因；全部成功且期间没有新追加的条目时关闭弹窗。
关闭会清空列表；导入进行中不能关。已安装列表由 `plugin-added` / `plugin-changed` 事件更新。

点某一行的名称区域打开只读预览 `components/import/PluginPreviewDialog.vue`：正文是插件详情的 `PluginDetailContent`（`is-remote`），
底部只有 id / 版本标签与「关闭」，没有安装按钮。预览由列表弹窗持有、后打开，层级在列表之上；列表关闭时预览一起关。
后端的预览 token 只保留最近 8 个（见 [../plugins/PLUGIN_FILE_ENDPOINT.md](../plugins/PLUGIN_FILE_ENDPOINT.md)），
列表行只用解析返回的 `Plugin` 本身（含 `iconPngBase64`），不依赖 token；预览每次打开都重新解析一次拿新 token，并按请求序号丢弃过期结果。

## 浮层

`FileDropOverlay.vue` 的层级用 `useLayerZIndex(visible)`（非模态，每次显示向全局计数器取新号），所以拖到打开着的对话框上时，
浮层画在对话框之上。不能用 `useModal` 的模态栈（`stores/modalStack.ts`，2000 起）：它在 `Dialog`（`useLayerZIndex`，3000 起）之下，会被盖住。

浮层的副文案取计划的 `hint`，没有时用 `common.releaseToImport` 兜底；根热区与画册页给「松开后在弹窗里确认」，`KbPath` 给拖入项的路径。

样式上的两个坑（非 scoped 全局样式）：

- **虚线框是独立一层 `.drop-frame`（`position: absolute; inset: 6px`）**，不是浮层自身的 `border`。边框自然内缩一圈，
  也不受 `box-sizing` 影响：浮层的 `width/height` 直接取自热区 rect，边框画在自己身上且是 content-box 时会比热区大出 4px。
  框内的淡色蒙层铺在这一层上，框外 6px 保持完全通透。
- **`.drop-icon` 不能用 `background-clip: text` 做渐变色**。图标是 SVG（`@lucide/vue` 的 `Upload`），文字裁剪对它无效，
  会渲染成继承来的黑色。直接给 `color: var(--kb-accent)`，SVG 的 `currentColor` 会跟着走。

浮层是 `pointer-events: none`，只是提示，不可点击。

## 应用内部拖拽静默

`ImageContent.vue` 的原生 `dragstart` 调 `beginInternalDrag()`，`utils/dragExport.ts` 记下起手时刻。`useFileDrop` 在拖放会话开始时
（首个 `enter`；Linux CEF 上内部拖拽有时不发 `enter`，此时是首个 `over` / `drop`）调一次 `claimInternalDrag()`：起手后 1 s 内开始的会话
认领为内部拖拽，无论认领与否都把起手记录清零。内部会话不做类型探测、不抢焦点、不显示浮层、不调任何热区的 `plan()` / `onDrop()`，
松手也不提示「此处不支持」，直到 `drop` / `leave` 清会话。

不用 `dragend` 判断拖拽结束：Linux CEF 上原生拖拽一交给系统，页面的 `dragend` 就在约 20 ms 内触发，早于 Tauri 的第一个
`enter` / `over`；起手到 Tauri 首个拖放事件约 30 ms（引入认领窗口时在 Linux CEF 上的实测，`dragExport.ts` 的注释指向这里）。
1 s 的认领窗口足够宽松，又不会误认之后的外部拖入。

认领只有一次，以下两点按代码推断，没有真机验证：

- 拖出窗口再拖回来：拖出时 `leave` 结束了那次会话，拖回来是新会话，起手记录已清零，会被当成外部拖入。CEF 补丁 03 让拖出的载荷带着
  库内文件的真实路径（见 [../tauri/LINUX_REAL_FILE_DRAG_OUT.md](../tauri/LINUX_REAL_FILE_DRAG_OUT.md)），按图片分类，松手后打开本地导入弹窗。
- 起手后没有产生拖放会话（例如立刻取消），1 s 内开始的外部拖入会被误认成内部拖拽而静默。

## 后端命令

这套机制没有专用的 Rust 命令，沿用：

| 用途 | 命令 |
| --- | --- |
| 拖入项分类 | `get_file_drop_kinds`（扩展名 + infer） |
| 本地导入 | `local-import` 任务（经本地导入弹窗的 `enqueueTask`；`copy_to_dir` 由 local-import 处理） |
| 插件包解析 / 安装 | `preview_import_plugin` / `import_plugin_from_zip` |

## 排障

| 症状 | 检查 |
| --- | --- |
| 拖进去完全没反应，连浮层都没有 | `IS_WEB` / `IS_ANDROID` 是否为真；`useAppFileDrop()` 是否在 `App.vue` 里调用、`body` 是否已登记；会话是否被误认领为内部拖拽（起手后 1 s 内） |
| 松手只提示「此处不支持拖入这些文件」 | 拖入的全是既不是图片 / 视频 / 文件夹、也不是 `.kgpg` 的文件；或落在 `KbPath` 上而类型 / 扩展名不符（`block`）；或链上有热区带了 `block`。在 `plan()` 里打点看 `items` 的分类标志 |
| 在路径控件上拖错类型，却弹出了导入弹窗 | `KbPath` 的 `<DragFileZone>` 少了 `block` |
| 拖到打开着的弹窗上没反应 / 浮层被盖住 | 弹窗内容不该吃掉命中：确认没有被 `pointer-events: none` 掉；浮层必须用 `useLayerZIndex` 取号，不能回到 `useModal` |
| 拖到画册页却导入了画廊、没预填画册 | 选中的是收藏 / 隐藏 / 标签目录或没有选中（预期冒到根热区）；否则看 `Albums.vue` 的 `planDrop` |
| 文件夹画册拖入后没有复制进同步目录 | 提交前改过输出画册（预期按普通导入）；或拖入项都已在同步目录直接下级（`dropConfigFor` 返回 null，什么都不做） |
| 弹窗开着时再拖入，草稿被清空 | 追加路径要走 `dropLocal` 的队列，不能再调 `openLocal`（会 `openSeq++` 重挂面板） |
| 弹窗开着时再拖入，列表没变 | `LocalFolderPanel` 的 `pendingLocalPaths` watch 是否 `immediate`；路径是否已在列表里（去重） |
| 拖入或经「导入源」选 `.kgpg` 只提示「这些源插件包都已导入」 | 同 id 同版本都已安装（这两个入口会跳过）；要再次安装同一版本就双击那个包 |
| 插件包和图片一起拖入，插件包没装 | 预期：混在本地资源里的 `.kgpg` 被忽略并提示，插件包要单独拖入 |
| 从应用网格拖出时出现导入浮层或「不支持」提示 | `ImageContent` 的 `dragstart` 是否调 `beginInternalDrag()`；会话开始时是否调了 `claimInternalDrag()`（含没有 `enter`、首个事件是 `over` 的情况） |
| 虚线框位置偏移 / 落在错的区域 | 多显示器缩放不一致，见坐标契约；确认 `window.devicePixelRatio` 与 Rust 侧取的主显示器 scale factor 是否一致 |
| 虚线框比区域大一圈 | 有人把 `border` 挪回 `.file-drop-overlay` 自身了，且 `box-sizing` 不是 border-box |
| 图标是黑色的 | `.drop-icon` 被改回 `background-clip: text` 了 |
| 拖入文件夹却创建了同步画册 | 页面又加了「拖目录建同步画册」的分支；媒体与文件夹都应经 `dropConfigFor` 进本地导入弹窗 |

## 涉及文件

- `apps/kabegame/src/utils/dragFileZones.ts` —— 类型、模块级注册表、`hitTestDragZones`（z 序命中、返回热区链）、`resolveDragDrop`（冒泡）
- `apps/kabegame/src/components/common/DragFileZone.vue` —— 热区组件（挂载登记 / 卸载注销，`block`）
- `apps/kabegame/src/composables/useFileDrop.ts` —— 窗口级监听 / 路由层
- `apps/kabegame/src/composables/useAppFileDrop.ts`、`utils/appFileDrop.ts` —— 应用层根热区与分类规则 `classifyAppDrop`
- `apps/kabegame/src/utils/dragFileImport.ts` —— `buildDropPlan`（浮层文案）、`dropConfigFor`（本地导入弹窗的初始参数）
- `apps/kabegame/src/stores/collectDialogs.ts`、`components/collect/LocalFolderPanel.vue` —— `dropLocal`、待追加队列
- `apps/kabegame/src/stores/pluginImport.ts`、`components/import/PluginImportDialog.vue`、`PluginPreviewDialog.vue` —— 插件包导入列表与只读预览
- `apps/kabegame/src/composables/usePluginActionState.ts` —— `pluginActionStateOf`（安装 / 更新 / 再次安装）
- `apps/kabegame/src/components/FileDropOverlay.vue` —— 浮层
- `apps/kabegame/src/views/Albums.vue` —— 画册页热区
- `apps/kabegame/src/components/common/form/KbPath.vue` —— 路径类变量热区（`block`）
- `apps/kabegame/src/views/PluginBrowser.vue`、`App.vue` —— 「导入源」按钮（`show`）、`app-import-plugin` 与 Android 回调接到 `request`
- `apps/kabegame/src/composables/pickPluginPackages.ts` —— 选 `.kgpg` 文件交给导入列表（弹窗里的「选择文件」与 Android 的「导入源」共用）
- `apps/kabegame/src/utils/dragExport.ts`、`components/image/ImageContent.vue` —— 内部拖拽的起手时刻与认领
- `src-tauri/kabegame/src/commands/misc.rs` —— `get_file_drop_kinds`
- `src-tauri/tauri-runtime-kbcef/src/webview.rs` —— `TauriCefDragHandler`
- `third-patches/cef/02-drag-drop-client-events.patch` —— CEF 侧的 over / leave / drop 回调
