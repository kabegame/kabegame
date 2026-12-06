# 主窗口自绘标题栏 —— P0 实测结果（Linux 部分）

> 实测时间：2026-12-06（本机，KDE Plasma Wayland）。对应计划：[README.md](README.md) 的「P0 实测」表。
> 本文只记录结果与建议。手测记录由用户写在「手测清单」各条末尾；计划 README 已按结论改写（最终定为方案 A，理由见 README「标题栏与浮层的层级」）。
> 状态用三个词：**已确认**（本机自动测出，有原始证据）、**需手测**（要真实鼠标经过系统命中测试，见「手测清单」）、
> **本机无法测**（缺平台或会话）。

## 结论速览

| # | 项 | 结论 | 状态 |
|---|---|---|---|
| 1 | KWin Wayland 上无边框窗口外面有没有 KWin 标题栏 | 有（窗口外框比客户区高 28.28 逻辑像素），与计划推断一致；CEF 补丁 13 之后消失，外框 = 客户区 | 已确认 |
| 1 | 补丁 13 之后拖边缩放有无残影 | 由混成器改尺寸、最大化 / 还原后画面铺满、四边没有未画到的条带；用鼠标拖边的过程没法自动看。手测：无残影，只有毫秒级的空白边缘，与原来带边框的窗口一致 | 已确认（H1 手测通过） |
| 2 | 拖动、缩放、双击最大化、右键窗口菜单、Meta+拖动、最大化后的边缘 | 全部要真实鼠标。手测：拖动、四边四角缩放、双击最大化、右键窗口菜单、Meta+拖动、最大化后的边缘、三个窗口按钮全部正常 | 已确认（H2 手测通过）；X11 会话本机无法测 |
| 3 | 第一次拖动区报告时 BrowserView 是否已挂窗 | 已挂。3 次冷启动与全部 53 次报告里 `view` / `window` 都非空，不需要「挂窗后补交」 | 已确认 |
| 4 | 子 frame 里的 `app-region` 会不会报上来 | 不会。同进程 `srcdoc` iframe、跨进程的网页壁纸 iframe、场景宿主 iframe 三种都不报，回调里的 frame 恒为主 frame | 已确认 |
| 5 | Windows | — | 本机无法测 |
| 6 | macOS | — | 本机无法测 |
| 7 | 对话框、看图打开时标题栏可拖可点；DevTools 打开时 | 区域层面：真实对话框（层级 3002）、预览（2000）、下拉菜单、DevTools 打开时区域列表都不变。另发现：Reka 的模态层打开时 `<body>` 是 `pointer-events: none`，标题栏只提层级还点不到，要自己写 `pointer-events: auto`（见「与计划不符」第 2 条）。手测：对话框盖住顶部条时能拖、能双击；顶部条提到浮层之上时按钮能点，但点一下对话框就关；下拉菜单开着时拖标题栏菜单不关（接受）；预览弹窗在夹具里低于顶部条（顶部条在上的情形都通过）；DevTools 打开时照常 | 已确认（H7、H8 手测） |
| 8 | GNOME Wayland | — | 本机无法测 |
| 9 | 遮罩盖住顶部条 | 区域层面三条推论都成立：开关遮罩、只改层级时 Blink 不重报（列表不变）；`no-drag` 的按钮与浮层按钮在列表里；列表顺序就是布局树先序，浮层按钮放在顶部条之前时它的 `no-drag` 排在 `drag` 前面。手测 (a)–(e) 全部符合，方案 B（遮罩盖住标题栏）可行；两种摆法上手对比后，计划仍定为方案 A（标题栏始终在应用之外、盖在所有浮层上面） | 已确认（H9 手测通过，2026-12-06 02:12） |

补丁 13 已写、已增量重编 CEF（约 6.5 分钟）、已在重启后的 dev 上验证。

## 环境

| 项 | 值 | 依据 |
|---|---|---|
| 系统 | Ubuntu 26.04 LTS，内核 7.0.0-22 | `lsb_release -ds`、`uname -r` |
| 桌面 / 会话 | KDE Plasma 6.6.4，KWin 6.6.4，Wayland 会话 | `XDG_SESSION_TYPE=wayland`、`XDG_CURRENT_DESKTOP=KDE`、KWin `supportInformation` 的 `Operation Mode: Wayland` |
| 装饰 | KWin 装饰插件 `org.kde.breeze` | 同上 |
| 屏幕 | 逻辑 2648×1490，缩放 1.45（页面 `devicePixelRatio` = 1.45） | 同上、页面求值 |
| CEF / Chromium | CEF 分支 8078（上游 `6028375a`）+ kabegame 补丁 02–13，Chromium 156.0.8078.96 | CDP `/json/version` 报 `Chrome/156.0.8078.96`；导出包名 `cef_binary_156.4.36-kabegame-build.3676+ga3efa12+chromium-156.0.8078.96` |
| 主窗口是原生 Wayland 还是 XWayland | **原生 Wayland** | 见下 |

主窗口是原生 Wayland 的三条依据（缺省启动）：
- 子进程命令行带 `--ozone-platform=wayland`（`ps` 看 `kabegame-cef-helper --type=gpu-process`）。
- 主进程连着 `/run/user/1000/wayland-0`（`ss -xp` 按 inode 配对，两条连接）。它同时连着 `@/tmp/.X11-unix/X1`，那是 CEF 里
  编译期就有的 X11 代码建的连接，不是窗口。
- XWayland 的根窗口树里没有这个窗口：`xwininfo -display :1 -root -tree | grep -i kabegame` 无输出。
  （对照：用 `KABEGAME_OZONE_PLATFORM=x11` 启动时，同一条命令列出 `0x1600004 "画廊 - Kabegame"`。）

实测期间本机还开着已安装版的 Kabegame（`/usr/lib/kabegame/`，另一套 CEF profile），没有动它。另有别的会话在同一个工作区里改
前端（拖入 / 插件导入相关），dev 的热更新把那些改动也带了进来，与本实验无关，也不在 `p0-temp.patch` 里。

## 临时构建怎么启动

```bash
cd /home/cm/code/kabegame
deno task dev -c kabegame                                  # 原生 Wayland（缺省）
KABEGAME_OZONE_PLATFORM=x11 deno task dev -c kabegame      # 同一个构建当 XWayland 客户端跑（不等于 X11 会话）
```

- 带补丁 13 的 `libcef.so` 已经导出到 `bin/linux/x86_64/cef-build/`，上一次启动时也已拷进 `target-dev/debug/`
  （两处 md5 都是 `ff6707ba…`），直接启动即可，不用再编 CEF。
- 我启动的 dev 进程已全部停掉。
- 看拖动区日志：`grep "titlebar-p0 regions" .kabegame/debug/data/logs/kabegame.<UTC 日期>.log | tail`。
- 窗口现在没有系统标题栏。顶部 36 px 蓝灰色的条是拖动区，右端四个按钮：测试按钮、最小化、最大化、关闭（关闭走
  `CloseRequested`，隐藏到托盘）。右下角是夹具的控制面板，左下角绿字是最近 8 条点击记录。
- 打开 DevTools：`Ctrl+Shift+D`（DevTools 是另一个带系统标题栏的窗口）。
- 想暂时回到系统标题栏：`git apply -R .claude/plans/custom-titlebar/p0-temp.patch`（CEF 不用换，补丁 13 只作用于无边框窗口）。

### 夹具（`window.__titlebarP0`）

| 面板按钮 | 等价的 JS | 作用 |
|---|---|---|
| 遮罩 开/关 | `__titlebarP0.mask(true / false)` | 铺满视口的半透明遮罩，没有 `app-region`，层级 2600，高于顶部条（2500）。被点时记 `click #tbp0-mask（遮罩）at x,y` |
| 测试按钮 遮罩之上/之下 | `__titlebarP0.probeAbove(true / false)` | 把顶部条（连同右端的 `no-drag` 按钮）提到遮罩之上（2700）或放回之下 |
| 顶部条 在所有浮层之上 开/关 | `__titlebarP0.barTop(true / false)` | 顶部条提到 2000000000 并写 `pointer-events: auto`（计划方案 A 的摆法），用来在应用真实的对话框 / 预览打开时对照 |
| 浮层按钮 关→之后→之前 | `__titlebarP0.float("off" / "after" / "before")` | 一个 `no-drag` 的粉色按钮，位于 x 300–450、y 18–54，上半截（y 18–35）伸进顶部条。`after` 放在 `<body>` 末尾（布局树里顶部条之后），`before` 放在顶部条之前 |
| iframe 开/关 | `__titlebarP0.iframe(true / false)` | 一个 `srcdoc` iframe，里面有 `app-region: drag` 的块 |
| 清空记录 | `__titlebarP0.clearLog()` | — |
| — | `__titlebarP0.reset()`、`.state()`、`.log`、`.rects()` | 全部复位、当前状态、完整记录、各夹具元素的矩形 |

记录框里两类行：`click #…` 是夹具元素自己的 click 监听；`page <事件> … target=… trusted=…` 是文档捕获阶段记下的、
落在 y ≤ 54 的 `pointerdown` / `mousedown` / `mouseup` / `click` / `dblclick` / `auxclick` / `contextmenu`。在拖动区里
按下鼠标时，预期两类都不出现。面板和记录框的层级高于应用的所有浮层并写了 `pointer-events: auto`，应用的对话框开着时也能点。

## 逐项结果

证据文件都在 [p0-evidence/](p0-evidence/)。日志行的格式：
`titlebar-p0 regions label=<webview> count=<区域数> view=<BrowserView 存在> window=<BrowserView 已挂窗> frame[<上报的 frame>] [<区域列表>]`，
区域是 BrowserView 坐标（DIP），`drag(x,y 宽x高)` / `no-drag(…)`，顺序就是 CEF 回调给的顺序。

### 第 1 项 — KWin 标题栏与补丁 13

**怎么测的**
- KWin 脚本（`qdbus6 org.kde.KWin /Scripting … loadScript` + `run`，结果 `print` 到 journal）读主窗口的
  `frameGeometry` / `clientGeometry` / `noBorder` / `maximizeMode`。
- KWin 脚本把主窗口设为活动窗口，`spectacle -b -a -n -o <文件>` 截活动窗口（带装饰），再把原来的活动窗口还原。
- 补丁 13 之前、之后各做一遍；之后另用 KWin 脚本改 `frameGeometry`（1000×700、1400×900）、最大化、还原，每步读页面的
  `innerWidth` / `innerHeight`、Tauri 的 `plugin:window|is_maximized` 与新的区域日志，最大化与还原后各截一张。

**观察到什么**

补丁 13 之前（`01-before-patch13-kwin.json`、`01-before-patch13-active-window.png`）：
```
"noBorder": false, "frame": [724, 296, 1199.31, 827.59], "client": [724, 324.28, 1199.31, 799.31], "maximizeMode": 0
```
外框比客户区高 28.28 逻辑像素（1.45 倍下 41 物理像素），客户区整体下移同样的量。截图 1927×1388，窗口顶上是 KWin 的标题栏
（「画廊 - Kabegame」+ 最小化 / 最大化 / 关闭），下面才是页面的 36 px 顶部条；四周有 KWin 画的阴影。
窗口没有因为无边框崩溃或报错（CEF 的 X11 分支 `SetUseOSWindowFrame` 在 Wayland 会话里也会执行，dev 输出与应用日志里没有 X 错误）。

补丁 13 之后（`01-after-patch13-kwin.json`、`01-after-patch13-active-window.png`）：
```
"noBorder": false, "frame": [724, 310, 1199.31, 799.31], "client": [724, 310, 1199.31, 799.31], "maximizeMode": 0
```
外框与客户区相同。截图 1739×1159（= 1199.31×799.31 × 1.45），顶上直接是页面的顶部条，没有 KWin 标题栏，也没有阴影。
`noBorder` 两次都是 false：它是 KWin 侧「用户 / 规则要求不要边框」的开关，不反映客户端选了哪种装饰，判断要看两个几何的差。

补丁 13 之后由混成器改尺寸（每行依次是 KWin 几何、页面、最新区域日志的第一个区域）：
```
frameGeometry=724,310,1000,700   frame=client=[724,310,999.31,699.31]    innerWidth×innerHeight=1000×701   drag(0,0 999x35)
frameGeometry=600,200,1400,900   frame=client=[600,200,1399.31,899.31]   1401×900                          drag(0,0 1400x35)
最大化                            frame=client=[0,0,2648.28,1419.31] maximizeMode=3   2648×1420，is_maximized=true   drag(0,0 2648x35)
还原                              frame=client=[724,310,1199.31,799.31] maximizeMode=0   1199×799，is_maximized=false   drag(0,0 1199x35)
```
最大化与还原后的截图（`01-after-patch13-maximized.png`、`01-after-patch13-restored.png`）四条边逐像素检查：alpha 全为 255、
没有纯黑像素，画面铺满。

**结论**
- 计划现状 d 的推断成立：不打补丁时，Chromium 在 Wayland 上给无边框的 CEF 窗口请求服务端装饰，KWin 照画标题栏。
- 补丁 13 有效：`set_frame_type(kForceCustom)` + `FrameTypeChanged()` 之后 KWin 不再画标题栏。156 里三个名字与计划写的一致
  （`ui/views/widget/widget.h`：`enum class FrameType { kDefault, kForceCustom, kForceNative }`、`set_frame_type`、
  `FrameTypeChanged`；后者经 `DesktopWindowTreeHostPlatform::FrameTypeChanged` 到 `platform_window()->SetUseNativeFrame(false)`
  与 `NonClientView::UpdateFrame()`）。
- 服务端装饰没了之后，混成器也不再给阴影（计划「不做」里已写：先用 1 px 边线）。
- 改尺寸后没有残留条带。**用鼠标拖边缩放的过程**（CEF 注释说的 resize artifacts 指的就是这个）没法自动看，归手测 H1。

**状态**：标题栏有无、补丁效果——已确认；拖边缩放残影——需手测。

**附：同一个构建当 XWayland 客户端跑**（`KABEGAME_OZONE_PLATFORM=x11`，`02-xwayland-client.txt`、`02-xwayland-client-kwin.json`、
`02-xwayland-client-active-window.png`）。这不是 X11 会话（窗口管理器仍是 KWin Wayland 经 XWayland），只说明 Chromium 的 X11 路径：
```
_MOTIF_WM_HINTS(_MOTIF_WM_HINTS) = 0x2, 0x0, 0x0, 0x0, 0x0        ← decorations = 0
KWin: frame = client = [723.45, 344.14, 1202.76, 802.76]
titlebar-p0 regions label=main count=7 view=true window=true … [drag(0,0 1202x35) drag(0,12 976x12) no-drag(977,0 225x35) …]
```
同样没有 KWin 标题栏，拖动区照常上报。没有在不带补丁 13 的 libcef 上跑这一条（旧的 libcef 已被覆盖），所以不能说明 X11 上
补丁 13 是否必要；按 CEF 源码，X11 上原有的 `SetUseOSWindowFrame(false)` 已经够。

### 第 2 项 — 拖动、缩放、双击、右键、Meta+拖动

**怎么测的**：没法自动测。本机没有输入注入工具，CDP 的鼠标事件不经过窗口的命中测试。

**观察到什么**：只有间接的两条。
- 混成器一侧能移动、缩放、最大化这个窗口（第 1 项的 KWin 脚本），`resizeable` / `moveable` 都是 true。
- 补丁 13 之前的那次运行里，页面记录到一串可信的鼠标事件（`observed-real-mouse-events.txt`）：点了右端的测试按钮、最小化、
  最大化（之后在最大化状态下的 (2588, 11) 又点了一次还原）、关闭。坐标不在元素中心且带小数、按下到抬起 80–120 ms、
  最小化之后窗口又被还原，推断是当时在场的人用真实鼠标点的；不是本任务注入的。它说明 `no-drag` 按钮收得到真实点击、
  Tauri 的 `minimize` / `toggleMaximize` / `close` 在无边框窗口上可用。只作旁证。

**状态**：需手测（H2）。X11 会话：本机无法测。

### 第 3 项 — 第一次报告时 BrowserView 是否已挂窗

**怎么测的**：runtime 在 `on_draggable_regions_changed` 里每次记一行，带 `browser_view_get_for_browser()` 是否有值与
`view.window()` 是否有值。冷启动三次（补丁前、补丁后、X11 后端），期间多次整页重载。

**观察到什么**（`regions-before-patch13.log`、`regions-after-patch13.log`、`02-xwayland-client.txt`）
```
00:43:08.037 DEBUG … windowed top-level CEF window created and attached
00:43:10.143  INFO … titlebar-p0 regions label=main count=7 view=true window=true frame[main=1 … url=http://localhost:1420/] [drag(0,0 1188x35) …]
00:54:20.237 DEBUG … windowed top-level CEF window created and attached
00:54:22.209  INFO … titlebar-p0 regions label=main count=7 view=true window=true frame[main=1 … url=http://localhost:1420/] [drag(0,0 1199x35) …]
01:00:24.318 DEBUG … windowed top-level CEF window created and attached
01:00:26.169  INFO … titlebar-p0 regions label=main count=7 view=true window=true …
```
三次运行的日志里共 53 次报告，`view=false` 或 `window=false` 的 0 次。整页重载时先来一次空列表、0.3–1.1 秒后才是完整列表：
```
00:56:18.045 … count=0 view=true window=true … []
00:56:18.329 … count=7 view=true window=true … [drag(0,0 1199x35) …]
```

**结论**：BrowserView 在建窗时同步挂上（`attach_windowed_browser_views`），第一次报告在页面加载之后约 2 秒，此时早已挂窗。
计划点 2 的备注（handler 记住最后一份、挂窗后补交）不需要，没有加这层状态。重载后有一小段没有拖动区，属正常。

**状态**：已确认（Linux）。Windows / macOS 上建窗顺序相同，但没测。

### 第 4 项 — 子 frame 里的 `app-region`

**怎么测的**（`auto-experiments.txt` 的 4-1 … 4-6，补丁前另做过一遍含场景宿主）
- 同进程：夹具的 `srcdoc` iframe，里面一个 `app-region: drag` 的 320×60 块；读它的计算样式确认生效。
- 对照：给主文档里的 `<iframe>` 元素自己加 `app-region: drag`。
- 跨进程：打开网页壁纸 19748 的预览（`file:` iframe），经 CDP 在那个 iframe 的文档里插入一个 `app-region: drag` 的 300×80 块；
  场景壁纸 19585 的场景宿主 iframe 同样做了一遍。

**观察到什么**
```
4-1 打开 srcdoc iframe                       → 这期间没有新的拖动区报告
4-2 iframe 内的块                             → {"appRegion":"drag","rect":[0,0,317,60]}
4-3 对照：iframe 元素自己加 app-region: drag   → count=8 … [… no-drag(1154,0 45x35) drag(120,96 319x119)]
4-5 网页壁纸 iframe 里注入                     → {"isTop":false,"appRegion":"drag"}，这期间没有新的拖动区报告
4-9 场景宿主 iframe 里注入（补丁前那次，extra-before-patch13.txt） → {"isTop":false,"appRegion":"drag"}，这期间没有新的拖动区报告
```
全部 53 次报告的 `frame[…]` 都是 `main=1`、地址都是应用页。

**结论**：子 frame 里的 `app-region` 不上报，主文档里的盒子（包括 `<iframe>` 元素本身）才上报，与计划预期一致。源码依据：
`WebViewImpl::DraggableRegionsChanged`（`third_party/blink/renderer/core/exported/web_view_impl.cc`）只取
`MainFrameImpl()->GetDocument().DraggableRegions()`，跨进程子 frame 所在的进程没有主 frame，直接返回。不需要按 frame 过滤。

**状态**：已确认（Linux；这段是 Blink 的平台无关代码）。

### 第 7 项 — 对话框、看图、DevTools

**怎么测的**（`auto-experiments.txt` 的 7-1 … 7-9、D-1 … D-4；截图 `07-preview-open-page.png`、`07-dialog-open-page.png`）
- 打开网页壁纸的预览；打开「开始收集」下拉菜单，再打开「本地」收集对话框（合成点击只用来打开它们）。
- 每个状态下看区域日志，并在页面里用 `document.elementFromPoint` 读顶部条位置的命中元素、`<body>` 与顶部条的 `pointer-events`。
- 把顶部条提到所有浮层之上（`barTop`）再读一次。
- 经 `plugin:webview|internal_toggle_devtools` 打开 DevTools，看有没有来自 DevTools 的报告、主窗口的区域是否照常更新。

**观察到什么**

区域：预览、菜单、对话框打开与关闭都没有产生新的报告（列表不变）；整页重载后重新报出同样的 7 个区域。

命中（`elementFromPoint`，是页面内的命中，不是系统命中测试）：
```
预览打开      bodyPointerEvents=none barPointerEvents=none barZ=2500  (500,18) → 预览遮罩 "fixed inset-0 bg-[var(--kb-overlay)]…" z=2000
菜单打开      bodyPointerEvents=none barPointerEvents=none            (500,18) → <html>
对话框打开    bodyPointerEvents=none barPointerEvents=none barZ=2500  (500,18) → 对话框遮罩 z=3002；(1100,18) → 同一个遮罩
barTop 打开   bodyPointerEvents=none barPointerEvents=auto barZ=2000000000   (500,18) → tbp0-title；(1100,18) → tbp0-max
```
补丁前另单独试过（`extra-before-patch13.txt`）：只把顶部条的 `z-index` 提到 4000（高于对话框的 3002）、不写 `pointer-events`，
(1100,18) 命中的仍是对话框遮罩。

DevTools：
```
D-1 打开 DevTools → 这期间没有新的拖动区报告；KWin 多出一个窗口 frame=[924,396,799,628]，clientOffsetY=28.28（带系统标题栏）
D-2 DevTools 开着时打开浮层按钮 → count=8 … [… no-drag(300,18 150x35)]（主窗口的区域照常更新）
```

**结论**
- 浮层盖在顶部条上面不影响拖动区（也不看 `pointer-events`：顶部条的计算值是 `none` 时区域照样在）。
- Reka 的模态层（Dialog、DropdownMenu、预览弹窗）打开时把 `<body>` 设成 `pointer-events: none`。层外的元素继承这个值，
  即使层级更高也不是命中目标。标题栏 / 窗口按钮要在模态期间能点，必须自己写 `pointer-events: auto`（见「与计划不符」第 2 条）。
- DevTools 是独立的带系统标题栏的窗口，它的页面没有报拖动区，不影响主窗口。

**状态**：区域层面已确认；实际可拖可点——需手测（H7、H8）。

### 第 9 项 — 遮罩盖住顶部条

**怎么测的**（`auto-experiments.txt` 的 9-1 … 9-9）：依次开关遮罩、改顶部条层级、把浮层按钮放到布局树里顶部条之后 / 之前，
每步看区域日志。

**观察到什么**
```
基线                              count=7 [drag(0,0 1199x35) drag(0,12 973x12) no-drag(974,0 225x35) no-drag(974,0 67x35) no-drag(1042,0 55x35) no-drag(1098,0 55x35) no-drag(1154,0 45x35)]
9-1 打开遮罩                       → 没有新的报告     （页面里 elementFromPoint(500,18) = tbp0-mask）
9-2 关闭遮罩                       → 没有新的报告
9-3 顶部条提到遮罩之上（只改层级）   → 没有新的报告
9-5 顶部条 z-index 2000000000 + pointer-events:auto → 没有新的报告
9-7 浮层按钮 after（<body> 末尾）   → count=8 [drag(0,0 1199x35) … no-drag(1154,0 45x35) no-drag(300,18 150x35)]
9-8 浮层按钮 before（顶部条之前）   → count=8 [no-drag(300,18 150x35) drag(0,0 1199x35) … no-drag(1154,0 45x35)]
```
基线的 7 个区域对应：顶部条、它的标题子元素、按钮组、四个按钮。

**结论**（区域层面）
- 遮罩、层级、`pointer-events` 都不进入拖动区的计算；列表没变时 Blink 根本不回调（`LocalFrameView::UpdateDocumentDraggableRegions`
  里 `new_regions == document->DraggableRegions()` 直接返回）。
- `no-drag` 元素作为单独的区域报上来；报告顺序是布局树先序。CEF 的 `SetDraggableRegions` 按这个顺序并 / 减，所以 `before`
  时 `no-drag(300,18 …)` 先对空区域做减法、之后被顶部条的 `drag` 并回去，挖不掉；`after` 时挖得掉。这一步「挖不挖得掉」是按
  CEF 源码推的，实际点击归手测 H9 (c)。
- `app-region` 是继承属性：顶部条里没写 `app-region` 的标题子元素也报成 `drag`，按钮组里的四个按钮各自报成 `no-drag`
  （见「与计划不符」第 1 条）。

**状态**：区域层面已确认；(a)–(e)——需手测（H9）。旁证：`observed-real-mouse-events.txt` 里，遮罩开着、顶部条在遮罩之上时
测试按钮收到了真实点击（对应 (d)）。

### 第 5、6、8 项

Windows、macOS、GNOME Wayland：本机无法测。`p0-temp.patch` 可以拿到那两个平台上复用，见「改动清单」。

## 手测清单

每条都在 `deno task dev -c kabegame` 起来的主窗口上做。先点面板的「清空记录」。「不符合」的情况请记下记录框里的行。
做 H2、H9 时留意记录框：**在拖动区里按下鼠标，预期不出现任何 `page …` 行**。

### H1 — 拖边缩放有无残影（第 1 项）
- 先执行：无（`__titlebarP0.reset()`）。
- 动手：分别拖四条边、四个角，慢拖几秒、快速来回拖几次，放大与缩小都做；松手后再看一眼。
- 预期：内容始终贴着窗口边缘跟着变；没有残留的旧画面条带、黑条或透明条；松手后画面完整。
- 不符合：拖动中或松手后，边缘出现旧画面 / 黑色 / 透明的条带，或内容与窗口边缘错位、留下拖影。
  （出现的话，按计划改看 `DesktopWindowTreeHostPlatform` 一侧。）——符合，有毫秒级空白边缘和原窗口一致。

### H2 — 标题栏的原生行为（第 2 项）
- 先执行：`__titlebarP0.reset()`。
- 动手与预期：
  1. 在顶部条空白处（x < 970）按住拖动 → 窗口跟着移动；拖到屏幕边缘有 KWin 的贴靠预览。
  2. 四条边、四个角 → 光标变缩放形状，能缩放。顶部条最上面 4 px 也是缩放区（光标变上下箭头），再往下才是拖动。
  3. 双击顶部条空白处 → 最大化；再双击 → 还原（按 KDE「标题栏双击」的设置，缺省是最大化）。
  4. 右键顶部条空白处 → KWin 的窗口菜单（移动、调整大小、最大化、关闭……）。中键按 KDE 的设置。
  5. `Meta`+左键在窗口任意处拖动 → 移动；`Meta`+右键拖动 → 缩放。
  6. 最大化后：屏幕边缘不再出现缩放光标；按住顶部条往下拖 → 窗口还原并跟着移动。
  7. 依次点右端的 最小化 / 最大化 / 关闭 → 最小化到任务栏；最大化 / 还原；关闭后窗口隐藏到托盘，从托盘能再打开。
     记录框各出现一行 `click #tbp0-min` / `#tbp0-max` / `#tbp0-close`。
- 不符合：任何一步没有反应或行为不是系统的；第 1–4 步时记录框出现 `page pointerdown` / `page dblclick` / `page contextmenu`
  （说明页面收到了拖动区里的事件）；第 4 步弹出的是页面自己的菜单。
- X11：本机没有 X11 会话。之后登录 Plasma (X11) 会话时把 1–7 重做一遍。
- 12/06：用户确认 1–7 全部测过，正常。

### H9 — 遮罩盖住顶部条（第 9 项）
- (a) 先执行：`__titlebarP0.reset(); __titlebarP0.mask(true)`（面板「遮罩 开/关」，状态显示 `"mask":true`，整窗变暗）。
  动手：在变暗的顶部条空白处拖动、双击、右键。
  预期：与 H2 的 1、3、4 相同。不符合：拖不动 / 双击不最大化 / 右键没有窗口菜单。
- (b) 状态同 (a)。动手：在顶部条空白处（y < 36、x < 970）单击一下；再在条下面（y > 60）单击一下。
  预期：第一下记录框没有新行；第二下出现 `click #tbp0-mask（遮罩）at x,y`。
  不符合：第一下出现 `click #tbp0-mask` 或任何 `page …` 行。
- (c) 先执行：`__titlebarP0.float("after")`（面板点一次「浮层按钮」）。粉色按钮在 x 300–450、y 18–54。
  动手：点它的上半截（在顶部条里的那一半），再点下半截；再在上半截按住拖一下。
  预期：两下都出现 `click #tbp0-float（浮层按钮，after）…`；按住拖时窗口不动。
  不符合：上半截点不到，或按住拖时窗口跟着走。
  接着执行 `__titlebarP0.float("before")`（面板再点一次），重复同样三个动作。
  预期：上半截点不到、按住拖时窗口跟着移动（它的 `no-drag` 排在顶部条的 `drag` 之前，挖不掉）；下半截照常能点。
  不符合：`before` 时上半截仍能点（说明「按报告顺序并 / 减」的推断在命中测试上不成立）。
  做完执行 `__titlebarP0.float("off")`。
- (d) 先执行：`__titlebarP0.mask(true); __titlebarP0.probeAbove(true)`。动手：点右端的「测试按钮」。
  预期：出现 `click #tbp0-probe（顶部条右端的 no-drag 测试按钮）`。不符合：没有这一行。
- (e) 先执行：`__titlebarP0.mask(true); __titlebarP0.probeAbove(false)`。动手：点「测试按钮」所在的位置（它在遮罩下面，变暗了）；
  再在那里按住拖一下。
  预期：出现 `click #tbp0-mask（遮罩）at x,y`（y < 36），没有 `click #tbp0-probe`；按住拖时窗口不动。
  不符合：出现 `click #tbp0-probe`，或窗口被拖动，或什么都不记。
- 判定：(a)–(d) 都符合 → 方案 B 可行。（最终决定见 README：上手对比后定为方案 A。）
- 12/06 2:12: 记录全部符合

### H7 — 真实的对话框、看图打开时（第 7 项）
- (1) 先执行：`__titlebarP0.reset()`。动手：点「开始收集」→「本地」打开对话框（顶部条被遮罩盖住、变暗）。
  在顶部条空白处拖动、双击；再点右端「测试按钮」的位置。
  预期：能拖、能双击最大化，拖动与双击时对话框不关；点测试按钮的位置时点击落在对话框遮罩上（没有 `click #tbp0-probe`），
  对话框是否因此关闭请记下来。
  不符合：拖不动。——符合，但收集对话框遮罩能盖住，图片预览遮罩不行。
- (2) 对话框开着，点面板「顶部条 在所有浮层之上 开/关」（`__titlebarP0.barTop(true)`，顶部条恢复原色）。
  动手：拖动顶部条；点「测试按钮」；点「最大化」。
  预期：能拖；出现 `click #tbp0-probe`；能最大化。**请记下点这些按钮时对话框有没有被关掉**（按钮在对话框之外，Reka 可能把它
  当成「点外面」）。
  不符合：按钮点不到，或拖不动。——符合，且点击按钮对话框被关闭，因为点到no-drag会执行js.
- (3) 关掉对话框，打开一张图的预览（看图），把 (1)(2) 重做一遍。——预览遮罩调整不到head下方，在上方的case里都通过
- (4) `__titlebarP0.barTop(false)`，只打开「开始收集」的下拉菜单，在顶部条空白处拖动。
  预期：窗口能拖；菜单是否保持打开请记下来（拖动区里按下时页面收不到事件，菜单大概不会关，这与系统标题栏的习惯不同）。——正常拖动，菜单不会关，但这些都接受，因为js不执行。

### H8 — DevTools 打开时
- 先执行：`__titlebarP0.reset()`，按 `Ctrl+Shift+D` 打开 DevTools。
- 动手：拖动主窗口的顶部条、双击、点右端按钮；在 DevTools 里用元素选取（左上角箭头）去点主窗口顶部条的空白处和按钮。
- 预期：拖动、双击、按钮都照常；元素选取模式下，顶部条的按钮能选中，空白处（拖动区）选不中、按下时仍然是拖窗口。
- 不符合：DevTools 开着时顶部条拖不动或按钮点不到。选取模式下的表现请照实记下。——符合

### H0 — 启动与重载期间（顺带看）
- 动手：启动后页面还没出来的那一两秒，以及 `Ctrl+Shift+R` 重载后的一秒内，试着拖窗口。
- 预期：这段时间拖不动（拖动区列表是空的），只能用 `Meta`+拖动。P1 里启动页要挂同一个标题栏（计划点 7）。

## 改动清单

全部改动的 diff 在 [p0-temp.patch](p0-temp.patch)（只含本任务的文件；`git apply --check -R` 通过）。CEF 补丁本身在
`third-patches/cef/13-linux-frameless-custom-frame.patch`，也已经应用在 `third/cef` 的工作树里。

**留给 P1 的正式代码**

| 文件 | 内容 |
|---|---|
| `src-tauri/tauri-runtime-kbcef/src/titlebar.rs`（新） | label → 标题栏高度的登记表，`register` / `height`，一个单测（照 `page_zoom.rs` 写的，没有运行：`test-kabegame` 不覆盖这个 crate） |
| `src-tauri/tauri-runtime-kbcef/src/lib.rs` | `mod titlebar;`、公开 `custom_titlebar(label, height_dip)` |
| `src-tauri/tauri-runtime-kbcef/src/webview.rs` | `TauriCefDragHandler` 加 `drop_enabled` / `forward_drag_regions`；handler 在「开了拖放或登记了标题栏」时创建；拖放回调按 `drop_enabled` 早退；新增 `on_draggable_regions_changed`（去掉里面的 DEBUG 块后即正式形态） |
| `src-tauri/kabegame/src/startup.rs` | 常量 `MAIN_TITLEBAR_HEIGHT`；Linux 上登记 `custom_titlebar("main", …)` 并 `decorations(false)` |
| `third-patches/cef/13-linux-frameless-custom-frame.patch`（新） | 补丁 13 |
| `third-patches/cef/README.md` | 补丁表加 13 |

cef-rs 绑定里四个名字与计划的示意一致（`third/cef-rs/cef/src/bindings/x86_64_unknown_linux_gnu.rs`）：
`ImplDragHandler::on_draggable_regions_changed(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, regions: Option<&[DraggableRegion]>)`、
`browser_view_get_for_browser(browser: Option<&mut Browser>) -> Option<BrowserView>`、
`ImplView::convert_point_to_window(&self, point: Option<&mut Point>) -> c_int`、
`ImplWindow::set_draggable_regions(&self, regions: Option<&[DraggableRegion]>)`；`DraggableRegion.draggable` 是 `c_int`。

**脚手架**（`grep -rn "DEBUG-titlebar-p0" src-tauri apps` 共三处）

| 位置 | 去掉的办法 |
|---|---|
| `apps/kabegame/src/debug/titlebarP0.ts`（新，整个文件） | 删除文件（`apps/kabegame/src/debug/` 目录只有它） |
| `apps/kabegame/src/bootstrap/app.ts` | 删掉带标记的注释与下面那行 `if (IS_LINUX) void import("@/debug/titlebarP0")…` |
| `src-tauri/tauri-runtime-kbcef/src/webview.rs` 的 `on_draggable_regions_changed` | 删掉带标记的 `{ … tracing::info!(…) }` 块；之后 `frame` 参数没人用，改回 `_frame` |

**构建副作用**（不在 git diff 里）
- `bin/linux/x86_64/cef-build/` 换成了带补丁 13 的 CEF；`kabegame-cefbuild` 构建树同步更新。
- `third/cef` 子模块里的桥接分支 `kabegame-build` 多了一个自动固化的提交（`a3efa12db`，`build-chromium.ts` 的既有行为）。

**拿到 Windows / macOS 上复用**：应用 `p0-temp.patch` 后，把 `startup.rs` 里三处 `#[cfg(target_os = "linux")]` 与 `bootstrap/app.ts`
里的 `IS_LINUX` 放开到目标平台即可（计划的 P0 原本写三个平台都开，这次按任务只开了 Linux）。补丁 13 只在 Linux 编译。

**编译检查**：`check-kabegame`（vue-tsc + cargo check）通过，0 error。没有写 `versions/latest/` 的 changelog 与回归，没有改 `cocs/`。

## 与计划不符之处与修改建议

1. **`app-region` 是继承属性，现状 g 的注释不准确。**
   计划写「只收自己写了 `app-region` 的元素」。实测顶部条里没写 `app-region` 的子元素也各自报成一个区域，按钮组里的按钮各自报成
   `no-drag`。源码：`css_properties.json5` 里 `app-region` 是 `window-drag` 的代理属性，`window-drag` 是 `inherited: true`。
   影响：标题栏里的每个盒子都是一个区域（数量无妨）；**放在拖动元素里面、又没被 teleport 出去的浮层会继承 `drag`**，要点击就得
   自己写 `no-drag`。建议把现状 g 的那句注释改成「收计算值不是 `none` 的盒子，属性会继承」。

2. **模态期间标题栏只提层级点不到（影响方案 A 与 B）。**
   计划点 6、点 8 说标题栏层级高于所有浮层，「模态期间照样能拖、能关」。实测 Reka 的 Dialog、DropdownMenu、预览弹窗打开时
   `<body>` 是 `pointer-events: none`，层外元素继承它；把顶部条提到 4000 或 2000000000 都不够，要再写 `pointer-events: auto`
   才成为命中目标。拖动不受影响（拖动区不看 `pointer-events`）。
   建议：点 6 的 `WindowTitleBar`（方案 B 则是拆出来的按钮组）加 `pointer-events-auto`。另外要在 H7 (2) 里确认：点窗口按钮时
   Reka 会不会把它当成「点外面」而关掉对话框；会的话，要照 `layer.ts` 的 `keepOpenOnToast` / `isInAnyLayer` 的做法把窗口按钮排除。

3. **点 2 的「挂窗后补交」不需要。**
   第 3 项实测第一次报告时 BrowserView 已挂窗（三次冷启动、53 次报告无一例外），没有实现那层状态。建议删掉点 2 末尾的备注，
   改成一句「BrowserView 在建窗时同步挂上，第一次报告在页面加载之后」。

4. **区域换算成 DIP 时向内取整。**
   `WebViewImpl::DraggableRegionsChanged` 用 `BlinkSpaceToEnclosedDIPs`。1.45 倍缩放下，36 px 高的条报成 35 高
   （`drag(0,0 1199x35)`），按钮组 CSS 矩形 [973, 0, 226, 36] 报成 `no-drag(974,0 225x35)`。后果：标题栏最下面 1 DIP 不可拖
   （落到页面）；`no-drag` 元素的边缘可能有 1 DIP 仍算拖动区（点不到）。整数缩放下没有这个差。建议计划里记一笔即可；
   如果在意，窗口按钮组可以比视觉范围各多出 1 px。

5. **点 2：文件拖出的回调也按 `drop_enabled` 早退。**
   计划写「文件拖入的四个回调在 `!drop_enabled` 时早退」。实现里 `on_start_dragging`（真实文件拖出）也加了同样的早退：原来没有
   handler 时拖出同样不生效，这样才是「照没有 handler 的行为」。主窗口开着拖放，不受影响。请 P1 的评审确认这个取舍。

6. **列表没变时不回调；重载时先报空列表。**
   遮罩开关、层级变化不产生回调。整页重载时先来 `count=0`，0.3–1.1 秒后才是完整列表，这段时间窗口没有拖动区。runtime 原样
   转发即可（与「不存状态」的设计一致）。启动页挂标题栏（点 7）之前，启动的头一两秒窗口拖不动。

7. **DevTools 与弹窗的防护（建议，未观察到问题）。**
   DevTools 以 `client = None` 打开，沿用主 webview 的 client，`on_draggable_regions_changed` 理论上也会收到 DevTools 或弹窗
   browser 的报告，并转给它们各自的窗口。这次 DevTools 的页面没有报任何拖动区。P1 可以在回调里加一道「不是这个 webview 自己的
   browser 就不转发」。

8. **`--gen` 把 `third/cef` 里的残留文件带进了新补丁。**
   `third/cef/patch/patches/kabegame_flat_subprocess_path.patch` 是已删除的补丁 01 留下的未跟踪文件（`patch.cfg` 里没有引用它）。
   `deno task patch cef --gen --from 12` 把它当成新文件写进了补丁 13，我手工删掉了那一段，补丁 13 现在只含 `window_view.cc`
   的 16 行；`deno task patch cef --check` 通过。建议删掉那个残留文件，免得下次 `--gen` 再带上。

9. **现状 d 的两处补充。**
   - KWin 的 `noBorder` 在有无服务端装饰时都是 false，验收要比 `frameGeometry` 与 `clientGeometry`。
   - CEF 的 X11 分支在 Wayland 会话里照常执行（计划点 4 已提到），实测没有报错。

10. **与计划一致、可以落定的几条**：补丁 13 的写法（点 4）原样可用；主窗口 `decorations(false)` + `custom_titlebar`（点 5）可用；
    `is_maximized` 随混成器的最大化正确变化、尺寸变化后拖动区会重报（点 6 的 `useWindowFrameState` 有依据）；
    子 frame 不上报（第 4 项，不用按 frame 过滤）；窗口没有阴影（「不做」里的 1 px 边线仍然需要）。

## 证据文件

| 文件 | 内容 |
|---|---|
| `p0-evidence/01-before-patch13-kwin.json`、`01-after-patch13-kwin.json` | KWin 脚本读到的窗口信息（补丁前 / 后） |
| `p0-evidence/01-before-patch13-active-window.png`、`01-after-patch13-active-window.png` | spectacle 截的活动窗口（带装饰） |
| `p0-evidence/01-after-patch13-maximized.png`（缩到 1920 宽）、`01-after-patch13-restored.png` | 补丁后最大化、还原后的窗口 |
| `p0-evidence/02-xwayland-client.txt`、`02-xwayland-client-kwin.json`、`02-xwayland-client-active-window.png` | 同一构建当 XWayland 客户端跑 |
| `p0-evidence/regions-before-patch13.log`、`regions-after-patch13.log` | 两次运行的全部拖动区日志与建窗日志 |
| `p0-evidence/auto-experiments.txt` | 补丁后的自动实验全程：每步执行的 JS、返回值、新增的区域日志（第 4、7、9 项与 DevTools） |
| `p0-evidence/07-preview-open-page.png`、`07-dialog-open-page.png` | 预览、对话框打开时的页面截图（CDP 截图，不含窗口装饰） |
| `p0-evidence/observed-real-mouse-events.txt` | 补丁前那次运行里页面记录到的真实鼠标事件（旁证） |
| `p0-evidence/extra-before-patch13.txt` | 补丁前做过、补丁后没有重复的两个实验（场景宿主 iframe、只提层级不写 `pointer-events`） |
