# 组件库：reka-ui + 设计 token（`components/ui/`）

**结论先行：前端只有一套组件库——`apps/kabegame/src/components/ui/`。** 行为与无障碍来自 npm 的 `reka-ui`
（无头原语，不 fork），外观是仓库里自己写的薄封装（UnoCSS），颜色、圆角、阴影只来自 `styles/tokens.css` 的 `--kb-*`，
图标是 `@lucide/vue`。从 `@/components/ui` 导入。

**element-plus 与 Vant 已删除**（界面重构 P9，2026-11-13）：vendored 的 `@kabegame/element-plus` /
`@kabegame/element-plus-icons`（`packages/kabegame-element-plus*`）、Vant、`@vitejs/plugin-vue-jsx`（只给 EP 的 `.tsx` 用）
都已移除，接线（vite alias、两处 tsconfig `paths`、web 的 `manualChunks`）一并删掉。不要再引入任何组件库；缺什么组件就在
`components/ui/` 里用 Reka 原语写一个。web 构建的 JS 从 3.90 MB 降到 2.81 MB（gzip 1.24 → 0.91 MB），CSS 从 592 KB 降到
151 KB（gzip 113 → 27 KB）。

<details>
<summary>历史：vendored element-plus（2026 年上半年 → P9）</summary>

本仓曾把 element-plus 2.13.0 与 element-plus-icons 2.3.2 vendor 进 `packages/`、作为自有组件库 fork 维护：根因是项目从没
覆盖过 EP 的全局 token，而是逐个重写具体类，vendor 前有 49 个文件、约 1733 行覆盖、147 处 `!important`。vendor 之后主题
下沉进包内的 token map，覆盖层逐步消失；界面重构（P0–P9）又把整个组件层换成 reka-ui，最终整包删除。旧约定（`--kb-el-*`
token map、`el-` 前缀、`KbTab` / `KbFilterDropdown` 放进 vendored 包等）都已失效，git 历史里仍可查。

</details>

## 组件与约定

目标观感是「中性外框 + 一个强调色」的简约风（参照 ChatGPT / Claude 一类应用）。壁纸本身是彩色的，
外框越中性，图越突出；强调色（`--kb-primary`，默认主题是粉）只留给选中、焦点、计数。

**三层分工**

| 层 | 位置 | 说明 |
| --- | --- | --- |
| 行为与无障碍 | npm `reka-ui`（Radix 的 Vue 版） | 焦点管理、键盘、点外部关闭、层栈、定位都由它负责，不 fork |
| 样式与组件 | `apps/kabegame/src/components/ui/` | 自己写的薄封装（思路同 shadcn-vue：源码在仓库里），只用 UnoCSS；从 `@/components/ui` 导入 |
| token | `apps/kabegame/src/styles/tokens.css` | `--kb-fg` / `--kb-surface` / `--kb-line` / `--kb-primary` / `--kb-accent` / 圆角 / 阴影 / 层级；UnoCSS 里是 `kb` 色板（`text-kb-fg`、`bg-kb-hover`、`border-kb-line`）与 `rounded-kb-*`、`shadow-kb-*`（`uno.config.pub.ts`） |

图标用 `@lucide/vue`，`bootstrap/app.ts` 经 `LUCIDE_CONTEXT` 把默认线宽设为 1.75。

**现有组件**（dev 下打开 `/dev/ui` 是陈列页 `views/dev/UiShowcase.vue`，含「嵌套」场景，改组件后在那里对照）：

| 类 | 组件 | 要点 |
| --- | --- | --- |
| 按钮与小件 | `Button`、`CountBadge`、`Spinner`、`Tag`、`Tooltip`、`HelpTip` | `HelpTip` 是「?」说明（桌面悬停提示、Android 点按气泡），取代 `el-tooltip` + `QuestionFilled`；`Button` 变体 `primary`（墨色实心）/ `danger`（危险色实心）/ `outline` / `ghost` / `ghost-danger`，尺寸 `sm` / `md` / `icon` / `icon-sm` / `icon-xs`，可做 Reka 触发器的 as-child 子元素；`Tag` 五种色调、可关闭；`Tooltip` 的 `content` 为空不弹，自带 Provider |
| 弹层 | `Dialog`、`AlertDialog`、`Lightbox`、`Sheet`、`Popover` + `PopoverContent`、`Popconfirm`、`PickerSheet` | 都用 `v-model:open`，根组件已接 `useModalBack`（调用方不要再套 `useModal`）；`Dialog` 有 `title` / `description` / `width` / `#footer`，`height`（固定高度，正文自己管滚动的工作台）与 `fullscreen`（紧凑档铺满）走内联样式，去正文内边距用 `body-class="!p-0"`；关闭按钮在 DOM 末尾（打开时焦点先落正文）；`AlertDialog` 点遮罩不关，`action` 返回 Promise 时按钮转圈、Esc 不关，完成才关、抛错留在框里；`Lightbox` 是桌面看图（v-model `open` / `index` + `images` URL 数组，方向键翻页、`loop` 关时到头停住，滚轮以光标为中心缩放、放大后拖动、双击切 2 倍，取代 `el-image-viewer`；触屏看图仍用 photoswipe，在对话框里打开时 `append-to` 那个对话框，否则 Reka 模态下 body 不可点）；`Sheet` 四个方向，底部即 Android 底部弹层（把手、安全区）；`Popover` 默认非模态，`PopoverContent` 的 `anchor` 可锚在任意元素上（没有触发器的浮层，如锚在列表某一行的编辑浮层）；`Popconfirm` 是就地的气泡确认（默认插槽是触发按钮，取代 `el-popconfirm`）；`PickerSheet` 是底部滚轮选择（P9 起自写，见下「滚轮选择」） |
| 菜单 | `DropdownMenu` + `DropdownMenuContent`、`ContextMenu`；共用的 `MenuItem`（= `DropdownMenuItem`，`danger` / `shortcut`）、`MenuSeparator`、`MenuSub`、`MenuCheckboxItem`、`MenuRadioGroup`、`MenuLabel` | Reka 的菜单项不依赖根组件类型，下拉与右键共用一套项；`ContextMenu` 默认插槽是触发区域、`#menu` 是菜单，要在某个坐标打开时对触发区域派发带 `clientX` / `clientY` 的 `contextmenu` 事件 |
| 表单 | `Field` + `useForm`、`Input`、`Autocomplete`、`Textarea`、`NumberField`、`Checkbox`、`CheckboxGroup`、`RadioGroup`、`Select`、`Slider`、`RangeSlider`、`Switch`、`SegmentedControl`、`Combobox`、`DatePicker`、`TimeField`、`ColorPickerPanel`、`KbFilterDropdown`；分节标题 `SectionTitle` | `KbFilterDropdown` 见下「过滤 chip 下拉」；`ColorPickerPanel` 是取色面板（v-model `#rrggbb`，饱和度 / 明度区 + 色相条 + 十六进制输入，内部持有 HSB，拖到灰色色相不丢），取代 `el-color-picker-panel`；`RangeSlider` 的 v-model 是 `[起, 止]`；`Field` 给标签 / 说明 / 错误（取代 `el-form-item`，`orientation="horizontal"` 标签在左，`#label-end` 放标签行右侧的附加操作），控件经 `field.ts` 自动拿 id 与出错状态，校验见下「表单校验」。`Select` / `Combobox` / `RadioGroup` / `CheckboxGroup` 用 `options` / `items` 数组；`Select` / `Combobox` 的 `clearable` 清空后 v-model 为 `undefined`，**选项值不能是空字符串**（Reka 的限制，空串表示未选，需要时由调用方编码，见 `KbSelect`）；`Combobox` 给了 `filter` 时只按用户键入的文字过滤（展开时清空，不拿输入框回显的已选文字去匹配）；`DatePicker` 的 v-model 是 `YYYY-MM-DD`，日历气泡 «/» 跳年、‹/› 跳月，`isDateDisabled` 收 `YYYY-MM-DD`；`TimeField` 的 v-model 是 `HH:mm`（Reka TimeField，固定 24 小时制，时 / 分两段可键入或方向键步进，清空某段不更新 v-model；原生 `type=time` 在 CEF 下会显示成 12 小时制）；`Autocomplete` 是自由输入的补全（地址栏）：v-model 是文字本身、`items` 由调用方按文字算好，打字不自动高亮，回车 emit `submit`（原文），只有方向键选中后回车或点击才 emit `select`，焦点始终在输入框、失焦收起；要整体换造型就给 `anchorClass` / `contentClass` / `itemClass` / `inputClass`（整体替换默认类，外框带 `data-open` 供 `data-[open]:` 写展开态）——要「从选项里选一个值」用 `Combobox`；`Input` 的 `inputClass` 加在内层 input 上；`Slider` 拖动中更新 v-model、松手发 `commit`；`NumberField` 清空时是 `undefined`；`SectionTitle` 是长表单的分节标题（取代 `el-divider content-position="left"`） |
| 展示 | `Alert`、`DescriptionList` + `DescriptionItem`、`Empty`、`Paginator`、`Progress`、`ScrollArea`、`Separator`、`Skeleton`、`Tabs` | `DescriptionList` 取代 `el-descriptions`；`Tabs` 接口同原 `KbTab`（只管 tab 头）；`Progress` 的 `value` 为 null 是不定进度；`Paginator` 是翻页（`v-model:page` 从 1 起 + `pageCount`，上一页 / 可输入的当前页 / 总页数 / 下一页，输入按 1～总页数收拢、不是数字就复原；`compact` 时按钮只剩图标、页码点开 `PickerSheet` 级联滚轮），只管翻页本身，外框、吸顶与「一页时隐藏」归调用方：画廊等大页翻页条是 `components/GalleryBigPaginator.vue`（套外框、跟随 `isCompact`），「从 Steam 导入」的条目网格直接用它 |
| 反馈 | `Toaster` 与 `MessageBoxHost`（`App.vue` 各挂一份）、`toast`、`messageBox`、`vLoading` | 见下「反馈门面」 |

**反馈门面**（P2）：
- `toast`（`components/ui/toast.ts`）：签名同 `ElMessage`——`toast.success(msg)`、`toast({ type, message, duration })`、`toast.closeAll()`，`duration: 0` 不自动关。顶部居中，同类型同文字只留最新一条，最多同时 4 条。业务里多数提示走 `kameMessage`（吉祥物气泡），气泡被遮住时降级到 `toast`；直接调 `toast` 的是不需要吉祥物的地方。
- `messageBox`（`components/ui/messageBox.ts`，P9 起自己实现，渲染在 `MessageBoxHost.vue`）：调用方式沿用 `ElMessageBox`
  （`confirm` / `alert` / `prompt` / `close`），请求排队、同时只显示一个，外观同 `AlertDialog`（点遮罩不关，焦点落在主按钮，
  `prompt` 落在输入框并选中原文）。结果约定：
  - `confirm`：确定 resolve `"confirm"`；取消 reject `"cancel"`；Esc / 返回键 / `close()` reject `"close"`，没开
    `distinguishCancelAndClose` 时也报 `"cancel"`。
  - `prompt`：确定 resolve `{ value, action: "confirm" }`；`inputValidator(value)` 返回 `true` 才放行，返回字符串就显示成错误、
    留在框里（回车等同确定）。其余同 `confirm`。
  - `alert`：只有一个按钮，怎么关都 resolve，不会抛。
  - `dangerouslyUseHTMLString` 的正文经 DOMPurify 清洗，插进去的用户数据仍要调用方自己转义；`danger: true` 让确定按钮用危险色。
    `type` / `center` / `customClass` 照收但不改变外观（中性风格不按类型配图标）。
  - `checkbox: { label, model, hint? }`：正文下方放一个勾选项（确认框带选项时用，如清空隐藏画册的「同时把源文件移到回收站」）。
    `model` 是调用方持有的 `Ref<boolean>`，勾选直接写回它；`hint` 只在勾上时显示（放不可逆提醒）。
    结果仍是普通的 `"confirm"` / `"cancel"`——确定之后自己读 `model.value`，取消了就别读。每次打开前自己复位，
    门面不记忆上次的勾选。
  - 有触发按钮、要转圈等异步操作完成的确认，用 `AlertDialog` 的 `action`，不用 `messageBox`。
- `vLoading`（`components/ui/loading.ts`）：在 `<script setup>` 里导入即可，模板写 `v-loading="busy"`（没有全局注册）。
- service / composable / util 里直接从 `@/components/ui/toast`、`@/components/ui/messageBox` 导入，不经 `@/components/ui`（免得把全部组件拉进来）；测试里 mock 这两个模块。

**迁移记录**（P0–P9，留作排查时对照「这块界面是哪一期换的」）：
- P0：`PageHeader` 与所有顶栏功能按钮（注册表 `header/headerFeatures.ts` 的图标已换成 lucide）、`CollectAction`、
  插件详情顶栏、画廊副标题与查询行行尾的清除过滤。
- P1：`App.vue` 布局与侧栏导航、底部导航、工具箱（`GlobalToolsPopover` /
  吉祥物气泡共用 `GlobalToolsList` + `ToolRow`；整理、清理隐藏、检查更新三个自带逻辑的条目也是 `ToolRow`，做完
  emit `done` 让工具箱关闭）、后台任务入口与卡片（共用 `busy/BusyTaskCard`）、`UpdateButton`、`KbTab` 的四处调用、
  `ScrollButtons`、`EmptyState` / `DetailPanelEmptyState`、`SuperModeToggle`、`FileDropOverlay`、启动页、吉祥物气泡。
  同时做了 EP 全局换皮（vendored 包里的 `kb-reskin.scss`，P9 随包删除），没迁的界面观感先行对齐。
- P2：上表的弹层 / 菜单 / 表单 / 展示组件与反馈门面；`ElMessage` 的直接调用（6 个文件）换成 `toast`，`kameMessage as ElMessage`
  的别名改成直呼 `kameMessage`；`ElMessageBox`（31 个文件）换成 `messageBox`；`v-loading`（10 个文件）换成 `vLoading`；
  混用期垫片 `compat.ts`（层级向 EP 计数器取号、暂停 EP 焦点陷阱、新浮层挂进 EP 对话框，P9 删除）。
- P3：画廊整簇——查询行（`KbFilterDropdown` 重写并移出 vendored 包、搜索、路径栏、收藏视图、色桶面板、高级查询、排序控件）、
  网格（`ImageItem` / `ImageContent` / `ImageGridCore`）、自写右键菜单 `ContextMenu.vue`（换成 Reka 下拉在点击处打开，
  调用方不变）、`actions/*` 的图标、树（`KbTreePanel` / `KbTreeRow`）、画廊发起的对话框（加入画册与 `AlbumPicker`、移除确认、
  失败图片、整理、设置选择、壁纸目标选择、`OptionPickerDrawer`）、分页器与每页条数、Android 底部弹层与三个 `AndroidPicker*`、
  `views/Gallery.vue` 的空状态与收集方式选择。
- P4：图片预览（桌面对话框直接用 Reka 原语写，见下）、Android 详情弹窗 `ImageDetailDialog`、两侧详情面板（折叠外壳
  `CollapsibleDrawerPanel`、基本信息、原生元数据、插件描述、标签、`CodeBlock`、壁纸属性面板与属性对话框）、插件快捷预览
  `HoverRevealPanel`（紧凑端换底部 `Sheet`）、显示器布局图；共用表单门面 `KbColor` 提前换成色块 + `Popover` + `ColorPickerPanel`。
  预览不用 `ui/Dialog` 的原因：层级沿用 `useModal` 的栈位（吉祥物按栈位浮在预览上，向层级计数器取号会盖住它，预览里再弹的
  新浮层照常取号在它之上）、点吉祥物不关预览、只做淡入淡出（缩放会让 Panzoom 量到的容器偏小，全屏的 `position: fixed`
  也不能有 transform 祖先）。插件描述给模板 iframe 注入的 `--anime-*` 变量名是插件约定，名字不改、取值来自 `--kb-*`。
- P5：共用表单门面 `common/form/Kb*` 换芯（接口不变，插件参数、壁纸属性、设置页跟着变；`KbColor` 已在 P4）；收集对话框、
  收集表单与其小件（`OutputDirSelect`、`HttpHeadersEditor`、并发 / 重试字段）、`PluginPickerField`（桌面 Combobox 自定义行）、
  三个导入对话框、`MediaPicker`；任务抽屉（`Sheet`）、卡片、计数、右键菜单、运行参数、日志、重试记录。这些文件不再用
  `useModal`：开关直接给 `Dialog` / `Sheet` / `Popover`，紧凑档的 `AndroidDrawer` 不传 `z-index`、自己占栈位，免得 Android
  返回栈登记两次。表单校验见下「表单校验」。

- P6：画册页（`views/Albums.vue` 的紧凑档左右 `Sheet`、新建 / 移动画册 `Dialog`、自写面包屑）、画册树面板与树（`AlbumTreePanel`
  的「+」新建菜单、`AlbumTreeView` 的图标与状态标记）、右栏 `AlbumDetailPanel`、`utils/albumSyncMode.ts` 的图标；畅游页
  （`views/Surf.vue` 的地址栏换 `Autocomplete`、站点卡片、记录详情与帮助对话框）。树里类型只靠图标形状区分、统一中性灰，
  强调色只给收藏的星与「轮播中」。画册的无调用方旧组件 `contextMenu/AlbumContextMenu.vue` 已删。
- P7：插件页（`views/PluginBrowser.vue` 的列表、搜索、与卡片同尺寸的骨架 `plugin/PluginGridSkeleton.vue`、空状态、源管理三列列表、
  新增 / 编辑源 `Dialog`）、插件详情（`views/PluginDetail.vue` 的安装 / 卸载确认换 `AlertDialog` 的 `action`；`plugin/` 下
  详情主体、配置面板、文档渲染器与目录、PathQL 面板、右侧信息栏、卡片、快捷预览与走马灯、`KbLabel`）、导入 `.kgpg` 的
  `import/PluginImportDialog.vue`。插件文档看图换成新组件 `Lightbox`。
  之后「导入源」不再有自己的对话框，按钮打开的就是 `PluginImportDialog`（空着打开，里面选文件）；它成了多选列表，没有 props，开关与条目在
  `stores/pluginImport.ts`，点一行打开只读预览 `import/PluginPreviewDialog.vue`，见 [FILE_DROP_ZONES.md](FILE_DROP_ZONES.md)。

- P8：运行配置页（`views/AutoConfigs.vue` 与 `components/scheduler/` 全部：卡片与插件卡片同一套外框，定时编辑气泡 `Popover` +
  `ScheduleSpecEditor`（`SegmentedControl`、快捷取值胶囊、`NumberField` / `Select`、新组件 `TimeField`），详情的分节 `DescriptionList`
  与 `TaskRunParamsContent` 一致，进度条 `Progress` + 自算倒计时，编辑去掉 `el-form`、来源改用 `PluginPickerField`；漏跑提醒点遮罩不关、
  关闭即「稍后再说」）、设置页与设置对话框（`views/Settings.vue`、`components/settings/` 全部，左导航与 `KbMenuList` 的选中项改中性浅灰块、
  强调色只在图标上；开关不再有 `before-change`，受控的 `Switch` 在 `@update:model-value` 里写入、失败时显示值不变；滑块拖动只改本地值、
  `commit` 才保存；`LanguageSetting` 紧凑档用 `AndroidPickerSelect`）、检查更新与下载进度、应用日志（级别多选用 Reka `ToggleGroup`，
  模块前缀是 `Autocomplete` 的草稿值、回车 / 选中 / 失焦才生效）、吉祥物历史对话框；吉祥物、工具箱注册表、外链选择的图标换 lucide。
  这些文件都不再借 `useModal`。`CodeBlock` 的复制按钮改为单独一列（pre 的右内边距会随横向滚动一起滚走，长单行会钻到按钮底下）。
  至此业务界面不再有 EP 组件。
- P9：确认框门面换成自己的实现（`MessageBoxHost`）；`PickerSheet` 的 `van-picker` 换成自写的滚轮 `WheelColumn`；删掉混用期垫片
  （`compat.ts`、`kb-compat.css`）与全部 `TODO:[REF_UI]` 代码，层级改由 `layer.ts` 自己的计数器给；删掉 vendored element-plus /
  icons、Vant、`el-config-provider`、全局图标注册、`vCornerBadge`、`dialogs.css`、`vant-theme.css` 与接线；无调用方的
  `GalleryPageSizeControl` / `SearchInput` / `EdgeArrows` 删除；Uno 快捷方式 `kb-chip` / `kb-grad` 删除，`kb-card` 改取 token。

**表单校验**（P5，`components/ui/form.ts` + `Field`，取代 `el-form` 的 `validate` / `rules` 与 async-validator）：

- 表单根组件里 `const form = useForm()`（向子孙 provide 上下文），字段写 `<Field :validator="() => 错误文字或 undefined">`，
  提交时 `if (!form.validate()) return;`。`validate()` 让所有已挂载的 Field 显示错误、把第一个出错的滚进视野；`reset()` 回到不显示。
- 显示时机：某个 Field 的校验结果变过一次（用户改过值）之后实时显示；没改过也没提交过的空必填项不提前标红。
  调用方自己算好的 `error` 优先于 `validator`。
- 被 `v-if` 隐藏的 Field 卸载即注销，不参与校验（插件变量的 `when` 就靠这一条）。
- 插件变量的校验是纯函数 `utils/pluginVarForm.ts` 的 `varFieldError(varDef, value, 显示名, { ignoreRequired })`，
  `PluginVarsForm` 每个字段一个 `Field`，注册进最近的 `useForm()`（P8 起已没有 `el-form`：`AutoConfigDialog`、
  `PluginDefaultConfigsPanel`、`PluginConfigPanel` 都是一个表单一个 `useForm()`，名称、来源等字段与插件变量一起校验）。
- `KbIntegerInput` 不再调 `useFormItem`：整数文本的实时校验由 Field 的 validator 随值跟随。

**过滤 chip 下拉**（`KbFilterDropdown`，`components/ui/FilterDropdown.vue` + 类型与上下文 `filterDropdown.ts`）：

- 本质是「chip 触发器 + 浮层」的通用单选器，画廊查询行、高级查询条件行、自动任务页的筛选共用。两种面板：给 `options`
  （可带 `count`）由组件渲染内置列表（可搜索、键盘上下 / 回车），或用 `#panel` 插槽整体自定义（过滤树、搜索模式 + 输入框）。
- 选项可带 `expandable: true`：点它不选中、不关闭，在它下方就地展开 `#option-panel="{ option, close }"`，调用方在里面完成
  选择后调 `close()`（画廊排序「颜色」一行的色桶面板）。同一时间至多展开一个；打开时当前值是可展开选项就展开它（选它本来就要在
  展开区里挑）并滚进视野，否则全部收起。
- `clearable`（默认 `true`）：过滤维度有「任意」行、选中后 chip 进淡强调色态并在右上角出清除徽章；排序这类恒有值的传
  `false`，三者都关掉。`chipAction="toggle"` 不开面板、点 chip 发 `toggle`（升序 / 降序）。
- `chipDisplay` 控制 chip 信息密度（`full` / `value` / `icon`），收掉的维度名与取值由 `title` 在悬停提示里补回。
- 承载方式由祖先 `provide(kbFilterDropdownContextKey, { panelMode })` 决定：`App.vue` 在紧凑布局下给 `dialog`（居中
  `Dialog`），否则是 chip 下方的 `Popover`。Android 返回栈由组件自己接（`useModalBack`），上下文里不再有 `bindVisible`。
- 弹层按 chip 元素定位（`reference`），chip 不是 Reka 的触发器，所以点 chip 本身由 `@pointer-down-outside` 判成「层内」、
  交给 chip 的 click 切换，关闭时自己把焦点还给 chip。
- 面板里再弹出的子层（`Popconfirm`、编辑浮层、`Select`）都是 Reka 层，Reka 按层在 DOM 里的先后把它们算作层内，点它们
  **不会**关掉外层面板，所以没有 EP 版的 `clickOutsideIgnore`（收藏视图、色桶面板里给子层挂豁免类的做法已删）。
- 面板给里面的过滤树设好 `--kb-tree-row-*` 变量（文字、计数、悬停、选中），内置列表与树同一套颜色。

**写法约定**

- 仓库没有 Tailwind 式 reset：`border` 要配 `border-solid`，`button` 要自己清边框、内边距与字体
  （`Button` 的基础类已处理）。
- 组件的变体类表写在 `.vue` 里：UnoCSS 默认不扫描 `.ts`，写在 `.ts` 里的类不会生成。
- 颜色是 CSS 变量，`/50` 这类透明度修饰不生效；需要半透明就在 `tokens.css` 加 token，或写
  `bg-[color-mix(in_srgb,var(--kb-danger)_10%,transparent)]`。
- 没有 tailwind-merge：调用方再加一个同类工具类（如 `text-*`）覆盖不了变体，CSS 顺序说了算。要不同的
  颜色就加变体（`ghost-danger` 即如此），不要在调用处叠类。
- 禁用的按钮 `pointer-events: none`，`Tooltip` 要包在外面一层 `span` 上才能在禁用时弹出。
- `Tooltip` 只在悬停与键盘聚焦（`:focus-visible`）时弹（Reka `ignoreNonKeyboardFocus`）：弹层、对话框关闭时会把焦点还给触发元素，
  Reka 默认一收到 focus 就立即打开，鼠标选完一项、指针不在按钮上也会冒出提示。新写的提示一律经 `Tooltip`，不要直接用 Reka 的 Tooltip 原语。
- 弹层触发器外面可以直接套 `Tooltip`（`<Tooltip><PopoverTrigger as-child><button/>`）。Reka 的 Tooltip 自己也是
  一个 Popper，触发器默认的锚点登记会被就近的 Tooltip 收走、浮层停在 (0,0)；我们的 `DropdownMenuContent` /
  `PopoverContent` 因此显式把 `reference` 设成触发器元素。直接用 Reka 原语写新的弹层组件时也要这样做。
- 工具箱这类「整行可点 + 右侧开关」的行，开关只做状态显示（`as="span"`、`pointer-events-none`、`aria-hidden`），
  否则 `button` 套 `button`，且点在开关上会切两次。
- IDE 的 Tailwind v4 插件会提示把 `z-[var(--x)]` 写成 `z-(--x)`，那是 v4 语法，presetWind3 不认，忽略。
- 菜单面板、菜单项、输入类控件的外框是 Uno 快捷方式 `kb-menu-panel` / `kb-menu-item` / `kb-control`（`uno.config.pub.ts`），
  新写这几类组件时直接用，保持一致。
- 动作菜单项（`actions/*Actions.ts` 的 `ActionItem.icon`）放图标组件本身；要按上下文换图标（收藏 / 已收藏）就用
  `iconBy(ctx => …)` 包出解析器，渲染处一律经 `resolveActionIcon` 取图标。lucide 图标本身是函数，不能再用
  `typeof icon === "function"` 判断是不是解析器。lucide 没有的实心变体放 `components/ui/icons.ts`（`StarFilled`）。
- 查询 chip 的维度图标是设计稿画的那套（`components/icons/filterIcons.ts` 的 `Filter*`，P3 从 vendored 图标包搬进来），
  其余图标一律 lucide。
- 页面级的键盘 / 滚轮 / 点击处理要给浮层让路时，用 `layer.ts` 的 `isInAnyLayer(target)`（对话框、菜单、Reka 定位容器、
  提示消息都算层内），不要在业务里各写一份 `closest(...)`。
- 滚动条全应用统一，不用各处写：`anime-theme.css` 在 `:root` 上设 `scrollbar-color: var(--kb-scrollbar-thumb) transparent`
  （会继承）、在 `*` 上设 `scrollbar-width: thin`（不继承），拇指是 `--kb-fg-subtle` 的 40%，跟着颜色主题走；`ScrollArea`
  的拇指用同一个 token（悬停取 `--kb-scrollbar-thumb-hover`）。要藏滚动条写 `scrollbar-width: none`（`[scrollbar-width:none]`，
  类选择器比 `*` 具体）。不要再用 `::-webkit-scrollbar`：Chromium 121 起元素上 `scrollbar-width` / `scrollbar-color` 不是 `auto`
  时它整个不生效，而全局规则让每个元素都不是 `auto`。唯一的例外是窗口标题栏里视图路径的 3 px 滚动条，见下「窗口标题栏」。
- 铺满视口的浮层用 `fixed inset-app`（让出自绘窗口标题栏），见下「窗口标题栏」。
- 改 `uno.config.pub.ts` 后，跑着的 dev 不会自动重载（它是被 `apps/kabegame/uno.config.ts` 间接引入的），
  `touch apps/kabegame/uno.config.ts` 即可；改 `bootstrap/app.ts`（如新增全局 css）要整页刷新。

**token 方向**：
- **`tokens.css`** 是唯一来源，`:root` 上的值就是默认主题「动漫粉」。颜色分两条线：**主色** `--kb-primary`（主操作、选中、
  焦点、强调）与**点缀色** `--kb-secondary`（第二个色相）。基色只有这两条线加四档文字，其余按固定关系推出：
  - 填充 `--kb-fill-lighter` / `-light` / 本身 / `-dark` 是主色混白 4% / 7% / 11% / 18% 的四阶；
  - 浅阶 `--kb-primary-soft` / `--kb-secondary-soft`（不透明，选中项、标签的浅底）；
  - 渐变 `--kb-gradient`（主色 → 点缀色，主按钮、计数徽标）、`--kb-gradient-hover`、`--kb-gradient-soft`（两个浅阶，侧栏选中项）；
  - 页面底 / 侧栏底是主色浅阶 → 点缀色浅阶的渐变；悬停 / 按下 / 分隔线 / 焦点环是主色加透明度，阴影描边用主色、投影用压暗的点缀色。
  
  说明文字与图标（`--kb-fg-muted` / `-subtle`）取点缀色的色相，正文取深色：这样每个主题天然有两个色相，不会整片同色
  （第一版只有主色一条线，高级灰整片发灰，像色盲模式）。UnoCSS：`bg-kb-primary-soft`、`bg-kb-secondary(-soft)`，渐变是
  `bg-kb-gradient` / `bg-kb-gradient-hover` / `bg-kb-gradient-soft`（`background-image`，和 `bg-kb-primary` 底色叠用，底色兜底）。
  状态色 `--kb-danger` / `--kb-success` / `--kb-warning` 是定值、不归主题管。新加的颜色 token 若要跟主题，也从这两条线推。
- **`--anime-*` 已下线**（2026-11-16）：品牌色、状态色改成直接定义的 `--kb-*`，残留引用全部迁走，`anime-theme.css` 只剩全局规则。
  不要再写 `--anime-*`。唯一例外是插件描述给模板 iframe 注入的五个 `--anime-*`：插件模板约定，名字不改、取值来自 `--kb-*`。
- **颜色主题**（设置「外观 → 颜色主题」，`src/theme/`）：一个主题是一份 JSON（`builtin/*.json`：`id`、多语言 `name`
  `{ default, zh, … }`、`vars`），`vars` 只能写 `THEME_VARIABLES` 白名单里的 `--kb-*`（必填 7 个：主色与悬停、点缀色、
  四档文字；派生 token 可选覆盖），
  校验口是 `parseColorTheme`。`applyColorTheme` 把 `vars` 写到 `<html>` 的行内样式上（并标 `data-kb-theme`），换主题时先清掉
  上一个主题写的键；主窗口 bootstrap 先按 localStorage 里存的值应用一次（启动页也换肤），之后 `App.vue` 跟随设置
  `colorTheme`（localStorage 后端，跨窗口经 storage 事件同步）。壁纸窗口不应用主题（只用到加载进度的颜色）。
  目前只有五个内置主题，都是浅色调，主色 → 点缀色分别是：清爽蓝（天蓝 → 薄荷青）、动漫粉（粉 → 紫）、高级灰
  （石板蓝灰 → 香槟金）、清新绿（绿 → 暖阳黄）、优雅紫（紫 → 天蓝）；设置里的色样就是这条渐变。新增主题只加一份 JSON 并登记进
  `BUILTIN_COLOR_THEMES`，`colorTheme.test.ts` 会检查基色与五种语言的名字。

**层级**（`components/ui/layer.ts`）：

- 浮层不用固定 z-index。打开时 `useLayerZIndex(open)` 向全局计数器取号（3000 起、只增不减），后打开的总在上面；提示消息每推
  一条取一次（`nextLayerZIndex()`）。直接用 Reka 原语写新弹层时也要接它。
- 例外是桌面图片预览：沿用 `useModal` 的栈位（2000 起），吉祥物按栈位浮在预览之上；预览里再弹出的浮层照常取号（3000 起）在它之上。
- 模态层（`Dialog`、`AlertDialog`、`Sheet`、`MessageBoxHost`、`Lightbox`）取号时传 `{ modal: true }`，打开期间登记自己的层级号；
  吉祥物取 `useModal` 栈位与 `topModalLayerZIndex("kamechan")` + 1 的高者，浮在所有模态层之上，之后打开的菜单、气泡取到更大的号照样盖住它。
  吉祥物自己的对话框（消息历史）传 `layer-owner="kamechan"`，排层级时被排除，不会被吉祥物盖住。P9 之后到这条之前，Reka 对话框
  不在 `useModal` 栈位里，吉祥物一直被压在所有对话框下面。新写的模态层也要传 `{ modal: true }`。
- 层的 `@pointer-down-outside` / `@focus-outside` / `@interact-outside` 接 `keepOpenOnToast`：点提示消息（关闭按钮、滑动关闭）
  或常驻浮层（带 `data-kb-persistent`：吉祥物、自绘窗口标题栏）不关当前层——它们不属于任何层。层与层之间的「层内」由 Reka
  按层栈自己判断，不需要额外处理。
- 盖在模态层之上、模态期间也要能点的常驻元素要同时带 `data-kb-persistent` 与 `pointer-events: auto`：Reka 的模态层打开时给
  `<body>` 设 `pointer-events: none`，层外的元素只提层级点不到；点得到之后不带排除标记，点一下就把对话框关掉。

**窗口标题栏**（`components/window/WindowTitleBar.vue`、`utils/windowFrame.ts`、`composables/useWindowFrameState.ts`、
`composables/useWindowTitle.ts`）：

- 主窗口在三个桌面平台上都是无边框窗口，标题栏由应用页自己画：一行 36 px、横跨整个窗口，放在 `.app-container` 最上面，下面才是侧栏 + 主内容
  （`.app-body`）。启动页（`InitScreen.vue`）挂同一个组件。`HAS_CUSTOM_TITLEBAR` 决定画不画（三个桌面平台的主窗口都画；壁纸窗口、
  Web 与 Android 没有），Rust 侧 `startup.rs` 是同一组条件，高度 `TITLEBAR_HEIGHT` 与 `MAIN_TITLEBAR_HEIGHT` 成对。
- 内容分三栏（`grid`，左右两栏等宽，中间一栏相对整个窗口居中）：
  - **左**：logo 占一个与侧栏同宽（64 px）的格子并居中；图片预览打开时右边是图片名（带小图标，放不下截尾）。画了标题栏时侧栏顶部
    不再放 logo（`App.vue` 的 `showTitleBar`）；没有标题栏的平台与窗口、窗口全屏时 logo 仍在侧栏顶部。
  - **中**：页面名（当前路由 `meta.title` 的翻译）+ PathQL 视图路径 + 复制按钮，连成一个胶囊；当前页没有视图路径时只有页面名、没有外框，
    连页面名也没有时（启动页、没有 `meta.title` 的路由）显示 `Kabegame`。路径是完整的 `images://gallery/…`（不含分页尾），等宽字体，协议前缀
    与斜杠用浅色，从头显示；放不下时在胶囊里横向滚动（竖向滚轮换成横向，也可以拖滚动条），右端有一段渐隐、滚到底后消失，文字可以选中。
    复制按钮复制完整路径（与滚动位置无关，走 `utils/imageLabels.ts` 的 `writeClipboardText`），图标变对勾 1.2 s。
  - **右**：（中文界面下的 QQ 群按钮 +）GitHub 链接 + 窗口按钮（最小化 / 最大化 / 关闭），GitHub 贴在窗口按钮左边（右边没有窗口按钮时贴窗口右边，离边 8 px）。
    - **QQ 群**：只在中文界面（locale 以 `zh` 开头，简体、繁体）显示，在 GitHub 左边、间距 4 px，同样是 28 px 的幽灵按钮、图标同样只 `?raw` 引
      `simple-icons/icons/qq.svg`。点一下弹出 `components/window/QqGroupDialog.vue`（群二维码 + 一行提示 + 底部「我知道啦」，再点按钮也关），
      语言换走时按钮与对话框一起卸载，所以词条只在 `zh` / `zhtw` 里有。对话框外观照 `ui/Dialog`，但直接用 Reka 原语写：`Dialog` 在 setup 里调
      `useI18n()`，启动页不装 i18n、会抛错；文案走全局 composer。二维码图是 `src/assets/qq-group-qrcode.webp`（从群名片截图里抠出中间的卡片，
      四角透明圆角，原分辨率存）。
    - **GitHub 链接**：28 px 的幽灵按钮，图标取自 `simple-icons`（lucide 1.x 已删掉全部品牌图标）。只 `?raw` 引
      `simple-icons/icons/github.svg` 一个文件、取出 path 自己画 `<svg>`（颜色跟 `currentColor`）：包的总入口带全部约 3400 个图标、5 MB，
      生产构建能摇树，dev 下 Vite 预构建却会整包送进页面。点击用 opener 的 `openUrl` 交给系统浏览器打开仓库主页，不走 `openExternalLink`
      （它按「链接打开方式」可能开进畅游，畅游要 pinia，启动页没有；点星、提 issue 也要浏览器里的 GitHub 登录态）。
    - 窗口按钮谁来画按平台分，页面按 `frame.nativeControls` 分支（`useWindowFrameState.ts`）：
      - Linux：CEF 的窗口框架把 Chromium 自己的按钮叠在这一行上面（CEF 补丁 15）。按钮在哪一边、有几个跟桌面的设置（GNOME / KDE 的
        按钮布局），所以也可能在左边：那时左上角归按钮，logo 回到侧栏顶部（`App.vue` 的 `showSidebarLogo`），图片名排在按钮后面。
        右栏按 `controlsRight` 给右边的按钮留出位置（`paddingRight`），GitHub 排在留位的左边。
        没有这套的运行环境（旧的 libcef）里页面自己画三个按钮，贴右边。
      - Windows：CEF 的无边框框架视图（`CaptionlessFrameView`）没有自己的窗口按钮，也不报 Window Controls Overlay，所以**页面自己画**
        三个按钮、贴右边（取值照 VSCode 的自绘按钮：46 px 宽、16 px 图标，关闭键悬停红底），点击调 Tauri 的窗口 API。
      - macOS：系统的红绿灯，总在左端，所以右栏只有 GitHub、logo 在侧栏顶部。CEF 按 runtime 报的标题栏高度把它垂直居中在这一行里，水平位置
        是系统的、不给调，也不经 Window Controls Overlay 告诉页面；页面按实测的宽度 `MAC_TRAFFIC_LIGHTS_WIDTH`（`utils/windowFrame.ts`）
        给它留出左端。
    - 右栏本身仍是拖动区（按钮之间、按钮左边的空白都能拖），GitHub 按钮与页面画的窗口按钮组各自标 `app-no-drag`。
  - 挤的时候先截图片名，再让路径滚动；页面名、复制按钮、logo、QQ、GitHub、窗口按钮不截。中间一栏的宽度上限按标题栏自身的宽度算
    （`container-type: inline-size` + `max-w-[min(58cqw,720px)]`），左右两栏的最小宽度按里面固定的东西算（组件里的 `columns`：
    左栏是左边的原生按钮 + logo，右栏是 GitHub 的 36 px（按钮 28 + 右边距 8）、中文界面下再加 QQ 的 32 px（按钮 28 + 右边距 4），
    加右边的原生按钮，或页面自己画的三个按钮）。
  - 主体名（画册名、任务名、插件名）不在标题栏里显示，只在系统窗口标题里。
- 标题栏的内容读 `useWindowTitle.ts` 的三个只读值：`windowPreviewName`（预览弹窗登记的 `preview` 段）、`windowPageName`
  （`useWindowTitleSync` 的页面名）、`windowViewBody`（视图路径）。组件里不按页面分支算路径，也没有 props。
  - **视图路径的来源**：`ImageGrid` 调 `useWindowViewBody(() => …)` 登记自己的 `paged.viewBody`（即提供给 `gridViewKey` 的那个路径：
    route store 的 `computedPath`，为空时取 adapter 的 `rootPathFallback()`）。自己不是当前激活页或路径无效时返回空串，条件与它算行路径时相同
    （`isRouteActive`、`adapter.isActive()`、`adapter.validatePath`）；卸载时撤掉。画廊、画册、任务详情、畅游图片四个页面因此都有路径，
    没有网格的页面、画册页没选中画册时只有页面名。同时登记的网格可以不止一个，取给出非空路径的那个。
  - 标题栏显示与复制的是 `viewRotationPath(viewBody)`（`utils/wallpaperRotationPath.ts`），与「用当前视图轮播」存的路径是同一个函数的结果。
    显示时由 `components/window/viewPathTokens.ts` 切成小段上色，各段文字连起来就是原串。
  - 视图路径只给标题栏用，**不进系统窗口标题**：`document.title` 仍是「预览名 - 主体 - 页面 - Kabegame」（`useWindowTitlePart` 登记
    `preview` / `subject` 两段，空段略去）。
- 移动、缩放、双击最大化、右键窗口菜单都是系统行为，页面不模拟：整行标了 `app-drag`（CSS `app-region: drag`），runtime 把拖动区交给窗口
  （见 `src-tauri/tauri-runtime-kbcef/README.md`「自绘标题栏」）。按钮调 Tauri 的窗口 API，关闭走 `CloseRequested`（隐藏到托盘）。
  macOS 上双击按系统设置「连按窗口标题栏以…」（缩放 / 最小化 / 不执行），右键没有窗口菜单；红灯同样走 `CloseRequested`。
  Windows 上右键标题栏与 Alt+Space 弹系统菜单（移动 / 大小 / 最小化 / 最大化 / 关闭），这要 runtime 把 Chromium 对无边框窗口摘掉的
  `WS_SYSMENU` 补回来；贴靠（拖到屏幕边缘、Win+方向键）与「拖最大化的窗口还原」要系统设置里的「贴靠窗口」打开
  （`WindowArrangementActive`，关掉时这两样对任何应用都不生效）。
- **标题栏在应用之外，同系统标题栏**：它的层级高于所有浮层（不参与 `layer.ts` 的取号），浮层不进它的范围；对话框、看图打开时标题栏不变暗，
  照样能拖、按钮照样能点，点按钮不关对话框（上一条的两个标记）。
- 让位只读一个量：`<html>` 上的 CSS 变量 `--kb-titlebar-h`（`applyTitlebarVars()` 写；没有标题栏的平台与窗口不写，全屏时写 0，
  用的地方一律带回退 `var(--kb-titlebar-h, 0px)`），脚本里读同值的 `titlebarHeight`（响应式）。写新浮层时：
  - 铺满视口的浮层（遮罩、居中内容、全屏看图）用 UnoCSS 快捷方式 `fixed inset-app`，不要写 `fixed inset-0`；只要顶边的用 `top-app`。
    居中内容写 `inset-app m-auto` 就在标题栏以下的区域里居中。应用背景层这种本来就该铺满整窗的不改。
  - 用 `100vh` 算的高度上限减去标题栏：`calc(100vh_-_var(--kb-titlebar-h,0px)_-_32px)`（UnoCSS 任意值里用 `_` 写空格）。
  - `inset` 定了上下边的 `fixed` 元素不要再写 `h-full` / `height: 100%`：那是整个视口的高，底边会溢出一个标题栏。
  - Reka 定位浮层的 `:collision-padding` 传 `components/ui/popper.ts` 的 `popperCollisionPadding`（四周 8 px，顶边再加标题栏），
    靠上的菜单翻转时不钻到标题栏下面；现有的菜单、选择框、气泡、提示都已接好。
  - 脚本里按视口定位或夹取的（`HoverRevealPanel`、拖入提示 `FileDropOverlay`、看板娘的拖动范围）顶边加 `titlebarHeight`。
- `app-drag` / `app-no-drag` 是 UnoCSS 规则。`app-region` 会继承：拖动元素里要能点的子元素必须自己写 `app-no-drag`，
  也不要把大块元素放进拖动元素里（窗口边线因此 teleport 到 body，放在标题栏里整个窗口都会变成可拖）。拖动区里按下鼠标时页面收不到事件。
  标题栏里声明 `app-no-drag` 的有三处：视图路径（要能滚、能选字）、复制按钮、窗口按钮组；logo、图片名、页面名那一格以及各栏的空白
  仍是拖动区。往标题栏里加可交互的东西时照此逐个写。
- 视图路径的滚动条是全应用统一滚动条的一个例外：3 px 高，只在放不下时出现。做法是在这个元素上把 `scrollbar-width` 与 `scrollbar-color`
  设回 `auto`，再写 `::-webkit-scrollbar`（UnoCSS 的 `[&::-webkit-scrollbar]:h-[3px]` 等，拇指颜色仍取 `--kb-scrollbar-thumb`）——两个属性
  都是 `auto` 时 `::-webkit-scrollbar` 才生效。标准属性最细只有 `thin`，画不出 3 px，这是用它的理由；别处不要照做。
- 窗口状态（最大化 / 全屏 / 激活 / 有没有圆角）由 `useWindowFrameState()` 给，全窗口一份、跟随窗口的 Resized / Focused 事件：最大化按钮据此换图标，
  失去焦点时左、中、右三块内容降到 60%；未最大化时沿窗口四边画 1 px 边线（只 Linux，`DRAWS_WINDOW_BORDER`：那里的无边框窗口没有系统边框；
  macOS 的边框是系统画的，再画一圈直角线会在圆角处被裁断）；全屏时标题栏与边线都不画。
- **原生窗口按钮的占位**读 `useWindowFrameState()` 的 `nativeControls` / `controlsLeft` / `controlsRight`：来源是标准的 Window Controls Overlay
  接口（`navigator.windowControlsOverlay.getTitlebarAreaRect()` 给按钮没占的那一段，`geometrychange` 事件在桌面改了按钮布局、进出全屏时触发；
  换算在 `utils/windowFrame.ts` 的 `windowControlInsets`），样式里也可以直接用 `env(titlebar-area-x)` 等。`nativeControls` 见到过一次就一直为真
  （全屏时接口报「不可见」，那时本来也不画标题栏）。往标题栏两端放东西时让开这两个宽度；原生按钮的命中优先于拖动区，按钮下面不用写 `app-no-drag`。
  macOS 不走这个接口：`nativeControls` 恒为真，`controlsLeft` 是 `MAC_TRAFFIC_LIGHTS_WIDTH`（全屏时 0），`controlsRight` 为 0。
  原生按钮的图标取与标题栏底色反差大的颜色：`WindowTitleBar` 把这一行实际的底色写进 `<meta name="theme-color">`（`cssColorToHex`），
  `<html>` 的行内样式变了（换颜色主题）或 `<head>` 里加进了样式表就重写；挂载时样式可能还没生效、读到的是透明色，那时每 200 ms 重读一次直到读到
  （没报上去的话，原生按钮按系统的深浅色取图标颜色，深色系统上是浅色图标配浅色标题栏）。别处不要再写这个 meta。
- **圆角和阴影不是页面画的**：macOS 的无边框窗口仍是系统窗口，圆角、阴影、边框都是系统的，`rounded` 恒为假，页面什么都不用做。
  Linux 上由 CEF 的窗口框架给（CEF 补丁 15，见 runtime 说明「窗口框架」），网页内容被它按 8 px 圆角裁掉，页面不用
  给根元素写 `border-radius`，也不要自己画阴影。页面只做一件事：让那条 1 px 窗口边线跟着弯，半径 `WINDOW_CORNER_RADIUS`（`utils/windowFrame.ts`，
  与 Chromium 的值成对）。什么时候有圆角读 `useWindowFrameState().rounded`：窗口的 `outerSize` 比 `innerSize` 大（差出来的是阴影边距）就是有；
  最大化、全屏、平铺（贴边半屏）、没有混成器时两者相等，窗口是直角。贴着窗口四个角放的东西会被圆角裁掉最多 8 px 的一个小角，不要把要点的东西放在角尖上。
- 标题栏只依赖 Tauri 窗口 API、全局 i18n 实例（`i18n.global.t`，文案键 `window.*`）与 `useWindowTitle.ts` 的模块级状态，不用 pinia：
  启动页不安装 i18n 也能挂，那时三个只读值都是空的，左边是 logo、中间只有 `Kabegame`。

**页面页头**（`components/common/PageHeader.vue`，各页面顶部那一条：标题、副标题、功能按钮）：

- **贴边**：页头贴着主内容区（`.app-main` 的内容区）的顶边与左右两侧，直角，只有一条下边线，没有四周的留白、外框和阴影；
  桌面与紧凑布局（安卓、窄屏 Web）是同一套。页头下面留 20 px（`mb-5`）才是正文。
- **页面容器不留顶部和左右内边距**，只留底部；水平留白（gutter，20 px，详情页 16 px，`.app-container` 上的
  `--kb-page-gutter` / `--kb-detail-page-gutter`）下移到正文。新页面照这个写，不要再给整页套 `p-5`。
- **页头在带 gutter 的滚动容器里时**（`ImageGrid` 的 `before-grid`：画廊、畅游图片、任务详情、紧凑布局的画册），那个容器在
  App.vue「公共页头」一节里同时写 `padding` 与 `--kb-page-header-bleed`，页头按这个变量用负外边距伸回两侧。不要再用
  `100vw` 算宽度（桌面有侧栏，主内容区不是整个视口）。
- **画册三栏**：页头在 `ImageGrid` 的 `#header`，本来就是全宽；树列贴左缘，右侧留白在页头之下的 `.image-grid-body` 上，
  树列的 sticky 高度按「视口 − 标题栏 − 页头块 − 底部留白」算（`Albums.vue` 的 `--albums-*`）。
- **安全区**（安卓的状态栏、导航栏、刘海）由 `.app-main` 的内边距让开，页头贴的是它的内容区，不用自己再加。
  贴着屏幕边的浮层不在 `.app-main` 里，用 `tokens.css` 的 `--kb-safe-top / -bottom / -left / -right` 让开（`Toaster`、`Sheet`、
  `Dialog` 的 `fullscreen` 已经做了）；不要直接写 `env(safe-area-inset-*)`，安卓 WebView 里它恒为 0，真实值在原生写入的 `--sat` 等变量里。
- 页头 `sticky top-0`，它下面的 sticky 元素（画廊的分页条 `top-16`）按页头高度 64 px 接在下面。

**滚轮选择**（`PickerSheet` + `WheelColumn`，P9 起取代 `van-picker`）：

- `PickerSheet` 是底部 `Sheet` 里一到多列滚轮，`v-model:open` 开合、`v-model` 是各列的值（滚动停稳即更新），「确定」发
  `confirm({ selectedValues, selectedOptions, selectedIndexes })` 并关闭；取消就是关闭（遮罩、Esc、返回键）。
- `columns` 三种写法同原 van-picker：单列选项数组、多列的列数组、带 `children` 的级联（后一列取前一列选中项的 children，前一列
  变了后面的列落到仍存在的值或第一项）。值不在选项里时按第一项算。
- `WheelColumn` 是原生滚动 + `scroll-snap`，惯性与回弹交给浏览器；停稳（`scroll` 之后 120 ms 无新事件）才发值，点某一项滚到它，
  方向键 / Home / End 逐项移动；点「确定」时惯性还没停，按此刻位置取值（`settle()`）。
