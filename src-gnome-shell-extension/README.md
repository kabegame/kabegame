# Kabegame GNOME Shell 扩展（插件模式，Linux / GNOME 42–51）

GNOME 会话下的插件模式由它把 Kabegame 的壁纸窗口放到桌面上：
- 按标题 `kabegame-wallpaper <序号>` 认出壁纸窗口，序号 0 放主屏；
- 让窗口铺满那块屏、钉在所有工作区、压在最底层，不让最小化，并跟着显示器变化重新铺放；
- 经 D-Bus 告诉应用窗口在全局坐标里的位置，主窗口里的光标据此换到壁纸上；
- 把鼠标发给应用，应用再注入壁纸页面（壁纸窗口自己收不到，见下「桌面上的鼠标」）。

应用侧是 `src-tauri/kabegame/src/wallpaper/manager/gnome/`：
- `extension.rs`：版本门槛、在线检测、版本比对、安装、掉线监听；
- `mod.rs`：插件模式要求扩展在线，掉线就退回原生模式；
- `window_locator.rs`：问窗口位置；
- `../pointer_socket.rs`：收扩展发来的鼠标。

## 组成

- `core.js`：两份共用的逻辑。不写 `import`，也不定义入口。
- `legacy.js`：GNOME 42–44 的包装（`imports.*` 模块），`init()` 返回扩展对象。
- `esm.js`：GNOME 45+ 的包装（ES 模块），`export default class extends Extension`。
- `metadata.json`：扩展的 `metadata.json`（`uuid`、名字、说明、`version`、`session-modes`、`url`），改名字、说明或版本改这里。
  - **`version` 是约定版本，只在这里改**：应用编译期从这个文件读成 `extension.rs` 的 `PROTOCOL`，安装时再填进
    `extension.js`（`core.js` 里的占位 `@@KABEGAME_PROTOCOL@@`）。不用再改 Rust 或 js。
  - `shell-version` 不写在里面，安装时由应用按装的是哪一份包装填。
  - `uuid` 要等于 `extension.rs` 的 `UUID`，`session-modes` 要留着 `unlock-dialog`（单测核对）。

扩展不单独构建。应用用 `include_str!` 把这四个文件编进程序，安装时按当前 Shell 的主版本选一个包装，把 `core.js` 填进
`/* @@KABEGAME_CORE@@ */`、把约定版本填进 `@@KABEGAME_PROTOCOL@@`，拼成 `extension.js`；`metadata.json` 取源码里的那份再补一项：
- `shell-version` 按同一条线分开写：旧式那份是 42–44，ESM 那份是 45–51。
- `version`（源码那份里就有）是约定版本，应用升级后据此判断磁盘上的扩展是不是自己这一版。
- 源码那份里的 `session-modes` 含 `unlock-dialog`，锁屏时也保持启用，否则一锁屏应用就会退回原生模式。

## 两条线

- **模块格式按 45 分**：45 起扩展必须是 ES 模块，之前只能是 `imports.*`，一个文件两边都加载不了。
- **挂到桌面的手段按 49 分**：mutter 49 才把 `Meta.Window.set_type` / `hide_from_window_list` 公开。这是对照 42–51 每个版本的
  `gir1.2-mutter-*` typelib 查到的；46–48 只有 `Meta.WaylandClient.make_desktop`，它要求窗口属于扩展自己拉起的进程，用不上。
  `core.js` 运行时看 `Meta.Window.prototype.set_type` 在不在：
  - **49+**：设成 `DESKTOP` 类型并从窗口列表里藏起来。
  - **42–48，X11 窗口**：用 `xprop` 给窗口写 `_NET_WM_WINDOW_TYPE_DESKTOP`，mutter 读到后重新定窗口类型，窗口就成了真正的桌面窗口。
  - **42–48，Wayland 窗口**：仍是普通窗口，被压在普通窗口层的最底层。补丁把它从 Alt+Tab（`Meta.Display.get_tab_list`）、概览和工作区缩略图
    （`_isOverviewWindow`）里滤掉，每处都先确认方法存在，`disable()` 时还原。已知局限：
    - 窗口受顶栏、Dock 的保留区约束，铺不到它们下面；
    - 盖住桌面图标（DING 的窗口在更低的桌面层）；
    - Dash 里 Kabegame 的图标把这个窗口算作 Kabegame 的窗口。

## 与应用的约定

- 约定版本是 `metadata.json` 的 `version`，唯一的来源，改版本只改那里（`extension.rs` 的 `PROTOCOL` 与 `core.js` 的 `PROTOCOL`
  都从它来）。改了 D-Bus 接口、窗口处理或鼠标上报就加一；约定版本不同的扩展仍算在线，但会提示用户更新（见下「版本对不上」）。
  - 1：把壁纸窗口挂到桌面，`GetWindowFrame`。
  - 3：把鼠标发给应用（2 是开发中的版本，没有发布）。
- 扩展启用期间在会话总线上占着 `app.kabegame.Shell`（应用监听它的属主变化来发现掉线），并在 `/app/kabegame/Shell` 导出
  `app.kabegame.Shell1`：
  - 属性 `Protocol`（`u`）；
  - `GetWindowFrame(s 标题) -> (b 找到, d x, d y, d 宽, d 高)`：只回答调用方进程自己的窗口（按 D-Bus 连接核对进程号），最小化的算找不到。
- 壁纸窗口的标题前缀是 `wallpaper::manager::window::WINDOWED_TITLE_PREFIX`（单测核对）。
- 鼠标消息的版本 `POINTER_MESSAGE_VERSION`、socket 的文件名与目录名，等于 `pointer_socket.rs` 的 `PROTOCOL_VERSION`、`SOCKET_FILE`、
  `SOCKET_DIRS`（单测核对）。

## 桌面上的鼠标

壁纸窗口不能指望鼠标直接进来。Ubuntu 自带的桌面图标扩展（DING）有一个铺满全屏的桌面窗口，为了让图标显示在壁纸上面，它叠在
壁纸窗口之上，桌面上的输入全被它接走（2026-12-06 在 GNOME 42.9 Xorg 上实测：光标下的窗口是 DING 的，壁纸页面一个鼠标事件都收不到）。
所以由扩展把鼠标发给应用（`core.js` 的 `KabegamePointerReporter`），行为同 Windows 上应用自己轮询全局光标：**壁纸一直跟着光标，
光标在别的窗口、顶栏、Dock 上也跟；只有光标下是桌面时才算点击**。

- **只在管着壁纸窗口时工作**。Shell 里没有可听的事件（客户端窗口上的输入到不了 stage），所以轮询 `global.get_pointer()`：每 16 ms
  一次；光标不在桌面上、并且连续 60 次没动（约 1 秒）后降到每 60 ms 一次，一动就恢复。光标停在桌面上时不降：下一步可能就是点击，比轮询间隔短的点击整个看不到（实测 60 ms 的间隔下按住 30 ms 的点击漏一半）。位置和按键都没变就不发。锁屏时不发，并发一条离开。
- **光标下是不是桌面**（`pointerOnDesktop`）：概览、Shell 自己的对话框开着时不是；光标处最上面的窗口是桌面类型（Kabegame 的
  壁纸窗口，或它上面的桌面图标窗口）或没有窗口，并且不在 Shell 自己的界面（顶栏、Dock）上。后一条用拾取判断：拾到的 actor 不是
  stage、也不在窗口组里，就是 Shell 的界面。
- **发什么**：每个壁纸窗口一条，光标在它框架里的归一化坐标（0..1，可越界）、全局坐标、按着的键。格式与版本同 Plasma 壁纸插件的消息
  （`pointer_socket.rs` 的 `Message::parse`：1 移动、2 按键、3 离开）。扩展不知道页面的视口有多大，壁纸页面把视口宽高报给应用，
  归一化坐标乘它得到页面坐标。
- **不在桌面上时**：消息的 `buttons` 带 `POINTER_OFF_DESKTOP`（0x100，Plasma 的插件从不带）、不带按键，应用只移动壁纸里的光标。
  光标在壁纸窗口之外（顶栏、Dock 那一条）时注入器把位置钳到窗口边缘，同 Windows。
- **主窗口那一路**（图库预览跟着窗口外的光标动）：主窗口的页面自己也在报的时候这一路让开，否则两路交替推，预览里的拖动会被
  扩展这边「没按着」的样本打断。两种情况：光标落在主窗口里；在主窗口里按下后拖到了窗口外（页面靠指针捕获照样在报）。
  后一种靠 `POINTER_FOREIGN_LEFT`（0x200）认：左键按着但不算数（别处按下的，或不在桌面上）。扩展说左键已经没按着，
  应用就当拖动结束了。
- **发到哪**：应用的壁纸鼠标回传 socket，`$XDG_RUNTIME_DIR/kabegame/wallpaper-input.sock`（已安装版）与 `kabegame-dev/`（dev）。哪个在
  就发哪个（每 2 s 重新找一次），没人听就丢。目录只有本用户能进。
- **按键**：在别处按下再拖到桌面上的不算按着；在桌面上按下后拖到别的窗口上，松开之前一直算。
- 桌面图标也收得到这次点击（点图标、拖框选时壁纸同样收到），同 Windows。
- 轮询的间隔意味着短于 16 ms 的点击可能漏掉。

没测过的：Wayland 会话，GNOME 45 及以上（ES 模块那份；`Gio.UnixSocketAddress` 在新 GLib 上移到了 `GioUnix`，GJS 留着兼容名）。

## 安装与在线（应用侧）

- 切到插件模式前，前端调 `get_plugin_mode_readiness`，按结果处理：
  - Shell 版本不在 42–51：提示升级系统，比 51 新的提示等 Kabegame 更新；
  - 扩展不在线：问用户要不要安装。确认后 `install_gnome_shell_extension` 把扩展写进
    `~/.local/share/gnome-shell/extensions/kabegame@kabegame.app/`（整个覆盖，不看装没装过），把 UUID 加进
    `org.gnome.shell enabled-extensions`、从 `disabled-extensions` 拿掉，再提示注销重新登录（GNOME 只在登录时扫描扩展目录）。
    系统的扩展总开关关着时一并提示。
- **版本对不上**（应用升级了，Shell 里跑的还是旧扩展；`get_plugin_mode_readiness` 返回 `gnomeExtensionOutdated`）：扩展仍算在线，
  插件模式照常运行，不退回原生模式，只是新版本才有的功能（如桌面上的鼠标）不工作。前端在两个时机检查
  （`utils/wallpaperMode.ts`）：切到插件模式前、在插件模式下设壁纸之后（不拦设壁纸）。
  - 先比磁盘上那份：`metadata.json` 的 `version` 不等于应用的 `PROTOCOL`（约定版本 1 的扩展没有这个字段）就弹窗问要不要装对的
    版本，不管 Shell 里正在跑的是哪一版。确认就安装并提示注销重新登录；取消则提示之后切换壁纸模式或再设壁纸时会再检测。
  - 磁盘上的对了、Shell 里跑的不对（`installed: true`，刚装完还没重新登录）：每次运行提醒一次重新登录，不再问。
  - 手动测这条流程：把 `metadata.json` 的 `version` 改成别的数就行，不用重启 Shell。
- 在插件模式里任何地方发现扩展不在线就退回原生模式，并经 `user-message` 告诉用户。检查的地方有：
  - 后端 `init` / `set_wallpaper` / `reconcile`；
  - 问窗口位置开始失败时；
  - 监听到 `app.kabegame.Shell` 没了属主。
- 开机自启时 Shell 可能还在加载扩展：恢复壁纸前最多等 15 s。

## 测试

- `scripts/gnome-nested.sh` 起一个嵌套 GNOME Shell（自带会话总线），它加载用户目录里的扩展（扩展代码按进程缓存，改了要重启嵌套 Shell）。
  `scripts/gnome-nested.sh run <命令>` 往里开程序。用一个标题为 `kabegame-wallpaper 0` 的窗口就能测，不必起应用。
- Shell 的日志里搜 `[kabegame]`：启用时打印约定版本和走的是哪条路（`desktop window type` / `kept at the bottom`），认出窗口时打印 `managing`。
- 鼠标：往 socket 手发一条消息能区分问题在扩展还是在应用（Python `struct.pack("<HHIffIIff", 1, 1, 序号, x, y, 0, 按键, 全局x, 全局y)`
  发到 `wallpaper-input.sock`，壁纸页面里应当收到一次 `mousemove`）。锁屏时扩展按设计不发；X11 上 Alt+F2 输入 `r` 重启 Shell 能让
  改过的扩展生效，但扩展的总线名字会掉一下，应用随即退回原生模式，要再切回插件模式。
- 2026-11-22 在 Ubuntu 22.04 虚拟机（GNOME 42，X11）里起嵌套 Shell 时，它一直没导出 `/org/gnome/Shell`、也没加载扩展；当时外层会话
  正处于锁屏（`LockedHint=yes`），疑与此有关，未确认。在这种环境里测，先解锁外层会话。
