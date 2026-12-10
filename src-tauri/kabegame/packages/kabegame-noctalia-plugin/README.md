# Kabegame Noctalia 插件（Noctalia / Umbriel 等 wlroots 桌面）

这个服务插件把 Noctalia 的背景层交给 Kabegame：Kabegame 渲染壁纸期间，插件把当前壁纸的静态图
（图片原图；视频 / WPE 壁纸用图库缩略图）交给 Noctalia 取色，并关掉 Noctalia 自己的壁纸表面；
Kabegame 停止渲染或退出后再把表面还回去。

设计背景见 issue [#32](https://github.com/kabegame/kabegame/issues/32)：

- 4.7.1 起的通用 `zwlr_layer_shell_v1` 后端（PR #33）在 Umbriel 上可用，Kabegame 的
  background 表面会盖在 Noctalia 的壁纸上面；不接管也能显示，但 Noctalia 的 Material You
  调色板仍然来自它自己的壁纸。
- Noctalia 的「外部壁纸引擎」接口（`noctalia.setWallpaperEnabled` / `noctalia.setWallpaper`）
  只暴露给 Luau 插件，外部进程没有等价 IPC，所以由这个插件做桥。

## 要求

- Kabegame **4.7.1 或更新**（通用 layer-shell 后端）。插件启动时会读
  `~/.local/share/Kabegame/logs/` 里最新的日志，确认出现过「启用通用 layer-shell 壁纸后端」
  才接管；4.7.0 及更早版本不会动 Noctalia 的壁纸。
- Noctalia（已安装并在当前会话运行）。
- `sqlite3` 命令（读取 `images.db`，拿图片路径 / 缩略图）。没有时插件只记一条日志，不接管。

## 安装

```bash
mkdir -p "${XDG_DATA_HOME:-$HOME/.local/share}/noctalia/plugins"
cp -r src-tauri/kabegame/packages/kabegame-noctalia-plugin \
  "${XDG_DATA_HOME:-$HOME/.local/share}/noctalia/plugins/kabegame"
```

然后在 Noctalia 的设置 → 插件里启用 **Kabegame Wallpaper**（`mousebar01/kabegame`）。
本地数据目录里的插件优先级最高，改 `service.luau` 会自动热重载。

## 行为

每 2 秒检查一次：

1. `pgrep -x kabegame`：Kabegame 没在跑 → 恢复 Noctalia 的壁纸表面；
2. 读 `~/.local/share/Kabegame/settings.json`：只有 `wallpaperEnabled=true`、
   `wallpaperMode="native"`、显示器模式 `multiple`、`wallpaperTargets.multiple.currentImageId`
   非空时才接管（layer-shell 后端的唯一显示器模式就是 `multiple`）；
3. 读 `images.db` 取 `type` / `local_path` / `thumbnail_path`：
   - `image/*` → 原图；
   - 视频与 `x-wpe/*`（视频 / 网页 / 场景）→ 缩略图；
   - 没有可用静态图 → 不接管（Kabegame 的背景层仍然可见，只是调色板不跟随）；
4. 对每个输出调用 `noctalia.setWallpaper(connector, still)`（取色 + 作为退出后的静态回退），
   再调用 `noctalia.setWallpaperEnabled(connector, false)`（关掉 Noctalia 的壁纸表面）；
5. 壁纸 id 变化时只换静态图；新接入的输出自动补上；停止渲染 / 退出时 `setWallpaperEnabled`
   恢复（`onExit` 也会兜底）。

Noctalia 自己的壁纸配置会被改成最后一张静态图（视频 / WPE 就是缩略图），退出 Kabegame 后
桌面保持这张静态图，和 Noctalia 官方 mpvpaper 插件的「抽一帧当壁纸」行为一致。

## IPC

```bash
# 查看当前接管状态（写到 Noctalia 日志）
noctalia msg plugin mousebar01/kabegame:service all status

# 立即重新检查日志门控 / 壁纸状态
noctalia msg plugin mousebar01/kabegame:service all refresh

# 把所有输出还给 Noctalia（不卸载插件）。同一张壁纸保持交还状态，换壁纸或 refresh 后恢复接管。
noctalia msg plugin mousebar01/kabegame:service all release
```

## 已知限制

- 只支持 `multiple`（所有屏同一张）。Kabegame 的 layer-shell 后端本身也只提供这一种显示器模式。
- 调色板对视频 / WPE 壁纸用的是缩略图，不是实时画面。
- 插件被禁用 / 卸载时 `onExit` 会尽力恢复；若 Noctalia 被 SIGKILL 或插件在异常路径下退出，
  输出可能保持「外部接管」状态，重启 Noctalia 即可恢复。
- `noctalia.setWallpaper` 是持久化写入，会覆盖用户原来的 Noctalia 壁纸设置。

## 后续

- 若要进 Noctalia 插件商店，把本目录移到 `noctalia-dev/community-plugins`（目录名 `kabegame/`），
  补 `README.md`、`thumbnail.webp`、`translations/en.json`，并跑 `noctalia plugins lint`。
- 插件读取 Kabegame 的 `settings.json` / `images.db` 属于内部格式；如果以后要稳定对外，
  可以在 Kabegame 侧加一个 `wallpaper-state.json` / CLI 查询命令，插件改成读它。
