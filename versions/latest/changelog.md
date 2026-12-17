# v4.7.2 changelog

## 用户侧

### Added

- Android：可以同时打开多个畅游站点，每个站点在最近任务里有自己的卡片，标题和图标是站点的。划掉卡片就关闭这个站点；划掉 Kabegame 主界面，开着的畅游不受影响。畅游的「更多」菜单加了「回到 Kabegame」。
- Android：点畅游站点的桌面快捷方式直接打开网站，不再先经过主界面。以前添加的快捷方式打开一次应用后自动更新。
- Android：在浏览器或别的应用里看到链接，可以「分享」给 Kabegame，直接用畅游打开。
- Android：工具箱里的「整理」可以用了：去重、清除失效、移除无法识别的媒体、补缩略图与元数据、重算代表色。勾选删除源文件时是永久删除，不进回收站。
- 中文界面下，窗口右上角 GitHub 图标左边多了 QQ 群按钮：点开显示群二维码，遇到问题可以加群快速解决。
- 桌面三个平台的任务栏显示任务进度（同 Chrome 下载文件时）：Windows 的任务栏按钮、Linux 的启动器图标（KDE Plasma、Ubuntu Dock 等）、macOS 的 Dock 图标上显示开始最早、还没结束的那个任务的进度；任务还没报过进度时 Windows 显示走马灯。Linux / macOS 另在图标上显示在跑的任务数，只有一个时不显示。

### Changed

- 网页 / 场景壁纸显示不了时，红字原因改到缩略图正中显示（原来在底部）。
- 场景壁纸找不到 Wallpaper Engine 目录时不再尝试加载，直接停在预览图上并提示「找不到 Wallpaper Engine 目录」，不再给没有用的「我就要看」；预览里点「打开设置」会打开设置、滚到并高亮「Wallpaper Engine 目录」，指定目录后预览与桌面自动重新加载。
- 「Wallpaper Engine 目录」不再跟着「打开壁纸」一起置灰：关着桌面壁纸时，预览场景也用得到它。
- 手机布局的工具箱去掉「畅游」，底部标签栏里已经有了。
- 手机布局的设置改成和桌面一样的弹窗，分类在顶部一排标签里切换，不再是先选分类再进去的单独页面；打开时停在上次看的分类。
- 安装包小了约 7 MB：看板娘、空画册等五张插画改用压缩过的 WebP，显示效果不变。
- 本地导入「Wallpaper Engine 壁纸」的说明文字不再写场景壁纸「只能渲染一小部分」，改成：场景壁纸显示缩略图时，从窗口右上角打开 GitHub，截图提 issue。
- Android 安装包换成正式的签名证书（原来是调试证书），装着旧版的可以直接覆盖升级，不用卸载。
- `kabegame-cli` 改成随应用安装，不用再单独下载：Windows 在安装目录里、和 `kabegame.exe` 放在一起，Linux 是 `/usr/bin/kabegame-cli`，macOS 是 `Kabegame.app/Contents/MacOS/kabegame-cli`。命令、子命令与参数都不变；它只是把命令交给应用执行，`kabegame --cli …` 与它等同。发布页不再单独提供 `kabegame-cli`。

### Fixed

- Android：畅游开着时应用被系统回收，再从最近任务点开，主界面会出现在畅游的工具栏里、点 × 后整个应用退出，选文件也可能失效；现在会直接回到原来的页面。
- Android：关掉的畅游页有时一直留在内存里。
- Android：从畅游的桌面快捷方式启动，再回到 Kabegame 后，按返回键会直接退出主界面，而不是回上一页或关掉弹窗；这时畅游页里的返回键也不起作用。
- 畅游站点已经开着时，点它记录上的箭头、输入框里的历史候选或站点图片页的「打开畅游」，会把正在看的页面冲回首页；现在只切过去，页面保持原样。在输入框里输入地址仍会跳到那个地址。
- 手机上任务面板的左右留白太宽，内容挤在中间；现在左右各留 10 像素。
- Android：顶部弹出的提示、全屏对话框的标题和关闭按钮不再压在状态栏上，底部弹层的按钮不再贴着手势条。
- Android：应用日志收在一屏内，只有中间的日志列表滚动；每条日志分两行，消息不再被时间和模块名挤没。打开时直接停在最新一条。
- 整理时同时勾选「去重」与「清除失效图片」，如果该保留的那条原图已经不在，同一张图的所有记录会一起被删；勾了删除源文件时，剩下的那份文件也会进回收站。现在先清掉失效的，再从还能用的里面留一条。
- 整理或清空隐藏图片中途出错后，有时要重启应用才能再次开始；完成后进度卡片可能闪回一下。
- Android：清空隐藏图片、插件数据迁移等后台任务的进度卡片不显示。
- Android：下载超过 5 MB 的图片没有生成缩略图，网格里直接加载原图；已有的图片跑一次「整理 → 补充缩略图」即可补上。
- Android：从文件夹或别的应用导入的视频没有缩略图和代表色；已有的跑一次「整理」，勾选「补充缩略图」与「重新计算代表色」即可补上。
- 同时开着几个畅游站点时，只有一个站点显示「关闭畅游」；现在开着的都显示。
- Linux：NVIDIA 独显 + 核显的笔记本上，场景壁纸用开关绕过门控之后十几秒内设备丢失、退回预览图。Kabegame 启动时按合成器的主显示设备设 `MESA_VK_DEVICE_SELECT`，让 Chromium 的 Vulkan 设备与 GL 在同一块卡上。
- Linux：AMD 显卡（Mesa ≥ 22）与 NVIDIA 混合显卡上场景壁纸默认拿不到 WebGPU 适配器、只显示预览图（`webgpu:no-adapter`）。自编 CEF 先认出在渲染的显卡再记驱动版本，并对 AMD + Mesa 放行 Vulkan 与 GL 互通。
- Linux 插件模式（Plasma）：共享纹理离屏采集第一帧就分配不到缓冲时桌面一直是黑的。开始推流 5 秒内一帧都没收到，就改走共享内存并重建壁纸窗口。
- 场景壁纸设备丢失后重建失败时，退回原因带上丢失的原因，不再只剩 `webgpu:no-adapter`。

## 开发侧

### Added

- `tauri-runtime-kbcef` 实现 `set_progress_bar` / `set_badge_count` / `set_badge_label`（原来是空实现，`taskbar.rs`）：Windows 走 `ITaskbarList3`，Linux 在会话总线上发 Unity LauncherEntry 信号（不依赖 libunity），macOS 交给 tao 的 Dock 进度条与角标。应用侧新增 `taskbar_progress.rs`，只订阅全局事件广播器的任务事件，不改任务调度器。见 `cocs/downloader-tasks/TASKBAR_PROGRESS.md`。

- kabegame-dev MCP 加 `settings_get` / `settings_set`：快捷读写应用设置（后端设置、前端本地偏好、壁纸目标），写完给出改回去要传的值。
- dev 命令框架 `listenDevCmd`（`apps/kabegame/src/api/devCmd.ts`）：前端像 `listen` 一样登记命令，开发工具经 CDP 按名字调、等返回，只有 dev 构建才挂。kabegame-dev 原来往主窗口塞的临时 JS（调应用命令、页面状态、预览、屏外宿主）都改走它，工具与 REST 的接口不变。命令的类型在新的共享包 `packages/kabegame-dev-mcp-bridge`，前端与工具两边对不上就编译不过。
- 发布流水线加 Android job：在 `ubuntu-22.04` 上出 `Kabegame_<版本>_android-preview.apk`（arm64），用仓库 secret 里的发版 key 签名并核对证书指纹，随桌面三平台一起挂到 Release、写进下载说明表格。
- 安卓发版包用密钥轮换签名（`scripts/android-signing.ts`）：Gradle 仍用旧 key 签，复制到 `.kabegame/release/` 时用 apksigner 带上轮换凭证 `signing-lineage.bin` 重签，Android 13 起认新 key、12 及以下认旧 key。全仓库忽略 `*.jks` / `*.keystore` / `*.p12`。
- `deno task build:v8 --prebuilt` / `--pack`：Android 的 rusty_v8 静态库照 CEF 的做法发预编译包到 `kabegame-cef-builds`，按 v8 版本、子模块提交与补丁内容的指纹取包，CI 与只做 App 的开发者不用再编 V8。下载与校验的代码从 `build-chromium.ts` 抽到 `scripts/prebuilt-releases.ts`，两者共用。
- `@kabegame/types`、`@kabegame/plugin-sdk` 两个子仓库各加发布流水线 `.github/workflows/publish.yml`：推到 `main` 时 npm 上没有 `package.json` 的版本，就预检（`npm pack` 出的包里文件齐不齐；types 装包后按插件模板的编译选项做类型检查，plugin-sdk 从 npm 装同版本的 types、构建、对 `test-d/smoke.ts` 做类型检查）、用 npm trusted publishing 发布（仓库里没有 npm token，自动附来源证明），npm 上看得到之后才打 `v<版本>` tag。以前手动发，4.7.0、4.7.1 漏发了。
- tao 改由子模块 `third/tao`（上游 `tao-v0.37.1`，即 crates.io 0.37.1 的发布提交）+ `third-patches/tao` 提供，`tao` 与 `tao-macros` 一起经 `[patch.crates-io]` 指过去，补丁 01 让窗口能按 id 绑到已经存在的 Activity（经 tauri 补丁 23 的 `WebviewWindowBuilder::activity_id` 使用），02 修好取窗口尺寸时 JNI 局部引用不释放、已关闭的 Activity 留在内存里。只有安卓构建用它，桌面 `tauri-runtime-kbcef` 要的 tao 0.35 照旧走 registry。四个平台的 CI 都要拉 `third/tao`（`[patch.crates-io]` 指向的路径不在，cargo 连依赖都解析不了）；新 checkout 跑 `git submodule update --init third/tao` 再 `deno task patch tao`，tauri 补丁 23 依赖它。

### Changed

- 安卓的 `main` 窗口不再来自 `tauri.conf`：主界面、从快捷方式或最近任务进来的畅游页各自带 wry id 请求窗口（Kotlin `WindowHost` → Rust `android_window_host.rs`），Rust 用 `WebviewWindowBuilder::activity_id` 绑定。`surf-session-changed` 与 `surf_get_session_status` 的形状改成 `{ activeHosts: string[] }`（桌面、安卓一致）。见 `cocs/surf/ANDROID_SURF.md`「窗口请求」。
- 合成器主显示设备的探测从插件模式推流（`pipewire/device.rs`）挪到 `linux_gpu.rs`，进程内只探测一次，启动时对齐 Vulkan 设备与推流共用。
- CEF 补丁 17–19：17 搬上游 CL 8605410（先认 active GPU 再记 GL 驱动版本，升到 Chromium 159 时删）；18 给软件渲染黑名单第 186 条加 AMD + Mesa ≥ 22 的例外；19 把离屏采集帧池的分配失败从 `DLOG` 改成 `LOG`，带上尺寸、格式与用途。
- `release.yml` 的 gate 查三个子仓库：`packages/kabegame-types`、`packages/kabegame-plugin-sdk` 记录的提交上要有 `v<应用版本>` tag，`src-crawler-plugins` 记录的提交上要有 tag，缺了当场失败、不构建。
- `deno task set-version` 接受 `v` 开头的版本号（文档与流水线报错里一直写的是 `set-version v<版本>`，原来会被拒），跑完打印发版步骤：先 types、再 plugin-sdk、插件仓库，最后主仓库更新子模块指针。
- 命令行并入主程序：`src-tauri/kabegame-cli/` 删掉，代码搬进 `src-tauri/kabegame/src/cli/`，由新的 cargo feature `cli` 控制（只有桌面的 `standard` 打开）；构建脚本去掉 `kabegame-cli` 组件，`deno task b` 就是构建主程序。仓库内用新的 `deno task cli <子命令…>`：编出与 `deno task dev` 同一份 debug 主程序与它旁边的薄封装 `kabegame-cli`（`src/bin/kabegame-cli.rs`，等同于 `kabegame --cli`，三个桌面平台都随安装包装在主程序旁边）再运行它，命令在当前所在的目录里跑，标准输出只有命令自己的结果。顺带删掉主 crate 里空的 `default` feature，`tauri dev` 与裸 cargo 不再因为 feature 集不同互相掀翻主 crate 的编译缓存。
- 仓库里打包爬虫插件不再调用 `kabegame-cli`，由 `src-crawler-plugins/package-plugin.ts` 自己校验、写出 `.kgpg`：`deno task dev`、`deno task b`、`deno task build:web` 之前不用再先编 release 版 `kabegame-cli`。
- 桌面三个平台的流水线不再单独编 `kabegame-cli`，artifact 与发布页也不再有 `kabegame-cli-*` 文件：它随 `tauri build` 编进安装包，所以「Verify packages」改查包里的封装——Linux 在解开的 deb 里去掉显示环境跑 `kabegame-cli --version`、rpm 查有 `/usr/bin/kabegame-cli`，macOS 挂上 dmg、从里面的 `.app` 跑 `--version`，Windows 查安装包清单。Windows 另把安装包静默装到临时目录，用装好的 `kabegame-cli.exe` 在 PowerShell 7、Windows PowerShell 5、cmd 里各跑一遍（等命令结束、管道、退出码、带空格 / `&` / `%` 的参数；cmd 里另外直接跑主程序），再静默卸载看残留，脚本在 `.github/scripts/windows-cli-check.ps1` 与 `.cmd`。Release 的下载表格去掉命令行那一行；AUR 包检查并给 `/usr/bin/kabegame-cli` 加执行权限。
- 前端去掉生成的 PathQL 客户端 `@kabegame/pathql-client`：真正用到的只有路径段转义的 `encodeSeg` / `decodeSeg`，改写成普通文件 `apps/kabegame/src/utils/pathqlSegment.ts`。`deno task pathql:generate` 与流水线里的那一步随之删除，新 checkout 不用再先编 `kabegame-cli` 生成代码；CLI 的 `pathql generate` 保留。
- Android 流水线不再编宿主的 FFmpeg 与 `kabegame-cli`：内置插件包改从 `kabegame/crawler-plugins` 的 Release 下载，版本取 `src-crawler-plugins` 记录的提交对应的 tag，没发版就报错停下。也不再检出 `src-crawler-plugins` 子模块。
- 文档与技能跟上命令行并入主程序：用户文档（四份 README、文档站的命令行参考、打包与发布、开发总览、安装与 Android 说明）不再有单独下载命令行的说明，改写各平台装在哪、Windows 用 PowerShell 把安装目录加进用户级 `PATH`、macOS 软链到 `/usr/local/bin`，仓库内用 `deno task cli`；`AGENTS.md`、`scripts/AGENTS.md` 与 `cocs/` 下的文档改指 `src-tauri/kabegame/src/cli/` 与 `src/bin/kabegame-cli.rs`，`LINUX_BUILD_WORKFLOW.md` 的构建步骤按现在的三步重写（不再引用早已不存在的 guest 一键构建脚本）。`kabegame-plugin` 技能的 `run-cli.sh` 与插件仓库的 `run-crawler-plugin` driver 先 `deno task cli --version` 编好、再直接运行 `target-dev/debug/kabegame-cli`，`--release` 改用 `PATH` 里安装版的 `kabegame-cli`，driver 删掉早已失效的数据目录参数、超时改发 SIGINT；`check-kabegame` / `test-kabegame` 的 driver 收到 `kabegame-cli` 直接报错并给出替代写法。
- 删掉前端 i18n 包里的 `help` 命名空间（五种语言的 `help.json`）：帮助页早已下架，这些文案在应用里没有引用。
- `build.yml` 按平台拆成 `build-macos.yml` / `build-linux.yml` / `build-windows.yml` / `build-android.yml`，彼此不依赖，`build.yml` 只负责挑平台。测试标签可以只跑一个平台：`v<版本>-ci-test-<平台>.<序号>`（如 `v4.7.2-ci-test-android.1`），不带平台还是全跑；写错的标签由新的 `select` job 报错。
- 测试标签只读 main 的构建缓存、自己不再存（FFmpeg、Qt、MSYS2、Gradle，加上原来就有的 Rust）：别的标签读不到它存的，却会占掉仓库 10 GB 的缓存配额。
- 发布流水线的 publish job 三步（建 Release、changelog 归档、合并 `main`）改成幂等，中途哪一步挂掉都可以直接 re-run 补完，不用人工收尾。
- `aur-publish.yml` 去掉 `release: published` 触发器，只留 `workflow_call`（由 `release.yml` 在 publish 之后显式调用）与 `workflow_dispatch`，接力顺序写死。
- 发布流水线的触发器从「打 tag」改成「推到 `main`」，tag 由流水线自己打；新增 `gate` job 判断这次推送算不算发布（判据是 `Cargo.toml` 版本对应的 tag 还不存在），「把版本分支合进 main」那一步随之删除。这样构建跑在默认分支上，缓存才有人读得到——GitHub 的缓存按 ref 隔离，tag 触发的 run 写出的缓存没有任何后续 run 能读到。
- `build.yml` 的版本标签改成显式入参 `inputs.tag`（原来读 `github.ref_name`），`release.yml` 与 `release-ci-test.yml` 各自传入。
- 三个 `Cache Rust` 加 `save-if: github.ref == 'refs/heads/main'`，只让默认分支写缓存。
- 删掉主仓的 `.husky/pre-push` 钩子与无人引用的 `scripts/git/ensure-tag.mjs`：tag 现在是发布流水线的产物，push 前抢先打 tag 会让 gate 判成「tag 已存在 = 不是发布」，永远发不出版。（它此前也并未真正生效：读主仓根 `package.json` 的 `version`，而那里没有这个字段，每次 push 只打一行非阻断警告。）插件子仓 `src-crawler-plugins` 自己的同名钩子是它自己的发版流程，不受影响。
- 删掉没人用的窗口状态设置 `windowState`：它从来没有被写入过（主窗口每次居中弹出）。`get_window_state` 命令、core 的 `WindowState` 与读写方法、app IPC 的 `SettingsGetWindowState`、前端的设置项与文案一起去掉；IPC 协议版本不变，旧设置文件里残留的 `windowState` 会被忽略、下次保存时消失。

### Fixed

- 发布流水线最后一步合并 `main` 被仓库 ruleset 拒掉（`GH013: Cannot update this protected ref`）：push 的身份是 `GITHUB_TOKEN`，不在 `main-protect` 的 bypass 名单里。publish job 改用专用 GitHub App `kabegame-release-bot` 的安装 token（已加进 bypass 名单），建 Release 与两次 `git push` 同一个身份。
- Android 构建在没装 LLVM 的机器（如 CI）上编 OpenSSL 失败（`aarch64-linux-android-ranlib: not found`）：`mode-plugin.ts` 设 `RANLIB_aarch64_linux_android` 指向 NDK 的 `llvm-ranlib`。
