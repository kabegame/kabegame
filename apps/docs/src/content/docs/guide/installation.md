---
title: 安装与首次启动
description: 按平台下载 Kabegame 发行包，并了解首次启动后数据目录的位置。
---

Kabegame 面向 Windows、macOS、Linux 桌面与 Android 发布。桌面端是单一的标准（standard）构建，安装包里带有命令行工具 `kabegame-cli`，不用另外下载。本页说明在各平台下载哪个包、以及首次启动后数据落在哪里。

## 选择发行包

从 [GitHub Releases](https://github.com/kabegame/kabegame/releases/latest) 下载对应平台的文件：

| 平台 | 安装包 |
|---|---|
| Windows | `Windows-Kabegame-standard_<版本>_x64-setup.exe` |
| macOS | `MacOS-Kabegame-standard_<版本>_aarch64.dmg` |
| Linux（Debian / Ubuntu） | `Linux-Kabegame-standard_<版本>_amd64.deb` |
| Linux（Fedora / openSUSE） | `Linux-Kabegame-standard_<版本>_x86_64.rpm` |
| Linux（Arch） | AUR 包 [`kabegame-bin`](https://aur.archlinux.org/packages/kabegame-bin) |
| Android | `Kabegame_<版本>_android-preview.apk` |

:::note
三个桌面平台的安装包都带有命令行工具 `kabegame-cli`，和主程序装在同一个目录：Linux 是 `/usr/bin/kabegame-cli`，macOS 是 `/Applications/Kabegame.app/Contents/MacOS/kabegame-cli`，Windows 是安装目录下的 `kabegame-cli.exe`。怎么放进 `PATH` 见 [kabegame-cli 用法](/reference/cli/#启动与定位)。Android 版没有命令行。
:::

## Windows

下载 `Windows-Kabegame-standard_<版本>_x64-setup.exe`，双击运行 NSIS 安装向导。

安装向导默认为当前用户安装，安装目录默认是 `%LOCALAPPDATA%\Kabegame`（安装时可以改），开始菜单会出现 Kabegame 图标。命令行工具 `kabegame-cli.exe` 在安装目录里，安装器不会把它加进 `PATH`，需要时见 [kabegame-cli 用法](/reference/cli/#启动与定位)。

## macOS

下载 `MacOS-Kabegame-standard_<版本>_aarch64.dmg`，双击挂载后把 `Kabegame.app` 拖入「应用程序」。

:::caution[安装包未签名]
macOS 安装包目前没有签名和公证。首次打开时 Gatekeeper 会拦下它，提示「已损坏」或无法验证开发者，这不是文件真的坏了。在终端执行下面的命令去掉隔离标记，再重新打开：

```bash
xattr -d com.apple.quarantine /Applications/Kabegame.app
```

这条命令会让 macOS 不再对这个应用做安全检查。只对从 [GitHub Releases](https://github.com/kabegame/kabegame/releases) 下载的安装包这样做，不要对来路不明的应用执行。
:::

最低系统要求为 macOS 11（Big Sur）。

## Linux

deb 与 rpm 出自同一次构建、同一份二进制，文件布局相同，按发行版选一个即可。

### Debian / Ubuntu

下载 `Linux-Kabegame-standard_<版本>_amd64.deb`，在终端执行：

```bash
sudo dpkg -i ./Linux-Kabegame-standard_*_amd64.deb
```

如果提示依赖缺失，再执行以下命令补齐：

```bash
sudo apt-get install -f
```

最低支持 Ubuntu 22.04 / Debian 12：发行包在 Ubuntu 22.04 上做最终链接，glibc 下限是 2.35。

### Fedora / openSUSE

下载 `Linux-Kabegame-standard_<版本>_x86_64.rpm`，在终端执行：

```bash
sudo dnf install ./Linux-Kabegame-standard_*_x86_64.rpm
```

openSUSE 上用 `sudo zypper install ./Linux-Kabegame-standard_*_x86_64.rpm`。依赖按库名能力（`lib*.so*()(64bit)`）解析，由包管理器自动补齐。

### Arch Linux

AUR 上有 [`kabegame-bin`](https://aur.archlinux.org/packages/kabegame-bin)，每次发版自动同步，内容就是上面那个 deb 解包出来的文件，不用手动下载：

```bash
paru -S kabegame-bin
```

:::note
在 Wayland 下 Kabegame 会自动设置 `GDK_BACKEND=x11`，以 X11 渲染方式运行。这是为规避兼容性问题采取的默认行为，不是异常。
:::

## Android

从 [Releases](https://github.com/kabegame/kabegame/releases/latest) 页面下载最新的 `Kabegame_<版本>_android-preview.apk`，按照以下步骤安装：

1. 在系统设置中允许浏览器或文件管理器「安装未知来源的应用」。
2. 在文件管理器中点击下载的 APK，按提示完成安装。
3. 首次启动会自动创建数据目录，无需额外配置。

最低 Android 8.0（API 26+）。

## `.kgpg` 文件关联

桌面平台安装完成后会自动注册 `.kgpg` 文件关联：

- Windows、macOS：安装器自动写入注册表与 UTI。
- Linux：deb 的 postinst 脚本刷新 mime 数据库。

双击 `.kgpg` 插件包会打开 Kabegame，在应用里列出包内的插件供确认导入；应用已经在运行时，交给正在运行的那个窗口。Android 没有 `.kgpg` 关联。

## 首次启动后的数据目录

应用不会弹出安装引导窗口，启动后会直接创建数据与缓存目录。各平台路径如下：

| 平台 | 应用数据 | 缓存 |
|---|---|---|
| Windows | `%LOCALAPPDATA%\Kabegame` | `%LOCALAPPDATA%` 下的 `Kabegame` 子目录 |
| macOS | `~/Library/Application Support/Kabegame` | `~/Library/Caches/Kabegame` |
| Linux | `~/.local/share/Kabegame`（或 `$XDG_DATA_HOME/Kabegame`） | `~/.cache/Kabegame` |
| Android | `/data/data/app.kabegame/files` | `/data/data/app.kabegame/cache` |

Android 的大文件目录位于 `/storage/emulated/0/Android/data/app.kabegame/files`。所有平台的临时目录都是系统 `temp` 下的 `Kabegame` 子目录。

:::note
图片默认收藏在用户目录下的 `Pictures/Kabegame`，与应用数据目录分离。卸载应用不会删除 `Pictures/Kabegame` 中的图片。
:::

## 卸载

桌面端可通过系统的「应用与功能」或「应用程序」卸载 Kabegame。需要注意：

- `Pictures/Kabegame` 中的图片不会被删除，若要清理需手动操作。
- 应用数据目录和缓存目录（见上一节）同样不会随卸载移除，请按需手动删除。

## 排障

- **macOS 启动提示「已损坏」或无法打开** → 安装包未签名被 Gatekeeper 隔离 → 执行 `xattr -d com.apple.quarantine /Applications/Kabegame.app`。
- **Linux 在 Wayland 下看起来仍然走 X11** → 应用主动设置了 `GDK_BACKEND=x11` 作为兼容方案 → 这是正常行为，无需处理。

## 延伸阅读

- [快速上手](/guide/quickstart/) — 装好之后的第一步。
- [kabegame-cli 用法](/reference/cli/) — 随应用安装的命令行工具。
- [Android 专版说明](/guide/android/) — Android 限制、返回键、分享体验。
- [故障排查](/guide/troubleshooting/) — 更完整的 FAQ 与常见错误。
