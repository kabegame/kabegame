# 主窗口自绘标题栏 —— P1（Linux）结果

> 2026-12-06，本机 KDE Plasma 6 Wayland（缩放 1.45），dev 应用。对应计划：[README.md](README.md) 的点 1、2、4、5（Linux）、6、7、8、10。
> 实现与大部分验证由子代理完成（03:21 之后没有再动，被停掉），收尾由主会话接手：审阅全部改动、重跑类型检查与单测、
> 在真实应用里复核关键行为、写本文。下面每条验证都标明是谁做的。
> 改动都在工作区（分支 `feat/app-file-drop`），没有提交。

## 结论

P1 的代码、文档、回归条目都已完成，P0 脚手架已删。自动能验证的全部通过；真实鼠标的部分（拖动、双击、右键、缩放）
在正式实现上还没有人测过，见「手测清单」。

## 改动清单

**Rust / CEF**（P0 时已是正式代码，P1 只删了日志块）
| 文件 | 内容 |
|---|---|
| `src-tauri/tauri-runtime-kbcef/src/titlebar.rs`（新） | label → 标题栏高度的登记表 |
| `src-tauri/tauri-runtime-kbcef/src/lib.rs` | 公开 `custom_titlebar(label, height_dip)` |
| `src-tauri/tauri-runtime-kbcef/src/webview.rs` | `on_draggable_regions_changed` 转发拖动区；拖放回调按 `drop_enabled` 早退。P0 的区域日志已删 |
| `src-tauri/kabegame/src/startup.rs` | Linux 上登记 `custom_titlebar("main", 36)` 并 `decorations(false)` |
| `third-patches/cef/13-linux-frameless-custom-frame.patch`（新）、`third-patches/cef/README.md` | CEF 补丁 13 |

**前端：新增**
| 文件 | 内容 |
|---|---|
| `apps/kabegame/src/utils/windowFrame.ts` | `TITLEBAR_HEIGHT`、`HAS_CUSTOM_TITLEBAR`、`titlebarHeight`（响应式，给脚本里按视口定位的东西用）、`applyTitlebarVars()` |
| `apps/kabegame/src/composables/useWindowFrameState.ts` | 最大化 / 全屏 / 激活态，全窗口一份 |
| `apps/kabegame/src/components/window/WindowTitleBar.vue` | 标题栏与三个按钮；窗口边线也在这里（teleport 到 `<body>`） |
| `apps/kabegame/src/components/ui/popper.ts` | `popperCollisionPadding`：Reka 定位浮层的碰撞边距，顶边加标题栏高度 |
| `packages/kabegame-i18n/src/locales/*/window.json` | `window.minimize` / `maximize` / `restore` / `close`，五种语言 |

**前端：修改**
- 布局：`App.vue`（`.app-container` 改纵向、新增 `.app-body`、挂标题栏、全屏时不画）、`bootstrap/app.ts`（入口调 `applyTitlebarVars()`）、
  `composables/useWindowTitle.ts`（导出 `windowTitle`）、`views/InitScreen.vue`（启动页挂标题栏）。
- UnoCSS 与 token：`uno.config.pub.ts`（快捷方式 `top-app` / `inset-app`，规则 `app-drag` / `app-no-drag`，色板 `kb-bg-titlebar`）、
  `styles/tokens.css` 与 `theme/colorTheme.ts`（`--kb-bg-titlebar`）。
- 铺满视口的浮层换 `inset-app`：`ui/Dialog.vue`、`ui/AlertDialog.vue`、`ui/MessageBoxHost.vue`、`ui/Sheet.vue`、`ui/Lightbox.vue`、
  `common/ImagePreviewDialog.vue`（含应用内全屏态）；`FileDropOverlay.vue` 按标题栏下沿裁切；`100vh` 的高度上限减标题栏。
- 碰撞边距改用 `popperCollisionPadding`：`ui/` 下的 `Autocomplete`、`Combobox`、`ContextMenu`、`DropdownMenuContent`、`FilterDropdown`、
  `MenuSub`、`Popconfirm`、`PopoverContent`、`Select`、`Tooltip`，以及 `components/ContextMenu.vue`、`common/form/KbMultiSelect.vue`。
- 贴顶的东西让出标题栏：`ui/Toaster.vue`、`common/FrameMonitor.vue`、`common/HoverRevealPanel.vue`、`kamechan/KamechanMascot.vue`（拖动范围）、
  `views/Albums.vue`（侧栏高度）。
- i18n：各语言 `index.ts` 引入 `window.json`。

**文档**：`src-tauri/tauri-runtime-kbcef/README.md`（「自绘标题栏」一节）、`cocs/README.md`、`cocs/ui/COMPONENT_LIBRARY.md`、`AGENTS.md`、
`.cursor/rules/unocss-migration.mdc`、`versions/latest/changelog.md`、`versions/latest/regression.md`（TB1–TB26）。

**已删**：`apps/kabegame/src/debug/titlebarP0.ts`、`bootstrap/app.ts` 里的引入、`webview.rs` 的区域日志块。
`grep -rn "DEBUG-titlebar-p0" src-tauri apps` 为空。

## 验证

### 主会话复核（2026-12-06 10:27 之后，在用户正在运行的 dev 上）
| 项 | 做法 | 结果 |
|---|---|---|
| 类型检查 | `deno task check -c kabegame` | 通过，exit 0 |
| 前端单测 | `deno task --cwd apps/kabegame test` | 120 个文件、1252 个用例全部通过 |
| 标题栏在页面里的状态 | CDP 求值 | 矩形 `[0, 0, 1199.3, 36]`；`z-index: 2000000000`；`pointer-events: auto`；`app-region: drag`；带 `data-kb-persistent`；`--kb-titlebar-h: 36px`；标题文字「画廊 - Kabegame」与 `document.title` 相同；`.app-body` 从 36 开始 |
| 对话框打开时的遮罩 | 「从本地导入」对话框开着，量遮罩矩形并截图 | 遮罩 `[0, 36, 宽, 高−36]`，标题栏在它上面、不变暗 |
| 对话框打开时点最大化 / 还原 | CDP 鼠标事件点标题栏第二个按钮，各一次 | 按钮是命中目标（此时 `<body>` 是 `pointer-events: none`）；窗口 1199×799 → 2648×1419 → 1199×799；对话框始终还在；最大化时边线消失、还原后回来 |
| `titlebar.rs` 单测 | `deno task test -c kabegame --skip vue -- -p tauri-runtime-kbcef --lib titlebar` | 1 个用例通过 |
| 脚手架残留 | `grep` 与目录检查 | 无 |

### 子代理留下的验证（证据在 [p1-evidence/](p1-evidence/)，主会话读过记录、没有逐条重做）
- **各种浮层**（`overlays.txt`、`03`–`14` 号截图）：Dialog、AlertDialog、`messageBox.confirm`、右侧与底部 Sheet、Lightbox、图片预览及其应用内
  全屏、拖入提示，最小 `top` 都是 36；toast 视口从 48 开始。每种浮层开着时用 CDP 点最大化，窗口最大化且浮层不关。
- **最小化与关闭**：Dialog 开着时 CDP 点最小化、恢复、点关闭（隐藏到托盘）、恢复，对话框都还在。
- **菜单的碰撞边距**：下拉菜单与选择框的触发器滚到视口底部再打开，翻到上方，`--reka-popper-available-height` 等于「触发器 top − 偏移 − 标题栏 − 8」。
- **拖动区**（当时构建里的区域日志）：10 个区域，标题栏整行 `drag(0,0 1179x35)`，按钮组与三个按钮是 `no-drag`；Dialog、AlertDialog、Sheet、toast
  开合不产生新的报告；窗口全屏时列表为空，退出后恢复。
- **窗口全屏**：没有标题栏与边线，`--kb-titlebar-h` 为 0，内容从 0 开始；退出后恢复。
- **失去焦点**：KWin 脚本切换活动窗口，标题与按钮 `opacity` 0.6 ↔ 1。
- **启动页**（`coldstart.txt`、`18`–`20` 号截图）：冷启动时启动页有标题栏（标题 `Kabegame`、三个按钮）；失败态同样有。
- **应用背景开 / 关**（`15`、`16` 号截图）：开着时标题栏与侧栏同一套毛玻璃，关着时是侧栏底色。
- **KWin 窗口几何**（`kwin-windows.txt`）：主窗口外框 = 客户区（没有服务端装饰）；畅游窗口客户区比外框低 28.28（仍是系统标题栏）。

## 与计划不符之处

实现比计划多做或做法不同的地方，都是为了让效果成立，计划 README 没有逐条回写：
1. **标题栏高度用行内样式写死 36 px**，不读 `--kb-titlebar-h`：标题栏只在非全屏时渲染，不需要跟着变量归零。
2. **标题栏底色是新 token `--kb-bg-titlebar`**（侧栏底渐变的起点色），不是计划写的「背景透明」；开着应用背景时才换成和侧栏同一套毛玻璃。
3. **窗口边线画在标题栏组件里并 teleport 到 `<body>`**，不是给 `.app-container` 加边框：放在标题栏里会继承拖动区，整个窗口都变成可拖。
   边线是 `pointer-events: none` 的覆盖层，不占布局。
4. **按钮悬停底色只有浅色一套**（`rgba(0,0,0,0.1)`）：计划写了深色主题用 `rgba(255,255,255,0.1)`，实现没有区分。现有五个内置主题
   （`src/theme/builtin/`）都是浅色，目前无影响；以后加深色主题要补。
5. **多出一个 `popper.ts` 与 `titlebarHeight`**：Reka 的碰撞边距是脚本里的数，读不了 CSS 变量，所以另有一个响应式的高度。
6. **让出标题栏的地方比计划列的多**：`FrameMonitor`、`HoverRevealPanel`、看板娘的拖动范围、画册页侧栏高度、`Sheet` 的三个方向。
7. **标题左侧垫了一块与按钮组等宽的空白**，让标题相对整个窗口居中。
8. **按钮不进 Tab 序、按下不抢焦点**（`tabindex="-1"`、`@mousedown.prevent`）：计划没写。
9. **`.app-main` 加了 `position: relative`**：为了保持改前的计算值。`App.vue` 有一条规则
   `.app-container > :not(.app-background-layer):not(.file-drop-overlay) { position: relative; }`，改前 `.app-main` 是
   `.app-container` 的直接子元素、靠它得到 `relative`；包进 `.app-body` 之后不再是直接子元素，所以显式补上。行为与改前相同，
   不是新的行为变化。

P0 里已知、仍然成立的两条：分数缩放下拖动区向内取整（36 px 的标题栏报成 35 高）；页面重载的头 0.3–1.1 s 没有拖动区。

## 子代理事后补充的情况（2026-12-06，问答所得，主会话没有复核）

- **最大化后自己还原，出现过两次，原因不明**：最开始两次用 CDP 点最大化，窗口约 2 秒后自己还原（03:04:18 最大化 → 03:04:20 还原；
  03:04:20 最大化 → 03:04:22 还原），期间没有点击；之后 15 次都正常，主会话复核的那一次也正常。可能是当时有人在动窗口。手测 TB19 时留意。
- **最终构建上没有直接看过拖动区列表**：区域日志在删脚手架时一起删了，「拖动区到了窗口」的证据来自只差那段日志的前一个构建；
  最终构建只核对了页面里的 `app-region` 计算样式与 KWin 几何。真实鼠标拖得动（TB15）就等于确认了。
- **只测了一部分的**：碰撞边距只量了下拉菜单与选择框，其余 10 个组件只是换成同一个值；Sheet 只测了右和底；`Dialog` 的 `fullscreen`
  形态没测；看板娘只确认了顶部边距是 36 px，没有真的拖到顶；启动页的失败态是在运行中的页面里临时挂载的，不是真的启动失败。
- **没验证的**：按钮悬停底色与原生提示；畅游里外部页面写 `app-region` 不起作用（P0 只在区域层面确认过未登记的 webview 不转发）。
- **考虑过、没做的**：DevTools / 弹窗 browser 共用 client 时不转发拖动区（P0 的建议）；看板娘气泡的顶边夹取；上下 Sheet 默认的 `85vh`；
  窗口边线用 `--kb-line` 偏淡、要不要换更深的没定（1.45 倍缩放下边线实际是 1 个物理像素、0.69 CSS px）。
- **观察到的小事**：拖动区列表里有一条零高度的 `drag`（标题左侧的占位块）和三个图标的 `no-drag`，无影响；`InitScreen` 的 `bg-kb-bg`
  可能是无效的背景色（token 是渐变），是既有问题、没查。
- **验证时动过、没恢复的应用状态**：原来开着的图片预览（应用内全屏）被关掉，画廊页码与滚动位置重置；DevTools 窗口因 dev 重启 3 次而关闭；
  窗口大小与位置变成重启后的缺省值。应用背景开关、全屏、最大化、畅游记录都已恢复原样。

## X11 会话：右键标题栏后整个桌面收不到鼠标（已修，CEF 补丁 14）

2026-12-06，用户在 Ubuntu 22.04 虚拟机（GNOME 42.9，Xorg）里发现：右键标题栏弹出系统的窗口菜单，左键点别处关掉后，虚拟机不再接受
鼠标输入（所有应用，键盘正常）。

- **现象的直接原因**（[p1-evidence/x11-gnome-pointer-grab.txt](p1-evidence/x11-gnome-pointer-grab.txt)，X 服务器的抓取记录）：指针设备被
  gnome-shell 的一个被动抓取冻结（`from passive grab`、`device frozen`），X 认为左键一直按着。
- **复现**（虚拟机里用 XTest 发真实输入，`p1-evidence/scripts/xt.py`）：右键标题栏后菜单弹出（`21-x11-gnome-window-menu.png`），但这时
  没有任何客户端抓着指针；再左键点一下任何地方，指针就永久冻结。
- **根因**：Chromium 在 X11 上处理标题栏右键时（`WindowEventFilterLinux::OnClickedCaption` → `X11Window::ShowWindowControlsMenu`）向窗口
  管理器发 `_GTK_SHOW_WINDOW_MENU`，发之前没有放掉这次按键带来的指针抓取。mutter 给菜单建抓取失败，菜单在没有抓取的状态下显示，之后的
  点击被 Shell 的被动按键抓取截住、不再放行。同一个文件里移动窗口的那条路（`DoWMMoveResize`）是先 `UngrabPointer` 再发消息的。
- **对照**：不按鼠标键，由外部客户端替主窗口发同一条消息（`p1-evidence/scripts/menu.py`），菜单打开时 Shell 正常抓着指针，点外面后
  正常释放，不卡。
- **修复**：`third-patches/cef/14-x11-window-menu-ungrab.patch`（Chromium 侧补丁，发消息前 `connection_->UngrabPointer`）。增量重编 CEF 后
  在同一台虚拟机复测：右键标题栏后分别用点应用内容、按 Esc、点桌面关闭菜单，共 5 次，菜单打开时有抓取、关闭后释放，鼠标照常可用。
- **恢复办法**（没带补丁 14 的构建上遇到时）：键盘 Alt+F2，输入 `r`，回车，重启 GNOME Shell；应用不会被关掉。
- 这个问题与标题栏自绘无关的窗口也有（任何没有 Views 上下文菜单的 CEF 窗口，X11 上右键其标题区域），只是有系统标题栏时右键落在窗口
  管理器自己的装饰上，走不到这条路。Wayland 不受影响。

同一台虚拟机上用 XTest 顺带测了 GNOME Xorg 下的其它行为（`p1-evidence/scripts/x11test.sh`），全部符合：没有系统标题栏
（无 `_NET_FRAME_EXTENTS`，`_MOTIF_WM_HINTS` 的装饰位为 0）；拖动标题栏窗口跟着移动；双击最大化、再双击还原；拖右边缘、标题栏顶边、
右下角能缩放；点最大化后按住标题栏往下拖会还原；最小化、关闭（隐藏到托盘）之后都能恢复。

## 手测清单（需要真实鼠标）

回归文档 `versions/latest/regression.md` 的 TB15–TB26 是未勾选项，其中本机能做的：

| 项 | 做什么 | 预期 |
|---|---|---|
| TB15 | 主界面：在标题栏空白处拖动、双击、右键；`Meta`+左键拖动 | 窗口移动、最大化 / 还原、弹出 KWin 窗口菜单 |
| TB17 | 对话框、确认框、侧边面板、看图、图片预览、下拉菜单各开着时：拖动、双击、右键标题栏；点三个按钮 | 都照常；浮层不因此关闭（下拉菜单开着时拖标题栏、菜单不关，属已知） |
| TB18 | 拖四条边、四个角；最大化后把鼠标移到屏幕边缘、按住标题栏往下拖 | 能缩放（标题栏顶上 4 px 也是缩放区）；最大化后边缘不再缩放、往下拖会还原 |
| TB19 | 点最小化、最大化 / 还原、关闭；悬停看底色与提示 | 行为同系统按钮；关闭后从托盘能再打开；关闭按钮悬停是红底白字 |
| TB16 | 启动期间与启动失败时拖动标题栏、点三个按钮 | 能拖、能最小化 / 最大化 / 关闭 |
| TB20 | 从文件管理器拖文件到窗口，包括拖到标题栏上 | 提示浮层从标题栏下沿开始；松手照常进导入对话框 |
| TB22 | 插件页把卡片滚到贴近标题栏时右键 | 快捷预览面板顶边不高于标题栏下沿 + 8 px |

本机做不了的：TB23（X11 会话）、TB24（GNOME）、TB25（Windows / macOS 不变）、TB26（Web / Android 不变）。
