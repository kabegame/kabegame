# 主窗口自绘标题栏 v2 —— 结果

> 2026-12-06，本机 KDE Plasma 6 Wayland（缩放 1.45），用户正在运行的 dev 应用（`deno task dev -c kabegame`，没有重启）。
> 规格：[design/titlebar-v2.html](design/titlebar-v2.html)（方案 A）。改动都在工作区（分支 `feat/custom-titlebar`），没有提交。
> 证据在 [v2-evidence/](v2-evidence/)。

## 结论

代码、单测、文档、回归条目都已完成。页面层面的验收逐条做过、全部符合；要真实鼠标的（按住标题栏内容拖窗口、在路径上选字 / 滚轮 /
拖滚动条、真实点击复制按钮）没有做，见「手测清单」。

标题栏现在是三栏：左上角 logo（64 px 的格子）+ 正在预览的图片名；中间「页面名 + PathQL 视图路径 + 复制」的胶囊，相对整个窗口居中；
右侧窗口按钮。系统窗口标题（`document.title`）的字符串逻辑没有动。

## 改动清单

**前端：修改**
| 文件 | 内容 |
|---|---|
| `apps/kabegame/src/composables/useWindowTitle.ts` | 新增 `useWindowViewBody(get)`（图片网格登记视图路径，卸载时撤掉，可以同时有几个）与三个只读值 `windowPreviewName` / `windowPageName` / `windowViewBody`；导出 `APP_NAME`；删掉不再有人用的 `windowTitle`。`document.title` 的拼法不变 |
| `apps/kabegame/src/components/window/WindowTitleBar.vue` | 三栏布局；读上面三个只读值，没有 props；路径滚动（滚轮换向、右端渐隐、3 px 滚动条）、复制按钮；路径与复制按钮 `app-no-drag` |
| `apps/kabegame/src/components/ImageGrid.vue` | 调 `useWindowViewBody` 登记 `paged.viewBody`，条件同 `currentRowsPath`（`isRouteActive`、`adapter.isActive()`、`adapter.validatePath`） |
| `apps/kabegame/src/App.vue` | `showTitleBar`（有自绘标题栏且不是全屏）；标题栏不再传 `title`；侧栏顶部的 logo 只在 `!showTitleBar` 时渲染 |
| `apps/kabegame/src/views/InitScreen.vue` | 标题栏不再传 `title`（启动期间三个只读值都是空的，中间显示 `Kabegame`） |
| `packages/kabegame-i18n/src/locales/{zh,zhtw,en,ja,ko}/window.json` | `window.copyViewPath`、`window.viewPathCopied` |

**前端：新增**
| 文件 | 内容 |
|---|---|
| `apps/kabegame/src/components/window/viewPathTokens.ts` | 把完整路径切成显示用的小段（斜杠单独成段，`images://gallery/` 前缀用浅色），各段连起来等于原串 |
| `apps/kabegame/src/components/window/viewPathTokens.test.ts` | 4 个用例 |
| `apps/kabegame/src/composables/useWindowTitle.test.ts` | 7 个用例：文档标题的格式、视图路径不进文档标题、三个只读值、登记 / 撤销、多个网格并存 |
| `apps/kabegame/src/components/window/WindowTitleBar.test.ts` | 8 个用例：启动页、只有页面名、路径、图片名、复制成功 / 失败、失焦变淡、拖动区的类 |

**文档**：`cocs/ui/COMPONENT_LIBRARY.md`（「窗口标题栏」一节与滚动条约定里的例外）、`cocs/README.md`（组件库条目）、`AGENTS.md`（标题栏那一条补一句内容与路径来源）、
`versions/latest/changelog.md`（用户侧 Added 一行、Changed 那一行里标题栏的描述、开发侧 Added 一行）、`versions/latest/regression.md`（引言一段、TB28–TB44；
TB3 / TB11 / TB12 里「标题文字」的措辞改成现在的说法，勾选状态没有动）、`.claude/plans/custom-titlebar/README.md`（状态行）。

没有 Rust 改动，没有重启 dev。复制用的是现成的 `utils/imageLabels.ts` 的 `writeClipboardText`（`ImageGrid` 复制标签也用它）。

## 验证

| 项 | 做法 | 结果 | 证据 |
|---|---|---|---|
| 类型检查 | `deno task check -c kabegame`（最后一次改动之后重跑） | 通过，exit 0 | — |
| 前端单测 | `deno task --cwd apps/kabegame test` | 123 个文件、1271 个用例全部通过（新增 3 个文件、19 个用例） | — |
| 格式 | `prettier --check` 改动的前端文件 | 通过 | — |
| 画廊：页面名 + 路径 | 量矩形、截图 | logo 格 `[0, 6.6, 64, 22]`；胶囊中心与窗口中心差 0.1 px；侧栏顶部没有 logo | `01-gallery.png`、`regions-long-path.txt` |
| 复制的内容 | 读 ImageGrid 的 `gridViewKey.path`；路径滚到中间（`scrollLeft` 257.9）后 CDP 点复制，读系统剪贴板 | 剪贴板 = 标题栏文字 = `images://gallery/` + `gridViewKey.path`，与查询行 `GalleryQueryBar.vue` 的 `rotationPath`（`viewRotationPath(gridView.path.value)`）是同一个算法；按钮变绿色对勾、提示「已复制」，1.9 s 后已还原 | `copy-gallery.txt` |
| 路径跟随视图 | 换排序、加筛选、切全局隐藏开关、点「下一页」「上一页」 | 前三者路径跟着变；翻页（页码 1 → 2 → 1）路径不变 | `path-follow.txt` |
| 预览的图片名 | 打开图片 374 的预览，再关闭 | 左边出现图片名（长文件名截尾）、关闭后消失；`document.title` 是「图片名 - 画廊 - Kabegame」，与改前格式相同 | `preview-open.txt`、`04-preview-open*.png` |
| 画册页 | 清掉选中 → 选中画册 `a` | 没选中：只有「画册」、没有胶囊外框与复制按钮；选中：`images://gallery/hide/album/7c36ef4f-…/sort/by-album-order` | `pages.txt`、`08-album-selected.png` |
| 任务详情、畅游图片 | 各进一个 | `…/hide/task/<id>/sort/by-time`、`…/hide/surf/anime-pictures.net/sort/by-time`；文档标题照旧带主体名，标题栏里不显示 | `pages.txt` |
| 没有网格的页面 | 畅游列表、源、运行配置 | 只有页面名 | `pages.txt`、`07-plugins-page-name-only.png` |
| 长路径 | 叠 5 个筛选（1025 px 的内容放进 647 px） | 从头显示；滚轮事件后 `scrollLeft` 变化（竖向 120 → 120，横向 60 → 180，滚到底 377.9 / 378）；滚动条占 3 px（`offsetHeight − clientHeight`，短路径时为 0）；渐隐在没到底时有、到底后消失 | `wheel-scroll.txt`、`regions-long-path.txt`、`02-long-path-*.png`、`03-long-path-scrolled-middle.png` |
| 窄窗口 | 缩到 800 宽（最小宽度），预览开着，短 / 长路径 | 图片名先截（长路径时剩 104 px）；页面名 45 px、复制按钮 26 px、窗口按钮 138 px、logo 格 64 px 都完整；三栏 168 / 464 / 168 | `narrow-window.txt`、`05-narrow-800-preview*.png` |
| 全屏 | `set_fullscreen` 进、出 | 全屏：没有标题栏与边线、`--kb-titlebar-h` 为 0、侧栏 logo `[14, 14, 36, 36]` 回来；退出后恢复 | `fullscreen.txt`、`06-fullscreen.png` |
| 启动页 | 在没有页面名的路由 `/dev/ui` 上临时挂一份 `InitScreen`（与启动期间的模块状态相同），测完卸载 | 左边 logo、中间只有 `Kabegame`、没有路径与复制、三个窗口按钮 | `init-screen.txt`、`12-init-screen*.png`；另有单测 |
| 失去焦点 | 主窗口不是活动窗口时读计算值 | 左、中、右三块 `opacity` 0.6，标题栏本身 1 | 计算值见回归 TB38；有焦点时的样子见 `01-gallery.png`；切换由单测覆盖 |
| 应用背景 | 开、关各截一张 | 开：标题栏与侧栏都是 `rgba(255,255,255,0.28)` + `blur(24px) saturate(1.4)`；关：`--kb-bg-titlebar` | `app-background.txt`、`09-*.png`、`10-*.png` |
| 对话框打开时 | 「从本地导入」对话框、图片预览各开着时 CDP 点复制 | 复制按钮是命中目标（`<body>` 为 `pointer-events: none`）；剪贴板得到完整路径；对话框数不变；遮罩从 36 开始、标题栏 `z-index` 2000000000 | `copy-with-dialog.txt`、`copy-with-preview-dialog.txt`、`11-dialog-open.png` |
| `app-region` 计算值 | 逐个读 | 标题栏、左栏、logo 格与图片、图片名、胶囊、页面名：`drag`；路径（及里面的文字）、复制按钮、窗口按钮组与三个按钮：`no-drag` | `regions-long-path.txt`、`preview-open.txt`、`narrow-window.txt` |

**滚动条的做法在真实应用里生效**：路径元素上 `scrollbar-width` 与 `scrollbar-color` 的计算值都是 `auto`，`::-webkit-scrollbar` 的 3 px 高度生效
（放不下时 `offsetHeight − clientHeight` = 3，截图放大后可见一条细拇指）。没有用到「隐藏原生滚动条 + 自己画指示条」的备选。

**没做 / 做不了的**
- 没有主动把主窗口抢到前台去量「有焦点时 `opacity` 为 1」的计算值（不想打断正在用的窗口）；依据是一开始有焦点时的截图与单测。
- 窗口最小宽度是 800，缩不到任务里写的 760，窄窗口按 800 测。
- 滚轮是在页面里派发的合成 `WheelEvent`，验证的是处理函数；真实滚轮、拖滚动条没有测。验证开始前采样页面状态时见过路径的 `scrollLeft`
  自己从 0 变到 44（当时路径也不是我设的），应该是用户在试，没有当作证据。
- 其它语言的文案只核对了 JSON，没有切语言看。

## 与设计稿不一致之处

1. **栅格的最小宽度**：设计稿是 `minmax(0,1fr) auto minmax(0,1fr)`，实现是 `minmax(64px,1fr) auto minmax(138px,1fr)`。「logo 与窗口按钮不截」在设计稿里
   没有约束保证，这样写之后左栏至少放得下 logo 格、右栏至少放得下三个按钮；主窗口最小宽度 800 时两边各有 168 px，平时不起作用。
2. **复制成功的颜色**：设计稿写死 `#16a34a`，实现用 token `--kb-success`（`#10b981`）。
3. **等宽字体**：设计稿有 `--kb-font-mono`，`tokens.css` 里没有这个 token，实现用 UnoCSS 的 `font-mono`（`ui-monospace, SFMono-Regular, Menlo, …`），没有为此新增 token。
4. **滚动条拇指的颜色**：取真实的 `--kb-scrollbar-thumb`（`--kb-fg-subtle` 的 40%），比设计稿里临时写的主色 38% 淡一点。
5. **复制后的提示**：设计稿是「已复制：<完整路径>」，实现是「已复制」（`window.viewPathCopied`）。
6. **没有页面名时**：设计稿没有这种情形；实现里页面名为空（启动页、没有 `meta.title` 的 `/dev/ui`）时中间显示 `Kabegame`。
7. **macOS 的红绿灯布局**没有实现（按要求）；左栏是一个 flex 容器，以后在 logo 前面加一格即可。
8. **侧栏**：logo 拿掉后没有另加留白，第一个导航项在标题栏下 4 px（导航原有的 `py-1`）。设计稿只画了标题栏，没有规定这里。

## 实现上的取舍

- **视图路径的登记是一个列表，不是单个槽**：`useWindowTitlePart` 是「后登记的覆盖先登记的」，够用是因为现在没有 keep-alive。`ImageGrid` 自己是按
  keep-alive 写的（`isRouteActive`），几个网格并存时单槽会让非激活的那个占着位置，所以视图路径取「给出非空路径的那个」。登记的写法（setup 里调一次、卸载时撤掉）与原来相同。
- **标题栏没有 props**：启动页与主界面是先后两个 Vue app，启动页卸载后主界面才挂载，启动期间模块状态是空的，自然只显示应用名。
- **路径的文字是 `v-for` 出来的行内 `<span>`**：之间没有空白节点，选中复制出来的与复制按钮给的一样；拖动区只按盒子算，行内元素不会多报区域。

## 应用状态

开始时：路由 `/gallery?pvwimgid=…`，图片预览开着、处于应用内全屏并在自动播放（每几秒换一张）；窗口 1624×926、未最大化、未全屏；应用背景关；
画册页的本地选中记忆 `/c3cc78c0-…/`；隐藏过滤开。

结束时：已恢复成同样的状态——路由 `/gallery?pvwimgid=374` 起、预览开着、应用内全屏、向后自动播放（`13-after-restored-state.png`）；窗口 1624×926、
未最大化；应用背景关；画册选中记忆与隐藏开关是原值；临时挂的启动页已卸载；系统剪贴板的文本每次测完写回。

没法完全一样的：
- 页面整页重载过几次（改完源码后的热更新与一次手动重载，另有两次经 dev 工具打开预览），自动播放从图片 374 重新开始，不是当时播到的那一张；画廊网格的滚动位置也随之重置。
- 验证期间用户也在操作这个窗口（画廊的筛选被换过几次，不是我做的）。
- 画廊头部的总数在验证期间从 14632 变成 14631。我做过的操作里没有删除、隐藏或改图片的（只有路由跳转、切隐藏开关并还原、改两个前端设置并还原、
  点翻页 / 复制 / 关闭按钮、开关对话框与预览），应用日志里这段时间也没有相关记录，原因没有查到；请留意是不是自己操作的。
- 12:59:38 的应用日志里有两条前端报错（`useWindowViewBody is not defined`）：是我分两步写 `ImageGrid.vue`（先加调用、再加 import）时热更新的中间状态，随后整页重载过。

## 手测清单

| 项 | 做什么 | 预期 |
|---|---|---|
| TB42 拖动 | 按住 logo、图片名、页面名那一格、各栏空白处拖动；双击页面名 | 窗口移动；双击最大化 / 还原 |
| TB42 路径 | 在路径上按住拖动选字；滚轮；拖底部 3 px 的滚动条 | 文字被选中、路径滚动，窗口不动 |
| TB42 复制 | 真实点击复制按钮；悬停看提示 | 变对勾约 1.2 s，窗口不动；提示「复制完整路径」 |
| TB43 语言 | 切到英文 / 日文 / 韩文 / 繁体中文 | 页面名与复制提示跟着语言变 |
| TB16 冷启动 | 重启应用，看启动页的标题栏 | 左边 logo、中间 `Kabegame`，能拖、三个按钮可用 |
| TB44 其它平台 | Windows / macOS / Web / Android 平板 | 侧栏顶部仍有 logo，布局同改前 |

回归文档 `versions/latest/regression.md` 的 TB28–TB41 已勾选（各条写明了怎么确认的），TB42–TB44 未勾选。
