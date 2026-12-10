# Linux 通用 Wayland layer-shell 壁纸后端

PR #33（2026-11-28 合并）引入。GNOME 与 KDE Plasma 以外的 Wayland 会话里，只要合成器暴露 `zwlr_layer_shell_v1`（Hyprland、Sway、niri、River 等 wlroots 系与同类合成器），原生模式（`native`）就不再调系统壁纸接口，而是由 Kabegame 自己渲染：一个离屏 CEF 壁纸窗口出帧，帧直接提交到每块显示器背景层（`background` layer）的 surface。这些桌面因此不需要插件、扩展或外部壁纸程序，原生模式就能设图片、视频、网页与场景壁纸；代价是壁纸只在 Kabegame 运行时存在。

真机走查（2026-11-29，嵌套 sway 1.11 与本机 KDE）见 `versions/latest/regression.md`「Wayland layer-shell 原生壁纸」。

## 什么时候用它

`layer_shell::available()`（`wallpaper/manager/layer_shell/mod.rs`）在进程内判一次并缓存：

1. 桌面识别（`linux_desktop()`）是 KDE Plasma（任何版本、有没有内置插件）或 GNOME：不用，这两种桌面走各自的原生 / 插件后端；
2. 没有 `WAYLAND_DISPLAY`（X11 会话）：不用；
3. 按 `WAYLAND_DISPLAY` 单独建一条连接（2 s 超时）列全局对象，`zwlr_layer_shell_v1`、`wl_compositor`、`wl_shm` 都有才用。

判定结果写一行 info 日志：「检测到 Wayland zwlr_layer_shell_v1，启用通用 layer-shell 壁纸后端」或「Wayland 合成器未暴露 zwlr_layer_shell_v1，layer-shell 壁纸后端不可用」。用户想先确认自己的合成器支不支持，可以跑 `wayland-info | grep zwlr_layer_shell_v1`（`wayland-info` 在 `wayland-utils` 包里）。

结果决定 `WallpaperController::new` 里的原生后端：可用时是 `LayerShellWallpaperManager`，否则照旧是 `NativeWallpaperManager`（按 GNOME、Plasma 的方式设系统壁纸）。能力表只在 Plasma / GNOME 可用时列出插件模式（`plasma-plugin`），所以 layer-shell 桌面上的壁纸模式只有原生这一项。

为什么要按桌面整个排除 Plasma：KWin 也实现了这个协议（Plasma 6 Wayland 上 `wayland-info` 能查到）。PR #33 原来只排除「Plasma 6 且有插件」，Plasma 5 的 Wayland 会话与没有内置插件的 Plasma 6 会落到这个后端。2026-11-29 在 Plasma 6 Wayland 上以 `KDE_SESSION_VERSION=5` 模拟实测：后端照样启用、壁纸窗口照常出帧，背景层表面盖在 plasmashell 的桌面上面、挡住了桌面图标（桌面右键菜单没有核对），系统壁纸也不再设。别用 KWin 的「显示桌面」来看这个表面：它会被一起藏起来，截图里看不到，当天因此一度误记成「被桌面盖住、看不见」，是用户看到图标被挡才更正的。当天改为按桌面排除，同样的模拟下回到普通原生后端（regression LS13）。

## 「自渲染模式」随桌面变化

以前「Kabegame 自己渲染壁纸」的模式写死为 `window`（Windows / macOS）或 `plasma-plugin`（Linux）。layer-shell 桌面上这个模式是 `native`，所以改为按桌面算：

- 后端 `rendered_wallpaper_mode()`（`wallpaper/manager/mod.rs`）：Windows / macOS 返回 `window`，layer-shell 可用时返回 `native`，其余 Linux 返回 `plasma-plugin`；`is_rendered_wallpaper_mode(mode)` 判断某个模式是不是它。以下都按它判断：
  - 一张壁纸能不能在当前模式下显示（`displayable_in_mode_with_rendered`：WPE、视频、GIF 只在自渲染模式下显示）；
  - 轮播的有效路径要不要追加只留图片的过滤（rotator）；
  - 壁纸窗口的布置。
- 能力表（`get_wallpaper_capabilities`）新增 `renderedMode` 字段。前端 `useWallpaperCapabilities` 读出 `renderedMode`，并给出 `isRenderedMode` / `isRenderedWallpaperMode`（能力表还没读到时退回 `window` / `plasma-plugin`）。用到它的地方：
  - 设置页：暂停只在自渲染模式下显示（`desktopWallpaperLive`）；音量、倍速、过渡在 layer-shell 的 `native` 下也显示；关掉「打开壁纸」时，只有普通原生模式才提示「系统壁纸保持现状」（layer-shell 的表面会随之移除，不提示）；
  - 查询行「用当前视图轮播」：判断要不要提示「视频会被跳过」；
  - 壁纸窗口（`WallpaperWindow.vue`）：初始化时按能力表的 `renderedMode` 读该模式名下的样式与过渡。

新增「这个模式能不能放视频 / 网页 / 场景」之类的判断，一律经 `renderedMode`，不要写死模式名。

## 渲染链路

- **窗口**：`LayerShellWallpaperManager` 只是给 `WindowWallpaperManager::new_layer_shell(app, "native")` 包了一层。它和 Plasma 插件模式一样是离屏 CEF 壁纸窗口（`LinuxBackend::LayerShell`，`is_offscreen()` 为真），页面、过渡、就绪握手与 ping 看门狗都是窗口后端那一套。样式有 fill / fit / stretch / center / tile，过渡有无 / 淡入淡出 / 滑动 / 缩放。
- **帧接收器**：`surface::LayerShellSink`（`layer_shell/surface.rs`）在独立线程维护一条 Wayland 连接，每个 `wl_output` 建一个 `Layer::Background` 的 layer surface（`anchor = ALL`、`exclusive_zone = -1`、不收键盘）。
  - CEF UI 线程上的 `on_frame` 只持短锁写进空闲槽，再往非阻塞唤醒管道写 1 字节，不等 Wayland 往返；
  - 环形缓冲池至少 3 槽，随输出数扩容，空闲后缩容。
- **传帧**：收到 `DmaBuf` 帧且合成器与本机 GPU 有公共 modifier 时，经 GBM / EGL 拷进新缓冲，再用 `zwp_linux_dmabuf_v1` 异步建 `wl_buffer`（`Created` 后提交）。否则走 `memfd` + `wl_shm`：`DmaBuf` 帧读回内存，`Cpu` 帧直接写入。
- **多屏**：只有一个离屏窗口，所有输出贴同一帧。输出的物理比例与帧不同时居中裁切：有 `wp_viewporter` 用 `set_source`，没有就在 SHM 里做等价的裁切缩放。显示器模式只有 `multiple`：`unavailable_reason` 对 `single` / `span` 返回 `settings.displayModeLater`，设置页不显示选择器（见 [MULTI_SCREEN.md](MULTI_SCREEN.md) 的显示器模式表）。
- **鼠标**：同一条连接绑定 `wl_seat` / `wl_pointer`。背景层表面上的移动与左键，按那块屏最近一次提交的画面（含裁切）换算到离屏坐标，经 `tauri_plugin_cursor` 的外部指针来源注入壁纸 iframe（与 Plasma 插件经 `pointer_socket.rs` 注入是同一个入口）。表面不收键盘。

## 降级与恢复

- 单个缓冲的 `zwp_linux_dmabuf_v1` 创建失败（`Failed`）时，那一帧改走 SHM。
- dmabuf 帧连续 3 次导入或读回失败（`MAX_CONSECUTIVE_DMABUF_FAILURES`），或期待 dmabuf 却超过 3 s 没出帧（`DMABUF_STALL_TIMEOUT`）时，由看门狗调 `WallpaperController::recover_layer_shell`：本会话关掉 dmabuf（`plasma::pipewire::disable_dmabuf_for_session`，离屏窗口改出 CPU 帧），再按当前布局重建壁纸窗口。
- Wayland 连接异常断开时同样走 `recover_layer_shell`。请求带实例代际（`expected_gen`），过期或已经恢复过的请求直接忽略。
- 连接合成器用非阻塞 connect 加截止时间（`connect_unix_socket_with_timeout`：监听队列满返回 EAGAIN 时退避重试，可取消）。探测与后端都按 `WAYLAND_DISPLAY` 各自建连，不在运行期读写 `WAYLAND_SOCKET`。

## 生命周期与其它壁纸程序

- 壁纸只在 Kabegame 运行时存在：进程退出时由合成器移除表面；关掉「打开壁纸」或切走壁纸时，`cleanup` 销毁壁纸窗口与表面。之后桌面露出合成器自己的底色，或者其它壁纸程序画的画面。
- swaybg、hyprpaper、swww、mpvpaper 这类程序同样画在背景层。协议没有规定同一层内的先后，谁盖住谁由合成器决定，代码里不处理；README 建议用户先关掉它们。

## Noctalia（Umbriel 等）

Noctalia 的壁纸也画在 background 层，和本后端的表面同一层。协议没有规定同层先后，实测 Umbriel 上后创建的
表面在上，所以不接管也能显示；但 Noctalia 的 Material You 调色板仍来自它自己的壁纸。Noctalia 给外部壁纸
引擎的接管接口（`noctalia.setWallpaperEnabled` / `noctalia.setWallpaper`）只暴露给 Luau 插件，外部进程没有
等价 IPC，因此集成放在 [`packages/kabegame-noctalia-plugin/`](../../src-tauri/kabegame/packages/kabegame-noctalia-plugin/)：
插件在 Kabegame 渲染期间关掉 Noctalia 的壁纸表面，并把当前壁纸的静态图（视频 / WPE 用图库缩略图）交给
Noctalia 取色，停止渲染或退出时恢复。插件只在日志确认本后端已启用后才接管，4.7.0 及更早版本不受影响。
安装与限制见该目录的 README。

## 已知局限

- 每块屏只能显示同一画面：没有 Linux 的显示器枚举，逐屏独立与跨屏拼接都没做（见 [MULTI_SCREEN.md](MULTI_SCREEN.md)）。
- X11 会话不走这个后端。
- 嵌套 sway 1.11 上 `swaymsg output <名> unplug` 会让 sway 自己卡死在它与宿主合成器的连接上，测拔屏改用 `output <名> disable` / `enable`。

## 涉及文件

- `src-tauri/kabegame/src/wallpaper/manager/layer_shell/mod.rs`：探测、带超时的连接、`LayerShellWallpaperManager`
- `src-tauri/kabegame/src/wallpaper/manager/layer_shell/surface.rs`：`LayerShellSink`、缓冲池、dmabuf / SHM、裁切、指针、降级判定
- `src-tauri/kabegame/src/wallpaper/manager/mod.rs`：`rendered_wallpaper_mode`、原生后端的选择、能力表的 `renderedMode`、`recover_layer_shell`
- `src-tauri/kabegame/src/wallpaper/manager/window/mod.rs`：`new_layer_shell`、`LinuxBackend::LayerShell`、重建
- `apps/kabegame/src/composables/useWallpaperCapabilities.ts`：`renderedMode` / `isRenderedWallpaperMode`
- `apps/kabegame/src/views/Settings.vue`、`apps/kabegame/src/views/WallpaperWindow.vue`、`apps/kabegame/src/components/gallery/GalleryQueryBar.vue`：按自渲染模式显示设置项与提示
