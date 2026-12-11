---
title: Wallpaper Engine 壁纸
description: 把 Wallpaper Engine 壁纸导入 Kabegame，并自己准备场景壁纸需要的资源。
---

Kabegame 能导入 Wallpaper Engine 的壁纸目录，支持视频、网页、场景三类。Wallpaper Engine 是 Steam 上的付费应用，Kabegame 不附带它的文件。

视频和网页壁纸导入即可，场景壁纸还要读 Wallpaper Engine 的内置资源。如果你用的是 macOS、Linux，或者不想在这台电脑上装 Wallpaper Engine，需要自己把这些资源放到本机，做法见[拿到 Wallpaper Engine 资源](#拿到-wallpaper-engine-资源)。各平台能做什么见[平台差异](#平台差异)。

---

## 导入壁纸（仅桌面）

入口在画廊顶栏的「开始收集」，有两处：

- **本地 → Wallpaper Engine 壁纸**：自动列出本机 Steam 库里的来源：「创意工坊订阅」「官方默认壁纸」「我的项目」。也可以点「添加文件夹」选任意文件夹，然后点「开始导入」。已导入的壁纸会自动跳过。
- **网络 → Steam**：登录 Steam 账号，从你的创意工坊订阅里挑，或者浏览、搜索整个创意工坊，下载并导入，不用装 Steam。见下一节。

「本地」「网络」对话框顶部可以切换来源，下次打开会停在上次用的来源。

:::caution
导入是**原地引用**：Kabegame 不复制文件，也不修改这些文件。导入后不要移动或删除原目录，否则对应壁纸会失效。
:::

### 从 Steam 导入创意工坊壁纸

1. 在「开始收集」里选「网络」，对话框顶部的来源切到「Steam」。
2. 登录购买了 Wallpaper Engine 的 Steam 账号，二选一：
   - **扫码**：打开 Steam 手机 App 的「Steam 令牌 → 扫描二维码」，扫对话框里的二维码，再在手机上确认。不需要输密码。
   - **账号密码**：输入账号和密码。需要邮箱验证码或 Steam 令牌验证码时，对话框里会出现输入框；开着手机确认的账号在手机上点确认即可。
3. 登录后下面出现「选择壁纸」，有两个页签，一页 20 条，勾选的壁纸两个页签合在一起导入：
   - **我的订阅**：按分级（全年龄 / 需谨慎 / 成人）筛选，按最近更新或最近订阅排序。勾「全部 N 个」导入当前分级下的全部订阅。
   - **工坊发现**：浏览整个创意工坊。可以搜索，按分级和类型（场景 / 视频 / 网页）筛选，按最热门（可选时间范围）、最多订阅、评分最高、最新发布、最近更新排序，搜索时还可以按相关度排序。搜索框里填条目编号或创意工坊链接（可以一次填几个，用空格或逗号隔开）时，直接列出这几条。
4. 点「开始导入」。

说明：

- 壁纸下载到「Wallpaper Engine 目录」下的 `projects/myprojects/<条目编号>`。设置里还没有 Wallpaper Engine 目录时，任务会先把 Wallpaper Engine 本身下载下来（见[方法一](#方法一在-kabegame-里从-steam-下载推荐)）。
- 列表里标着「已下载」的壁纸再导入时不会重新下载；标着「有更新」的只下载变化的部分。标着「不支持」的是程序壁纸或预设，Kabegame 导入不了，不能勾选。
- 订阅很多时注意磁盘空间，每条的大小写在列表里。
- 密码只用于这次登录，不会保存。Kabegame 保存的是登录凭证，有效期内再打开对话框会显示「以 <账号> 继续」，不用重新登录。要收回授权，在 Steam 的「已授权的设备」里删掉 Kabegame。
- 下载过程在任务抽屉里看进度和日志，可以随时取消，已经下完的壁纸会保留。

### 其它导入方式

除了「壁纸」入口，下面几种方式遇到 Wallpaper Engine 壁纸目录时，也会把整个目录作为一张壁纸导入，不会把里面的预览图和视频拆成一张张图片：

- **本地导入**：在「开始收集 → 本地」的「文件夹」来源里添加，或把文件夹拖进主窗口。选中的文件夹本身是壁纸目录，或者它下面某一层是壁纸目录，都能识别。
- **文件夹画册**：同步目录里的壁纸目录会出现在这个画册里，不会为它另建子画册。旧版本已经为它建了子画册的目录保持原样。已经同步过的文件夹里原有的壁纸目录，要等这个文件夹下次有变化时才会被识别。
- **从另一台电脑复制**：见下一节。

### 从另一台电脑复制壁纸

没法在这台电脑上装 Wallpaper Engine（比如 macOS）时，可以把另一台电脑上已经导入 Kabegame 的壁纸传过来：

1. 在源电脑（通常是 Windows）的 Kabegame 里，到「设置 → 高级」开启 Web 服务器。两台电脑的 Kabegame 都需要 4.7.0 或更高版本。
2. 在这台电脑上安装「Kabegame 服务器」插件，「服务器地址」填源电脑的地址（如 `http://192.168.1.10:7490`），然后开始收集。只想复制壁纸时，用「过滤」模式并在源电脑的「高级查询」里把类型选成 Wallpaper Engine。

壁纸会被完整下载到这台电脑的下载目录，一张壁纸一个文件夹，标签一并带过来。任务日志逐个文件显示进度；这台电脑上已有内容相同的壁纸时不会多存一份。

:::caution
桌面端 Web 服务器没有鉴权，请只在你信任的网络里开启。从图库删除这类壁纸只删记录，下载目录里的壁纸文件夹不会被删除，需要时请手动清理。
:::

### 手选文件夹时选哪一层

手选文件夹时，Kabegame 只看该文件夹自身和向下两层，找含 `project.json` 的目录。

| 选择的文件夹 | 能否识别 |
|---|---|
| `wallpaper_engine/projects/defaultprojects` | 可以 |
| `wallpaper_engine/projects` | 可以 |
| 创意工坊内容目录（路径以 `steamapps/workshop/content/431960` 结尾） | 可以直接选 |
| `wallpaper_engine` 根目录 | 不行，壁纸藏得太深 |
| Steam 库根目录 | 不行，壁纸藏得太深 |

选得太靠上时会提示「未识别到 Wallpaper Engine 壁纸目录」。

---

## 哪些情况需要 Wallpaper Engine 资源

只有**场景壁纸**需要，视频和网页壁纸不需要。

场景壁纸要读 Wallpaper Engine 安装目录里的内置资源，主要是 `assets` 目录（内置着色器、effect、材质等）。读不到时，场景壁纸显示预览图。

| 你的情况 | 要做什么 |
|---|---|
| 在 Windows 上通过 Steam 安装了 Wallpaper Engine | 什么都不用做，Kabegame 自动找到 |
| 在 macOS、Linux 上，或者不想在这台电脑上装 Wallpaper Engine | 在 Kabegame 里从 Steam 下载（推荐），或自己把资源放到本机，见下文 |

:::note
如果场景壁纸只显示预览图，先按[排障](#场景壁纸还是显示预览图)检查一遍。还是不行，就从 Kabegame 窗口右上角打开 GitHub，截图[提 issue](https://github.com/kabegame/kabegame/issues/new/choose) 给我们。
:::

---

## 拿到 Wallpaper Engine 资源

:::caution[付费与版权前提]
Wallpaper Engine 是 Steam 上的付费应用（app id 431960）。Kabegame 不附带它的文件，只能用你自己已购买的 Steam 账号下载。

默认壁纸（比如 Razer Bedroom）是 Wallpaper Engine 自带的，不是创意工坊条目，没有单独的公开下载。

不要用第三方转存包：那是付费软件里的内容，来源也不可靠。
:::

### 方法一：在 Kabegame 里从 Steam 下载（推荐）

按上文[从 Steam 导入创意工坊壁纸](#从-steam-导入创意工坊壁纸)导入任意一张壁纸。设置里还没有「Wallpaper Engine 目录」时，任务会先把 Wallpaper Engine 下载到 Kabegame 的数据目录，并自动写进这项设置。

说明：

- 第一次下载约 380 MB，占用约 800 MB 磁盘。之后每次从 Steam 导入都会顺带检查 Wallpaper Engine 有没有更新，只下载有变化的文件。
- 设置里已经有「Wallpaper Engine 目录」（比如 Windows 上 Steam 装的 Wallpaper Engine）时不会下载，从 Steam 导入的壁纸放进那个目录。想改用下载的版本，先到设置的壁纸分区点「恢复默认」清空。
- 官方默认壁纸不会自动导入。Wallpaper Engine 下载好之后，在对话框的「本机」来源里勾「官方默认壁纸」导入。

### 方法二：从装了 Wallpaper Engine 的 Windows 电脑复制

Steam 上的默认位置是 `<Steam 库>\steamapps\common\wallpaper_engine\`，例如 `D:\Applications\Steam\steamapps\common\wallpaper_engine\`。

复制这些内容，放在本机任意位置，保留相对结构：

```text
wallpaper_engine/
├── assets/                    # 必需：内置着色器、effect 等
├── projects/defaultprojects/  # 可选：官方默认壁纸；导入它之后 Kabegame 能自动定位这个目录
├── locale/                    # 可选：壁纸属性里内置文字的翻译
└── config.json                # 可选：「场景后处理」选「跟随 Wallpaper Engine」时读取
```

各项缺失的后果：

| 内容 | 是否必需 | 缺了会怎样 |
|---|---|---|
| `assets/` | 必需 | 场景壁纸显示预览图 |
| `projects/defaultprojects/` | 可选 | 没有官方默认壁纸；要在设置里手动指定目录 |
| `locale/` | 可选 | 壁纸属性里的部分文字显示成 `ui_` 开头的键名 |
| `config.json` | 可选 | 「跟随 Wallpaper Engine」时视为关闭后处理。这个文件运行过 Wallpaper Engine 才有，直接下载的版本没有它 |

创意工坊壁纸在 `<Steam 库>\steamapps\workshop\content\431960\`，要用的话也复制过来，放在别处也行，用「添加文件夹」导入。它们和默认壁纸共用同一份 `assets`。

### 方法三：用 DepotDownloader 手动下载

[DepotDownloader](https://github.com/SteamRE/DepotDownloader) 是开源命令行工具，可以用你自己已购买 Wallpaper Engine 的 Steam 账号，在其它系统上下载 Windows 版文件。

:::caution
运行时会要求输入 Steam 密码和令牌验证码。这是第三方工具，请自行判断是否使用。
:::

macOS 上用 Homebrew 安装，其它系统可以从它的 GitHub Releases 下载：

```bash
brew tap steamre/tools && brew install depotdownloader
```

下载到 `~/wpe/wallpaper_engine`（`<你的账号>` 换成自己的 Steam 账号名）：

```bash
depotdownloader -app 431960 -os windows -username <你的账号> -dir ~/wpe/wallpaper_engine
```

- `-os windows` 不能省，Wallpaper Engine 只有 Windows 版。
- 下载的是完整的 Windows 版文件，已经包含 `assets`、`projects/defaultprojects`、`locale`，**没有** `config.json`。

### 目录要求

方法二、方法三放好的目录都要满足（方法一由 Kabegame 自己放好，不用管）：

- 目录里必须有 `assets/shaders/common.h`，否则选择时会报错。自动查找也用这条判断。
- 目录名不要求必须叫 `wallpaper_engine`，里面的结构要保留。
- 要用真实目录，不要用符号链接（软链接），否则 `assets` 读取会被拒绝。

---

## 放好之后

1. 在画廊的「开始收集」里选「本地」，切到「Wallpaper Engine 壁纸」，点「添加文件夹」，选 `wallpaper_engine/projects/defaultprojects`，再点「开始导入」。
2. 导入后打开一张场景壁纸的预览。Kabegame 会自动找到目录并写入设置，不用重启。

如果没有导入任何该目录下的壁纸（比如只复制了 `assets`），到设置的壁纸分区手动选择「Wallpaper Engine 目录」。

壁纸属性里的内置文字是例外：词条每次运行只读取一次，如果放好目录之前已经打开过壁纸属性，要重启应用才生效。

---

## Kabegame 怎么找到这个目录

设置的壁纸分区有一项「Wallpaper Engine 目录」，三个桌面平台都有。

| 这项设置 | 效果 |
|---|---|
| 留空 | 自动查找：先看 Steam 库，再从库里已导入的壁纸所在路径逐级往上找。找到后写入这项设置，之后一直用它 |
| 「选择」 | 手动选 `wallpaper_engine` 目录，手动指定的值优先 |
| 「恢复默认」 | 清空这项设置，并立即重新自动查找 |

都找不到时，场景壁纸显示预览图，日志里有一条警告。

---

## 平台差异

三个桌面平台上，网页与场景壁纸都能拿到音频和媒体数据（频谱、正在播放的歌名等），设成桌面壁纸后也能响应鼠标。

| 平台 | 导入与预览 | 设为桌面壁纸 | 其它 |
|---|---|---|---|
| Windows | 支持 | 支持（窗口模式） | — |
| macOS | 支持 | 支持（窗口模式） | 音频数据需要 macOS 14.2 或更高，第一次会请求「录制系统音频」权限 |
| Linux | 支持 | KDE Plasma 6、GNOME 42–51 用插件模式；Hyprland、Sway 等支持 `wlr-layer-shell` 的 Wayland 桌面用原生模式；其它桌面不支持，只能预览和用作应用内背景 | 音频数据需要 PipeWire；系统不支持 WebGPU 时场景显示预览图 |
| Android / Web 版 | 不能导入 | 不支持 | 已有的 Wallpaper Engine 壁纸只显示预览图 |

---

## 排障

### 场景壁纸还是显示预览图

依次看：

1. 设置里的「Wallpaper Engine 目录」有没有值、目录是否还在。
2. Linux 上系统是否支持 WebGPU。
3. 查看日志，方法见[故障排查](/guide/troubleshooting/)的「查看日志」。日志里出现 `assets:missing` 表示没找到目录。

都没问题的话，从 Kabegame 窗口右上角打开 GitHub，截图[提 issue](https://github.com/kabegame/kabegame/issues/new/choose) 给我们。

### 属性名显示成 `ui_` 开头的键名

缺 `locale` 目录，或者刚放好目录。放好 `locale` 后重启应用生效，词条每次运行只读取一次。

### 添加文件夹提示「未识别到 Wallpaper Engine 壁纸目录」

选的目录太靠上，改选 `projects/defaultprojects` 或 `projects`。

### 移动了 `wallpaper_engine` 目录后壁纸失效

导入是原地引用。到设置里重新选择目录，再重新导入壁纸。失效的旧记录可以从图库删除，这只删记录，不碰磁盘上的文件。

### macOS 上频谱条、随音乐跳动的效果不动

1. 系统要 macOS 14.2 或更高。
2. 第一次显示这类壁纸时，系统会询问是否允许 Kabegame 录制系统音频，要选允许。点过「不允许」的，到「系统设置 → 隐私与安全性 → 录屏与系统录音」的「仅系统录音」里打开 Kabegame。
3. 壁纸本身要声明了处理音频。没声明的壁纸在 Wallpaper Engine 里同样不动。

---

## 延伸阅读

- [壁纸](/guide/wallpaper/)——「抱到桌面上」与壁纸轮播。
- [故障排查](/guide/troubleshooting/)——「查看日志」。
