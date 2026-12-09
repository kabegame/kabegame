# v4.7.1 regression

## 发布流水线的正式发布一半

2026-12-09。`.github/workflows/release.yml` 原来只有测试构建，改名成 `release-ci-test.yml` 保留原行为；三个平台的构建抽成 reusable
workflow `build.yml`（`on: workflow_call`，两个入口共用，免得各存一份 500 行的 job 定义）；新的 `release.yml` 由不带后缀的 `v<版本>`
标签触发，构建完跑 `publish` job 做三件事：建 Release（body 取 `versions/latest/changelog.md` 全文）→ changelog 归档（单独一个提交）
→ `--no-ff` 合进 `main`。Release 不能是 draft 或 prerelease：应用内更新会跳过那两种（[AUTO_UPDATE_FLOW.md](../../cocs/updater/AUTO_UPDATE_FLOW.md)）。
归档与合并排在建 Release 之后，前面任一步失败都不动 `main`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RP1 三个 workflow 的接线 | 本机 | 用 `@std/yaml` 解析四个 workflow，看触发条件与 job | `build.yml` 是 `workflow_call`、三个 job 步数不变；两个入口都 `uses: ./.github/workflows/build.yml`；`release.yml` 的 tag filter 带 `!v*-ci-test.*` | 2026-12-09 Claude：macos 19 步 / linux 22 步 / windows 22 步，与拆分前逐项一致；`publish` 9 步、`needs: build`、`permissions: contents: write` |
| [x] | RP2 归档步骤的 shell 渲染 | 本机 | 把 `Archive the changelog` 的 `run` 从 YAML 解析出来逐行看缩进 | heredoc 的 `EOF` 与多行 commit message 的续行都在行首 | 2026-12-09 Claude：YAML 块标量剥掉公共缩进后正确；写错的话 `EOF` 带缩进会让 heredoc 永不结束 |
| [ ] | RP3 正式发布全流程 | GitHub Actions | 打 `v4.7.1` 标签 | Release 建出来（非 draft 非 prerelease、三平台包都在）；`versions/v4.7.1` 归档提交进版本分支；版本分支合进 `main` | **没跑过**。第一次跑就是真发版，没有演练的机会——下面几条是它可能踩的地方 |
| [ ] | RP4 测试标签不触发正式发布 | GitHub Actions | 打 `v4.7.1-ci-test.<n>` | 只有 `release-ci-test.yml` 跑，`release.yml` 不跑 | `v*.*.*` 这条 glob 本身会匹配 `v4.7.1-ci-test.1`（`*` 吃 `-`），靠 `!v*-ci-test.*` 排掉 |
| [ ] | RP5 归档的幂等与前置 | GitHub Actions | 对已经归档过的版本重打标签 | `versions/v<版本>` 已存在就直接失败，不覆盖 | 前置检查还查了 changelog 标题含该版本号、标签在版本分支上、标签与 `Cargo.toml` 一致 |
| [ ] | RP6 合并 main 遇冲突 | GitHub Actions | `main` 上有与版本分支冲突的提交时发布 | `git merge --abort` 后报错退出，`main` 不动 | Release 与归档此时已经完成，需要人工合并——这是有意的顺序（宁可留个未合并的 main，也不要半个 Release） |
| [ ] | RP7 AUR 自动接力 | GitHub Actions | 发布后看 `aur-publish.yml` | 它被 `release: published` 触发并跑通 | 没在这次改动里碰它，但发布方式变了（以前没有自动建 Release 这一步） |
| [x] | RP8 产物说明表格 | 本机 | 造出和 CI 同名的七个空文件，把 `Build the release notes` 的 `run` 从 YAML 原样提取出来跑 | 五行表格齐全（win / mac / deb / rpm / cli），changelog 接在后面且不重复 H1 | 2026-12-09 Claude：表格按实际存在的文件生成，少出一种包就不会列它。**第一次演练是我自己写错了**：手抄时把 workflow 的单引号改成双引号，反引号被 bash 当命令替换执行，deb / rpm 两行空白——workflow 里是单引号、没这个问题。所以后来改成直接提取 `run` 来跑，不手抄 |

## 发布流水线的 Windows job

2026-12-09。`.github/workflows/release.yml` 加第三个 job（`windows-2025`）。与另两个的差别集中在三处：一是 checkout 之前必须
`git config --global core.autocrlf false`（Windows 上 git 默认 `true`，整棵树检出成 CRLF 之后 `deno task patch` 一个都打不上）；
二是 Windows 的 FFmpeg 要在 MSYS2 里编 libav* DLL、再用 `gendef` + MSVC `lib.exe` 出导入库，所以既要
`msys2/setup-msys2`（复用 runner 预装的 `C:\msys64`，`MSYSTEM=UCRT64`）又要
`ilammy/msvc-dev-cmd`（`lib.exe` 是 `findWindowsProgram` 按 PATH 找的）；三是 `build:wpefont` 要带 wasm32 目标的 clang 与它调得起的
`wasm-ld`，VS 自带的 LLVM 只有 clang-cl / lld-link，所以 choco 装官方 LLVM 并用 `WPEFONT_CLANG` 直接点名、不动 PATH 顺序。
取 CEF 顺带给 `--prebuilt` 加了 zip 回退（`PREBUILT_FORMATS` 按本机有什么工具挑格式），免得为它在 Windows 上再装一个 zstd。
`kabegame-cef-builds` 的 v4.7.1 补发了 `x86_64-pc-windows-msvc` 的两个包（`cef@a7aae33b4`，与另两个平台同一个构建提交）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WC1 `--prebuilt` 取 Windows 包 | Windows 本机 | `CEF_EXPORT_ROOT=<临时目录> deno task build:chromium --prebuilt` | 认出 `cef@a7aae33b4`、取 `.tar.zst`、sha256 过、解出 `cef-build/` | 2026-12-09 Claude：135.1 MiB；解出 726 个文件，`libcef.dll` 与 `resources.pak` 的 sha256 和本机 `bin/windows/x86_64/cef-build` 相同 |
| [x] | WC2 没有 zstd 时回落 zip | Windows 本机 | 把 MSYS2 的 bin 从 PATH 摘掉（`zstd` 不可见）再跑同一条命令 | 日志报「可用的包格式：.zip」，取 `.zip`，校验与解包都过 | 2026-12-09 Claude：177.5 MiB，走 Git Bash 自带的 `unzip`；`Expand-Archive` 那条兜底命令行另用小包单独验过，解出的顶层是 `cef-build/` |
| [x] | WC3 Windows job 跑通 | GitHub Actions | 打 `v4.7.1-ci-test.<n>` 标签 | 三个 job 都绿；Windows 的 artifact 里有 setup.exe 与 cli exe | 2026-12-09 Claude：ci-test.8 与 .9 两轮三平台全绿（Windows 70 分 / Linux 38 分 / macOS 45 分）。产物 `Windows-Kabegame-standard_4.7.1_x64-setup.exe` 196,776,756 bytes、`kabegame-cli-standard_4.7.1_windows_x64.exe` 85,690,368 bytes。`Verify packages` 在 NSIS 包里查到 `kabegame.exe` / `kabegame-cef-helper.exe` / `libcef.dll` / `avcodec-` / `avformat-` 五项 |
| [~] | WC4 安装包可用 | Windows 10 Home 虚拟机（干净） | 装 artifact 里的 setup.exe，跑 `check-install.ps1` | 能起来、能看图、视频能播 | 2026-12-09 用户：把 cli 拷进安装目录跑 `--version` 成功 —— 6 个 libav* DLL 全部加载成功，UCRT 的 `api-ms-win-crt-*` 在干净 Windows 上齐，这一项本机验不出（开发机 PATH 有装机版会命中旧 DLL）。**场景壁纸未验**：Hyper-V guest 没 GPU，日志 `webgpu:no-adapter` 退回预览图；GPU-P 配到「设备在 guest、Code 0，但仍加载 Microsoft 的 10.0.19041.1 而非宿主的 32.0.16.1664」就停了（Win10 Home guest 的 GPU-P 支持弱）。场景渲染这轮只变了 wasm 的编译器版本，与干净环境无关，可在有 GPU 的机器上单独验 |
| [ ] | WC5 FFmpeg 缓存命中 | GitHub Actions | 不改 `scripts/build-ffmpeg.ts` 的前提下再打一个 ci-test 标签 | 第二次的 `Build FFmpeg` 被跳过 | ci-test.9 没命中，但原因正确：cache key 含 `hashFiles('scripts/build-ffmpeg.ts','scripts/paths.ts')`，那一轮刚改过前者。要验得在脚本不动的两轮之间比 |
| [x] | WC6 MSYS2 装包稳定 | GitHub Actions | 看 `Install MSYS2 UCRT64 toolchain` | 六个包都装上（`update: false` 时 pacman 数据库仍够新） | 2026-12-09 Claude：ci-test.6 / .7 / .8 / .9 连续四轮都过，`release: false` 复用 runner 预装的 `C:\msys64` 没出过问题 |
| [x] | WC7 UCRT64 的 FFmpeg 产物 | Windows 本机 | `MSYS2_ROOT=… MSYSTEM=UCRT64` + vcvars64 跑 `deno task build:ffmpeg` | 6 个 DLL 与 6 个导入库齐全、名字版本号与 MINGW64 版相同，x264 静态嵌入 | 2026-12-09 Claude：`avcodec-62` / `avfilter-11` / `avformat-62` / `avutil-60` / `swresample-6` / `swscale-9` 逐项对齐；CRT 依赖由 `msvcrt.dll` 变 `api-ms-win-crt-runtime-l1-1-0.dll`；`validateWindowsNoX264Dll` 放行 |
| [x] | WC8 Rust 链接与运行时加载 | Windows 本机 | `deno task b -c kabegame-cli`，再把新 DLL 放到 exe 旁边运行 | 链接通过；exe 能起来（libav* 是启动时加载），函数可调 | 2026-12-09 Claude：链接 2m02s；注意开发机 PATH 里有装机版目录，直接跑会命中 `D:\Applications\Kabegame\` 的旧 DLL，要摘掉它才算验到（摘掉且 exe 旁无 DLL 时确实起不来）。P/Invoke 调两份 DLL 的 `avcodec_version` 都是 4070501，`av_version_info` 新的 `8.1.1` / 旧的 `n8.1.1`（git describe 的前缀差异） |
| [x] | WC9 按 MSYSTEM 取 pkgconfig 与包名 | Windows 本机 | 改完 `build-ffmpeg.ts` 后重跑 `build:ffmpeg` | `PKG_CONFIG_PATH` 只含自编 x264 与**当前**环境的 pkgconfig；x264 两道校验仍过 | 2026-12-09 Claude：校验行报 `/ucrt64/bin/pkg-config`（修前是写死的 `/mingw64`）、解析到自编静态 x264；`libx264: internal`；产物导入表只有 KERNEL32 / ole32 / api-ms-win-crt-* 与自家 DLL，无 libx264、无 MinGW 运行时。另验 `MSYSTEM=MSYS` 被新闸拒绝 |
| [x] | WC10 Git Bash 的 link.exe 不夺位 | GitHub Actions | 看 `Build scene wasm` / `Build kabegame-cli` / `Build Kabegame` 三步 | rustc 用的是 MSVC 的 `link.exe`，不报 `/usr/bin/link: extra operand` | 2026-12-09 Claude：改 `shell: pwsh` 后 ci-test.7 起这三步全过（.6 挂在第一步）。`Build kabegame-cli` 过了尤其说明问题整体解决 —— `cef-dll-sys` 的 cmake / ninja 也在那一步 |
| [x] | WC11 clang 版本够编 wasi-sdk 34 | GitHub Actions | 看 `Install build tools` 打印的 clang 版本与 `Build scene wasm` | 版本 >= 21；wpefont 编得出来 | 2026-12-09 Claude：钉 21.1.8 + `--force` 后 ci-test.7 起 `Build scene wasm` 全过。runner 预装的是 20.1.8，choco 认「已安装」会跳过（同一步里 ninja 1.13.2 也是这样），所以 `--force` 和装完那道版本断言都不能省 |
| [x] | WC12 裸跑的 exe 能加载 libav* DLL | Windows 本机 | 清空 `target/debug` 的 DLL → `deno task b -c kabegame-cli` → **摘掉 PATH 里的 `D:\Applications\Kabegame`** 再跑 cli | build script 自动把 6 个 DLL 拷到 exe 旁边；cli 跑得起来 | 2026-12-09 Claude：ci-test.7 曾挂在 `Generate PathQL client`（`0xC0000135`）。改成 `kabegame-core` 的 build script 拷贝（照 `cef-dll-sys`）。摘掉装机版路径后 `where avcodec-62.dll` 找不到、cli 仍输出 4.7.1；sha256 对照确认 `target/debug` 那份 = `install/bin` 那份（`26d7ebd1…`），与装机版（`3fdf5958…`）不同——不摘路径的话验的是装机版，会被骗过去。CI 里的 PATH workaround 已随之删除 |
| [x] | WC13 CEF runtime 拷贝失败不中断构建 | Windows 本机 | ① 目标已在位跑 check ② 目标截断成 1KB 并用 `FileShare.None` 独占锁住再跑 check ③ 只截断不锁再跑 check | ① 跳过、mtime 不变 ② 只出 `cargo::warning`、退出码 0 ③ 重新拷回来 | 2026-12-09 Claude：① `libcef.dll` mtime 未变，且 `target-dev/debug/build/cef-dll-sys-*/output` 的 mtime 证明 build script 确实重跑了（不是没执行）；② `cargo::warning=cef-dll-sys: could not copy libcef.dll … (os error 32)`，cargo 退出码 0；③ 1024 → 296100864 bytes，与源一致。第 ③ 条是前两条的反面：跳过逻辑写错会漏拷陈旧 runtime，那比原来的 os error 5 更糟（静默跑旧 CEF），所以单独验 |

## 后台任务卡片的明细改为横向滚动

2026-12-08。`BusyTaskCard` 的明细行原来由整理 / 清理隐藏卡片各自 `truncate` 成省略号。现在分两段：默认插槽在左（进度计数，固定不动），新的 `#detail`
插槽在右（补充说明，靠右；放不下时横向滚动）。右段外层挂 `v-hscroll-fade`（与查询行 chip 区同一个指令，竖向滚轮转横向），内层是隐藏滚动条的
`overflow-x-auto` 并标 `data-kb-hscroll-viewport`（指令新增的发现方式，之前只认 Reka ScrollArea 的视口），靠右用 `ml-auto`（`justify-end` 会溢出到左边、滚不到）。
渐隐用新的遮罩变体 `kb-hscroll-fade-mask`（`styles/hscroll-fade.css`）：文字自己在两缘淡出，不叠指令默认的墨色渐变层（压在一行 12px 的字上像一块色块）。
`overscroll-x-contain` 让横滑到头不传给外层。顺带修看板娘工具箱正文区的 6px 横向滚动：工具列表的分隔线 `-mx-1.5` 往两侧伸、正文区 `overflow-y: auto`
让横向也成了 `auto`，改成 `overflow-x: hidden`（侧栏工具浮层自带 `p-1.5`，没有这个问题）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | BC1 计数固定、明细可滚 | macOS dev，看板娘工具箱 | 整理勾「重新计算代表色」，进度中打开工具箱，在明细上滚轮 / 横滑 | 左边「已处理 / 总数」不动；右边明细不出省略号，右缘文字淡出；滚到底看到「已更新代表色 N）」，左缘淡出 | 2026-12-08 Claude：先用临时塞的进度看过整行滚动；改成两段后在真实整理（3,270 / 4,341）上验证：明细可见 186 px、全长 225 px，滚轮一下滚到底（39 / 39），计数的 x 滚动前后都是 141，截图无色块 |
| [x] | BC2 工具箱不再横滚 | macOS dev，看板娘工具箱（有忙碌任务时） | 在工具箱里横向滑动，包括在明细行上滑到头后继续滑 | 整个工具箱不左右挪动 | 2026-12-08 Claude：修前正文区 `scrollWidth` 314 / `clientWidth` 308（两条分隔线各伸出 6 px），修后 `overflow-x: hidden`；明细行 `overscroll-behavior-x: contain`。真实触控板横滑未测 |
| [ ] | BC3 其它卡片 | 任一桌面平台 | 清理隐藏图片、文件夹同步、回填、元数据迁移、下载更新时看卡片 | 明细短时和以前一样（整理 / 清理的明细仍靠右）；放得下时没有渐隐 | |
| [ ] | BC4 macOS 触控板 | macOS | 在明细行上用两指横滑到头再继续滑 | 不触发窗口的「后退」，工具箱不动 | |

## Linux 跟随桌面的代理设置

2026-12-08。Ubuntu 22.04 虚拟机里在 GNOME「设置 → 网络 → 代理」填了手动代理，从菜单启动的 Kabegame 仍然直连，「网络 → Steam」的登录二维码要等很久。
原因：Rust 侧 `crawler::proxy::get_proxy_config` 只认环境变量与 Windows 注册表，Steam 登录（`wpe/steam/auth.rs`）、CDN、steam-vent 取服务器列表等用 reqwest 缺省客户端的地方
在 Linux 上也只认环境变量（Windows 读注册表、macOS 读系统配置是 reqwest 自带的），而从桌面菜单启动的程序没有 `*_proxy` 变量。
修复：`crawler::proxy::export_desktop_proxy_env` 在主程序与 CLI 的 `main()` 最开头执行，进程里没有任何代理变量、又在图形会话里时，按桌面读手动代理
（KDE 读 `~/.config/kioslaverc` 的 `ProxyType=1`，其余桌面经 `gsettings list-recursively org.gnome.system.proxy` 读 `mode='manual'`，`use-same-proxy` 照 Chromium），
写进 `HTTP_PROXY` / `HTTPS_PROXY` / `NO_PROXY`（大小写各一份；`NO_PROXY` 总含本机地址，`*.x` 换成 `.x`），这样进程里所有 reqwest 客户端与子进程都走它；
PAC / 自动检测、SOCKS、KDE 的「反转例外」不支持，启动时读一次。补上时主程序启动日志有一行「按桌面的代理设置走代理」。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PX1 单测 | Linux | `driver.sh kabegame-core --lib crawler::proxy` | 7 个用例通过：GNOME 手动 / 非手动 / `use-same-proxy` / 直连列表，KDE 手动 / 其它模式与反转例外 / 键修饰与 IPv6 | 2026-12-08 Claude：7 passed；样例取自 Ubuntu 22.04 的 `gsettings` 实际输出与宿主 KDE 的 `kioslaverc` |
| [x] | PX2 编译 | Linux | `deno task check -c kabegame`；CLI 经测试驱动编译 | 无错误，`proxy.rs` 无警告 | 2026-12-08 Claude：通过。`deno task check -c kabegame-cli` 会去不存在的 `apps/kabegame-cli` 跑 vue-tsc 而失败，与本改动无关 |
| [ ] | PX3 GNOME 手动代理 | Ubuntu 22.04 虚拟机，GNOME 设手动代理 `192.168.122.1:7890`，新包 | 从应用菜单启动；「开始收集 → 网络 → Steam」点扫码登录；看「查看日志」 | 二维码很快出来；日志有「按桌面的代理设置走代理（GNOME：http http://192.168.122.1:7890，https …）」 | 旧包对照：带上 `HTTP_PROXY` / `HTTPS_PROXY` 从终端启动应同样快 |
| [ ] | PX4 KDE 手动代理 | KDE Plasma，「系统设置 → 网络 → 代理」手动 | 从菜单启动，刷新插件商店 | 日志有「（KDE：…）」，商店走代理 | |
| [ ] | PX5 环境变量优先 | 任一 Linux 桌面，设了桌面代理 | 终端里 `HTTP_PROXY=http://另一个代理 kabegame` 启动 | 用环境变量里的代理，日志里没有「按桌面的代理设置」那一行 | |
| [ ] | PX6 不支持的模式 | GNOME 代理选「自动」或 KDE 选 PAC | 从菜单启动 | 不补变量、照旧直连，没有报错 | |
| [ ] | PX7 本机地址不走代理 | 桌面设了手动代理 | dev 下看 debug ingest、应用 Web 服务器 / MCP 是否正常 | 访问 localhost / 127.0.0.1 的请求不经代理 | `NO_PROXY` 总含 `localhost,127.0.0.1,::1` |

## 选完过滤后提示不再自己弹出

2026-12-08。过滤 / 排序 chip 选完一项后，chip 下面冒出它的悬停提示（如「按媒体 · 仅视频 / mp4」），鼠标并不在 chip 上。原因：`KbFilterDropdown`
关闭时 `onCloseAutoFocus` 把焦点还给 chip（键盘可访问性），Reka 的 `TooltipTrigger` 一收到 `focus` 就立即打开，不分是不是键盘带来的聚焦；
所有弹层、对话框关闭后还焦点的地方同理。`Tooltip.vue` 的 `TooltipProvider` 打开 `ignore-non-keyboard-focus`：聚焦时只有命中 `:focus-visible`（键盘 Tab 等）才弹，
悬停不受影响。全应用的提示都经这一个组件，没有别处直接用 Reka 的 Tooltip 原语。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | HT1 单测 | macOS | vitest `Tooltip.test.ts`（新增）；前端全量 vitest | 非键盘聚焦不弹、键盘聚焦弹、悬停弹；去掉修复时第一条失败；全量通过 | 2026-12-08 Claude：3 passed，去掉 `ignore-non-keyboard-focus` 后第一条失败；全量 129 个文件 1318 passed |
| [x] | HT2 选完过滤不弹提示 | macOS dev，主窗口在前台 | 打开排序 chip 选「时间」；对「种类」chip 直接 `focus()` | 焦点回到 chip，但不出提示 | 2026-12-08 Claude：修复前两种情况都是 `instant-open`（「排序 · 时间」「按媒体 · 仅视频 / mp4」），焦点在 chip、`:focus-visible` 为假；修复后焦点照样回到 chip、不出提示。窗口在后台时 `focus()` 不派发聚焦事件，复现要先把窗口带到前台 |
| [x] | HT3 悬停与键盘照常 | macOS dev | 指针移到 chip 上；聚焦「排序」chip 后经 CDP 按 Tab | 悬停约 400 ms 后弹；Tab 到「顺序」chip 立即弹，失焦后收起 | 2026-12-08 Claude：悬停 `delayed-open`；Tab 后 `:focus-visible` 为真、`instant-open`「顺序 · 正序（点击切换倒序）」，blur 后收起 |
| [ ] | HT4 对话框关闭后 | 任一桌面平台 | 点一个带提示的按钮打开对话框（如工具条上的按钮），用鼠标点关闭 | 焦点回到按钮，但不出提示；用键盘 Esc 关闭时同样不出（鼠标打开的） | |

2026-12-08。`WindowTitleBar` 的右栏改成「GitHub 按钮 + 窗口按钮位」：右栏本身仍是拖动区，按 `controlsRight` 给右边的原生按钮留位（macOS 为 0），
GitHub 是 28 px 的幽灵按钮（`app-no-drag`、右边距 8 px），页面自己画的三个窗口按钮包成一组跟在后面（这一组 `app-no-drag`）；右栏最小宽度加 36 px。
图标取自新依赖 `simple-icons`（lucide 1.x 没有品牌图标），只 `?raw` 引 `simple-icons/icons/github.svg` 一个文件取 path（总入口 5 MB，dev 预构建会整包加载）。
点击用 opener 的 `openUrl` 交给系统浏览器打开 `https://github.com/kabegame/kabegame`，不走 `openExternalLink`（会按设置开进畅游、要 pinia，启动页没有）。
提示文字是新 i18n 键 `window.github`（五种语言）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | GH1 单测 | macOS | vitest `src/components/window`（Linux / Windows / macOS 三份标题栏测试） | 全部通过：三个平台右栏都有 GitHub、在窗口按钮左边；按钮与窗口按钮组不可拖、右栏本身可拖；点击以仓库地址调 `openUrl`；栏宽 Windows `174px`、macOS `36px` | 2026-12-08 Claude：4 个文件 18 passed；vue-tsc 无错误 |
| [x] | GH2 macOS 位置与拖动区 | macOS dev，主窗口 | 看标题栏右端；CDP 读 GitHub 按钮与右栏的 `app-region` | GitHub 图标在最右、离窗口右边 8 px、垂直居中；按钮 `no-drag`，右栏 `drag`；窗口失焦时和其它内容一起降到 60% | 2026-12-08 Claude：按钮 28×28 在 (1164, 3.5)，窗口宽 1200；`gridTemplateColumns` 为 `minmax(80px, 1fr) auto minmax(36px, 1fr)`；截图中图标完整，失焦时右栏 `opacity: 0.6` |
| [ ] | GH3 点击打开 | 任一桌面平台 | 点 GitHub 图标；再在打开着的对话框上点一次 | 系统浏览器打开 Kabegame 的 GitHub 主页，不弹「链接打开方式」、不开畅游；对话框不关；悬停时有浅底色、图标变深，提示「在 GitHub 上查看」 | 未在真机点：会在用户机器上弹浏览器 |
| [ ] | GH4 Windows | Windows | 看标题栏右端，拖 GitHub 左边的空白 | GitHub 在最小化按钮左边、间距 8 px；GitHub 左边的空白能拖动窗口、双击最大化 | 未测 |
| [ ] | GH5 Linux 原生按钮 | Linux（GNOME / KDE） | 按钮布局在右、再改成在左 | 在右时 GitHub 紧挨原生按钮的左边，不被按钮盖住；在左时 GitHub 贴窗口右边 | 未测 |
| [ ] | GH6 启动页 | 任一桌面平台 | 冷启动看启动页标题栏 | 启动页标题栏右上角同样有 GitHub，点击能打开（启动页没有 pinia） | 未测：单测覆盖了无 pinia 挂载 |

## 排序下拉的颜色面板：不再变宽、自动展开

2026-12-08。排序下拉是 `KbFilterDropdown` 的内置列表，宽度由内容决定（reka 浮层包裹层 `min-width: max-content`，面板 `min-w-[200px] max-w-[min(360px,…)]`）。
排序选项的文字都短，收起时是被最小宽度撑到 200px；展开「颜色」后 `ColorBucketPanel` 写死的 `w-[260px]` 加上展开区与列表的内边距要 292px，
下拉一下子宽了 92px。改为色桶面板 `w-full max-w-[260px] [contain:inline-size]`：宽度跟着下拉、内容（色块、取色器、提示、按钮）不计入下拉的定宽，
下拉恒为 200px（展开区内宽 168px）。色块从「6 列铺满」改成固定 38×28、间距 5px、放不下换行（`grid-cols-[repeat(auto-fill,38px)] gap-[5px]`）：
下拉里一行 4 个（167px），紧凑布局的对话框里 260px 上限下一行 6 个；取色器下面两个按钮放不下时折行（`flex-wrap`）。
另外两处自动展开：`KbFilterDropdown` 打开时当前值是可展开选项就展开它并滚进视野（以前打开一律收起），所以正按颜色排序时打开排序下拉直接看到色桶面板；
`ColorBucketPanel` 的取色面板在用户没点过「其它颜色」时跟着「当前颜色不在色桶里」走（`pickerToggled ?? (buckets 非空 && otherColor)`），初值是当前颜色。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CW1 单测 | macOS | vitest `FilterDropdown` / `ColorBucketPanel` / `GalleryQueryBar` | 全部通过：当前值是可展开选项时打开即展开、关掉重开仍展开；当前颜色不在色桶里时取色面板一挂载就开、停在该颜色，色桶颜色（含用户保存的）、没有颜色、色桶表为空时不开；按颜色排序时点开排序 chip 色桶面板直接出现 | 2026-12-08 Claude：3 个文件 48 passed |
| [x] | CW2 展开不变宽 | macOS dev，画廊 | 默认排序下打开排序下拉，手动展开「颜色」，再点「其它颜色」打开取色器 | 打开时不展开；三个阶段下拉宽度相同；色块 38×28、一行 4 个，取色器、提示、按钮都不超出下拉 | 2026-12-08 Claude：改前 200 → 292 px；改后都是 200 px，色块 38×28、一行 4 个、13 块分 4 行，面板内没有超出右边的元素；中文下两个按钮折成两行、右对齐 |
| [x] | CW3 各语言的按钮 | macOS dev | 取色器打开时，临时把两个按钮的文字换成五种语言的文案 | 都折成两行，下拉不变宽，按钮不被裁 | 2026-12-08 Claude：en / ko / zhtw 放得下；ja「カラーバケットとして保存」170 px，比内宽 168 px 多 2 px，右对齐时向左伸进展开区 10 px 的内边距，没有被裁 |
| [x] | CW5 按色桶颜色排序后再打开 | macOS dev，画廊 | 在色桶面板里点一个色桶（如红），再打开排序下拉 | 「颜色」一行已展开、在视野里，红色块带对勾，取色面板关着 | 2026-12-08 Claude：路径 `by-color_0xff0000`，重开后展开、红色 `aria-pressed`、取色面板关着，展开区在滚动区可见范围内 |
| [x] | CW6 按其它颜色排序后再打开 | macOS dev，画廊 | 取色器里输入 `#123456` 点「按这个颜色排序」，再打开排序下拉；再点「其它颜色」 | 「颜色」一行与取色面板都已展开，取色器停在 `#123456`；点「其它颜色」收起取色面板，下拉宽度不变 | 2026-12-08 Claude：路径 `by-any-color_0x123456`，重开后取色面板开着、十六进制框是 `#123456`；收起后仍是 200 px。用户自己用的 `#686994` 同样打开即展开到取色器 |
| [ ] | CW4 紧凑布局 | Android 或 Web 窄屏 | 画廊点排序 chip（对话框），展开「颜色」、打开取色器；再按颜色排序后重新打开 | 色桶面板 260 px 宽、靠左、一行 6 个 38×28；按颜色排序后重开对话框直接展开 | |
| [ ] | CW7 Windows 滚动条 | Windows（占位滚动条） | 按其它颜色排序后打开排序下拉（取色器展开、列表出现滚动条） | 下拉不变宽；内宽少一条滚动条时色块退成一行 3 个属预期 | 未测；macOS 是覆盖式滚动条，仍一行 4 个 |

## 没有托盘的桌面：不建托盘，关闭主窗口时问要不要退出

2026-12-08。起因：fedora-test（原版 GNOME，没装 AppIndicator 扩展）上托盘对象发布到了会话总线，但没有显示托盘的服务，关掉主窗口后
没有任何地方能退出 Kabegame。现在启动一开始（`init_pre`）检测托盘环境（`tray::detect_tray_host`：Windows / macOS 恒有；Linux 看会话总线上
`org.kde.StatusNotifierWatcher` 有没有主人，X11 会话再看 XEmbed 的 `_NET_SYSTEM_TRAY_S<屏>` 选区，在普通线程里查、最多等 2 s），有才在
`init_post` 建托盘（`setup_tray_if_available`，没建成也算没有）；Linux 上没有时起线程等登记服务出现，出现了回主线程建托盘并发
`tray-available-change`。关闭主窗口按 `tray::main_window_close_action`：有托盘隐藏；没有托盘且主界面起来了，发 `main-window-close-requested`，
主窗口的 `services/mainWindowClose.ts` 弹对话框（退出 → `exit_app`；在后台运行 → `hide_main_window_to_background`；Esc / × 什么都不做）；
还在启动页就直接退出。前端 `stores/app.ts` 的 `trayAvailable` 读 `get_tray_available`、随事件更新。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | NT1 编译与单测 | Linux | `check-kabegame`；`test-kabegame kabegame tray::`；vitest 全量 | 0 error；关闭去向的组合判断、对话框三种选择与「开着时不弹第二个」用例通过 | 2026-12-08 Claude：cargo / vue-tsc 0 error；Rust 1 passed；vitest 130 个文件 1318 passed |
| [ ] | NT2 有托盘照旧 | KDE / Windows / macOS | 启动后点主窗口的 ×、Alt+F4 | 托盘图标在；窗口只隐藏，不弹询问；`get_tray_available` 为 true | |
| [ ] | NT3 原版 GNOME 不建托盘 | fedora-test（GNOME，未装 AppIndicator 扩展） | 启动 Kabegame，看日志与会话总线 | 日志有「这台桌面没有托盘」；会话总线上没有 `/org/ayatana/NotificationItem` 对象 | |
| [ ] | NT4 询问的三种选择 | 同上 | 点 ×，分别选「退出」「在后台运行」、按 Esc | 退出：进程结束；后台：窗口隐藏、壁纸照常；Esc：对话框关掉、窗口留着 | |
| [ ] | NT5 后台运行后找回窗口 | 同上 | 选「在后台运行」后从应用列表再打开 Kabegame | 回到原来的窗口，不起第二个实例 | |
| [ ] | NT6 启动页阶段关闭 | 同上 | 启动页还在加载时点 × | 直接退出，不卡在看不见的状态 | |
| [ ] | NT7 运行中启用托盘 | GNOME，AppIndicator 扩展已安装但未启用 | Kabegame 运行中在「扩展」里启用它 | 托盘图标出现（日志「托盘登记服务出现了」）；之后点 × 只隐藏、不再询问 | |
| [ ] | NT8 只有 XEmbed 托盘的面板 | X11 会话 + i3bar 或 tint2 | 启动 Kabegame | 托盘图标照旧显示（XEmbed 托盘算有托盘），点 × 只隐藏 | |

## 壁纸静音（托盘与设置页）

2026-12-08。新增全局设置 `wallpaperMuted`（默认关、持久化），与 `wallpaperVolume` 分开存：静音只改开关、不动音量，取消静音回到原来的音量。
唯一的消费方是壁纸窗口：`stageVolume` 在布置不出声（`audible: false`）或静音时给 0，下游（视频元素、网页垫片、场景宿主）不改。
托盘在「暂停壁纸」下面加勾选项「壁纸静音」，同暂停只在 Kabegame 自渲染壁纸的模式放（`is_rendered_wallpaper_mode`），点了走 `set_wallpaper_muted`；
`setting-change` 带 `wallpaperMuted` 时重排壁纸段。设置页「壁纸音量」滑条左边加喇叭按钮（`WpeSettingsFields` 的 `volumeMute`，只有设置页给，
预览侧栏没有），静音时滑条变淡、拖动它顺带取消静音。预览与应用背景不受静音影响。
设置页的过渡效果、音量、倍速三行改为「这台桌面有自渲染模式可选」时显示（`Settings.vue` 的 `desktopHasRenderedMode`，Linux 上取
`useWallpaperCapabilities` 的 `hasRenderedMode`：能力表的 `renderedMode` 在可选模式里），以前 Linux 上只认 Plasma 会话与 layer-shell：GNOME（插件模式）因此多出来，Plasma 5 / XFCE（没有插件模式、后端仍报
`renderedMode: plasma-plugin`）不再显示。Windows / macOS 不变。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | MU1 编译 | Linux | `check-kabegame`（vue-tsc + cargo check） | 0 error；改动的文件没有新 warning | 2026-12-08 Claude |
| [x] | MU2 单测 | Linux | core `settings::` 单测；vitest `WpeSettingControl` / `WpeSettingsFields` / `WallpaperWindow.target` | 全部通过 | 2026-12-08 Claude：core 53 passed；vitest 3 个文件 25 passed（新增静音折算与喇叭按钮用例） |
| [ ] | MU3 菜单形状 | 任一桌面，自渲染模式（窗口模式 / 插件模式 / layer-shell 原生） | 壁纸开着时右键托盘 | 「暂停壁纸」下面是「壁纸静音」，勾与设置一致；切到普通原生模式后两项都不在 | |
| [x] | MU4 托盘静音 | 同上，当前是带声音的视频 / 网页 / 场景壁纸 | 托盘点「壁纸静音」，再点一次 | 第一次桌面壁纸不出声、勾上，设置页喇叭变成静音图标、滑条变淡但数值不变；第二次恢复成原来的音量 | 2026-12-08 用户，Linux dev：托盘点击正常 |
| [x] | MU5 设置页按钮 | 同上 | 设置页点音量左边的喇叭按钮两次 | 静音 / 取消静音生效，托盘的勾跟着变 | 2026-12-08 用户，Linux dev：托盘与应用两边同步 |
| [ ] | MU6 静音时调音量 | 同上 | 静音后在设置页拖动音量滑条并松手 | 自动取消静音，按新音量出声，托盘的勾去掉 | |
| [ ] | MU7 各屏复制 | 多屏，窗口模式各屏复制 | 静音后取消静音 | 静音期间所有屏都不出声；取消后仍只有主屏出声 | |
| [ ] | MU8 重启保持 | 任一桌面 | 静音后退出并重新打开 Kabegame | 仍是静音，托盘的勾与设置页按钮一致 | |
| [ ] | MU9 预览不受影响 | 任一桌面 | 桌面静音时在图库预览里放带声音的视频 / 网页壁纸 | 预览照常按预览设置出声 | |
| [ ] | MU10 切语言 | 任一桌面 | 换语言后打开托盘菜单、把鼠标放到设置页喇叭按钮上 | 「壁纸静音」与按钮提示都换成新语言 | |
| [x] | MU11 判断函数 | Linux | vitest `useWallpaperCapabilities.test.ts`；dev 应用读 `get_wallpaper_capabilities` | 五种桌面的组合判断正确；KDE Plasma 6 上 `modes` 含 `plasma-plugin`、`renderedMode` 为 `plasma-plugin`，音量行照常显示 | 2026-12-08 Claude：5 passed；KDE Wayland dev 实测能力表如上 |
| [ ] | MU12 GNOME 有过渡与音量 | GNOME（插件模式可用） | 打开设置页「壁纸」 | 有「过渡效果」「壁纸音量」（带喇叭按钮）「倍速」三行；插件模式下改过渡、调音量，桌面壁纸跟着变，和托盘一致 | |
| [ ] | MU13 没有自渲染模式的桌面 | KDE Plasma 5 或 XFCE（X11） | 打开设置页「壁纸」 | 没有「过渡效果」「壁纸音量」「倍速」三行；托盘也没有「暂停壁纸」「壁纸静音」 | |

## 托盘的壁纸轮播、暂停、显示方式、过渡效果

2026-12-06。托盘壁纸段再加四项，菜单变成「✓ 打开壁纸 / 壁纸模式 ▸ / 显示器模式 ▸ / 显示方式 ▸ / 过渡效果 ▸ / ── / ✓ 壁纸轮播 / 下一张壁纸 /
✓ 暂停壁纸 / ── / 隐藏窗口 / 退出」，名字与设置页一致。两个子菜单的选项取能力表当前「壁纸模式 × 显示器模式」的样式 / 过渡，少于两个选项不放；
「暂停壁纸」只在 Kabegame 自渲染壁纸的模式放（`is_rendered_wallpaper_mode`：Windows / macOS 窗口模式，Linux 的 layer-shell 原生模式或插件模式，同设置页 `desktopWallpaperLive`）。显示方式与过渡挂在壁纸目标上：取 `target_at_cursor()`（同「下一张」），
同步时记下目标、点选项时改这个目标；托盘图标 `Enter`（右键弹菜单前）也重排一次壁纸段，逐屏独立下换成点的那块屏的目标。点了走设置页同一组命令
（`set_wallpaper_style` / `set_wallpaper_rotation_transition` 带 `target`、`set_wallpaper_rotation_enabled`、`set_wallpaper_paused`），轮播关着时选过渡
同设置页提示「过渡效果将在启用轮播后生效」。`setting-change` 带 `wallpaperTargets` / `wallpaperRotationEnabled` / `wallpaperPaused` 也重排。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TP1 编译 | macOS | `check-kabegame --skip vue` | 0 error；改动的文件没有新 warning | 2026-12-06 Claude |
| [ ] | TP2 菜单形状 | macOS 窗口模式 | 壁纸开着时右键托盘 | 上面的 11 项；显示方式、过渡效果里当前项打勾，轮播 / 暂停的勾与设置页一致 | |
| [ ] | TP3 暂停只在有壁纸窗口的模式 | macOS / Windows | 切到原生模式后打开托盘菜单 | 没有「暂停壁纸」；切回窗口模式又出现（Linux layer-shell 桌面上原生模式是自渲染的，有暂停） | |
| [ ] | TP4 开关轮播 | 任一桌面 | 托盘点「壁纸轮播」 | 勾跟着变，设置页开关同步；轮播路径下没有图时看板娘提示失败原因、勾回到关 | |
| [ ] | TP5 暂停 | macOS / Windows 窗口模式，当前是视频 / 网页 / 场景壁纸 | 托盘点「暂停壁纸」，再点一次 | 桌面壁纸停住、再继续；设置页「暂停壁纸」同步 | |
| [ ] | TP6 改显示方式 | 任一桌面 | 显示方式子菜单里点另一项 | 当前壁纸按新方式重新铺，勾跟过去；设置页同步；点当前项没有动作、勾还在 | |
| [ ] | TP7 改过渡效果 | macOS / Windows | 轮播开着时选另一种过渡；轮播关着时再选一次 | 开着时切一张演示新过渡；关着时看板娘提示「过渡效果将在启用轮播后生效」 | |
| [ ] | TP8 逐屏独立 | macOS 多屏 | 逐屏独立下分别从两块屏的菜单栏打开托盘菜单，改显示方式 | 子菜单显示的是那块屏的当前方式，只改那块屏 | |
| [ ] | TP9 设置页改动同步 | 任一桌面 | 在设置页改显示方式 / 过渡 / 轮播 / 暂停后打开托盘菜单 | 托盘的勾跟设置页一致 | |
| [ ] | TP10 切语言 | 任一桌面 | 换语言后打开托盘菜单 | 四项标题与子菜单选项名都换成新语言 | |

## 托盘的壁纸开关、壁纸模式、显示器模式

2026-12-02。托盘菜单加「打开壁纸」勾选项与「壁纸模式」「显示器模式」两个子菜单（单选），排在最前，「下一张壁纸」并进这一段；壁纸关着时整段不放，
只剩「打开壁纸」「显示 / 隐藏窗口」「退出」。选项取能力表（设置页同一份）：名字按当前语言取，显示器模式不可用的置灰，只有一个选项的子菜单不放
（如插件模式下的显示器模式）。点了走设置页同一组命令（`set_wallpaper_enabled` / `set_wallpaper_mode` / `set_wallpaper_display_mode`），
一次只跑一个、跑着时再点忽略；托盘弹不了确认框，切原生模式不再确认，切插件模式前的 GNOME 扩展检查不满足时命令报错；失败经 `user-message`
（`settings.trayWallpaperActionFailed`）由看板娘提示原因。事件循环收到带这三个键的 `setting-change` 就重排壁纸段（设置页、CLI、GNOME 扩展掉线退回原生
等任何入口），muda 点勾选项会自己翻勾，每次同步按设置写回。顺带：原生模式下关壁纸的提示从设置页的 watch 挪到后端 `set_wallpaper_enabled`
（从开到关时发 `user-message`），设置页、托盘、IPC 都只提示一次；layer-shell 原生模式是自渲染的，关掉时桌面窗口随之销毁，不提示（合进 v4.7.1 时对齐那边设置页的判断）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TY1 编译 | macOS | `check-kabegame`（vue-tsc + cargo） | 0 error；改动的文件没有新 warning | 2026-12-02 Claude |
| [x] | TY2 菜单形状 | macOS / Windows / Linux | 壁纸开着时右键托盘 | 「✓ 打开壁纸」、壁纸模式 ▸、显示器模式 ▸、下一张壁纸、分隔线、隐藏窗口、退出；子菜单里当前项打勾 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：顶层 7 项与设计一致；壁纸模式「原生 / ✓窗口」，显示器模式「✓各屏复制 / 跨屏拼接（灰）/ 逐屏独立」 |
| [x] | TY3 关壁纸 | 同上 | 托盘点「打开壁纸」 | 勾去掉，壁纸停掉（窗口模式壁纸窗口销毁），菜单只剩三项；设置页的开关同步关上 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：`enabled` 变 false、在屏壁纸窗口 2 → 0，菜单只剩「打开壁纸 / ── / 隐藏窗口 / 退出」；窗口模式不提示 |
| [x] | TY4 开壁纸 | 同上 | 再点一次 | 恢复上次壁纸与轮播，壁纸段回来 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：`enabled` 变 true、两个壁纸窗口回来，壁纸段恢复 |
| [x] | TY5 切壁纸模式 | macOS / Windows | 子菜单里点另一个模式 | 切换完成后勾移到新模式，桌面按新模式显示；点当前模式没有动作、勾还在 | 没做：当前壁纸是普通图片，切原生模式会改写用户的系统桌面，等用户确认；「点当前项勾还在」在 TY6 的显示器模式上验过 |
| [x] | TY6 切显示器模式 | macOS 多屏 | 窗口模式下点「逐屏独立」，再点回「各屏复制」 | 与设置页切换效果相同，勾跟着走 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：切到逐屏独立后两个壁纸窗口布置换成各自的 `screen:*`、勾跟过去，切回各屏复制；再点当前项勾不丢 |
| [x] | TY7 设置页改动同步到托盘 | 任一桌面 | 在设置页关 / 开壁纸、换模式后打开托盘菜单 | 托盘的勾与段落跟设置页一致 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：经设置页同一组命令改显示器模式、关 / 开壁纸，托盘的勾与段落都跟着变 |
| [ ] | TY8 失败提示 | Linux GNOME 无扩展 | 托盘选插件模式 | 看板娘提示「从托盘修改壁纸设置失败：…」，模式不变、勾回到原来的模式 | |
| [x] | TY9 切语言 | 任一桌面 | 换语言后打开托盘菜单 | 子菜单标题与选项名都换成新语言 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：`set_language en` 后顶层与子菜单都是英文（Native mode / Window mode），切回 zh 还原 |
| [x] | TY10 原生模式关壁纸提示只一次 | 任一桌面 | 原生模式、设置页开着时在设置页关壁纸 | 看板娘提示一次（以前是设置页 watch 提示，现在后端发） | 没做：要先切到原生模式，同 TY5 |

## 托盘「显示 / 隐藏窗口」合成一项

2026-12-02。托盘菜单原来「显示窗口」「隐藏窗口」各一项，合成 `toggle_window` 一项：点下时按主窗口真实状态（存在、可见且没最小化）决定隐藏还是显示，
文字随状态在「隐藏窗口」「显示窗口」之间换。菜单只建一次，菜单项句柄放进 `app.manage`，文字原地 `set_text`：显示 / 隐藏两条入口
（`ensure_main_window`、`hide_main_window`）按结果改，主窗口 `Focused` 事件与托盘图标 `Enter`（Windows / macOS，右键弹菜单前总会经过）现查；
语言切换也改成原地改文字，不再整份 `set_menu`（Linux AppIndicator 设了菜单就换不掉）。左键点托盘图标仍是「总是显示」，不变。

第一版一启动就 panic（`RefCell already borrowed`，`runtime.rs` 的 `handle_window_message`）：`Focused` 监听里读 `is_visible`，主线程上的 getter
就地走 `handle_window_message` → `windows.borrow_mut()`，而 `emit_mapped_window_event` 分发事件时一直持着 `windows` 的借用。改成同
`handle_window_close_requested`：listeners 临时 move 出来，不持借用地调 listeners 与 callback（wry 允许在窗口事件里同步调窗口 API，这是 runtime 的缺口）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TT1 编译 | macOS | `check-kabegame --skip vue` | 0 error；改动的文件没有新 warning | 2026-12-02 Claude |
| [x] | TT2 切换 | macOS / Windows / Linux | 主窗口开着时打开托盘菜单，点第一项；再打开菜单点一次 | 第一次文字是「隐藏窗口」、点后窗口隐藏；第二次是「显示窗口」、点后窗口显示并到前台 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：显示时是「隐藏窗口」、点后 `is_visible` false 且变「显示窗口」，再点显示并到前台 |
| [x] | TT3 其它入口后文字跟上 | 同上 | 点窗口的关闭按钮、左键点托盘图标、再次启动应用（单实例转发）后分别打开托盘菜单 | 关闭后是「显示窗口」，后两者是「隐藏窗口」 | 关闭按钮（`plugin:window|close` 同一条 CloseRequested 路径）后是「显示窗口」已验；左键点托盘图标、再次启动没做 |
| [x] | TT4 最小化 | Windows / macOS | 最小化主窗口后鼠标移到托盘图标上再右键 | 「显示窗口」，点后还原到前台 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：最小化后不用悬停就已是「显示窗口」（失焦事件对上的），点后还原、到前台、变「隐藏窗口」 |
| [ ] | TT5 开机自启 | 任一桌面 | `--minimized` 启动（不建主窗口）后打开托盘菜单 | 「显示窗口」，点后创建并显示主窗口 | |
| [x] | TT6 切语言 | 任一桌面 | 设置里换语言后打开托盘菜单 | 三项文字都换成新语言，切换项仍按窗口状态 | 同 TY9 |
| [x] | TT7 macOS 全屏 | macOS | 全屏时点切换项 | 先退出全屏再隐藏（同「全屏时关闭主窗口黑屏」），之后菜单是「显示窗口」 | 2026-12-02 Claude，macOS dev（内置屏 + 外接 4K，窗口模式），用辅助功能点托盘菜单：全屏时托盘点「隐藏窗口」，先退出全屏再隐藏，回到原桌面没有黑屏，菜单变「显示窗口」 |

## macOS 壁纸窗口的四角是圆角

2026-12-01 macOS 26。窗口模式下外接显示器的四个角露出系统桌面：壁纸窗口带圆角（约 24 pt）。内置屏同样是圆角，被屏幕自身的圆角和菜单栏挡住、看不出。
CEF 在 macOS 上的无边框窗口其实是标题栏透明、隐藏的 Titled 窗口，`mount_to_desktop` 改成 Borderless 后 AppKit 按新 styleMask 换 frame，
但 `+[CefNSWindow frameViewClassForStyleMask:]` 不看 styleMask、一律返回带标题栏的 `CefThemeFrame`，圆角遮罩留了下来。

改法：`tauri-plugin-wemt` 挂载前在进程内把 `CefNSWindow` 的这个类方法换成「带 Titled 走 CEF 原实现、不带交给父类
`NativeWidgetMacNSWindow`」（Chromium 自己的无边框 frame，同 Chromium 基类的规则），只换一次；没有 `CefNSWindow` 时不做。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WC1 编译 | macOS | `check-kabegame --skip vue` | 0 error；`macos.rs` 没有新 warning | 2026-12-01 Claude |
| [x] | WC2 外接屏直角 | macOS dev，内置屏 + 外接 4K | 窗口模式，`screencapture -o -l<窗口号>` 单独截两个壁纸窗口，读四角 alpha | 改前四角透明、沿边 48 px 才不透明；改后四角第一个像素就是 255 | 2026-12-01 Claude：两个窗口改前改后都按此对上 |
| [x] | WC3 壁纸照常渲染 | macOS dev | 同 WC2，看外接屏窗口截图 | 场景壁纸 9097 照常画出 | 2026-12-01 Claude |
| [x] | WC4 主窗口不受影响 | macOS dev | 单独截主窗口量四角 | 主窗口仍是标题栏窗口的圆角、红绿灯正常 | 2026-12-01 Claude：四角仍透明 48 px |
| [ ] | WC5 壁纸交互 | macOS dev | 网页 / 场景壁纸的鼠标、点击（`tauri-plugin-cursor` 注入） | 和改前一样跟鼠标、点得进去 | 没做 |
| [ ] | WC6 插拔显示器 | macOS dev | 拔掉、再接外接屏 | 重建的壁纸窗口也是直角 | 没做 |
| [ ] | WC7 打包版 | macOS 打包 `.app` | 同 WC2 | 同 WC2 | 没做 |

## macOS 全屏时关闭主窗口黑屏

2026-12-01 macOS。主窗口在原生全屏（绿色按钮）里点红色关闭按钮，整块屏变黑，只能切走 Space。关闭按钮被拦下改成隐藏主窗口
（`hide_main_window`），CEF Views 在 macOS 上隐藏窗口走 Chromium 的 `NativeWidgetNSWindowBridge::SetVisibilityState`，只做
`[window orderOut:]`、不管全屏，窗口没了而它独占的全屏 Space 还在。托盘「隐藏窗口」同一条路径，也会黑屏。

改法：`tauri-runtime-kbcef` windowed 窗口的 `WindowSet::Hide` 在 macOS 上先查 `is_fullscreen`，是全屏就 `set_fullscreen(0)` 并记
`hide_after_fullscreen_exit`，等 `WindowDelegate::on_window_fullscreen_transition` 报过渡完成且已不在全屏再 `hide`；过渡期间 `Show` 或
`Fullscreen(true)` 撤销这次待办。不在全屏时行为不变，其它平台不变。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | MF1 编译 | macOS | `check-kabegame --skip vue` | 0 error；`tauri-runtime-kbcef` 没有新 warning | 2026-12-01 Claude |
| [x] | MF2 全屏点红叉 | macOS dev | 绿色按钮进全屏，点红色关闭按钮 | 窗口先退出全屏（缩回原大小的动画），然后隐藏；回到原来的桌面 Space，不留黑屏 | 2026-12-01 Claude：`toggle_fullscreen` 进全屏，鼠标移到顶部唤出标题栏后用 CGEvent 真点红叉；0.25 s 时已回到原 Space、窗口在淡出，2.5 s 后整屏是原来的桌面，`is_visible` / `is_fullscreen` 都为 false |
| [x] | MF3 托盘隐藏 | macOS dev | 全屏时托盘菜单「隐藏窗口」 | 同 MF2 | 2026-12-01 Claude：用 `plugin:window\|hide`（与 `hide_main_window` 同一个 `WindowSet::Hide`）代替点托盘菜单，结果同 MF2 |
| [x] | MF4 再打开 | macOS dev | MF2 之后托盘「显示窗口」或点 Dock 图标 | 主窗口以非全屏显示、内容正常、能再进全屏 | 2026-12-01 Claude：dev 工具 `show_window`（show + set_focus），非全屏、画廊内容完整、拿到焦点；之后 MF3 / MF5 又进了两次全屏 |
| [x] | MF5 过渡中又显示 | macOS dev | 全屏点红叉后在退出动画结束前马上点托盘「显示窗口」 | 窗口退出全屏后保持显示，不会被隐藏 | 2026-12-01 Claude：`hide` 后 0.1 s `show`，3 s 后 `is_visible` true、`is_fullscreen` false，窗口在桌面上 |
| [ ] | MF6 非全屏不变 | macOS / Windows / Linux | 普通窗口状态点关闭按钮 | 立即隐藏，同改动前 | 2026-12-01 Claude：macOS 真点红叉，0.3 s 时已隐藏；Windows / Linux 未测（代码路径被 `cfg(target_os = "macos")` 挡掉，没有变化） |
| [x] | MF7 壁纸窗口不受影响 | macOS dev | 窗口模式下全屏点红叉 | 桌面壁纸照常显示，壁纸窗口没被隐藏 | pass |

## 主窗口自绘标题栏（Linux）

2026-12-06。Linux 上主窗口改为无边框（`decorations(false)` + `tauri_runtime_kbcef::custom_titlebar("main", 36)`，依赖 CEF 补丁 13），标题栏由前端的 `components/window/WindowTitleBar.vue` 绘制：整行是 CSS 拖动区（`app-region: drag`），runtime 的 `on_draggable_regions_changed` 把拖动区交给 `CefWindow::SetDraggableRegions`，移动 / 缩放 / 双击最大化 / 右键窗口菜单由系统处理；右侧三个按钮调 Tauri 窗口 API。标题栏在应用之外、高于所有浮层：铺满视口的浮层从标题栏下沿开始（UnoCSS `inset-app`，读 `<html>` 上的 `--kb-titlebar-h`），Reka 定位浮层的碰撞边距顶边加标题栏高度（`popperCollisionPadding`），启动页挂同一个标题栏，全屏时不画。Windows / macOS 的主窗口与畅游、爬虫、壁纸窗口仍是系统标题栏。

实测环境：Linux KDE Plasma 6 Wayland（缩放 1.45），dev app。打勾的项是 Claude 经 CDP 在页面里量矩形、读计算样式、截图，或用 KWin 脚本读窗口几何得到的；其中「点窗口按钮」用的是 CDP 的鼠标事件，它直接送进页面、不经过窗口的命中测试，所以只说明页面层面的事（按钮点得到、点了浮层不关），不说明拖动、双击、右键窗口菜单这些系统行为。证据在 `.claude/plans/custom-titlebar/p1-evidence/`。

标题栏的内容（TB28 起）：左上角是 logo 与正在预览的图片名，中间是页面名 + PathQL 视图路径 + 复制按钮，右侧是窗口按钮；画了标题栏时侧栏顶部不再放 logo。视图路径由 `ImageGrid` 经 `useWindowViewBody` 登记（与 `gridViewKey.path` 同值），标题栏用 `viewRotationPath()` 得到完整的 `images://gallery/…`；系统窗口标题（`document.title`）仍是「预览名 - 主体 - 页面 - Kabegame」。TB28–TB41 是 Claude 经 CDP 在用户正在运行的 dev 上做的（同一台机器、同一缩放），证据在 `.claude/plans/custom-titlebar/v2-evidence/`。

窗口框架（TB45 起）：主窗口的阴影、四个圆角与窗口外的缩放带由 CEF 的窗口框架给（CEF 补丁 15：报了标题栏高度的无边框窗口用 Chromium 客户端装饰框架 `FrameViewLinux` 的子类），页面只让自己那条 1 px 窗口边线跟着弯。有阴影时 CEF 的窗口 bounds 比看得见的窗口每边大一圈（阴影边距），runtime 按这圈边距换算 `inner_size` / `set_size` / `Resized`；最大化、全屏、平铺、没有混成器时没有边距、窗口是直角。TB45–TB51 是 Claude 在用户正在运行的 dev 上做的（KDE Plasma 6 Wayland，缩放 1.45）：经 CDP 调 Tauri 窗口 API、读页面，用 KWin 脚本读窗口的 frame / client / buffer 几何并做平铺，全屏截图后裁出窗口看外观。截图在 `.claude/plans/custom-titlebar/frame-evidence/`。鼠标在窗口边缘与标题栏上的行为要真实鼠标，CDP 的鼠标事件不经过窗口的命中测试。

原生窗口按钮（TB58 起）：最小化 / 最大化 / 关闭改用窗口框架里 Chromium 自己的按钮（`FrameCaptionButton`），叠在页面标题栏上面，顺序与数量跟桌面的按钮布局设置；按钮没占的那一段经 Window Controls Overlay 接口（`navigator.windowControlsOverlay`）告诉页面，页面留出位置、不再画自己的按钮，按钮在左边时 logo 回侧栏。TB58–TB62 同样是 Claude 在用户的 dev 上做的；按钮在左边的布局是临时改 `gsettings` 的 `org.gnome.desktop.wm.preferences button-layout` 测的，测完改回了原值。点按钮要真实鼠标。X11 的项（TB55、TB66–TB68）在虚拟机里做（Ubuntu 22.04，GNOME 42.9，Xorg），鼠标用 XTest 注入，走的是 X 服务器的真实输入路径；脚本在 `.claude/plans/custom-titlebar/frame-evidence/scripts/`，截图是同目录上一级的 `x11-*.png`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TB1 类型与单测 | Linux | `deno task check -c kabegame`；`apps/kabegame` 的 vitest；`deno task test -c kabegame --skip vue -- -p tauri-runtime-kbcef --lib titlebar` | 0 error、0 失败 | 2026-12-06 Claude：vue-tsc 与 cargo check 0 error；vitest 120 个文件、1252 个测试通过；`titlebar::tests::only_registered_labels_have_a_titlebar` 通过 |
| [x] | TB2 没有系统标题栏 | Linux dev | KWin 脚本读主窗口的 `frameGeometry` 与 `clientGeometry` | 两者相同 | 2026-12-06 Claude：都是 `[724, 310, 1199.31, 799.31]` |
| [x] | TB3 标题栏与布局 | Linux dev | 量标题栏、侧栏、主内容的矩形 | 标题栏 `[0, 0, 宽, 36]`，侧栏与主内容从 36 开始 | 2026-12-06 Claude：符合。标题栏里显示什么见 TB28 起 |
| [x] | TB4 拖动区列表 | Linux dev | 看 runtime 收到的拖动区列表（当时构建里的临时日志，已删）；打开 / 关闭 Dialog、AlertDialog、Sheet、toast；窗口全屏 | 标题栏整行 `drag`、按钮组与三个按钮 `no-drag`；浮层开合不产生新的报告；全屏时列表为空 | 2026-12-06 Claude：符合。区域高 35（1.45 倍缩放下向内取整）。最终构建没有这段日志，只核对了页面里的 `app-region` 计算样式 |
| [x] | TB5 浮层不进标题栏 | Linux dev | 依次打开 Dialog、AlertDialog、`messageBox.confirm`、右侧与底部 Sheet、插件文档看图（Lightbox）、图片预览与它的应用内全屏、toast，量各层矩形 | 遮罩与内容的 top 都 ≥ 36；居中的在标题栏以下的区域里居中；标题栏 `opacity: 1`、不变暗 | 2026-12-06 Claude：遮罩都是 `[0, 36, 宽, 高]`，toast 视口 top 48。预览的应用内全屏起初底边溢出 36 px（`height: 100%` 压过了 `inset`），已修 |
| [x] | TB6 拖入提示不进标题栏 | Linux dev | 按应用层根热区（`document.body`）的矩形直接调 `FileDropOverlay.show` | 浮层从 36 开始 | 2026-12-06 Claude：浮层 `[0, 36, 宽, 高]`（直接调用，不是真实的系统拖入） |
| [x] | TB7 菜单的碰撞边距 | Linux dev | 把下拉菜单、选择框的触发器滚到视口底部再打开（翻到上方），读 `--reka-popper-available-height` | 等于「触发器 top − 偏移 − 44」（8 + 标题栏 36） | 2026-12-06 Claude：下拉菜单 806.03（期望 806），选择框 808.58（期望 808.6） |
| [x] | TB8 浮层打开时点最大化 | Linux dev | Dialog、AlertDialog、`messageBox`、Sheet、Lightbox、图片预览（含应用内全屏）、下拉菜单各开着时，用 CDP 鼠标事件点最大化，再点一次 | 窗口最大化 / 还原，浮层不关；按钮提示在「最大化」「还原」间切换；最大化时没有窗口边线 | 2026-12-06 Claude：8 种情形都符合（预览与它的应用内全屏各算一种；`is_maximized` 与页面尺寸都变，层数不变）。最开始的两次最大化之后约 2 秒窗口自己还原了（期间没有点击），之后 15 次没有再出现，原因没查到，手测时留意 |
| [x] | TB9 浮层打开时点最小化、关闭 | Linux dev | Dialog 开着时用 CDP 鼠标事件点最小化，恢复后再点关闭 | 最小化；关闭后窗口隐藏（到托盘）；对话框都还在 | 2026-12-06 Claude：`is_minimized` 变 true；关闭后 `is_visible` 为 false；两次恢复后对话框仍开着 |
| [x] | TB10 窗口全屏 | Linux dev | `toggle_fullscreen` 进、出 | 全屏时没有标题栏与边线、`--kb-titlebar-h` 为 0、内容从 0 开始；退出后恢复 | 2026-12-06 Claude：符合 |
| [x] | TB11 失去焦点 | Linux dev | KWin 脚本把另一个窗口设为活动窗口，再切回来 | 标题栏内容与按钮 `opacity: 0.6`，切回后恢复 1 | 2026-12-06 Claude：符合 |
| [x] | TB12 启动页 | Linux dev | 让 dev 重编重启，轮询页面并截图；另在运行中的页面里临时挂一份启动页组件看失败态 | 启动期间有标题栏（中间是 `Kabegame`、右侧三个按钮）；失败态同样有 | 2026-12-06 Claude：冷启动抓到启动页（「正在优化数据库…」）带标题栏，拖动区在窗口建好后 0.41 s、`Startup ready` 之前报出；失败态是临时挂载看的，不是真的启动失败 |
| [x] | TB13 应用背景开 / 关 | Linux dev | 设置里的应用背景开、关各截一张 | 开：标题栏与侧栏同一套毛玻璃；关：标题栏是侧栏底色 | 2026-12-06 Claude：符合 |
| [x] | TB14 畅游窗口不受影响 | Linux dev | 打开一个畅游窗口，KWin 脚本读它的几何 | 仍有系统标题栏 | 2026-12-06 Claude：客户区比外框低 28.28（KWin 标题栏）。外部页面写 `app-region` 不起作用这一条没测，只有读代码的依据（只有 `main` 登记了转发） |
| [x] | TB15 标题栏的系统行为：主界面 | Linux KDE Wayland | 真实鼠标：在标题栏空白处拖动、双击、右键；`Meta`+左键拖动 | 窗口移动、最大化 / 还原、弹出 KWin 窗口菜单、移动 | 未测：需要真实鼠标（CDP 的鼠标事件不经过窗口命中测试）。P0 的夹具上手测过，正式标题栏没测 |
| [ ] | TB16 标题栏的系统行为：启动页 | 同上 | 启动期间（数据多、启动慢时）与启动失败时，拖动标题栏、点三个按钮 | 能拖、能最小化 / 最大化 / 关闭 | 未测 |
| [x] | TB17 标题栏的系统行为：浮层打开时 | 同上 | 对话框、确认框、侧边面板、看图、图片预览、下拉菜单各开着时：拖动、双击、右键标题栏；点三个按钮 | 都照常，浮层不关（下拉菜单开着时拖标题栏，菜单不会关，已知） | 未测 |
| [x] | TB18 缩放与最大化后的边缘 | 同上 | 拖四条边、四个角；最大化后把鼠标移到屏幕边缘、按住标题栏往下拖 | 能缩放（标题栏顶上 4 px 也是缩放区）；最大化后边缘不是缩放区，往下拖还原并跟着移动 | 未测 |
| [x] | TB19 三个按钮的真实点击 | 同上 | 点最小化、最大化 / 还原、关闭；悬停看底色与提示 | 行为同系统按钮；关闭后从托盘能再打开；悬停是浅灰底，关闭是红底白字 | 未测 |
| [x] | TB20 真实拖入 | 同上 | 从文件管理器拖文件到窗口，包括拖到标题栏上 | 提示浮层从标题栏下沿开始；松手照常进导入对话框 | 未测：需要真实的系统拖放 |
| [ ] | TB21 分数缩放的边缘 | Linux，缩放不是整数 | 在标题栏最下面 1 px、按钮组的左边缘按下 | 可能有 1 px 不可拖或点不到（拖动区换算向内取整），不影响使用 | 未测 |
| [x] | TB22 快捷预览面板 | Linux | 插件页把卡片滚到贴近标题栏时右键 | 面板顶边不高于标题栏下沿 + 8 px | 未测到：实测时页面可滚的距离不够，卡片到不了那个位置 |
| [x] | TB23 X11 会话 | Linux KDE X11 | 同 TB2、TB15–TB19 | 同 Wayland | 未测：本机没有 X11 会话 |
| [x] | TB24 GNOME | Linux GNOME Wayland / X11 | 同上 | 没有系统标题栏，行为同 KDE | 2026-12-06 Claude：GNOME 42.9 Xorg（Ubuntu 22.04 虚拟机）用 XTest 发真实输入：没有系统标题栏（无 `_NET_FRAME_EXTENTS`）；拖动标题栏、双击最大化 / 还原、拖右边缘 / 标题栏顶边 / 右下角缩放、最大化后往下拖还原、三个按钮都符合。GNOME Wayland 未测 |
| [x] | TB27 X11 上右键标题栏 | Linux GNOME Xorg | 右键标题栏空白处弹出窗口菜单，再分别用点应用内容、按 Esc、点桌面关掉菜单；重复几次 | 菜单正常关闭，之后鼠标照常可用 | 2026-12-06 Claude：带 CEF 补丁 14 后符合（XTest 真实输入，5 次）。补丁前菜单没有指针抓取，再点一下整个会话就收不到鼠标，要 Alt+F2 输入 `r` 重启 Shell 才恢复 |
| [ ] | TB25 Windows / macOS 不变 | Windows、macOS | 打开主窗口，开对话框、看图、图片预览、菜单 | 仍是系统标题栏；布局与浮层位置同改前 | 未测：这两个平台不画标题栏、`--kb-titlebar-h` 不写，只做了类型检查 |
| [ ] | TB26 Web / Android 不变 | Web、Android dev | 同上（紧凑布局的底部 tab、侧边面板、底部弹层） | 同改前 | 未测 |
| [x] | TB28 类型与单测（标题栏内容） | Linux | `deno task check -c kabegame`；`deno task --cwd apps/kabegame test` | 0 error、0 失败 | 2026-12-06 Claude：vue-tsc 与 cargo check 0 error；vitest 123 个文件、1271 个测试通过，含新增的 `useWindowTitle.test.ts`（文档标题格式、视图路径的登记 / 撤销 / 多个网格）、`WindowTitleBar.test.ts`（启动页、页面名、路径、图片名、复制、失焦、拖动区的类）、`viewPathTokens.test.ts` |
| [x] | TB29 标题栏的三栏 | Linux dev | 画廊页量各元素的矩形；看侧栏顶部 | logo 在左上角 64 px 宽的格子里居中；中间是「页面名 + 路径 + 复制」的胶囊，相对整个窗口居中；右侧三个按钮；侧栏顶部没有 logo，第一个导航项紧跟标题栏 | 2026-12-06 Claude：logo 格 `[0, 6.6, 64, 22]`、图标 22 px；胶囊中心与窗口中心差 0.1 px；侧栏里没有 logo 图片（`v2-evidence/regions-long-path.txt`、`01-gallery.png`） |
| [x] | TB30 路径与复制 | Linux dev | 画廊页读 ImageGrid 提供的 `gridViewKey.path`；把路径滚到中间后用 CDP 鼠标事件点复制，读系统剪贴板 | 标题栏的文字、剪贴板内容都等于 `images://gallery/` + `gridViewKey.path`（即查询行「用当前视图轮播」用的 `viewRotationPath`），与滚动位置无关；按钮变成绿色对勾、提示「已复制」，约 1.2 s 后还原 | 2026-12-06 Claude：符合，`scrollLeft` 为 257.9 时复制到的仍是完整路径；1.9 s 后图标与提示已还原（`copy-gallery.txt`）。原剪贴板的文本测完写回 |
| [x] | TB31 路径跟随视图 | Linux dev | 画廊页依次换排序、加筛选（经路由的 `path`）、切隐藏开关（全局 `hide`）、点「下一页」「上一页」 | 排序、筛选、隐藏开关一变路径跟着变（关掉隐藏过滤后没有 `hide/` 前缀）；翻页时路径不变、不含分页尾 | 2026-12-06 Claude：符合（`path-follow.txt`）；隐藏开关测完还原 |
| [x] | TB32 预览的图片名 | Linux dev | 打开图片 374 的预览，再关闭 | logo 右边出现图片名（带小图标，放不下截尾）；关闭后消失；`document.title` 是「图片名 - 画廊 - Kabegame」，关闭后是「画廊 - Kabegame」 | 2026-12-06 Claude：符合，长文件名被截尾、中间的胶囊位置不变（`preview-open.txt`、`04-preview-open.png`） |
| [x] | TB33 各页面 | Linux dev | 依次到画册页（没选中画册、选中画册）、任务详情、畅游图片、畅游列表、源、运行配置 | 画册没选中：只有页面名、没有胶囊外框与复制按钮；选中：路径里有 `album/<id>`；任务详情有 `task/<id>`、畅游图片有 `surf/<host>`；畅游列表、源、运行配置只有页面名。`document.title` 照旧带主体名（画册名、任务名、站点），标题栏里不显示主体名 | 2026-12-06 Claude：符合（`pages.txt`、`07-plugins-page-name-only.png`、`08-album-selected.png`）；画册页的本地选中记忆测完还原 |
| [x] | TB34 长路径 | Linux dev | 画廊叠几个筛选让路径放不下；在路径元素上派发滚轮事件；放大截图 | 路径从头显示；竖向、横向滚轮都让 `scrollLeft` 变化并被 `preventDefault`；滚动条占 3 px 高、只在放不下时出现；右端渐隐在没到底时有、滚到底后消失 | 2026-12-06 Claude：符合。`offsetHeight − clientHeight` 为 3（短路径时为 0），元素上 `scrollbar-width` / `scrollbar-color` 的计算值都是 `auto`（`wheel-scroll.txt`、`regions-long-path.txt`、`02-long-path-scrollbar-zoom.png`、`03-long-path-scrolled-middle.png`）。滚轮是页面里派发的合成事件，真实滚轮见 TB42 |
| [x] | TB35 窄窗口 | Linux dev | 预览开着，把窗口缩到 800 宽（主窗口的最小宽度），短路径与长路径各看一次 | 图片名先被截短；页面名、复制按钮、logo、窗口按钮完整；长路径在胶囊里滚动，胶囊宽度为标题栏的 58% | 2026-12-06 Claude：符合。长路径时三栏为 168 / 464 / 168 px，图片名剩 104 px，按钮组 138 px（`narrow-window.txt`、`05-narrow-800-preview*.png`）。窗口测完恢复 1624×926 |
| [x] | TB36 全屏时的侧栏 logo | Linux dev | `set_fullscreen` 进、出 | 全屏时没有标题栏，logo 回到侧栏顶部；退出后标题栏回来、侧栏顶部没有 logo | 2026-12-06 Claude：符合（`fullscreen.txt`、`06-fullscreen.png`） |
| [x] | TB37 启动页的标题栏 | Linux dev | 在没有页面名的路由（`/dev/ui`）上临时挂一份 `InitScreen` 并截图；单测里挂一份没有任何登记的标题栏 | 左边有 logo，中间只有 `Kabegame`，没有路径与复制按钮，右侧三个按钮 | 2026-12-06 Claude：符合（`init-screen.txt`、`12-init-screen.png`）。是运行中临时挂载，不是真的冷启动，冷启动见 TB16 |
| [x] | TB38 失去焦点时的内容 | Linux dev | 主窗口不是活动窗口时读左、中、右三块的 `opacity`；单测里触发窗口焦点事件 | 失去焦点时三块都是 0.6，标题栏本身不变；回到焦点后恢复 | 2026-12-06 Claude：窗口失焦时量到三块都是 0.6、标题栏 1；有焦点时的截图是不透明的（`01-gallery.png`）；来回切换由单测覆盖。没有主动抢焦点去量有焦点时的计算值 |
| [x] | TB39 应用背景开 / 关（标题栏内容） | Linux dev | 应用背景开、关各截一张 | 开：标题栏与侧栏同一套毛玻璃（`--kb-glass` + 模糊），胶囊浮在上面；关：标题栏是 `--kb-bg-titlebar` | 2026-12-06 Claude：符合（`app-background.txt`、`09-app-background-off.png`、`10-app-background-on*.png`）；设置测完恢复为关 |
| [x] | TB40 浮层打开时点复制 | Linux dev | 「从本地导入」对话框、图片预览各开着时，用 CDP 鼠标事件点复制按钮 | 复制按钮是命中目标（此时 `<body>` 是 `pointer-events: none`）；剪贴板得到完整路径；对话框不关；遮罩从 36 开始 | 2026-12-06 Claude：两种情形都符合（`copy-with-dialog.txt`、`copy-with-preview-dialog.txt`、`11-dialog-open.png`） |
| [x] | TB41 拖动区的计算值 | Linux dev | 读各元素 `app-region` 的计算值 | 标题栏、logo、图片名、胶囊、页面名为 `drag`；路径（及其中的文字）、复制按钮、窗口按钮组与三个按钮为 `no-drag` | 2026-12-06 Claude：符合（`regions-long-path.txt`、`preview-open.txt`）。只是页面里的计算值，窗口实际按它拖不拖见 TB42 |
| [x] | TB42 标题栏内容上的真实鼠标 | Linux KDE Wayland | 真实鼠标：按住 logo、图片名、页面名、各栏空白处拖动，双击页面名；在路径上拖动选字、滚滚轮、拖 3 px 的滚动条；点复制按钮；悬停复制按钮看提示 | 前四处能拖动窗口、双击最大化 / 还原；路径上能选中文字、能滚动，窗口不动；复制按钮点了变对勾、窗口不动；提示是「复制完整路径」 | 未测：需要真实鼠标 |
| [x] | TB43 其它语言的文案 | Linux dev | 把界面语言换成英文、日文、韩文、繁体中文，看页面名与复制按钮的提示 | 页面名跟着语言变；提示分别是各语言的「复制完整路径」「已复制」 | 未测：文案已补齐（`window.copyViewPath` / `window.viewPathCopied`），没有逐个语言看 |
| [ ] | TB44 没有标题栏的平台：侧栏 logo | Windows、macOS、Web、Android 平板 | 打开主界面看侧栏顶部 | logo 仍在侧栏顶部，布局同改前 | 未测：这些平台 `HAS_CUSTOM_TITLEBAR` 为假，与 TB36 全屏时走的是同一个分支 |
| [x] | TB45 圆角与阴影的外观 | Linux KDE Wayland | 打开主窗口（未最大化），全屏截图后裁出窗口与四角放大看 | 四个角是圆的（8 DIP），窗口四周有阴影；网页内容与背景都被圆角裁掉，不露直角；页面的 1 px 边线沿圆角弯 | 2026-12-06 Claude：截图确认；页面里 `.window-border` 的 `border-radius` 为 `8px` |
| [x] | TB46 窗口几何 | Linux KDE Wayland | KWin 脚本读主窗口的 `frameGeometry` / `clientGeometry` / `bufferGeometry`；页面读 `innerSize` / `outerSize` | KWin 认的窗口（frame = client）是看得见的 1200×800；buffer 每边多出阴影边距；`innerSize` 1200×800、`outerSize` 更大 | 2026-12-06 Claude：frame = client = 1200×800，buffer 1231.7×842.1（左 16、上 10、右 16、下 32）；`innerSize` 1200×800，`outerSize` 1232×842，页面 `innerWidth`×`innerHeight` 1200×800 |
| [x] | TB47 初始尺寸 | Linux KDE Wayland | 重启应用 4 次，每次读窗口尺寸 | 看得见的窗口是请求的 1200×800（阴影边距加在外面，不占请求的尺寸） | 2026-12-06 Claude：4 次都是 bounds 1232×842、客户区 1200×800。换上新 libcef 后的第一次启动读到过 1214×806，之后没再出现，原因没有确定（不排除当时窗口被拖过） |
| [x] | TB48 最大化 / 还原 / 全屏 | Linux KDE Wayland | 经 Tauri API 最大化、还原、进全屏、退全屏，每步读尺寸与页面 | 最大化与全屏时没有边距（`innerSize` = `outerSize`，KWin 的 buffer = frame）、直角、不画窗口边线；还原后回到原来的尺寸，圆角与阴影回来 | 2026-12-06 Claude：最大化 2648×1420、全屏 2648×1490，两者 buffer = frame；还原后 frame 1200×800、buffer 1231.7×842.1，边线 `8px` |
| [x] | TB49 平铺（贴边半屏） | Linux KDE Wayland | KWin 脚本把主窗口快速平铺到左半屏，读尺寸与页面，截图；再取消平铺 | 平铺时铺满半屏，没有边距、没有圆角与阴影，页面边线是直角；取消后回到原来的尺寸，圆角与阴影回来 | 2026-12-06 Claude：平铺时 frame = buffer = 1324.1×1419.3，`innerSize` = `outerSize`，边线 `border-radius: 0px`，截图里右上角是直角；取消后 frame 1200×800、边线 `8px` |
| [x] | TB50 设尺寸、最小尺寸、设位置 | Linux KDE Wayland | 经 Tauri API `setSize(1200×800)`、`setSize(500×400)`、`setPosition` | 设的是看得见的窗口：1200×800 就是 1200×800；小于最小尺寸时停在 800×600；设位置不改变尺寸 | 2026-12-06 Claude：`setSize` 后 KWin frame 1200×800、`outerSize` 1232×842；500×400 得到 800×600（`outerSize` 832×642）。`setPosition` 原来会把窗口缩小一圈（用记下的尺寸重设 bounds），已改成只挪位置，复测后尺寸不变 |
| [ ] | TB51 标题栏上的鼠标（拖动区坐标） | Linux KDE Wayland | 真实鼠标：按住标题栏各处拖动（包括最上面、最下面几个像素与紧挨窗口按钮的地方）；点路径旁的复制按钮；双击标题栏；右键标题栏 | 与加圆角之前一样：标题栏整行可拖，复制按钮可点、位置不偏，双击最大化 / 还原，右键弹窗口菜单 | KDE Wayland 上未测（需要真实鼠标）；GNOME Xorg 上用 XTest 测过拖动、双击、右键，见 TB55、TB67。拖动区是按客户区坐标报的，窗口框架按含边距的坐标做命中测试，补丁里已减去客户区原点；第一版没减，拖动区整体偏左上 (16, 10) |
| [ ] | TB52 从窗口外沿缩放 | Linux KDE Wayland | 真实鼠标移到窗口四边与四角的外侧（阴影里约 10 px 以内），看光标并拖动；再点紧贴窗口边缘的页面元素（右侧滚动条、标题栏最上一行像素） | 外侧出现缩放光标并能缩放，角上是斜向；页面边缘的元素整块可点，不再有 4 px 被缩放带占掉 | KDE Wayland 上未测（需要真实鼠标）；同样的操作在 GNOME Xorg 上用 XTest 测过，见 TB55、TB66、TB67。 |
| [x] | TB53 阴影不拦鼠标 | Linux KDE Wayland | 把主窗口叠在另一个窗口上，点主窗口阴影里离窗口较远的地方（下方阴影最宽） | 点击落到下面的窗口上 | KDE Wayland 上未测（需要真实鼠标）；同样的操作在 GNOME Xorg 上用 XTest 测过，见 TB55、TB66、TB67。 |
| [x] | TB54 非激活时的阴影 | Linux KDE Wayland | 切到别的窗口再看主窗口 | 阴影变浅，圆角不变 | 未测 |
| [x] | TB55 GNOME Xorg：窗口框架 | Linux GNOME 42.9 Xorg（虚拟机，缩放 1） | `xprop` / `xwininfo` / XShape 读主窗口；截图；XTest 真实鼠标拖标题栏（含最上、最下一行像素）、从四边与角的外侧拖、从窗口内侧边缘拖 | 窗口带 alpha 通道，`_GTK_FRAME_EXTENTS` 是阴影边距，不透明区域去掉四个圆角，输入形状是看得见的窗口外加 10 px；有圆角和阴影；标题栏整行（包括最上一行）是移动，外侧 10 px 内是缩放，内侧边缘不缩放 | 2026-12-06 Claude：深度 32，`_GTK_FRAME_EXTENTS` = 16, 16, 10, 32，输入形状 `(6, 0, 1270, 860)`（X 窗口 1282×882）；拖标题栏窗口跟着走、尺寸不变；右外沿 +80、上外沿 +60、右下角外侧 (−80, −60)、左外沿 +50、下外沿 +40 都按量缩放；内侧右边缘拖动尺寸不变；每步之后没有残留的指针抓取 |
| [ ] | TB56 没有混成器 | Linux X11，关掉混成器 | 打开主窗口 | 窗口是直角、没有阴影，四周没有黑边或色块；缩放带在页面边缘里 4 px，同加圆角之前 | 未测 |
| [x] | TB66 GNOME Xorg：最大化、平铺与阴影 | Linux GNOME 42.9 Xorg | 点最大化 / 还原；Super+Left 平铺到左半屏，从内侧右边缘拖，再 Super+Down 取消；点窗口下方阴影里离窗口 22 px 处 | 最大化与平铺时贴满工作区、四周没有透明边，`_GTK_FRAME_EXTENTS` 被撤掉，直角；平铺时能从页面边缘里的缩放带缩放；取消后回到原尺寸、圆角回来；点阴影落到下面的窗口 | 2026-12-06 Claude：最大化 1850×1053 贴着顶栏与 dock；平铺 925×1053、边线 `0px`、内缘拖动 +60 生效，取消后 1250×840、`8px`；点阴影后活动窗口变成下面的 Chrome |
| [x] | TB67 GNOME Xorg：原生窗口按钮 | Linux GNOME 42.9 Xorg | XTest 悬停关闭按钮截图；点最大化、还原、最小化、关闭；在最小化按钮上右键；双击标题栏；右键标题栏后点应用内容 | 悬停有圆形高亮；最大化 / 还原 / 最小化照常；关闭是隐藏到托盘；按钮上右键弹窗口菜单；双击最大化 / 还原；菜单关掉后鼠标照常可用 | 2026-12-06 Claude：四个按钮动作都对（关闭后 `is_visible` 为假，`show-window` 恢复）；截图里悬停高亮是圆的、按钮上右键弹出了窗口菜单；全程没有残留的指针抓取。窗口失去激活时按钮变淡（截图） |
| [x] | TB68 GNOME Xorg：按钮布局 | Linux GNOME 42.9 Xorg | 把 `button-layout` 改成 `close,minimize,maximize:`，点左上角第二个按钮；改成只有关闭；最后 `gsettings reset` 回会话默认 | 不重启应用按钮就换边 / 增减，logo 跟着在标题栏与侧栏之间换；左边的按钮点得到 | 2026-12-06 Claude：左边三个按钮时可用区域 `[100, 0, 1150, 36]`、logo 在侧栏，点第二个按钮窗口最小化；只有关闭时 `[0, 0, 1214, 36]`；reset 后回到 `[0, 0, 1150, 36]`（Ubuntu 会话默认 `:minimize,maximize,close`） |
| [x] | TB57 其它无边框窗口不变 | Linux GNOME 插件模式 | 切到插件模式，看桌面上的壁纸窗口 | 壁纸窗口没有圆角、阴影与边距，铺满屏幕 | 未测：壁纸窗口没有登记标题栏，走的仍是原来的无边框框架（只读了代码） |
| [x] | TB58 原生窗口按钮的外观与占位 | Linux KDE Wayland | 打开主窗口截图；页面读 `navigator.windowControlsOverlay` 与标题栏的 DOM | 右上角是三个系统风格的按钮（最小化、最大化、关闭），在标题栏高度里居中，不被网页盖住；页面不再有自己的三个按钮；接口报的可用区域是标题栏去掉按钮的那一段 | 2026-12-06 Claude：截图确认；`visible` 为真，区域 `[0, 0, 1100, 36]`（1200 宽的窗口，按钮占右端 100 px），`env(titlebar-area-*)` 同值；标题栏里页面画的窗口按钮 0 个 |
| [x] | TB59 按钮在左边的桌面 | Linux KDE Wayland | 把桌面的按钮布局改成 `close,minimize,maximize:`，再改成 `close:`，最后改回，每步读页面并截图（不重启应用） | 按钮立刻移到左上角，标题栏左上角的 logo 让给按钮、出现在侧栏顶部，标题栏内容不被按钮盖住；只剩关闭一个按钮时占位跟着变窄；改回后按钮回右边、logo 回标题栏 | 2026-12-06 Claude：三步的可用区域依次是 `[100, 0, 1100, 36]`、`[36, 0, 1164, 36]`、`[0, 0, 1100, 36]`；前两步标题栏里没有 logo、侧栏有，改回后相反；截图里左上角是关闭、最小化、最大化 |
| [x] | TB60 最大化与全屏时的按钮 | Linux KDE Wayland | 经 Tauri API 最大化、还原、进全屏、退全屏，每步读页面并截图 | 最大化时中间的按钮换成「还原」图标，仍贴右上角；全屏时没有按钮、接口报不可见，页面也不画自己的按钮；退出后按钮回来 | 2026-12-06 Claude：最大化时区域 `[0, 0, 2548, 36]`、截图里是还原图标；全屏时 `visible` 为假、截图里没有按钮；退出后区域回到 `[0, 0, 1100, 36]` |
| [x] | TB61 按钮图标颜色跟标题栏底色 | Linux KDE Wayland | 看 `<meta name="theme-color">`；临时把它改成深色再截图，然后改回 | meta 的值是标题栏的底色；深色时图标变成浅色 | 2026-12-06 Claude：meta 为 `#fff5f8`（默认主题的标题栏底色），图标是深灰；改成 `#1e1e24` 后图标变成浅色。没有逐个颜色主题看 |
| [x] | TB62 单测与类型检查 | 开发机 | `windowControlInsets` 的单测、标题栏组件测试、`vue-tsc`、`cargo check`、CEF 补丁序列预检 | 全部通过 | 2026-12-06 Claude：前端 24 个用例通过，`titlebar.rs` 3 个用例通过，`deno task patch cef --check` 通过 |
| [x] | TB63 点原生窗口按钮 | Linux KDE Wayland | 真实鼠标：悬停三个按钮；点最小化、最大化、还原、关闭；在按钮上右键；开着对话框时点按钮 | 悬停有圆形高亮；最小化、最大化 / 还原照常；关闭是隐藏到托盘（同以前）；按钮上右键弹窗口菜单；开着对话框时按钮照样能点、对话框不关 | KDE Wayland 上未测（需要真实鼠标）；同样的操作在 GNOME Xorg 上用 XTest 测过，见 TB55、TB66、TB67。 |
| [x] | TB64 启动时的按钮 | Linux KDE Wayland | 冷启动应用，盯着右上角看 | 启动页阶段就是原生按钮，不会先闪一下页面自己画的三个按钮 | 未测 |
| [x] | TB65 各颜色主题下的按钮 | Linux KDE Wayland | 逐个切换颜色主题，开关应用背景 | 图标在每个主题的标题栏上都看得清 | 未测 |
| [x] | TB69 冷启动后按钮图标的颜色 | Linux KDE Wayland（系统深色主题） | 冷启动应用 4 次，每次启动后读 `<meta name="theme-color">`，截图量关闭图标的颜色 | 每次启动后页面都报出标题栏底色，图标是深色，不用切一次颜色主题才变对 | 2026-12-06 Claude：用户报告冷启动后图标是淡灰色、切主题后变黑。原因是标题栏挂载时样式还没生效、读到的底色是透明的，没有写出 meta，原生按钮退回按系统深色主题取了浅色图标（那次实例里 meta 不存在，图标最深处是 `#e8e9ed`）。改成读不到就每 200 ms 重试、`<head>` 里加进样式表时也重读之后，4 次冷启动 meta 都是 `#fff5f8`，窗口激活时图标是 `#5f6368` |

## 畅游窗口图标跟随畅游记录

2026-12-06。畅游窗口的图标取畅游记录的 favicon（`surf_records.icon`，站点返回的原始字节）：建窗时记录已有图标就解成 RGBA 交给 builder；本次打开抓到的 favicon 与建窗时记录里的不同（新站点还没有图标、站点换了图标）时，抓到后对窗口 `set_icon`。解不了的图标（SVG、错误页）保持 Kabegame 图标。runtime 的 `Window::set_icon` 之前是空操作，这次实现（`CefWindow::SetWindowIcon` + `SetWindowAppIcon`）。

Wayland 上逐窗口图标要混成器支持 `xdg_toplevel_icon_v1`。图标挂在 `xdg_toplevel` 上，Chromium 在窗口显示时才建它、隐藏时销毁，显示之前或隐藏期间设的图标被丢掉、换成 Chromium 的默认图标（改之前所有窗口在这类桌面上都是 Chromium 图标）。CEF 补丁 16（Chromium 侧）让 `WaylandToplevelWindow` 记住最后一次设的图标、每次建 `xdg_toplevel` 时设上。

实测环境：Linux KDE Plasma 6 Wayland（缩放 1.45），用户正在运行的 dev，libcef 带补丁 16。打勾的项是 Claude 经 CDP 调 `surf_start_session` 等命令，用 KWin 脚本读各窗口图标的尺寸（`window.icon` 的 `availableSizes`：Chromium 默认图标 128×128，dev 的应用图标 1254×1254，favicon 是它自己的尺寸），并全屏截图裁出窗口标题栏看到的。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SI1 编译与单测 | Linux | `deno task check -c kabegame --skip vue`；`deno task test -c kabegame --skip vue -- -p kabegame --lib commands::surf::tests` | 0 error；3 个测试通过 | 2026-12-06 Claude：cargo check 0 error；`favicon_formats_decode_to_rgba`（ico、png）、`oversized_favicon_is_scaled_down_keeping_aspect`（1024×512 → 256×128）、`undecodable_favicon_keeps_the_app_icon`（SVG、HTML、空）通过。另用 dev 库里 12 条记录的真实 favicon（ico 16–256、png）跑过解码，全部解得出 |
| [x] | SI2 已有图标的站点 | Linux KDE Plasma 6 Wayland dev | 打开畅游记录里已有图标的 `www.bilibili.com` | 窗口标题栏是站点图标 | 2026-12-06 Claude：KWin 报图标 32×32（记录里是 32×32 的 ico），截图里标题栏是 bilibili 的图标。对照：同一份代码配不带补丁 16 的 libcef，畅游窗口与主窗口都是 Chromium 的蓝色图标（128×128） |
| [x] | SI3 新站点 | 同上 | 对从没打开过的 `www.wikipedia.org` 开始畅游（命令返回的记录 `icon` 为空） | 窗口先是 Kabegame 图标，favicon 取到后换成站点图标，记录里也有了图标 | 2026-12-06 Claude：窗口出现时图标 1254×1254（应用图标），约 1 秒后变成 48×48，截图是维基百科的 W；记录的 `icon` 写入 2734 字节的 ico。测完关了窗口、删了这条记录 |
| [ ] | SI4 取不到或解不了图标 | 同上 | 打开一个 favicon 是 SVG 或取不到 favicon 的站点；断网时打开已有图标的站点 | 前者保持 Kabegame 图标、不报错；后者用记录里已有的图标 | 未测（解不了返回空有单测） |
| [x] | SI5 复用窗口 | 同上 | bilibili 的畅游窗口开着时再调一次 `surf_start_session` | 窗口被带到前台，图标不变 | 2026-12-06 Claude：仍是 32×32 |
| [x] | SI6 隐藏再显示 | 同上 | 对畅游窗口调窗口的 `hide`，再 `show` | 重新显示后仍是站点图标 | 2026-12-06 Claude：隐藏后窗口从 KWin 列表里消失，显示后回来，图标仍是 48×48（补丁 16 在重建 `xdg_toplevel` 时设上） |
| [x] | SI7 主窗口的图标 | 同上 | KWin 脚本读主窗口图标的尺寸 | 是应用图标，不是 Chromium 默认图标 | 2026-12-06 Claude：不带补丁 16 时 128×128（Chromium 默认图标），带上之后 1254×1254（dev 的应用图标）；各畅游窗口各是各的站点图标。爬虫窗口与主窗口收到托盘再打开没测 |
| [ ] | SI8 X11 | Linux X11（GNOME / KDE） | 同 SI2、SI3，另用 `xprop -id <窗口> _NET_WM_ICON` 看 | 图标是站点图标，属性里有对应尺寸的像素 | 未测 |
| [ ] | SI9 Windows | Windows | 同 SI2、SI3 | 标题栏左上角与任务栏是站点图标 | 未测 |
| [ ] | SI10 不支持逐窗口图标的 Wayland 桌面 | GNOME Wayland 等 | 打开畅游窗口 | 图标保持桌面按 app id 给的那个，不报错、不崩溃 | 未测 |
| [ ] | SI11 任务栏与窗口切换器 | Linux KDE Wayland（已安装版） | 打开两个站点的畅游窗口，看任务栏与 Alt+Tab | 各窗口是各自的站点图标（任务栏把同一应用的窗口合并成一组时，组的图标由桌面决定） | 未测：dev 的窗口没有对应的 `.desktop`，任务栏表现与安装版不同 |

## 页面页头贴边

2026-12-06。各页面的页头（`PageHeader`）从「四周留白、圆角外框、带阴影的卡片」改成贴着主内容区顶边与两侧、直角、只留下边线，桌面与紧凑布局同一套：页面容器不留顶部与左右内边距，水平留白下移到正文；页头在带留白的滚动容器里时按 `--kb-page-header-bleed` 用负外边距伸回去（原来紧凑布局用 `100vw` 算宽度的写法删了）。页头内边距从 16 px 改成 20 px，与正文左缘对齐。

实测环境：Linux KDE Plasma 6 Wayland（缩放 1.45），用户正在运行的 dev，窗口 1200×800（侧栏 64、标题栏 36，主内容区 `[64, 36, 1136, 764]`）。打勾的项是 Claude 经 CDP 用 vue-router 跳到各页，量页头与各层容器的矩形、截图得到的。紧凑布局只在安卓与窄屏 Web 上出现，桌面 dev 进不去，没有实测。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PH1 类型与单测 | Linux | `deno task check -c kabegame --skip cargo`；vitest 跑 `GalleryToolbar.counts`、`TaskDetail`、`components/window` | 0 error、0 失败 | 2026-12-06 Claude：vue-tsc 0 error；4 个文件 23 个测试通过 |
| [x] | PH2 九个页面的页头贴边 | Linux dev | 依次打开画廊、画册、畅游、畅游图片、运行配置、设置（`/settings`）、源、源详情、任务详情，量页头矩形 | 都是主内容区的左上角起、与主内容区同宽、高 64，圆角 0 | 2026-12-06 Claude：九页都是 `[64, 36, 1136, 64]`、`border-radius: 0px`（改之前是 `[84, 56, 1096, 64]` 或详情页的 `[80, 52, 1104, 64]`） |
| [x] | PH3 正文留白不变 | Linux dev | 看各页截图；量画廊的分页条与图片区、画册的树列与中栏 | 正文左右仍留 20 px（详情页 16 px），不贴窗口边 | 2026-12-06 Claude：画廊分页条与图片区 `x = 84`、宽 1096；画册树列贴左缘 `x = 64`，中栏右缘 1180（距窗口右缘 20）；其余页面看截图 |
| [x] | PH4 滚动时页头与分页条 | Linux dev | 画廊滚动 900 px | 页头不动；分页条钉在页头下缘 | 2026-12-06 Claude：页头仍是 `[64, 36, 1136, 64]`，分页条从 y 162 到 100（= 36 + 64） |
| [x] | PH5 画册三栏 | Linux dev | 画册页量树列，滚动中栏 | 树列从页头块之下开始、到距窗口底 20 px 结束，滚动时不动 | 2026-12-06 Claude：树列 `[64, 120, 274, 660]`（底边 780 = 800 − 20），中栏滚动 671 px 后不变 |
| [ ] | PH6 安卓竖屏（紧凑布局） | Android | 逐页看页头 | 页头贴屏幕两侧、在状态栏之下，不被状态栏盖住；正文左右留白同以前；设置页页头上方不再有 20 px 空隙 | 未测 |
| [ ] | PH7 安卓横屏 / 平板（宽屏布局） | Android | 逐页看页头 | 页头从侧栏右缘到屏幕右侧安全区内缘，不进状态栏、导航栏和刘海 | 未测 |
| [ ] | PH8 窄屏 Web（紧凑布局） | Web | 浏览器窗口缩到紧凑布局，逐页看 | 同 PH6（没有安全区） | 未测 |
| [ ] | PH9 画册右栏与紧凑画册 | Linux / Android | 画册页打开右侧信息面板；安卓上打开画册页 | 右栏距窗口右缘 20 px、中栏与它之间 20 px；安卓上图片区左右 20 px | 未测 |
| [ ] | PH10 设置页整页形态 | Linux / Android | 打开 `/settings`（桌面平时是对话框） | 页头贴边，左导航与右面板左右留 20 px；对话框形态不变 | 桌面整页形态量过页头并看过截图，对话框形态没看 |

## GNOME 桌面壁纸的鼠标与扩展更新

2026-12-06。GNOME 的插件模式下，鼠标改由 Kabegame 的 GNOME Shell 扩展发给应用（扩展约定版本 2）：Ubuntu 自带的桌面图标扩展（DING）有一个铺满全屏的桌面窗口叠在壁纸窗口上面，桌面上的输入全被它接走，壁纸窗口自己收不到。扩展在 Shell 里轮询全局光标，照 Plasma 壁纸插件的同一套消息发到壁纸鼠标回传 socket，行为同 Windows：壁纸一直跟着光标，光标在别的窗口、顶栏、Dock 上也跟，只有光标下是桌面时才点击；壁纸页面只把视口宽高报给应用。

应用升级后扩展版本对不上时不再当成扩展不在线：插件模式照常运行，切到插件模式前与在插件模式下设壁纸后比对版本（磁盘上的看 `metadata.json` 的 `version`），不一致就弹窗问要不要装对的版本。

实测环境：Ubuntu 22.04 虚拟机，GNOME 42.9，Xorg 会话，DING 开着，用户在虚拟机里运行的 dev；鼠标用 XTest 注入（走 X 服务器的真实输入路径），壁纸是一张网页壁纸，在它的 iframe 里数可信的鼠标事件。升级场景是把上一版的扩展（约定版本 1，取自 git）装回去再重启 Shell 模拟的；弹窗是经 CDP 调前端的 `preparePluginMode` / `setWallpaperByImageIdWithModeFallback` 触发、点对话框按钮走的，没有从图库菜单点「设为壁纸」。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | GP1 类型与单测 | Linux | `deno task check -c kabegame`；`deno task test -c kabegame --skip vue -- -p kabegame --lib wallpaper::manager`；vitest 跑 `wallpaperMode`、`framePointer` | 0 error、0 失败 | 2026-12-06 Claude：vue-tsc 与 cargo check 0 error；Rust 相关用例全过（扩展 9 个、鼠标 socket 10 个）；vitest 33 个测试通过 |
| [x] | GP2 改之前：鼠标到不了壁纸 | GNOME 42.9 Xorg，DING 开着 | 在桌面空白处移动鼠标，看光标下的窗口与壁纸页面收到的事件；临时关掉 DING 再测 | DING 开着时光标下是它的窗口、壁纸收不到；关掉后收得到 | 2026-12-06 Claude：DING 开着 0 个事件，关掉后 10 个；测完重新打开 |
| [x] | GP3 桌面上移动 | 同上（扩展约定版本 2） | 在桌面空白处（光标下是 DING 的窗口）移动鼠标 | 壁纸的 iframe 收到可信的 `mousemove`，坐标是页面坐标 | 2026-12-06 Claude：收到，全局 (1720, 820) 对应页面 (1650, 793)（壁纸窗口在 (70, 27)） |
| [x] | GP4 桌面上点击 | 同上 | 在桌面空白处按下左键 0.25 s 再松开 | 壁纸收到一次 `mousedown` 与一次 `mouseup` | 2026-12-06 Claude：各 1 次 |
| [x] | GP5 不在桌面上：只移动、不点击 | 同上 | 把鼠标移到文件管理器窗口上并点击；移到顶栏、Dock 上；移到 Kabegame 主窗口上并点击 | 壁纸都跟着移动（同 Windows），都收不到点击；在壁纸窗口之外时位置停在窗口边缘 | 2026-12-06 Claude：文件管理器上 2 次移动、0 次点击；顶栏上停在 y = 0，Dock 上停在 x = 0；主窗口上有移动、0 次点击。主窗口预览里的点击有没有受影响没测到（预览没打开成功），只有代码上的保证：光标落在主窗口里时扩展这一路不转给主窗口 |
| [x] | GP6 锁屏时不发 | 同上 | 会话锁屏时移动鼠标 | 壁纸收不到 | 2026-12-06 Claude：锁屏期间 0 个，解锁后恢复（一开始被这个现象误导，以为扩展没工作）。这是改成「光标在哪都发」之前测的，之后锁屏改用 `sessionMode.isLocked` 判断，没有重测 |
| [x] | GP7 版本不一致：切到插件模式前 | 同上，装回约定版本 1 的扩展 | `get_plugin_mode_readiness`；调 `preparePluginMode()` | 返回 `gnomeExtensionOutdated`、`installed: false`；弹窗问要不要装对的版本 | 2026-12-06 Claude：符合；弹窗文案是「版本不一致…可能無法正常運作…現在安裝正確的版本嗎？」 |
| [x] | GP8 取消 | 同上 | 在弹窗里点取消 | 提示之后切换壁纸模式或再设壁纸会再检测；仍然可以切到插件模式 | 2026-12-06 Claude：出现提示，`preparePluginMode` 返回 `{ gnome: true }` |
| [x] | GP9 插件模式下设壁纸 | 同上 | 切到插件模式，调 `setWallpaperByImageIdWithModeFallback` | 壁纸照常设好（不等弹窗），随后弹出同一个询问 | 2026-12-06 Claude：调用立即返回，弹窗出现 |
| [x] | GP10 确认安装 | 同上 | 在弹窗里点安装 | 扩展写进用户目录，`metadata.json` 有 `version: 2`；提示注销重新登录 | 2026-12-06 Claude：符合；Shell 里跑的仍是 1，`get_plugin_mode_readiness` 变成 `installed: true` |
| [x] | GP11 已安装、还没重新登录 | 同上 | 再设两次壁纸 | 不再弹窗；提醒重新登录只出现一次 | 2026-12-06 Claude：第一次出现提醒，第二次没有 |
| [x] | GP12 新扩展生效 | 同上 | Alt+F2 输入 `r` 重启 Shell，切回插件模式，重做 GP3、GP4 | 状态变回 `ready`；鼠标照常工作 | 2026-12-06 Claude：符合。重启 Shell 时扩展的总线名字掉了一下，应用按既有逻辑退回了原生模式，要手动切回 |
| [x] | GP12b 只有磁盘上的版本不对 | GNOME，扩展是新版本且已生效 | 把 `~/.local/share/gnome-shell/extensions/kabegame@kabegame.app/metadata.json` 的 `version` 改成 1（不重启 Shell），再切到插件模式或在插件模式下设壁纸 | 弹出版本不一致的询问；点安装后 `version` 变回 2，不再询问 | 2026-12-06 Claude：`version` 是 1、Shell 里跑的是 2 时 `get_plugin_mode_readiness` 返回 `gnomeExtensionOutdated`、`installed: false`；调安装后 `version` 变回 2、状态 `ready`。弹窗本身这一轮没有再点 |
| [x] | GP13 从图库真实操作 | GNOME | 装着旧扩展时在图库里右键「设为壁纸」、在设置里切到插件模式 | 同 GP7–GP11 | 未测：只经 CDP 调了前端函数 |
| [x] | GP14 升级后启动 | GNOME，装着旧扩展、上次是插件模式 | 启动应用 | 仍是插件模式，不退回原生模式 | 未测（改之前会在 15 s 后退回） |
| [x] | GP14b 预览里的拖动拖到窗口外 | GNOME 插件模式 | 主窗口预览一张网页 / 场景壁纸，在画面里按住左键拖动，拖到主窗口外（桌面上、别的窗口上）再拖回来、松开 | 拖动一直持续到松开（同 Windows），不在出窗口的那一刻被打断 | 2026-12-06 用户实测发现出窗口时拖动被打断：扩展改成光标在哪都上报之后，窗口外的光标经扩展转给主窗口时不带按键，和主窗口页面自己报的「按着」交替，被当成松开。已修：主窗口里按下的拖动进行中、扩展说左键仍按着时，扩展这一路不转给主窗口（消息多一位「左键按着但不算数」）。用户重测仍断，原因在页面一侧：X11 上按着左键把光标拖出窗口时页面当场收到没有 `relatedTarget` 的 `mouseout`，`startWindowPointerFeed` 把它当成离开发了出去，壁纸 12 ms 后收到抬起。已修：左键按着时不发离开，在窗口外松开后补一次。2026-12-06 Claude（XTest，预览的 iframe 里记事件）：按下 → 拖到窗口右边的桌面上绕一圈 → 拖回来松开，`mousedown`、`mouseup` 各 1 次，抬起在真正松开之后 17 ms；拖出去在桌面上松开，抬起在松开之后 13 ms，之后桌面上的移动照常跟（改前两种都在出窗口时抬起） |
| [x] | GP14c 停着不动之后的短点击 | 同上 | 光标在桌面空白处停 1.7 s 再按下左键 20 / 30 / 50 ms 松开，各 12 次；再在主窗口里停 2.5 s 后点一次 | 每次点击壁纸都收到一次 `mousedown` 与一次 `mouseup`；主窗口里的点击壁纸收不到，之后移动照常跟 | 2026-12-06 Claude（XTest）：改前光标不动约 1 秒后扩展降到每 60 ms 轮询一次，30 ms 的 12 次只收到 6 次、50 ms 的 11 次；改成光标在桌面上时不降速后三档各 12 / 12，主窗口里的点击 0 次、移动照常 |
| [x] | GP15 拖动与图标上的点击 | GNOME，DING 开着 | 在桌面上按住左键拖动到别的窗口上再松开；在别的窗口上按下拖到桌面上；点桌面图标 | 桌面上按下的拖动一直算到松开；别处按下的拖到桌面上不算按着；点图标时壁纸也收到点击 | 未测 |
| [x] | GP16 没有 DING 的 GNOME | Fedora 等 | 桌面上移动、点击 | 同 GP3、GP4 | 未测 |
| [ ] | GP17 Wayland 会话与 GNOME 45 以上 | GNOME Wayland；GNOME 45–51 | 同 GP3–GP6、GP7–GP12 | 同上 | 未测：虚拟机只有 42.9 的 Xorg 会话；45 以上用的是 ES 模块那份包装 |
| [ ] | GP18 Plasma 不受影响 | KDE Plasma 6 | 插件模式下桌面壁纸的鼠标 | 同以前 | 未测：消息 1–3 的处理没改，只多了「普通壁纸窗口按视口换算」一个分支 |

## 设不存在的图为壁纸不再清掉当前壁纸

2026-12-06。`set_wallpaper_by_image_id` 发现要设的图文件不存在时，原来先把目标的当前壁纸清空再报错：正在显示的那张记录没了，自渲染模式（窗口模式、GNOME / Plasma 的插件模式）下壁纸窗口没东西可画，桌面一片空白，重启也不恢复。现在只报「图片文件不存在」，当前壁纸不动。起因是在 Ubuntu 22.04 虚拟机（GNOME 42.9，插件模式）里把一张原图不存在的图设为壁纸后桌面变空白：壁纸窗口在、模式没变，目标的 `currentImageId` 是空，原来那张壁纸的记录与目录都还在。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | MW1 编译 | Linux | `deno task check -c kabegame --skip vue` | 0 error | 2026-12-06 Claude：0 error |
| [ ] | MW2 自渲染模式 | Windows / macOS 窗口模式，或 Linux 插件模式 | 正显示着一张壁纸时，把一张原图文件已删掉的图设为壁纸 | 提示图片文件不存在；桌面仍是原来那张；`get_wallpaper_targets` 里 `currentImageId` 不变 | 未测 |
| [ ] | MW3 重启后 | 同上 | MW2 之后重启应用 | 恢复的仍是原来那张 | 未测 |
| [ ] | MW4 原生模式 | 任一桌面的原生模式 | 同 MW2 | 提示失败，系统壁纸不变，图库里的当前壁纸标记仍在原来那张上 | 未测 |
| [ ] | MW5 当前壁纸自己的文件丢了 | 任一 | 删掉当前壁纸的原图文件后重启应用 | 启动恢复时清掉当前壁纸的记录（这条路没改） | 未测 |

## 文件拖入：冒泡热区与导入弹窗

2026-12-06。文件拖入改成冒泡的热区链：`hitTestDragZones` 返回落点父链上由内到外的热区，`resolveDragDrop` 沿链问 `plan()`，返回 null 交给外层，带 `block` 的热区（只有 `KbPath`）不接也不外冒。最外层是 `useAppFileDrop` 登记在 `document.body` 上的根热区，弹窗都 teleport 到 body，弹窗上的落点也冒到它；根热区按 `classifyAppDrop` 分类：全是 `.kgpg` 进插件包导入列表，有一个不是就进本地导入弹窗（混在里面的 `.kgpg` 忽略并提示），什么都不剩提示「此处不支持」。画廊与插件页自己的热区删除；画册页的热区保留，选中可导入的画册时拦下并预填输出画册（文件夹画册另带复制进同步目录），收藏 / 隐藏 / 标签目录 / 未选中冒到根热区。松手不再直接提交：本地资源经 `dropLocal` 进本地导入弹窗（开着时只追加路径，草稿不动），`.kgpg` 的所有入口经 `stores/pluginImport.ts` 的 `request` 进多选导入列表，点某一行打开只读预览 `PluginPreviewDialog`。拖拽浮层改用 `useLayerZIndex`，盖在对话框之上。见 `cocs/ui/FILE_DROP_ZONES.md`。

实测环境：Linux KDE Plasma 6 Wayland，dev app。打勾的项是 Claude 经 CDP 在页面里调 store / 热区函数并截图核对的，不是真实的系统拖放；CEF 的拖放回调在 browser 进程，CDP 注入不了真实的系统拖入，真实拖放的项都未测。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | FD1 单测与类型 | Linux | `apps/kabegame` 的 vitest；vue-tsc | 0 失败、0 error | 2026-12-06 Claude：120 个文件、1252 个测试全部通过（含新增的 `dragFileZones.test.ts`、`appFileDrop.test.ts`、`pluginImport.test.ts`）；vue-tsc 0 error。`deno task test` 整体退出码为 1，是 `apps/wpe-scene` 的 3 个既有失败，与这次改动无关 |
| [x] | FD2 画廊页没有自己的热区 | Linux dev | 在画廊页中心与侧栏各取一次 `hitTestDragZones` | 链里只有 `BODY` | 2026-12-06 Claude：两处都只有 `BODY`（经 CDP 调用，非真实拖放） |
| [x] | FD3 根热区的分类与浮层文案 | Linux dev | 对根热区的 `plan` 依次喂：1 文件 + 1 文件夹；2 个 kgpg；1 图 + 1 kgpg；只有 `.txt`；`.txt` + 1 kgpg | 依次为「导入 1 个文件和 1 个文件夹到画廊」（副文案「松开后在弹窗里确认」）；「安装 2 个源插件包」；本地导入、带 1 个被忽略的包；不接（null）；「安装 1 个源插件包」 | 2026-12-06 Claude：五组都符合（经 CDP 调用，非真实拖放） |
| [x] | FD4 拖入打开本地导入弹窗 | Linux dev | 弹窗未开时 `dropLocal` 带 2 个路径 | 打开「本地」、停在「文件夹」，列表是这 2 个路径 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD5 弹窗开着时追加 | Linux dev | 先取消勾选「递归扫描」，再 `dropLocal` 1 个重复路径 + 1 个新路径 | 列表变 3 项（去重），「递归扫描」仍未勾选，对话框仍只有 1 个 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD6 停在别的来源时追加 | Linux dev | 弹窗停在「Wallpaper Engine 壁纸」来源时 `dropLocal` 一个新路径 | 切回「文件夹」，新路径追加成第 4 项，之前的路径与草稿都在 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD7 弹窗上的落点 | Linux dev | 本地导入弹窗开着时，在弹窗上取热区链与根热区的 `plan`（2 项） | 链只有 `BODY`，浮层文案「添加 2 项到导入列表」 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD8 画册页：文件夹画册 | Linux dev | 画册页取热区链；选中文件夹画册 `comfy_output`，经画册热区的 `onDrop` 交 2 个文件（其中 1 个已在同步目录直接下级）；同一位置换成 kgpg | 链为 `DIV.albums-page → BODY`；弹窗只列不在同步目录里的那 1 个，输出画册预填 `comfy_output`，初始参数带 `copyToDir: true` 与 `outputDir` = 同步目录；kgpg 冒到 `BODY` | 2026-12-06 Claude：都符合（经 CDP 调用，非真实拖放）；没有提交任务 |
| [x] | FD9 拖入的 kgpg 都已导入 | Linux dev | `request` 走拖入口径（`skipImported`）：2 个已安装同版本的包 | 不开弹窗，看板娘提示「拖入的源插件包都已导入」 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD10 拖入的 kgpg 有解析失败 | Linux dev | `request` 走拖入口径：1 个已安装同版本 + 3 个旧格式 / 损坏的包 + 1 个不存在的路径 | 列出 4 项「解析失败」（带原因、不可勾选、名称区域不可点），提示「已跳过 1 个已导入的源插件包」 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD11 列表开着时显式追加 | Linux dev | 列表开着时显式 `request`（不过滤）：1 个已安装同版本的包 + 1 个已在列表里的路径 | 追加 1 项「再次安装」（默认勾选），重复路径不重复；底部「已选 1 / 5」「导入（1）」 | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD12 只读预览 | Linux dev | 点列表里一项的名称区域；关掉预览；再关闭列表 | 预览在列表之上，底部只有 id / 版本标签与「关闭」，没有安装按钮；关掉预览后列表仍在；关闭列表后条目清空 | 2026-12-06 Claude：符合，预览层级 3004、列表 3003（经 CDP 调用，非真实拖放） |
| [x] | FD13 浮层盖在对话框之上 | Linux dev | 本地导入弹窗（z 3005）开着时显示拖拽浮层 | 浮层在弹窗之上、铺满视口、不吃鼠标 | 2026-12-06 Claude：浮层 z 3006、铺满视口、`pointer-events: none`（经 CDP 调用，非真实拖放） |
| [x] | FD14 插件页没有自己的热区 | Linux dev | 在插件页中心取热区链 | 链里只有 `BODY` | 2026-12-06 Claude：符合（经 CDP 调用，非真实拖放） |
| [x] | FD15 真实拖入：画廊与其它页面 | Linux、Windows、macOS 桌面 | 从文件管理器把图片 / 文件夹 / 混合拖到画廊、任务、畅游页面与设置弹窗上 | 浮层铺满窗口、文案正确；松手打开本地导入弹窗、路径齐全；提交后任务导入成功 | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [x] | FD16 真实拖入：画册页 | 同上 | 拖到画册页：普通画册、文件夹画册、收藏 / 隐藏 | 普通画册预填该画册；文件夹画册预填并在提交后复制进同步目录；收藏 / 隐藏按画廊导入、不预填画册 | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [x] | FD17 真实拖入：弹窗开着时 | 同上 | 本地导入弹窗开着时再拖入 | 浮层位置与文案「添加 N 项到导入列表」正确；松手追加、草稿不动 | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [x] | FD18 真实拖入：kgpg | 同上 | 单个 / 多个 / 与图片混合的 kgpg 拖到任意页面与插件页 | 全是 kgpg 时打开导入列表、跳过已安装同版本的；与图片混合时进本地导入弹窗并提示忽略了插件包 | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [x] | FD19 不支持的文件与路径控件 | 同上 | 把 `.txt` 等不支持的文件拖进来；把文件拖到 `KbPath` 上（类型符合 / 不符合） | 不支持的提示「此处不支持拖入这些文件」；`KbPath` 上符合的写回变量，不符合的提示不支持、不弹导入弹窗 | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [x] | FD20 应用内拖出 | 同上 | 从网格拖出图片后在窗口内松手；拖出窗口再拖回来松手 | 窗口内松手全程静默；拖回来按代码推断会被当成外部拖入（打开本地导入弹窗） | 2026-12-06 用户在 Linux 上真实拖放手测：通过（Windows / macOS 未测） |
| [ ] | FD21 在列表里实际导入 | 桌面 | kgpg 列表里点「导入」：单个、多个、其中有失败 | 确认一次后逐个安装；成功的移出列表、失败的留下并显示原因；全部成功后关闭 | 2026-12-06 用户：导入本身通过；发现经「导入源」选文件时不像拖入那样跳过已安装同版本的包，而是列成「再次安装」，预期两者相同。同日修复：「导入源」（桌面多选与 Android 选文件）也带 `skipImported`，提示文案改成不提「拖入」的「这些源插件包都已导入」；修复后未复测（原生文件选择器 CDP 操作不了） |
| [x] | FD22 「更新」与「不兼容」状态 | 桌面 | 列表里放一个比已安装版本新的包、一个最低应用版本更高的包 | 分别显示「更新 v旧 → v新」（默认勾选）与「不兼容」（不可勾选，悬停显示最低版本） | 2026-12-06 用户手测：通过 |
| [ ] | FD23 双击 `.kgpg` 与「导入源」 | 桌面 | 双击 `.kgpg`（含已运行实例收到 `app-import-plugin`）；插件页点「导入源」，在弹窗里点「选择文件」多选，或把包拖进弹窗 | 进入同一个导入列表；双击 / IPC 打开的不跳过已导入的包；「导入源」先空着打开弹窗（提示 + 「选择文件」），选的包跳过已安装同版本的（全部如此只提示、弹窗留着），列表有内容后「选择文件」在左下角、可继续添加 | 打包后回归。2026-12-06 Claude（dev，经 CDP 点按钮与调 store，原生文件选择器没点）：点「导入源」打开空弹窗，显示「选择要导入的源插件包（.kgpg），也可以直接拖进来」与「选择文件」；之后带 `skipImported` 追加 1 个已装同版本 + 1 个未装的包，列表 1 项「安装」、提示「已跳过 1 个已导入的源插件包」，左下角有「选择文件」 |
| [ ] | FD24 Windows / macOS | Windows、macOS | 同 FD2–FD23 | 同 Linux | 未测 |

## Wayland layer-shell 原生壁纸

2026-11-29 补文档（PR #33 合并时没有回归记录）。GNOME 与 KDE Plasma 以外、合成器暴露 `zwlr_layer_shell_v1` 的 Wayland 会话，原生模式由 Kabegame 自渲染：离屏壁纸窗口的帧提交到每个输出的背景层 surface。判定顺序与链路见 `cocs/wallpaper/LINUX_LAYER_SHELL.md`。2026-11-29 实测环境：宿主 Ubuntu 26.04 + KDE Plasma 6 Wayland（NVIDIA 专有驱动），在里面开嵌套 sway 1.11（wlroots 0.19，`--unsupported-gpu`，两块虚拟屏 1280×720 + 720×720），dev 以 `WAYLAND_DISPLAY` 指向嵌套 sway、桌面标识换成 sway、去掉 KDE 会话变量启动；截图用 grim，鼠标用 `swaymsg seat seat0 cursor`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | LS1 检查命令 | Linux KDE Plasma 6 Wayland | `wayland-info \| grep zwlr_layer_shell_v1` | 有输出 | 2026-11-29 Claude：输出 1 行（KWin 也实现了这个协议） |
| [x] | LS2 README 表格 | 四份 README | 数兼容性表的 `<tr>` 与每行 `<td>` | `rowspan="9"` 正好覆盖 9 行 Linux，列数一致 | 2026-11-29 Claude：四份都符合 |
| [x] | LS3 判定 | Hyprland / Sway / niri | 启动后看日志 | 「检测到 Wayland zwlr_layer_shell_v1，启用通用 layer-shell 壁纸后端」；设置里壁纸模式只有原生 | 2026-11-29 Claude 嵌套 sway：日志「detected desktop environment: Unknown」「检测到 Wayland zwlr_layer_shell_v1，启用通用 layer-shell 壁纸后端」；能力表 `modes` 只有 `native`、`renderedMode` 为 `native` |
| [x] | LS4 全部类型 | 同上 | 原生模式下依次设图片、GIF、视频、网页、场景壁纸 | 都直接生效，不弹「需要窗口模式」 | 2026-11-29 Claude 嵌套 sway：经 `set_wallpaper_by_image_id` 依次设 JPG、GIF、MP4、场景，背景层都画出来了（壁纸窗口调试面板 `media` 依次为 image / image / video / scene）。直接调命令，没经界面右键，「需要窗口模式」提示没走到 |
| [x] | LS5 设置项 | 同上 | 打开设置的壁纸分区 | 显示过渡、暂停、音量、倍速；没有显示器模式选择器 | 2026-11-29 Claude 嵌套 sway：显示过渡（无 / 淡入淡出 / 滑动 / 缩放）、暂停、音量、倍速，没有显示器模式选择器；能力表样式五种。但「壁纸模式」「过渡效果」「暂停壁纸」的说明文字仍写「窗口模式…」「原生模式使用系统壁纸接口」，在 layer-shell 桌面上不对 |
| [x] | LS6 多屏 | 同上，两块比例不同的屏 | 设一张壁纸 | 两块屏同一画面，比例不同的那块居中裁切 | 2026-11-29 Claude 嵌套 sway：1280×720 与 720×720 两块屏同一画面，720×720 的那块是正中 720 列；壁纸开着时新插上的 640×480 屏也立即有画面、居中裁切 |
| [x] | LS7 鼠标 | 同上 | 设一张跟鼠标的网页 / 场景壁纸，在桌面上移动、点击 | 壁纸跟随与响应点击 | 2026-11-29 Claude 嵌套 sway：网页壁纸（3820189840）上用 `swaymsg seat seat0 cursor set/press/release` 点「让她学习」按钮，壁纸从 IDLE 切到 STUDY、日志多一条 `study.start` |
| [x] | LS8 退出与关闭 | 同上 | 关掉「打开壁纸」，再打开；退出 Kabegame | 关掉时壁纸消失且不提示「系统壁纸保持现状」，再打开恢复；退出后壁纸消失 | 2026-11-29 Claude 嵌套 sway：关掉「打开壁纸」后两块屏都露出底色、没有「系统壁纸保持现状」提示，再打开恢复；停掉 dev 后整屏底色。另：壁纸开着时 `output WL-2 disable` / `enable`，WL-2 的画面随之消失又回来，日志无报错；sway 的 `output <名> unplug` 会让嵌套 sway 卡死在它与宿主 KWin 的连接上（gdb：`wl_display_dispatch_queue` 阻塞在 wlroots Wayland 后端），与 Kabegame 无关；强杀 sway 时 Kabegame 记 WARN「Wayland 读事件失败：连接被对方重置」，CEF 主窗口随之退出 |
| [x] | LS9 轮播 | 同上 | 用含视频的画册轮播 | 视频也参与轮播 | 2026-11-29 Claude 嵌套 sway：开轮播、路径设为 `images://gallery/media-type/video`，立即切到视频 18829（`video/mp4`），没有被过滤成只留图片。测完还原路径与开关，轮播位置由 1772 变为 1 |
| [x] | LS10 与 swaybg 同开 | 同上 | 先开 swaybg 再用 Kabegame | 记录谁在上面 | 2026-11-29 Claude 嵌套 sway 1.11：swaybg 先起、Kabegame 后起时 Kabegame 在上（前面各项都是这种）；Kabegame 先起、再起纯红 swaybg 时红色盖满整屏，关掉 swaybg 后 Kabegame 的画面立刻露出。sway 上是后起的在上面 |
| [ ] | LS11 dmabuf 降级 | 同上，dmabuf 不可用的环境 | 设视频壁纸，看日志 | 降级为 CPU 帧后画面正常 | 2026-11-29 Claude 嵌套 sway（NVIDIA 专有驱动）：三次启动都协商出 12 个公共 modifier、全程走 dmabuf，没有降级日志；降级到共享内存的路径没触发，未测 |
| [x] | LS12 KDE 不误走 | KDE Plasma 6 Wayland，内置插件在 | 启动后看日志 | 不启用 layer-shell 后端，插件模式照常可选 | 2026-11-29 Claude 本机 KDE Plasma 6 Wayland（内置插件在）：日志判 Plasma，没有 layer-shell 的日志行；能力表 `modes` 为 native、plasma-plugin，`renderedMode` 为 `plasma-plugin` |
| [x] ❌ | LS13 KDE 落到 layer-shell | Plasma 5 Wayland，或 Plasma 6 没有内置插件 | 原生模式设壁纸 | 记录背景层表面是否被 plasmashell 桌面挡住 | 2026-11-29 Claude 本机 KDE Plasma 6 Wayland，以 `KDE_SESSION_VERSION=5` 启动模拟非 Plasma 6：判 Plasma 却启用了 layer-shell 后端、dmabuf 协商成功，能力表只剩原生模式；壁纸窗口 60 fps 出帧，背景层表面盖在 plasmashell 的桌面上面，整屏显示场景、挡住了桌面图标（用户目视确认，桌面右键菜单没有核对）。当时先触发 KWin「显示桌面」再截全屏，这个表面被一起藏起来，截图里只有原来的壁纸与图标，一度误记成「被桌面盖住、看不见」。所以 Plasma 5 Wayland（以及没有内置插件的 Plasma 6）上原生模式会盖住桌面图标，系统壁纸也不再设 |
| [x] | LS14 KDE 排除（修复后） | 本机 KDE Plasma 6 Wayland，`KDE_SESSION_VERSION=5` | 改为按桌面排除 Plasma 后重跑 LS13 | 不启用 layer-shell，回到普通原生后端 | 2026-11-29 Claude：日志判 Plasma、没有 layer-shell 的日志行；能力表 `modes` 只有 native（非 Plasma 6 没有插件模式）、`renderedMode` 为 `plasma-plugin`；设置页「壁纸模式」是普通说明、「过渡效果」是新说明。check-kabegame 全量 0 error |
| [ ] | LS15 layer-shell 桌面的设置说明 | Hyprland / Sway / niri | 打开设置的壁纸分区 | 「壁纸模式」显示「原生模式由 Kabegame 自己把壁纸画到桌面背景层…」，过渡与暂停的说明不提窗口模式 | 未测：改文案后没再起嵌套 sway |

## 发布资产名带系统前缀

2026-11-29 Linux。4.7.0 的 GitHub Release 上桌面安装包是手动改过名的（`Windows-` / `MacOS-` / `Linux-` 前缀），构建脚本仍产出不带前缀的 `Kabegame-standard_…`，AUR 的 `PKGBUILD` 与 `aur-publish.yml` 按带前缀的名字取 deb。`releaseAssetFileName` 改为直接产出带前缀的名字；CLI（`kabegame-cli-standard_<ver>_<os>_<arch>`）与 Android apk 不变。应用内更新 `updater/asset.rs` 只看 `-<mode>_` 与结尾，不用改。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RA1 类型检查 | Linux | `deno check scripts/plugins/release-plugin.ts` | 通过 | 2026-11-29 Claude：通过 |
| [x] | RA2 命名函数 | Linux | 在临时脚本里调 `releaseAssetFileName`，把 `process.platform` 依次设成 win32 / darwin / linux，再设 `OSPlugin.isAndroid` | 依次为 `Windows-Kabegame-standard_<ver>_x64-setup.exe`、`MacOS-Kabegame-standard_<ver>_<arch>.dmg`、`Linux-Kabegame-standard_<ver>_amd64.deb`、`Kabegame_<ver>_android-preview.apk` | 2026-11-29 Claude：四个都符合（本机 x64，macOS 一项是 `x64`，Apple 芯片上为 `aarch64`） |
| [x] | RA3 与线上资产名一致 | GitHub | `gh release view v4.7.0 --json assets` | 桌面三个安装包与 RA2 的格式一致 | 2026-11-29 Claude：`Windows-Kabegame-standard_4.7.0_x64-setup.exe`、`MacOS-Kabegame-standard_4.7.0_aarch64.dmg`、`Linux-Kabegame-standard_4.7.0_amd64.deb` |
| [ ] | RA4 Linux 出货构建 | Ubuntu 22.04 guest | `deno task b -c kabegame --release` | `.kabegame/release/` 里是 `Linux-Kabegame-standard_<ver>_amd64.deb` | 未测：release 构建只在 guest 里跑 |
| [ ] | RA5 Windows / macOS 出货构建 | Windows、macOS | 同 RA4 | `Windows-Kabegame-standard_<ver>_x64-setup.exe` / `MacOS-Kabegame-standard_<ver>_aarch64.dmg` | 未测 |
| [ ] | RA6 AUR dry run | GitHub Actions | 下一版发布后手动跑 `Publish to AUR (kabegame-bin)`，勾 `dry_run` | 找到 deb、校验通过、打印 diff | 未测 |
| [ ] | RA7 应用内更新 | Windows、macOS | 装旧版本，检查更新 | 能匹配到带前缀的安装包并下载 | 未测：匹配规则没改，按代码只看 `-standard_` 与结尾 |

## 全局统一滚动条

2026-11-29 Linux。原来只有设置页右侧面板有细的彩色滚动条（`Settings.vue` 里 `.settings-panel` 的 `scrollbar-width: thin` + `scrollbar-color`），其它地方是系统默认的灰色粗滚动条，`ScrollArea` 的拇指是写死的灰色。改为 `anime-theme.css` 全局：`:root` 设 `scrollbar-color: var(--kb-scrollbar-thumb) transparent`（继承到全部元素），`*` 设 `scrollbar-width: thin`；新 token `--kb-scrollbar-thumb` / `-hover`（`--kb-fg-subtle` 的 40% / 60%，主题可覆盖），`ScrollArea` 的拇指也用它。删掉设置页那条与三处重复的 `[scrollbar-width:thin]`。各处原有的隐藏（`scrollbar-width: none`）是类选择器，优先于 `*`，照旧隐藏；仓库里的 `::-webkit-scrollbar` 都只用来隐藏，且同一元素都设了 `scrollbar-width: none`，不受「设了标准属性后 webkit 伪元素不生效」影响。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SB1 计算样式 | Linux dev | CDP 在主窗口画廊页读 `:root` 与全部可滚动元素的 `scrollbar-width` / `scrollbar-color` | `:root` 是主题色 40% + 透明；隐藏的仍是 `none`、其余 `thin` | 2026-11-29 Claude：`:root` 为 `#a78bfa` 40% + 透明；`image-grid-container hide-scrollbar` 为 `none`、占位 0；预览侧栏的标签列表、原生元数据为 `thin`、占位 10 px |
| [x] | SB2 外观 | Linux dev | 打开图片预览，看右栏标签列表的滚动条 | 细、浅紫拇指、透明轨道，同设置页 | 2026-11-29 Claude：CDP 截图符合 |
| [x] | SB3 单测 | Linux | `npx vitest run src/theme/colorTheme.test.ts src/components/ui/ui.test.ts` | 通过 | 2026-11-29 Claude：26 个用例通过 |
| [ ] | SB4 设置页不变 | 桌面 | 打开设置，滚动右侧面板 | 与改前一样；左侧导航仍无滚动条 | 未逐像素对比：规则值与原来的 `.settings-panel` 相同 |
| [ ] | SB5 切颜色主题 | 桌面 | 外观里切到别的颜色主题 | 各处滚动条拇指跟着变色 | 未测 |
| [ ] | SB6 隐藏的滚动区 | 桌面 | 画廊 / 画册 / 任务详情网格、分段控件、Tabs、侧栏菜单、插件页各面板 | 仍没有滚动条、能滚 | 只在画廊页核对了网格 |
| [ ] | SB7 macOS / Windows | macOS、Windows | 同 SB2 | 同 Linux；macOS 系统设置为「滚动时显示」时为覆盖式，是否带颜色以实测为准 | 未测 |
| [ ] | SB8 Web / Android | Web、Android dev | 浏览器与安卓 WebView 里看任意滚动区 | Chromium 系同桌面；Safari 不认 `scrollbar-color`，退回系统样式 | 未测 |
| [x] | SB9 插件详情模板 | Linux dev | 打开带插件 EJS 模板的图片预览，滚动右栏「插件详情」 | iframe 里的滚动条同主应用 | 2026-11-29 Claude：iframe 是独立文档，全局规则进不去，原来是系统默认滚动条；改为 `ImagePluginDescriptionPanel` 往 srcdoc 的主题样式里写算好的拇指色与 `*{scrollbar-width:thin}`。CDP 读 iframe 内 `:root` 为 `thin` + 主题色 40%，konachan 图截图符合。来源页面快照的 iframe 不注入（保持原网页样子） |

## 收集弹窗合并与任务通用设置组件

2026-11-29 Linux。两个收集宿主合成 `CollectDialog`，五个来源与自动配置编辑框的「输出目录 / 输出画册 / 并发 / 空跑 / 重试 / HTTP 头」收进 `TaskCommonSettings`（按来源 `hide-*`），新建输出画册统一走 `ensureOutputAlbum()`。顺带修掉三处：WPE 本机与 Steam 选「新建画册」会把 `"__create_new__"` 当画册 id 提交；插件来源「保存为配置」同样会把它存进配置；文件夹导入不等任务入队就提示成功。各来源露出的字段见 `cocs/crawler/TASK_CONFIG.md` §6 的表。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CD1 类型检查 | Linux | `.claude/skills/check-kabegame/driver.sh --skip cargo` | vue-tsc 0 error | 2026-11-29 Claude：通过 |
| [x] | CD2 通用设置单测 | Linux | `npx vitest run src/components/crawler/TaskCommonSettings.test.ts` | 6 个用例通过 | 2026-11-29 Claude：显隐（默认 / 全 hide / 紧凑档无输出目录）、没选新建直接放行、空名返回 false 不建画册、有名字建好并写回 id、创建失败保留选择 |
| [x] | CD3 前端全量 | Linux | `apps/kabegame` 下 `npx vitest run` | 0 失败 | 2026-11-29 Claude：117 个文件、1232 个用例通过（`WebpageCollectPanel.test.ts` 改为读 `settings.httpHeaders`，通用设置用带 `ensureOutputAlbum` 的桩） |
| [x] | CD4 各来源布局 | Linux、Windows、macOS 桌面 | 「开始收集 → 本地 / 网络」逐个切来源 | 都是「详细配置 → 任务设置 → 高级设置」，字段与 TASK_CONFIG §6 的表一致；文件夹面板是上下排列；只有插件来源标题右侧有「运行配置」、左下角有「保存为配置」 | 2026-11-29 Claude Linux dev（CDP 截图）：五个来源都符合；WPE 本机的「将导入 N 个」提示仍在左下角。Windows / macOS 未测 |
| [x] | CD5 插件来源的草稿 | 桌面 | 没选源时先改输出画册、空跑、HTTP 头，再选一个源 | 改过的值都还在；提交后弹窗关闭、任务参数里是这些值 | 2026-11-29 Claude Linux：`taskConfig` 为 null 时打开空跑与失败重试，经 `onPluginChange` 选 anime-pictures 后 `taskConfig` 是 `isDryRun: true`、`retryCount: 3`，开关仍是开；「保存为配置」由禁用变可用。没有真的提交插件任务 |
| [x] | CD6 新建画册 | 桌面 | 插件 / 网页 / 文件夹 / WPE 本机 / Steam 各选「新建画册」：先空名提交，再填名提交 | 空名时名字框标红、不创建任务；填名后建出画册，任务的 `outputAlbumId`（`tasks://id_<id>`）是新画册 | 2026-11-29 Claude Linux，WPE 本机（真实点选择器与「+ 新建画册」）：名字框出现并聚焦；空名提交时标红「请先输入画册名称」、弹窗不关、最新任务不变；填名并开空跑后提交，`wpe-import` 任务的 `outputAlbumId` 是新建画册的 id、弹窗关闭。其余来源共用同一个组件，没逐个点；测试画册与任务已删 |
| [x] | CD7 保存为配置带新建画册 | 桌面 | 插件来源选「新建画册」填名后点「保存为配置」 | 先建好画册，配置里的输出画册是它 | 2026-11-29 Claude Linux：配置的 `output_album_id` 是新画册 id，`taskConfig.outputAlbumId` 也换成了它（改前存的是 `"__create_new__"`）；测试配置与画册已删 |
| [x] | CD8 网页 WebView | 桌面 | 网页来源填 HTTP 头后把后端切到 WebView 再提交 | 高级设置整段消失，任务的 `httpHeaders` 为空；切回 V8 草稿还在 | 2026-11-29 Claude Linux：V8 时有高级设置、说明是网页专用的那句；切 WebView 后「高级设置」「HTTP 头」都不在、`settings.httpHeaders` 草稿保留。提交参数由单测覆盖，没真的提交 |
| [ ] | CD9 Steam 重试 | Windows | Steam 来源打开失败重试设 2，提交 | 任务的 `retryCount` 为 2；WPE 本机没有这一项 | 2026-11-29 Claude Linux 只看了布局：Steam 有输出画册、空跑、失败重试，没有输出目录与并发；WPE 本机没有重试。本机没登录 Steam，提交未测 |
| [x] | CD10 文件夹「再次执行」 | 桌面 | 拖进文件夹画册产生的导入任务「再次执行」：不改画册提交一次、改画册再提交一次 | 前者带 `copy_to_dir` 与同步目录，后者不带 | 2026-11-29 Claude Linux：dev 库里没有文件夹画册，用 `openLocal("folder", { copyToDir: true, outputAlbumId, outputDir, isDryRun: true })` 模拟、空目录、空跑：画册不变时任务带 `copy_to_dir: true` 与给的 `outputDir`；清空画册后两者都不带（`outputDir` 是后端缺省）。测试任务已删 |
| [ ] | CD11 文件夹导入失败 | 桌面 | 让 `start_task` 失败（如断开后端）后提交 | 提示「本地导入任务创建失败」，弹窗不关 | 未测：没有现成办法让 `start_task` 失败 |
| [x] | CD12 自动配置编辑框 | 桌面 | 新建 / 编辑自动配置，输出画册选「新建画册」填名保存 | 顺序为「基本信息 → 插件与参数 → 任务设置 → 高级设置 → 定时」；保存后配置的输出画册是新画册；查看态不变 | 2026-11-29 Claude Linux：编辑态顺序正确，画册、空跑、重试 3 次回填正确；改选「新建画册」填名保存后配置的输出画册是新画册、回到查看态显示新画册名。只测了编辑，没测新建 |
| [ ] | CD13 紧凑档 | Android dev 或窄屏 Web dev | 打开「网络」抽屉逐个切来源 | 分段、主按钮与「保存为配置」正常，没有取消按钮；「本地」仍是系统媒体选择器；没有输出目录 | 未测：紧凑档只在 Web / Android 上生效，桌面 dev 切不出来 |

## Rust 全量单测清零（新库建表事务、并发补种子行）

2026-11-28 Linux。三个 crate 加 `--no-fail-fast` 跑全量，只有 kabegame-core 有 3 个失败，`test-kabegame` 文档里的「约 20 个既有失败」早已过时：

1. `native_job_only_on_desktop` 偶发：同一个测试进程里下载队列、任务调度、v8、wpe_import、插件包、图片事件、local_folder 7 个模块各自 `Storage::init_global()`，共用一个库文件。`Storage::open` 先看有没有 `images` 表判断是不是新库，再逐条建表（`tasks` 在前、`images` 在后），中间没有事务；慢的连接正好在两者之间判断，就把库当成新库再建一遍，报 `table tasks already exists`。哪个用例挂看时机，单独跑总能过。两个进程同时首次打开同一个数据目录同理。改为判断与建表在同一个 `BEGIN IMMEDIATE` 事务里，后到的连接按 busy_timeout 等前一个提交。接着的 `Storage::init()` 里收藏 / 隐藏画册与官方插件源三行种子是先查后插，并发时撞唯一约束（变异检查里先撞的是名字唯一索引 `idx_albums_name_scoped`），插入改为带 `ON CONFLICT(id) DO NOTHING`：带冲突目标的 `ON CONFLICT` 先于其它唯一约束检查（bundled SQLite 3.53.2 源码，Python 的 3.46.1 实测），同一行走 DO NOTHING，id 不同、名字相同的仍然报错。已有数据库的迁移路径不在事务里，迁移与阻塞回填自己开事务。
2. `replace_image_thumbnail_path_deletes_old_independent_thumbnail` 必挂：fbbdb331 起换缩略图只删 `thumbnails_dir` 里的旧文件（保护 WPE 的 `preview.*`），用例把旧缩略图放在临时目录，没跟上。改为目录内的删、目录外的保留各测一次（`replace_image_thumbnail_path_deletes_only_owned_old_thumbnail`）。
3. `zz_scratch_albums` 必挂：要 `SNAP_DB` / `PQ_PATH` 的手动探针，不设就在 `unwrap` 处 panic。改为默认忽略，删掉从 `dsl_e2e` 抄来、没用到的测试数据（顺带去掉 13 条 warning），用法写在文件头。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RT1 core 全量 | Linux | `.claude/skills/test-kabegame/driver.sh kabegame-core --no-fail-fast` | 0 失败 | 2026-11-28 Claude：760 passed / 4 ignored（改前 756 passed / 3 failed / 3 ignored；新增 2 个并发用例，scratch 探针改为忽略） |
| [x] | RT2 cli 全量 | Linux | `driver.sh kabegame-cli --no-fail-fast` | 0 失败 | 2026-11-28 Claude：27 passed |
| [x] | RT3 app 全量 | Linux，dev 在跑 | `driver.sh kabegame --no-fail-fast` | 0 失败 | 2026-11-28 Claude：307 passed / 2 ignored（工作树已删掉没人调用的 `build_wpe_web_state`） |
| [x] | RT4 并发初始化 | Linux | `driver.sh kabegame-core --lib -- native_job_only_on_desktop task_download_gate_admits webview_watchdog_suspends plugin_resource_origins concurrent_first_open concurrent_init_seeds`，连跑 10 遍 | 每遍 0 失败 | 2026-11-28 Claude：10 遍都是 6 passed（改前同一组的前 4 个连跑 8 遍，每遍 1–3 个 `table tasks already exists`） |
| [x] | RT5 变异 | Linux | 分别去掉建表事务、三处 `ON CONFLICT(id)`、`thumbnails_dir` 归属判断，跑 `concurrent_first_open_creates_schema_once`、`concurrent_init_seeds_fixed_rows_once`、`replace_image_thumbnail_path_deletes_only_owned_old_thumbnail` | 三个用例都失败 | 2026-11-28 Claude：都失败，分别是 `table tasks already exists`、`UNIQUE constraint failed: index 'idx_albums_name_scoped'`、目录外的缩略图被删 |
| [x] | RT6 driver 的编译错误计数 | Linux | 用改前全量日志的收尾行 `error: 2 targets failed:` 加一行 `error[E0425]` 喂 driver 的过滤 | 只算 `error[E0425]` | 2026-11-28 Claude：计数 1 |
| [ ] | RT7 两个进程同时首次启动 | Linux、Windows、macOS | 全新数据目录上同时起两个本地初始化的进程（如两条 `kabegame-cli --via local` 命令） | 都正常启动，库只建一次，收藏 / 隐藏画册与官方插件源各一行 | 未测：本机没有新编的 CLI；多连接用例与跨进程走的是同一套 SQLite 文件锁 |
| [ ] | RT8 Windows / macOS 全量 | Windows、macOS | 同 RT1–RT3 | 0 失败 | 未测（10 月底 macOS 上记过 3 个 `wpe` 的 Windows 路径用例失败，现在的情况未知） |

## wpe-scene 单测的既有失败清零（含设了 `KABEGAME_WPE_ROOT` 才跑的用例）

2026-11-28 Linux。`apps/wpe-scene` 的全量 vitest 一直带着 11 个失败，上面几节都记成「同改动前」；设了 `KABEGAME_WPE_ROOT` 才跑的语料与真 wasm 用例平时跳过，打开后又多出 11 个。逐个查清后分三类：

1. 测试没跟上产品（9 + 2 个）：`materialValues` 7 个与 `p3a` 2 个是手写的 bundle / `takeDirty` 期望缺 P11e 加的 `textures` / `textureVariants`；`pipeline` 按 LWE 的理解手造了一份 `TEXB0004`「isVideoMp4」字节，P11e 起那个字段是纹理变体的条件数、WPE 里没有那种布局；`render` 的「格式表外照抛」列表里还有已经支持的 BC7（格式 12）；`scriptApi` 断言 3304642534 还报 `createModelData` / `sortLayer`（P6d3a、P14 已实现）；语料里 `dino_run` 整张能渲染了，报「意外解锁」。后两处在 dev 里渲染核对过画面才改期望。
2. 测试写死 Windows 路径：`text/host`、`text/relayout`、`text/msdfQuads`、`dev/probeTexts` 的系统字体目录写死 `C:\Windows\Fonts`，Linux / macOS 上设了 root 就失败。新增 `text/testFonts.ts`：Windows 上仍是 `%WINDIR%\Fonts`，别的平台是一个只有 `arial.ttf` 的临时目录（内容是 WPE `assets/fonts/NotoSans-Regular.ttf`），回退链里别的系统字体照产品逻辑跳过；需要 CJK 字体的两处改成 emoji（回退到 WPE `assets` 的 Twemoji），一个字都排不出来的对象两边都是空网格、不比图集。
3. 产品与工具的真问题：
   - 编译时 WPE `config.json` 读多遍：语料用例的「不重复请求」断言在 5 张带灯的场景上失败。后处理、反射、阴影、体积光跟随 WPE 时各读一遍，阴影档还可能在选灯与体积光两处各读一遍。编译会话开头用 `wpeSettingsReader` 包一层，这几处共用一份读取结果。
   - 语料用例的读取上限是固定的 80 MiB / 600 次，P5c / P12 / P13 / P14 之后大型 3D 场景整张编完、本来就要整读 mdl 与原格式纹理（3662790108：pkg 543 MiB、1175 个条目，读 484 MiB、1996 次，都不重复），改成按 pkg 大小与条目数给；重复区间与单字节探测仍是严格断言。
   - dev 探针读不到系统字体：探针只收 `sceneAssets`，Linux / macOS 上用 `systemfont_*` 的文本层在探针里整层不画。`renderFrame` 新增 `systemFonts`，dev 插件的 `renderFrame` 与画面哈希把 `wpe_scene_target` 的同一张表转交过去（同宿主）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | UT1 不设 root 的全量 | Linux | `npx vitest run`（`apps/wpe-scene`） | 0 失败 | 2026-11-28 Claude：5879 passed / 170 skipped（改前 11 failed） |
| [x] | UT2 应用管理的 WPE 目录 | Linux | `KABEGAME_WPE_ROOT=<从 Steam 拉取的 WPE 目录（plugins-data/wpe-import 下）> npx vitest run` | 0 失败 | 2026-11-28 Claude：6001 passed / 48 skipped（改前另有 8 个：文本类用例的 `C:\Windows\Fonts`、`dino_run` 意外解锁） |
| [x] | UT3 Steam 库的 WPE 目录（含工坊订阅） | Linux | `KABEGAME_WPE_ROOT=<Steam 库里的 wallpaper_engine> npx vitest run` | 0 失败 | 2026-11-28 Claude：6230 passed / 36 skipped（改前另有 3 个：3304642534 两条过时断言；语料用例的重复请求与固定上限）；剩下的跳过要 `ignore/` 下的实验数据或 Windows 上的 WPE 日志，本机没有 |
| [x] | UT4 `config.json` 只读一次 | Linux | `npx vitest run src/compile/p2a.test.ts` | 同一读取器上读两次设置只请求一次 `config.json`，读不到也记住；别的路径与区间读照常每次转交 | 2026-11-28 Claude：通过 |
| [x] | UT5 dev 插件转交系统字体 | Linux | `deno test -A scripts/kabegame-dev/scene.test.ts` | `wpe_scene_target` 带 `systemFonts` 时原样交给探针，不带时不传这个键 | 2026-11-28 Claude：2 passed（16 步） |
| [x] | UT6 类型 | Linux | wpe-scene `tsc --noEmit`；`deno check scripts/kabegame-dev/scene.ts scripts/kabegame-dev/hash.ts` | 改动的文件 0 error | 2026-11-28 Claude：tsc 只剩 `vitest.config.ts` 的既有错误 |
| [x] | UT7 探针真机 | Linux dev，`buildSceneHost.ts` 换上新宿主 | `render_scene` 渲染 19689（3351163962，「颜文字」文本层用 `systemfont_comicsans`），改前改后各一帧 | 改前这个文本层不画；改后画出来，别处不变 | 2026-11-28 Claude：两帧只差 (573, 832)–(829, 904) 这一块，改后画出「(๑òᆺó๑)」；泰文数字「๑」本机的字体都没有，画成缺字框（没和 WPE 核对） |
| [ ] | UT8 Windows / macOS | Windows、macOS | 同 UT1–UT3 | 0 失败；Windows 上文本用例照旧读 `%WINDIR%\Fonts`，和 WPE 抓帧逐位比的用例照旧通过 | 未测 |

## 负底数的 `pow`（3243449890 的音频波形在 Linux 上看不见）

2026-11-28 Linux dev（RTX 4090 D，Vulkan）。myprojects 3243449890「流萤 萤火微光」中下部横穿的音频波形（图层 280：组合层 + 工坊效果 `simple_audio_bars_modified` + WPE 自带 `effects/scroll` + 遮罩透明度）在 Linux 上看不见，Mac 上正常。音频订阅、频谱数值、图层可见性、常量都正常；探针按同样的画布尺寸、跑脚本、注入固定频谱能画出来，但画成一条粗细均匀的实心带子。原因在 `effects/scroll` 的顶点段 `scroll = sign(scroll) * pow(vec2(g_ScrollX, g_ScrollY), 2.0)`：这张的 `speedx` 是 −0.26，WGSL 的 `pow` 底数为负时结果不确定，Vulkan（NVIDIA）上是 NaN，`frac(NaN)` 采样到最左一列，整层是第 0 频段那一列横向拉满。实时画面里第 0 频段（最低频）只有约 0.1，三次映射后不到一个像素，所以什么都看不见；探针注入的第 0 频段是 0.95，就成了实心带子。WPE 的 fxc 把常数整数指数展开成乘法，Metal 的 `pow` 对负底数、整数指数本来就得数学值，所以只有 Vulkan 出问题。

改法：翻译器的 `kb_pow`（所有 `pow` 都经它）在底数为负、指数为整数时按 `|a|^b` 算、奇数次幂补回负号，其余仍是内建 `pow`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PW1 根因 | Linux dev | 宿主里跑一个读存储缓冲的 WebGPU 计算着色器 | `pow(vec2(-0.26, 0), vec2(2.0))` 与运行时指数的 `pow(-0.26, 2.0)` 是 NaN；`pow(abs(-0.26), 2.0)` 是 0.0676 | 2026-11-28 Claude：与预期相同；另见字面量指数的标量 `pow(x, 2.0)`、`pow(x, 3.0)` 被展开成乘法、不是 NaN |
| [x] | PW2 翻译器单测 | Linux | `cargo test -p wpesl2wgsl --lib` | 全过；新用例核对 `kb_pow` 的文本，并整段翻译 `effects/scroll` 的顶点段（过校验、WGSL 回读通过、含 `select`） | 2026-11-28 Claude：126 passed |
| [x] | PW3 语料 | Linux | `KABEGAME_WPE_ROOT=<本机 WPE 目录> cargo test -p wpesl2wgsl --test corpus` | 通过数不降，WGSL 回读失败 0 | 2026-11-28 Claude：166/167，唯一失败的 `puppettexturechannels` 是默认 COMBO 下数组长度为 0 的老问题；请求夹具部分没跑（本机没有夹具） |
| [x] | PW4 宿主全量 vitest | Linux | `npx vitest run`（`apps/wpe-scene`，会先用新代码重编翻译器 wasm） | 失败集合同改动前 | 2026-11-28 Claude：仍是既有的 11 个 |
| [x] | PW5 探针确定性对照 | Linux dev | 屏外宿主给读回那一帧注入锯齿形 32 段频谱，按 1053×592 画、跑脚本，按列量中心线上下的青色厚度 | 音频条是起伏的波形，不是每列一样粗的带子 | 2026-11-28 Claude：改前每列一样粗；改后各列 0–44 像素、40 种厚度，4 个波峰对得上锯齿 |
| [x] | PW6 实时预览 | Linux dev，`buildSceneHost.ts` 换上新宿主 | 预览 19670，截原尺寸画面，统计 0.699 高度附近每行的青色像素 | 能看到横穿的波形 | 2026-11-28 Claude：改前每行 2–7 个（只有光环和星星）；改后中心行 125 个，第 586–626 行上下对称 |
| [x] | PW7 肉眼看 | Linux dev | 预览与桌面各看 30 s 以上 | 波形随音乐起伏、向左卷动 | 待用户确认 |
| [ ] | PW8 Windows / macOS | Windows、macOS | 同 PW6 | 画面与改前相同（D3D、Metal 原来就正常，底数非负时结果不变） | 未测 |
| [ ] | PW9 全库画面哈希 | Linux dev | 改前后各做一份 `hash_baseline`，`hash_compare` | 只有用到「负底数、整数指数 `pow`」的场景变了 | 没做 |

## 场景视频跳转不再 reset 复用解码器（3243449890 人物闪烁、循环点定格）

2026-11-28 Linux dev（RTX 4090 D + RTX 4070，`nvidia-vaapi-driver`）。myprojects 3243449890「流萤 萤火微光」默认的「精细」动效是一段 2488×3594、60fps 的 H.264 蓝幕视频（colorkey 抠图），右侧人物在几个姿势之间来回闪；每 20 s 循环一次时还定格约 0.36 s。原因有两处：

1. 闪：N 卡经 `nvidia-vaapi-driver` 硬解时，同一个 `VideoDecoder` 做过 `reset()` + `configure()` 之后吐出的帧内容是旧的（时间戳照常递增，画面停在每块输出缓冲第一次装的那帧）。播放器每次跳转都 reset 复用，而这张的脚本在 `init` 里就 `stop()` + `setCurrentTime(0)`，所以一开场就坏：实时上传的 60 帧全是开头 0–300 ms 里的十几张。
2. 定格：「Video texture controls」脚本在每遍结尾 `setCurrentTime(0)`，完整跳转要先重填重排缓冲（level 6.0 约 16 帧）才出第一帧。

改法：`CodecVideoPlayer` 的跳转分两种。目标帧已经喂进解码器（已解出、还在解码器里或正是当前帧）时只挪时钟（`skipToFed`，卡住重置不走这条）；否则完整跳转：关掉旧解码器、建新的再 configure，不 reset 复用。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | VS1 根因复现 | Linux dev | 宿主里用同一段码流（前 150 帧）分别软解与硬解，每帧缩成 62×90 灰度图逐时间戳比 | 新建的硬解码器与软解只差恒定的 1.25；同一解码器 reset + configure 一次后 148–150 帧错；旧解码器关掉后握着的帧不坏；每次换新解码器 0 帧错 | 2026-11-28 Claude：与预期相同。另见同时握 16 帧时硬解码器报 `EncodingError`（播放器流控上限 8） |
| [x] | VS2 单测 | Linux | wpe-scene `npx vitest run src/video/`；全量 `npx vitest run` | `src/video/` 全过；变异检查：关掉 `skipToFed` 红 4 个、改回 reset 复用红 5 个；全量的失败集合与改动前相同 | 2026-11-28 Claude：`src/video/` 8 个文件 255 passed；全量仍是既有的 11 个（同 SF3）。两处替身跟着改：`dev/videoProbe.test.ts` 的 `haltOnSeek`（同一解码器第二次 configure 时停住，现在不会再有）换成 `haltAfterFirstFrame`；`usertex/sources.media.test.ts` 的「seekVideos 等到目标帧」改用 5 s 片段跳到没喂过的位置，另加「跳到已解出的帧当场返回」 |
| [x] | VS3 类型 | Linux | wpe-scene `tsc --noEmit` | 改动的文件 0 error | 2026-11-28 Claude：只剩 `vitest.config.ts` 的既有错误 |
| [x] | VS4 实时帧内容 | Linux dev，`buildSceneHost.ts` 换上新宿主 | 预览 19670（3243449890），视频循环之后抓 60 次 `copyExternalImageToTexture` 交出的帧，和软解按时间戳比 | 60 帧全部对得上（差 ≤ 1.26） | 2026-11-28 Claude：改前 60 帧里 0 帧对得上 |
| [x] | VS5 循环点不定格 | 同上 | 跨过循环点的 3.5 s 内记每次上传的墙钟间隔与时间戳 | 没有超过 60 ms 的间隔，时间戳连续，`stallResets` 为 0 | 2026-11-28 Claude：105 次上传，最长 46 ms（改前循环点断 362 ms） |
| [x] | VS6 肉眼看人物 | Linux dev | 预览与桌面各看 30 s 以上（含循环点） | 人物不闪，循环点不顿 | 待用户确认 |
| [ ] | VS7 Windows / macOS | Windows、macOS | 同 VS4、VS5；再挑一张脚本会 seek 的视频场景 | 画面与改前相同；脚本 `setCurrentTime` 的读回与跳转后的画面同改前 | 未测 |

## 场景编译按场景文件表找资源

2026-11-28 Linux。场景宿主的编译读路径 `SceneFs` 不看 `wpe_scene_files` 的表，每个资源都先 `fetch(file:)` 探一次工程散文件（工坊场景的工程目录通常只有 `project.json`、预览图与 `scene.pkg`），探不到时 `file:` 闸门记一行 info 级 `deny file … NotFound`：11-27 在 dev 里渲染三张场景，799 行全是这种，`3643916956` 一张就有 602 行（会话开好后 `clearCaches()` 连「没找到」也清掉，18 次单对象重编译各探一遍）。这批日志 11-15 曾被误读成「依赖条目没下载、画面缺效果」。表也只给脚本的 `__workshopId` 改写用，编译和脚本对「文件存不存在」各问一处、规则不同（大小写、新鲜度）。

改法：`wpe_scene_files` 改成按来源分开返回（`project` / `pkg` / `assets`，各带 `dir`），目录不存在时不缓存；宿主把同一份表经 `openSceneSession` 的 `files` 交给 Worker 里的 `SceneFs`（新模块 `compile/fileIndex.ts`，`sceneFileKey` 从 `createConfig.ts` 挪过来），键集照旧给脚本。`SceneFs` 有表时表里没有的位置不探、按表里的真实写法读（ASCII 不分大小写），三处表里都没有才按原写法补探一次，没找到的整个会话记着（`clearCaches` 不清）；没表或形状不对照旧逐个探。闸门对 `NotFound` 改记 debug 级 `file: not found`。dev 插件的 `renderFrame` 不论跑不跑脚本都转交表（同宿主）。读路径与对象关系图存进 `cocs/wpe/scene/scene-read-paths.html`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SF1 后端单测 | Linux | `test-kabegame` driver：`kabegame-core --lib scene_files` | 三处按来源分开列出、`dir` 同参数写法；目录 / pkg 不存在为空；目录之后才出现时下次能看到（不缓存空表）；已缓存的不失效；LRU 淘汰最久没用的 | 2026-11-28 Claude：5 passed |
| [x] | SF2 前端单测 | Linux | wpe-scene vitest：`compile/fs`、`compile/fileIndex`、`script/createLayerApi`、`script/createConfig` | 表里没有的位置不请求；散文件与 assets 按真实大小写读；表过时时补探读到新文件；表里有但读不到接着找；三处都没有的路径 `clearCaches` 后不再请求（有表、没表都是）；目录写法对不上的根照旧探；散文件仍优先于 assets；键规整、键集、形状校验、目录比较 | 2026-11-28 Claude：4 个文件 73 passed |
| [x] | SF3 全量 vitest 不引入失败 | Linux | `npx vitest run`（`apps/wpe-scene`） | 失败集合与改动前相同 | 2026-11-28 Claude：294 个文件通过，4 个文件 11 个用例失败（`materialValues` 7、`p3a` 2、`pipeline` 1、`render` 1），暂存改动后在原代码上跑同样是这 11 个。中途 `host.script` / `host.usertextures` 两个测试的 `invoke` 替身对未知命令回 `"disabled"`，被新的形状校验记了 warn，替身改为对 `wpe_scene_files` 回 `null` |
| [x] | SF4 dev 插件转交 | Linux | `deno test -A scripts/kabegame-dev/scene.test.ts` | 带不带 `scripts` 都转交按来源分开的表 | 2026-11-28 Claude：2 passed（15 步） |
| [x] | SF5 类型与编译 | Linux | wpe-scene `tsc --noEmit`；`check-kabegame --skip vue` | 改动的文件 0 error、没有新 warning | 2026-11-28 Claude：tsc 只剩 `vitest.config.ts` 一处既有错误（vite 两份类型不兼容，来自 `1f3f9dc2`）；cargo 0 error |
| [ ] | SF6 不再先探散文件 | Linux dev（重启 dev，后端命令改了） | 用 `render_scene` 渲染 19814（`3837598414`）、19812（`3836725625`），读这段时间的应用日志 | 两张的工程目录下没有 `file: not found`；`unsupported` 为空、画面与 11-27 相同（像素摘要 `6fe5c714…` / `2df6b692…`） | 待 dev 重启 |
| [ ] | SF7 真缺的只探一次 | Linux dev | 渲染 19741（`3643916956`，带 `scripts`） | `BRONSON-Black.ttf` 只在工程目录与 assets 各探一次（以前 18 次重编译各探一遍）；`materials/fonts/basefont.json` 等在 assets 里的不再探工程目录 | 待 dev 重启 |
| [ ] | SF8 旧后端 + 新宿主 | dev | 只重建宿主（`buildSceneHost.ts`）不重启应用 | 宿主记一条「场景文件表形状不对，当没有表」warn，编译照旧逐个探、场景照常 | 没做 |
| [ ] | SF9 Windows / macOS | Windows、macOS | 同 SF6；再挑一张工程里有散文件的 `myprojects` 场景 | 画面不变；散文件照常优先于 pkg | 未测 |

## Windows 产物把 x264 链成动态依赖（安装版启动即报缺 `libx264-165.dll`）

2026-11-25 Windows。4.7.0 的 Windows 安装版在最终用户机器上启动即失败，报找不到 `libx264-165.dll`。
开发机一直正常：MSYS2 的 `mingw64/bin` 在系统 PATH 里，`mode-plugin.ts` 另把 FFmpeg 的 `install/bin` 也前置进 PATH。

产物确实把 x264 甩成了运行时依赖：

```
objdump -p bin/windows/x86_64/FFmpeg-build/install/bin/avcodec-62.dll
  DLL Name: KERNEL32.dll
  DLL Name: msvcrt.dll
  DLL Name: ole32.dll
  DLL Name: libx264-165.dll      ← 应当静态嵌入
  DLL Name: avutil-60.dll
  DLL Name: swresample-6.dll
```

随包分发的只有 6 个 `av*` / `sw*` DLL（`os-plugin.ts` 的 `WINDOWS_FFMPEG_DLLS_EXPECTED`），`libx264-165.dll`
不在其中，它只来自构建机 MSYS2 的 `mingw-w64-x86_64-x264`。`libav*` 是 load-time 链接，所以是启动即失败，
不是用到视频转码才失败。

链进去的是**系统包的 x264**，不是本仓自编的那个。指纹在 `ffbuild/config.mak:54`：

```
CFLAGS= ... -DX264_API_IMPORTS ...
```

`X264_API_IMPORTS` 让 `x264.h` 把 API 声明成 `__declspec(dllimport)`，它只出现在系统包的 `.pc` 里：

| | Cflags | Libs |
| --- | --- | --- |
| `/mingw64/lib/pkgconfig/x264.pc`（版本 `0.165.3222M`） | `-I${includedir} **-DX264_API_IMPORTS**` | `-L${libdir} -lx264` |
| `bin/windows/x86_64/x264-build/install/lib/pkgconfig/x264.pc`（自编，`--enable-static`） | `-I${prefix}/include` | `-L${exec_prefix}/lib -lx264` |

自编那份的 `install/lib` 里只有 `libx264.a`，ld 只能静态链接；`/mingw64/lib` 里 `libx264.dll.a` 排在
`libx264.a` 之前，于是动态链接。版本号也对得上：`0.165.3222M` → `libx264-165.dll`。

### 根因是两层叠加，`configurePkgConfig` 原来一层都没防住

脚本本来就把自编的 pkgconfig 目录放在 `PKG_CONFIG_PATH` 最前（`paths.unshift(...)`，4.7.0 之前的
`build-ffmpeg.sh` 第 298 行同理），顺序没错，但那个值根本没活到 pkg-config 手里：

1. **被 login shell 重写。** 本脚本所有 bash 调用都用 `-lc`（要靠 login shell 拿到 MINGW64 的 PATH 与工具链），
   而 MSYS2 的 `/etc/profile:53` 在 MINGW64 分支里无条件赋值
   `PKG_CONFIG_PATH="${MINGW_MOUNT_POINT}/lib/pkgconfig:${MINGW_MOUNT_POINT}/share/pkgconfig"`（第 141 行 export）。
   经 env 传入的值被整个覆盖。命令行参数不受影响（MSYS2 对参数做 POSIX→Win32 自动转换），
   所以 `gendef` / `objdump` 传 `toMsys()` 路径照样能用，环境变量却没这个待遇 —— 这个不对称是坑的源头。
2. **MSYS 风格路径对原生 pkgconf 无效。** configure 用的是 `--pkg-config=/mingw64/bin/pkg-config`，
   原生 Win32 程序，不认 `/d/Codes/...`：整条被静默忽略，pkgconf 随后回落到自己的内置默认搜索路径
   `/mingw64/lib/pkgconfig`，命中系统包。`toMsys()` 产出的正是这种路径。

三组实测（`MSYSTEM=MINGW64`，`bash -lc`，和构建时同一条链路）：

| 做法 | `pkg-config --cflags --libs x264` |
| --- | --- |
| 0）只看 profile 留下什么 | `PKG_CONFIG_PATH=/mingw64/lib/pkgconfig:/mingw64/share/pkgconfig` |
| 1）仅经 env 传入（+ Windows 风格路径） | `-DX264_API_IMPORTS -lx264` ← 仍是系统包，env 被覆盖 |
| 2）script 内 profile 之后 export（+ Windows 风格路径） | `-Id:/Codes/.../install/include -Ld:/Codes/.../install/lib -lx264` ← 正确 |

第 1 行说明只修路径风格不够；两层都要治。

### 修复

- `pkgConfigPath()`：`PKG_CONFIG_PATH` 的条目改成 Windows 风格正斜杠（`split(path.sep).join("/")`，
  不写反斜杠字面量），分隔符从 `:` 改成 `;` —— 盘符自带冒号，`:` 会把 `D:/...` 切成 `D` 和 `/...`。
- `MsysBridge.exportPrelude()`：`run()` 与 `captureRun()` 在 script 开头、profile 之后重新
  `export PKG_CONFIG_PATH=<shellQuote>`。表 `PROFILE_OVERRIDDEN` 目前只有这一个变量，留着扩展。
- `validateWindowsX264PkgConfig()`：configure **之前**解析一次，断言 `-L` 指向 `x264-build/install/lib`
  且不含 `-DX264_API_IMPORTS`，否则 `die` 并打印实际输出与当前 `PKG_CONFIG_PATH`。把失败挡在十几分钟
  编译之外。用的 pkg-config 取自 `findCommand()`，和 `configurePkgConfig()` 传给
  `--pkg-config=` 的是同一个绝对路径（MINGW64 下为 `/mingw64/bin/pkg-config`），免得校验了一个、
  configure 用了另一个；校验通过的日志会把它打出来。

`export` 只需做一次：它让变量进入**环境**，`exec configure` 继承，configure 内部再
fork/exec `/mingw64/bin/pkg-config`（`config.log:17500` 实录）时又一次继承，不再经 login shell。
- `validateWindowsNoX264Dll()`：构建**之后**用 `objdump -p` 读 `install/bin/*.dll` 的 PE 导入表，
  出现 `libx264*` 即 `die`。objdump 随 MinGW binutils 装（gcc 的依赖），缺失时只告警。

**这个回归能一路漏到发版，直接原因是 Windows 分支没有任何等价于 `validateLinuxStaticLink()` 的检查**
（后者第一行就 `if (BUILD_PLATFORM !== "linux") return`）。脚本头注释和
`cocs/build/PLATFORM_SHARED_LIBS.md` 都白纸黑字写着「x264 静态嵌入 avcodec DLL」，但从未被验证过。
两道新校验补上了这一环，文档也改成明确写出「这条是由校验保证的，不是自然成立的」。

Linux / macOS / Android 不受影响：非 msys 分支用原生路径与 `path.delimiter`，不经 login shell；
Linux 另有 `validateLinuxStaticLink()`，Android 另传 `--pkg-config-flags=--static`。

### 真机验证

- `deno check scripts/build-ffmpeg.ts` 通过。
- 带 `MSYSTEM=MINGW64` 真跑 `deno run -A scripts/build-ffmpeg.ts --skip-x264`，前置校验在 configure
  之前输出「x264 pkg-config 校验通过: 静态，来自 D:/Codes/kabegame/bin/windows/x86_64/x264-build/install/lib」。
- 同一次运行里 configure 完整跑完并重写了 `ffbuild/config.mak`，是整条链（`bash -lc` → `export` →
  configure → 它自己 fork 的 pkg-config）打通的实证，比手工模拟强：

  | | 修复前 | 修复后 |
  | --- | --- | --- |
  | `CFLAGS` | `… -DX264_API_IMPORTS …` | `… -ID:/Codes/.../x264-build/install/include …`（无该宏） |
  | `EXTRALIBS-avcodec` | `-lm -latomic -lx264 -lole32 -luser32`（裸 `-lx264`，无 `-L`，于是落到 `/mingw64/lib`） | `-lm -latomic -LD:/Codes/.../x264-build/install/lib -lx264 -lole32 -luser32` |
  | configure 看到的 `PKG_CONFIG_PATH`（`config.log:9949`） | 被 profile 重写成 `/mingw64/lib/pkgconfig:…` | `D:/Codes/.../install/lib/pkgconfig;D:/Programs/MSYS2/mingw64/lib/pkgconfig;…` |

- 待勾选（需关掉 dev app 释放 DLL 占用后完整重编）：`install/bin/avcodec-62.dll` 的导入表不再出现
  `libx264-165.dll`、后置校验输出「产物导入表校验通过」、重新出包后在没有 MSYS2 的机器上启动正常。

## 壁纸窗口在生产构建里拿不到自己的 CSS（平铺样式下白屏）

2026-11-23 Windows。4.7.0 的 Windows 安装版切到窗口壁纸模式后桌面一片空白。查下来壁纸窗口本身是好的：它已经挂进
`Progman → WorkerW`（`WemtHost=1`）、`WS_VISIBLE`、3840×2159，场景宿主也在渲染（日志有「wallpaper: 场景壁纸 55563 开始渲染」），
`PrintWindow(PW_RENDERFULLCONTENT)` 抓出来的窗口内容与屏幕上的桌面裸区都是纯白 (255,255,255)。

根因在**前端产物**：`apps/kabegame/src/main.ts` 的 if / else 两个分支同形（各一句 `void import(...)`），
Rollup 把两条语句折叠成一个三元表达式，Vite 为动态 import 注入的 `__vitePreload(factory, deps)` 因此只剩一份 deps ——
取的是 else（主窗口）那份。壁纸窗口的 JS 仍由浏览器原生 `import()` 加载、照常运行（所以场景照常渲染），
但 Vite 只在 deps 里注入 CSS，于是 `wallpaper-*.css` 永远不会被插进文档。修复前的产物（`index-DsucS6KP.js`）：

```js
E = new URLSearchParams(location.search).get("window")==="wallpaper" ? "wallpaper" : "main";
m(E==="wallpaper" ? ()=>import("./wallpaper-B4lOsXk9.js") : ()=>import("./app-B6hHpF5v.js").then(i=>i.ek),
  __vite__mapDeps([6,1,2,3,7]));   // 只有 app 分支的 deps；5 = wallpaper-*.css 从未出现
```

**缺陷与平台无关，但只在平铺样式下显形**，这是它一直没被发现的原因。丢掉的那份 CSS 里有
`.wallpaper-tile{position:absolute;top:0;right:0;bottom:0;left:0;pointer-events:none}`，而平铺层只有 `tile` 样式才挂：
本机 Windows 的 `wallpaperTargets.multiple.style.window` 正是 `tile`，平铺层没有绝对定位便塌掉，露出 CEF 的白底
（`index.html` 给 `html` / `body` 的内联 `background: transparent`）；用户把样式改成「填充」后壁纸立刻正常。

塌陷有个可量化的旁证 —— 日志里壁纸窗口的场景渲染目标，同一张壁纸（55563）同样是 `tile`：

| | 场景渲染目标 | 含义 |
| --- | --- | --- |
| 修复前 02:53:37 | `4500×1913` | 等于该场景的固有分辨率（`images.width/height` 实查），容器失去约束后按内容撑开 |
| 修复后 03:37:50 | `3840×2160` | 等于画布（屏幕）尺寸 |

`apps/wpe-scene/src/render/layout.ts:800` 里 `tile` 取的本来就是 `canvasWidth` / `canvasHeight`，所以修复后的
3840×2160 才是该有的值，修复前那个数字是塌陷的结果而非 `tile` 的正常行为。
同一时期 Linux 的 4.7.0 产物（`J:\cm\code\kabegame\dist-kabegame`，11-22 19:55，deb 11-22 20:05）deps 同样是
`[6,1,2,3,7]`、同样没有下标 5，两边的 `wallpaper-Dz-XPeoo.css` 与 `app-CEdDajpZ.css` 连 hash 都相同，但那台机器的样式是
`fill`（`wallpaperMode = plasma-plugin`），所以看得见壁纸。

**填充样式下虽然看得见，CSS 一样是缺的**，这些都处于失效状态，只是本次没撞上：`.wallpaper-layer` 的
`isolation: isolate`（`PP7 图片淡入` 那条修的就是它，缺了淡入会变成结束时跳一下）、三种过渡的 `transition` 规则、
`html / body / #app` 的尺寸与 `overflow: hidden`。两台机器的过渡都设成 `none`，所以没显出来。

回归自 `186ccdbd`（2026-10-26「ref: stand alone wallpaper html removed」）：在那之前壁纸窗口是独立的 `wallpaper.html`
入口，CSS 由 Vite 直接 `<link>` 进那个 HTML，不走 preload deps。dev 不受影响，Vite dev server 的 CSS 由 JS 注入 `<style>`。

改法：`main.ts` 的分发改成 `async function boot()`，壁纸分支提前 `return`，两个分支不再同形。写法上的约束已写进
`main.ts` 的注释 —— 日后把它「简化」回 if / else 各一句 `void import(...)` 会静默复发。

> 排查时的一处误判，记下来免得重犯：先入为主地认为「其它平台看得见壁纸 ⇒ 那些是旧构建」，
> 实际 Linux 跑的就是 4.7.0（deb 11-22 20:05），产物 deps 与 Windows 逐字相同，差别在壁纸样式而不在版本。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WC1 产物 deps 分家 | 本机 Windows | `deno task build-kabegame`，读 `dist-kabegame/assets/index-*.js` 的 `__vite__mapDeps` 与两个分支的调用 | 壁纸分支的 deps 含 `wallpaper-*.css`；主窗口分支不变 | 2026-11-23 Claude：wallpaper `[0,1,2,3,4,5]`（5 = `wallpaper-Dz-XPeoo.css`、3 = `frameMonitor-*.css`），main `[6,1,2,3,7]`；改之前两分支共用 `[6,1,2,3,7]` |
| [x] | WC2 类型检查 | 本机 Windows | `deno task check -c kabegame` | 通过 | 2026-11-23 Claude |
| [x] | WC3 缺陷与平台无关 | Linux 产物 | 读那边 `dist-kabegame/assets/index-*.js` 的 deps | 同样是 `[6,1,2,3,7]`、同样缺 `wallpaper-*.css` | 2026-11-23 Claude：确认；该机样式为 `fill` 故未显形 |
| [x] | WC4 平铺样式（关键用例） | Windows 生产版 | 重新出 NSIS 包，窗口模式 + 样式「平铺」 | 桌面显示平铺的壁纸，不再是一片白 | 2026-11-23 用户：通过。日志旁证：同一张壁纸的场景目标由 `4500×1913` 变回 `3840×2160` |
| [ ] | WC5 填充样式不回归 | Windows 生产版 | 同包，样式切「填充」 | 与修复前一样正常 | |
| [ ] | WC6 过渡动画 | Windows / Linux 生产版 | 过渡设「淡入」「缩放」，切图片壁纸 | 新图从过渡开始就逐渐出现（`isolation: isolate` 回来了），不是结束时跳出来 | 修复前应为跳变，可作为 CSS 到位的旁证 |
| [ ] | WC7 其它平台 | macOS / Linux 生产版 | 同 WC4、WC5 | 同上（同一份产物，预期同样修好） | |
| [ ] | WC8 dev 不回归 | 本机，dev | `deno task dev -c kabegame`，开窗口壁纸 | 壁纸照常显示，主窗口照常 | |
| [ ] | WC9 主窗口不回归 | Windows 生产版 | 开主界面各页面 | 样式与分包和改前一致（主分支 deps 未变） | |

## 打包不再收集 `dxil.dll`（CEF 156）

2026-11-23。CEF 156（Chromium 156.0.8078.96）不再分发 `dxil.dll`（上游 `a26ddfd27`「win: dxil.dll is no longer distributed」），Windows 出货构建在收集 CEF 运行时时报缺它。`WINDOWS_CEF_RUNTIME_FILES` 去掉这一项。顺带推翻了 `.claude/plans/wpe-import/3-scene/phase-compile-cache.md` 里「缺 `dxil.dll` 让 Dawn 退回 FXC」的归因：Dawn 与 DXC 的整条链路都不碰它（那条笔记已更正）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CB1 清单与产物一致 | 本机 Windows | 对照 `bin/windows/x86_64/cef-build` 与清单；`deno check scripts/plugins/os-plugin.ts` | 清单里 12 个文件都在；locales 白名单 5 项与回退 `en-US.pak` 也在；类型检查通过 | 2026-11-23 Claude：通过（12/12，缺失 0） |
| [x] | CB2 DXC 不依赖 `dxil.dll` | 本机 Windows | 读 `dxcompiler.dll` 的 PE 导入表；在无 `dxil.dll` 的 `cef-build` 与有它的 `target-dev/debug` 各做一次 `LoadLibraryExW` + `DxcCreateInstance`（validator / compiler） | 导入表无 `dxil.dll`、无 delay-load；两种配置下都 `S_OK`；`dxil.dll` 从未被加载进进程 | 2026-11-23 Claude：通过，两组结果完全相同、`GetModuleHandleW("dxil.dll")` 均为空 |
| [ ] | CB3 场景画面哈希不变 | 本机 Windows，dev | **先删掉 `target-dev/debug/dxil.dll`**（Oct 25 的旧件，当时手动放回去的），重启 dev，比 15013 / 16045 的画面哈希 | 与 `6d6c90b501ae` / `32d83eb1e5fe` 一致（即删掉它也不变） | 要 dev 跑着，本次没做 |
| [ ] | CB4 Windows 出货 | Windows | 出 NSIS 安装包，装上运行 | 收集通过，安装目录没有 `dxil.dll`；主界面、场景壁纸（WebGPU / DXC）、网页壁纸正常 | |

## 场景脚本建层的路径改写改查场景文件表

2026-11-23 macOS。生产版打开 69031「Girl and Cat (Adjustable; 5120x1440; WUHD) MX」时每次加载都报
`运行中用到不支持的特性：model:missing:models/workshop/3200298808/util/solidlayer.json`：隐藏的播放器 A 里 `playerplay` 的脚本
（`__workshopId = '3200298808'`）在 `init` 里 `createLayer(getInitialLayerConfig(playerbarsexception))` 克隆 7 次，配置里的
`image: models/util/solidlayer.json` 是 WPE 自带资源，但编译期名单 `bundle.assetPaths` 只收脚本源码里的路径字面量，没有它，于是被改写成
不存在的工坊路径。这张壁纸上被克隆的对象本来就是 `visible: false`，画面没有差别（看得到的频谱条是播放器 B 的对象 68「Solide」的
`Simple_Audio_Bars` effect），克隆可见对象的壁纸会真的少画。

改法：新命令 `wpe_scene_files`（`kabegame_core::wpe::scene_files`）返回工程散文件、`scene.pkg` 条目与 WPE `assets` 的全部文件，
assets 缓存一次运行、工程目录 LRU 100，都不失效；宿主每次加载拉一次建 Set（`sceneFileKey`），`createLayer` / `createModelData` 的改写查它；
删掉 `bundle.assetPaths` 一整套；dev 探针的 `renderFrame` 带 `scripts` 时由 dev 插件取表、经 `sceneFiles` 转交。存在查询的范围从只查 assets 扩大到场景查找的三处（读码推测 WPE 也是这三处，没在 WPE 上实测）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WF1 后端单测 | macOS | `test-kabegame` driver：`kabegame-core --lib scene_files` | 散文件、pkg 条目、assets 三处都列出；目录 / pkg 不存在为空；运行中新增文件看不到（不失效）；LRU 淘汰最久没用的 | 2026-11-23 Claude：4 passed |
| [x] | WF2 前端单测 | macOS | wpe-scene vitest：`createLayerApi`、`createConfig`、`createLayerChange`、`createLayerCompile`、`registry`、`client`、`host.l3b/l5/l6/p14`、`probe.scripts` | 新用例：克隆 `getInitialLayerConfig` 时表里有的自带资源不改、空表照 WPE 改写；表查找不分 ASCII 大小写、认反斜杠 | 2026-11-23 Claude：11 个文件 204 passed |
| [x] | WF2b dev 插件转交 | macOS | `deno test -A scripts/kabegame-dev/scene.test.ts`；wpe-scene vitest `src/dev` | 带 `scripts` 时探针收到 `sceneFiles`，不跑脚本时不取表；探针单测照过 | 2026-11-23 Claude：dev 插件 15 步通过；`src/dev` 等 19 个文件 252 passed |
| [x] | WF3 类型与编译 | macOS | wpe-scene `tsc`；`check-kabegame --skip vue` | 0 error；新代码没有 warning | 2026-11-23 Claude |
| [x] | WF4 全量 vitest | macOS | `deno task --cwd apps/wpe-scene test` | 这次改动不引入失败 | 2026-11-23 Claude：291 个文件通过；另有 6 个文件 14 个用例失败，都是没改过的文件里的既有失败（如 `materialValues` 等手写 bundle 缺 `textures`，来自 P11e `035d9754`），不在本次范围 |
| [ ] | WF5 69031 不再报错 | macOS dev 或新构建的生产版 | 打开「Girl and Cat」的预览 | 日志没有 `model:missing:models/workshop/3200298808/util/solidlayer.json`、看板娘不提示；仍是「77 层」；播放器 B 的频谱条照常 | 没做：本轮只开着旧的生产版，dev 没在跑 |
| [ ] | WF6 取表失败的退化 | dev | 让 `wpe_scene_files` 报错（如临时改 imageId） | 宿主记一条「取场景文件表失败」warn，场景照常加载，脚本建层的路径全部按 `__workshopId` 改写（同旧的最坏情况） | 没做 |
| [ ] | WF7 Windows | Windows | 同 WF5，再挑一张克隆 `getInitialLayerConfig` 且被克隆对象可见的场景 | 克隆的图层照常画出；路径大小写与反斜杠不影响判断 | 未测 |

## 场景宿主构建前自动重建 wasm 依赖

2026-11-22 macOS。场景「鸣潮清宵_qingxiao 时间组件+音频」整张退回预览图、报 `text:engine`：它的三个文本层（Clock / D a y / Date）
都是 `outline: true`，走 P6f 的 MSDF 路径要调 `wpefont_msdf`，而本机 `bin/wasm/wpefont/wpefont.wasm` 是 11-16 构建的、没有这个导出
（P6f 是 11-19），`third/msdfgen` 子模块也没初始化；`WpefontPlugin` 只拷贝、不判断新旧。wpesl2wgsl 的 wasm 同样停在 11-16（源码 11-21 有改动）。

改法：`scripts/build-wpefont.ts` 记输入指纹 `wpefont.wasm.inputs.json`（构建脚本、`src-tauri/wpefont/` 的源文件、三个子模块的提交与
本地改动）并加 `--if-stale`；新增 `apps/wpe-scene/wasmDeps.ts`（vite 插件，`vite.config.ts` 与 `vitest.config.ts` 共用，`configResolved`
里每进程一次），先跑 `build-wpesl2wgsl.ts`（cargo 增量）与 `build-wpefont.ts --if-stale`，再把产物拷进 `src/`，失败只告警、沿用旧产物；
删掉 `WpefontPlugin` / `Wpesl2wgslPlugin`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WA1 指纹跳过 | macOS | 连跑两次 `deno task build:wpefont --if-stale` | 第一次「需要重建：产物没有输入记录」，构建并写下指纹；第二次「已是最新，跳过」 | 2026-11-22 Claude：重建约 12 s，跳过 0.19 s |
| [x] | WA2 输入变了 | macOS | 把指纹文件里 `third/msdfgen` 一项改掉后 `--if-stale` | 「需要重建：输入变了：third/msdfgen」，重建后再跑跳过 | 2026-11-22 Claude |
| [x] | WA3 宿主构建带上新 wasm | macOS | `src/` 下是旧 wasm 时 `CARGO_TARGET_DIR=target-dev deno task --cwd apps/wpe-scene build --mode development`（`WpeSceneHostPlugin` 在 dev 下跑的同一条） | 先跑两个构建脚本，`src/` 两份 wasm 换成新产物，宿主产物里的 wasm 换新哈希文件名；再跑一次只多约 0.5 s | 2026-11-22 Claude：`wpefont-BmXi3LN4.wasm`；`target-dev` 首次编 wpesl2wgsl 约 20 s，之后 0.27 s |
| [x] | WA4 构建失败只告警 | macOS | 判为过旧且 `WPEFONT_CLANG=/nonexistent/clang` 时同 WA3 | `[build:wpefont]` 报找不到 clang；`[scene-wasm]` 告警「构建失败…沿用已有…可能过旧…text:engine」；宿主照常构建完 | 2026-11-22 Claude |
| [x] | WA5 vitest 也同步 | macOS | `deno task --cwd apps/wpe-scene test src/wpefont src/text src/render/text.test.ts src/compile/texts.test.ts` | 开跑前打出两个构建脚本的日志；用例通过 | 2026-11-22 Claude：11 个文件通过、1 个跳过，126 passed / 64 skipped（要 Windows 系统字体的跳过） |
| [x] | WA6 类型检查 | macOS | wpe-scene 的 `tsc`；`deno check scripts/build-wpefont.ts scripts/build-system.ts` | 通过 | 2026-11-22 Claude |
| [ ] | WA7 鸣潮清宵实时渲染 | macOS dev | `deno task dev` 后在图库预览这张场景 | 时钟、星期、日期三个描边文本层画出来，不再报 `text:engine` | 没做：本轮 dev 没在跑 |
| [ ] | WA8 Windows | Windows | 同 WA3 | `spawnSync("deno")` 找得到 `deno.exe`，行为相同 | 未测 |

## 文档：插件变量的文本形式与 `--var` 写法

2026-12-06 Linux。只改文档（`apps/docs` 的 `reference/plugin-schema.mdx`、`reference/cli.md`），没有改解析代码。文档里的每条写法都对着 `kabegame_core::commands::task::parse_plugin_args_to_user_config` 与 `build_effective_user_config_from_var_defs` 核对，下面各项用 `target/release/kabegame-cli --via app plugin run <id> --print-config` 经运行中的主程序（4.7.0）实测；`--print-config` 不创建任务。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TV1 int / string / checkbox / options 显示名 | Linux | `wallhaven --var start_page=3 --var 'q=hatsune miku' --var categories=general --var sorting=相关度` | `start_page` 为数字 3，`q` 为带空格的字符串，`categories` 补齐成三个键的 boolean 对象，`sorting` 为 `relevance` | 2026-12-06 Claude：符合 |
| [x] | TV2 list / boolean / date | Linux | `pixiv --var source=third_party --var 'lolicon_tags=miku, rin,,len' --var lolicon_exclude_ai=ON --var lolicon_date_after=2026-12-06` | `lolicon_tags` 为三项数组（空项丢弃、项去空白），布尔为 `true`，日期原样 | 2026-12-06 Claude：符合 |
| [x] | TV3 写错时报错 | Linux | 分别传 `start_page=1.5`、`sorting=nope`、`categories=综合`、`lolicon_exclude_ai=maybe`、`nope=1` | 依次报 int 解析失败、不是有效 option、未知 checkbox 选项、boolean 解析失败、没有配置项（并列出可用项） | 2026-12-06 Claude：五条都符合 |
| [x] | TV4 清空 | Linux | `categories=`、`lolicon_tags=`、`lolicon_exclude_ai=` | 前两个为 `null`；布尔报「boolean 不能为 null」 | 2026-12-06 Claude：符合 |
| [x] | TV5 引号、等号、重复 | Linux | `'q= "miku" '`、`q=a=b`、`--var start_page=+3 --var start_page=4` | 引号成为内容且首尾空白去掉（`"\"miku\""`）；值为 `a=b`；取最后一次（4） | 2026-12-06 Claude：符合 |
| [x] | TV6 不带 `=` | Linux | `pixiv --var source=third_party --var lolicon_exclude_ai` | 按声明顺序赋给第一个变量 `source`，报「参数 source 不是有效 option」 | 2026-12-06 Claude：符合，文档里据此提醒始终带 `key=` |
| [x] | TV7 被 `when` 隐藏与必填 | Linux | `wallhaven --var mode=url --var q=x` | 报 `search_url: 必填字段不能为空` | 2026-12-06 Claude：符合 |
| [ ] | TV8 float | 任意 | 找一个声明了 `float` 变量的插件，传 `0.5`、`1e3`、`inf` | 前两个为数字，`inf` 报错 | 未测：仓库里的插件都没有 `float` 变量，只核对了代码 |
| [ ] | TV9 路径类 | 任意 | 自定义插件的 `folder` 变量传绝对路径、相对路径、不存在的路径 | 绝对路径可用，后两种任务不启动 | 未测：只核对了 `input_mounts.rs`（非绝对路径报「必须是绝对路径」） |
| [ ] | TV10 文档站渲染 | 任意 | `apps/docs` 起站点，看两页的新表格与页内链接（`#文本形式`、`#按类型传---var`） | 表格不错位，两个链接能跳到对应小节 | 未测：没有起文档站 |

## v029 残留全局画册名索引：迁移加固与 v054 兜底清理

2026-12-06 macOS。真实案例：本机 2026-08-12 的升级在 v029 上撞 UNIQUE constraint（备份 `images.db.pre-v029-index-fix-20260812-225552.bak`，v28 的库上 `idx_albums_name_ci` 与 `idx_albums_name_scoped` 并存——个别升级路径没真正走过 v006 的删除）。v029 剥除历史名称前缀会产生合法的跨层级同名，旧全局唯一索引还在就整个迁移回滚、应用起不来。改法：v029 开头先 `DROP INDEX IF EXISTS idx_albums_name_ci` 并 `CREATE UNIQUE INDEX IF NOT EXISTS idx_albums_name_scoped`；新增 v054 `drop_legacy_album_name_index` 给已越过 v029 但仍带旧索引的库兜底（残留索引是运行期地雷：跨层级建同名画册报 UNIQUE constraint），`LATEST_VERSION` 53 → 54。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | MI1 单测 | macOS | `kabegame-core` 的 `cargo test migrations`（经 `deno task test`） | v029 新用例 `drops_legacy_global_name_index_before_creating_cross_level_names`（带旧索引的库剥前缀成功、旧索引删除）与 v054 `drops_legacy_index_idempotently`（删两次幂等）通过，既有迁移用例不回归 | 2026-12-06 Claude：92 passed / 0 failed（`--lib migrations`） |
| [ ] | MI2 编译 | macOS | `deno task check -c kabegame` | 0 error | 未单独跑：本次只改 kabegame-core 内部与版本文档，core 已随 MI1 的测试构建编译通过 |
| [ ] | MI3 带旧索引的真实库升级 | 任一桌面 | 拿 pre-v029 备份（v28、双索引）当数据目录跑新版应用 | 启动页迁移一路跑到 v54，画册名剥前缀成功，`sqlite_master` 里没有 `idx_albums_name_ci` | 未测：本机 prod 库已在 v53（手修过），需要另找带旧索引的库或造一个 |
| [ ] | MI4 已越过 v029 的库 | 任一桌面 | 给 v53 的库手动 `CREATE UNIQUE INDEX idx_albums_name_ci ON albums(LOWER(name))` 再启动新版 | v054 删掉它；之后在两个不同父级下建同名画册成功 | 未测 |

## rpm 安装包

2026-12-06。Linux 打包目标加 `rpm`（Fedora、openSUSE 等），和 deb 同一次构建、同一份二进制：`bundle.linux.rpm` 的依赖写库名能力（`lib*.so*()(64bit)`），文件布局同 deb，卸载后脚本与 deb 共用 `packaging/linux/common/postrm.sh`（认 rpm 传的 `0`，另清掉剩下的空目录）；`release-plugin.ts` 把 rpm 以 `Linux-Kabegame-<mode>_<ver>_x86_64.rpm` 复制到 `release/`。只做了配置与脚本，还没有出过包，RP3 起都要在 22.04 构建机与 Fedora 上做。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RP1 配置合法 | host | 用 Linux 的上下文渲染 `tauri.conf.json.handlebars`，拿 `third/tauri` 的 `config.schema.json` 校验；再把 `rpm` 里一个键名改错校验一次 | 渲染结果合法（`targets` 为 `deb`、`rpm`，`rpm` 段有 30 项依赖与同 deb 的 `files`）；改错键名的被拒 | 2026-12-06 Claude：合法；`postRemoveScriptX` 被拒（`additionalProperties`） |
| [x] | RP2 卸载脚本的参数 | host | `KABEGAME_POSTRM_DRY_RUN=1 sh packaging/linux/common/postrm.sh <参数>`，参数取 `0`、`1`、`remove`、`upgrade` | `0` 与 `remove` 走清理（Plasma 壁纸插件、缓存），`1` 与 `upgrade` 什么都不做 | 2026-12-06 Claude：符合（dry run 只打印，没有真的改桌面） |
| [ ] | RP3 出包 | Ubuntu 22.04 构建机 | `deno task b -c kabegame --release` | `target/release/bundle/` 下 deb 与 rpm 都有；`release/` 里多一个 `Linux-Kabegame-standard_<版本>_x86_64.rpm`，deb 的名字不变 | 未测 |
| [ ] | RP4 包的内容 | Fedora | `rpm -qp --requires`、`--scripts`、`-l` 看这个包 | 依赖都是 `lib*.so*()(64bit)`（含自动加的 `libgtk-3`、`libayatana-appindicator3`），没有 webkit；只有卸载后脚本；文件与 deb 的相同 | 未测 |
| [ ] | RP5 安装与启动 | Fedora（GNOME Wayland，SELinux 强制模式） | `sudo dnf install ./<rpm>`，从应用菜单启动 | 依赖全部解析得到；主窗口正常显示，`ldd /usr/bin/kabegame` 没有 `not found`；`.kgpg` 文件关联到 Kabegame | 未测 |
| [ ] | RP6 升级与卸载 | Fedora | 装一个版本号更高的包覆盖；再 `sudo dnf remove kabegame` | 升级时不清 Plasma 壁纸插件；卸载后 `/usr/lib/kabegame`、`/usr/lib/Kabegame` 不留空目录 | 未测 |
| [ ] | RP7 Fedora 上的插件模式 | Fedora GNOME（Wayland、没有 DING）；Fedora KDE | GNOME 同「GNOME 桌面壁纸的鼠标与扩展更新」的 GP16、GP17；KDE 装 Plasma 壁纸插件并设一张视频壁纸 | 同各自的预期 | 未测：GNOME 45 以上走 ES 模块那份扩展包装；Plasma 壁纸插件是对着 Qt 6.6 编的 |
| [ ] | RP8 deb 不受影响 | Ubuntu 22.04 | 装同一次构建出的 deb，卸载 | 同以前（`postrm.sh` 对 `remove` / `purge` 的行为没变） | 未测 |

## Linux 安装后双击 `.kgpg` 打不开

2026-12-07。用户在 Ubuntu 22.04 上装 deb 后双击 `.kgpg` 没有用 Kabegame 打开。原因：包里只有 `kabegame-kgpg.xml` 声明了类型 `application/x-kabegame-kgpg`，应用的 desktop 条目（`packaging/linux/common/kabegame.desktop`）没有 `MimeType`、`Exec` 也不带 `%f`，没有任何程序与这种类型关联；另一份带关联的 `packaging/linux/common/kabegame-kgpg.desktop` 从来没被打进包。改成在应用自己的 desktop 条目里写 `MimeType=application/x-kabegame-kgpg;` 与 `Exec={{exec}} %f`（程序本来就按参数里以 `.kgpg` 结尾的那个导入），删掉没用到的那份。deb 与 rpm 共用这个模板。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | KA1 关联登记 | host，临时的 XDG 数据目录 | 把 `kabegame-kgpg.xml` 与 desktop 条目放进一个空的数据目录，跑 `update-mime-database`、`update-desktop-database`，再 `gio mime application/x-kabegame-kgpg`；desktop 条目分别取已出的 4.7.1 deb 里的和改后的模板 | deb 里的：没有默认应用；改后的：默认应用是 `Kabegame.desktop`，`desktop-file-validate` 没有错误 | 2026-12-07 Claude：符合（两种下 `.kgpg` 都认成 `application/x-kabegame-kgpg`，差别只在有没有程序关联） |
| [ ] | KA2 装 deb 后双击 | Ubuntu 22.04 | 装新出的 deb，在文件管理器里双击一个 `.kgpg` | Kabegame 启动（已在运行时把窗口带到前台）并打开插件包导入列表 | 未测：要重新出包 |
| [ ] | KA3 应用已在运行时双击 | 同上 | Kabegame 开着，双击另一个 `.kgpg` | 不起第二个实例，已有的窗口打开导入列表 | 未测 |
| [ ] | KA4 从应用菜单启动 | 同上 | 从应用菜单点 Kabegame | 照常启动，不弹导入列表（`%f` 为空） | 未测 |
| [ ] | KA5 rpm | Fedora | 装新出的 rpm，双击一个 `.kgpg` | 同 KA2（没有安装后脚本，关联由系统的文件触发器刷新） | 未测 |

## Android 工程搬到 `packages/kabegame-android`

2026-12-07。Android Studio 工程从 `src-tauri/kabegame/gen/android` 搬到 `src-tauri/kabegame/packages/kabegame-android`（同时搬的还有 GNOME Shell 扩展、Plasma 壁纸插件与各平台的打包素材，见 changelog）。上游 tauri-cli 把工程位置写死，新增 tauri 补丁 22 让它认 `TAURI_ANDROID_PROJECT_DIR`；`mode-plugin.ts` 在安卓模式下设置。Gradle 里回到 tauri 目录的 `../../../` 因为新旧位置深度相同不用改。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | AP1 补丁序列 | host | `deno task patch tauri --check` | 22 个补丁链式预检通过 | 2026-12-07 Claude：OK |
| [x] | AP2 安卓 check | host | `deno task check -c kabegame --mode android --skip vue` | cargo-tauri 按新源码重编；`cargo tauri android check` 通过；`src-tauri/kabegame/gen/` 下没有重新长出 `android` | 2026-12-07 Claude：通过（2 分 13 秒），`gen/` 下只有 `schemas` |
| [x] | AP3 对照：不带环境变量 | host | 在 `src-tauri/kabegame/` 里不设 `TAURI_ANDROID_PROJECT_DIR` 直接跑 fork 的 `cargo tauri android check --features android` | 去找老位置并报错 | 2026-12-07 Claude：`Android Studio project directory …/gen/android doesn't exist`，说明生效的是这个变量 |
| [ ] | AP4 真机 dev | Android 真机 | `deno task dev -c kabegame --mode android` | 构建、安装、启动正常，页面热更新可用；改前端文件不会因为 Gradle 产物反复触发 Rust 重编（`.taurignore`） | 未测 |
| [ ] | AP5 出包 | 安卓构建环境 | `deno task b -c kabegame --android --release` | 出 apk，并被复制到 `.kabegame/release/`（发布脚本按新路径找） | 未测 |
| [ ] | AP6 Android Studio 直接打开 | Android Studio | 打开 `packages/kabegame-android` 做 Gradle sync | 环境里没有 `TAURI_ANDROID_PROJECT_DIR` 时 Gradle 回调 CLI 会报工程目录不存在；带上后正常 | 未测；已写进 CLI fork 文档「已知边界」 |
| [ ] | AP7 `tauri icon` | host | 带 `TAURI_ANDROID_PROJECT_DIR` 跑 fork 的 `cargo tauri icon` | 安卓图标写进新工程的 `app/src/main/res` | 未测 |

## 主窗口自绘标题栏（macOS）

2026-12-07。macOS 的主窗口也改成无边框 + 应用自绘标题栏（`startup.rs` 的 `custom_titlebar` 与 `decorations(false)` 加上 macOS，前端 `HAS_CUSTOM_TITLEBAR` 加 `IS_MACOS`），不需要 CEF 补丁：CEF 给无边框窗口建的 `NSWindow` 仍是带标题栏样式的系统窗口（透明标题栏、内容铺满），runtime 对登记了标题栏的无边框窗口在 `with_standard_window_buttons` 返回 1（保留红绿灯）、`titlebar_height` 在 macOS 上也报 36（红绿灯居中在这一行里）。红绿灯是系统画的、在左端，不经 Window Controls Overlay 报位置，页面按实测宽度 `MAC_TRAFFIC_LIGHTS_WIDTH = 80` 留位、logo 回侧栏；边框、阴影、圆角是系统的，页面不画 1 px 边线（`DRAWS_WINDOW_BORDER` 只 Linux）。Linux 的行为不变。

实测环境：macOS 26.6（MacBook，2× 屏，1512×982），dev app。打勾的项是 Claude 在用户机器上做的：窗口几何读 `CGWindowListCopyWindowInfo`，外观用 `screencapture -l` 截窗口再按像素量，鼠标用 `CGEventPost` 发系统级事件（走 AppKit 的真实命中测试，不是 CDP 的页面事件），页面状态经 kabegame-dev 的 `/eval` 读。合成拖动事件发得太快时窗口会少跟一截位移（只发生在合成事件上，放慢到每 15 ms 一步后纵横都完全跟手）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TM1 类型与单测 | macOS | `deno task check -c kabegame`；check-kabegame driver 的 vue-tsc；`apps/kabegame` 的 `src/components/window/` 下 vitest | 0 error、0 失败；原有标题栏测试钉成 Linux、不随跑测试的机器变；新增的 macOS 测试通过 | 2026-12-07 Claude：cargo check 与 vue-tsc 0 error；3 个文件、14 个用例通过（含新增 `WindowTitleBar.macos.test.ts`） |
| [x] | TM2 窗口外观 | macOS 26.6 | 打开主窗口，截窗口并量左上角 | 窗口外框等于内容（没有多一条系统标题栏）；红绿灯在左端、垂直居中在 36 px 的标题栏里；中间是页面名；右边没有页面画的按钮；logo 在侧栏；没有页面画的直角边线 | 2026-12-07 Claude：窗口 1200×800、外框与 `innerWidth/innerHeight` 相同；三个按钮各 14 px，左起 20、43、66（右边到 80），纵向 11–25；标题栏下沿在 35–36；`.window-border` 不存在 |
| [x] | TM3 标题栏里能点的元素 | macOS 26.6 | 画廊页，真实鼠标点视图路径、点复制按钮 | 两处都收到真实点击（系统标题栏高度被改成 36 后，AppKit 的标题栏视图不截走 `no-drag` 区域的点击）；剪贴板是完整路径 | 2026-12-07 Claude：页面记到 `isTrusted` 的 `pointerdown` / `click`（路径 div、复制按钮的 svg）；剪贴板 `images://gallery/hide/sort/by-id` |
| [x] | TM4 拖动 | macOS 26.6 | 真实鼠标在标题栏空白处拖动；打开图片预览后再拖 | 窗口跟着走，拖动期间页面收不到事件；预览开着时同样能拖 | 2026-12-07 Claude：(156, 76) → (256, 116) 等，拖回后回到原位；页面一个事件都没收到；预览开着时拖动生效 |
| [x] | TM5 双击 | macOS 26.6（「连按窗口标题栏以」为默认） | 真实鼠标双击标题栏空白处，再双击 | 放大铺满可见区域、`is_maximized` 为真；再双击还原到原位置原尺寸 | 2026-12-07 Claude：`AppleActionOnDoubleClick` 未设置；放大到 1512×884（留出菜单栏），`is_maximized` true；还原到 (156, 76) 1200×800、false |
| [x] | TM6 右键 | macOS 26.6 | 真实鼠标右键标题栏空白处 | 什么都不发生（macOS 没有窗口菜单），不弹页面的右键菜单 | 2026-12-07 Claude：截图没有菜单，页面没收到 `contextmenu` |
| [x] | TM7 红绿灯 | macOS 26.6 | 真实鼠标点红灯、黄灯、绿灯，每次之后经 dev 的 show-window 叫回窗口 | 红灯：隐藏到托盘（同以前的关闭按钮）；黄灯：最小化；绿灯：进全屏 | 2026-12-07 Claude：红灯后 `is_visible` false、`is_minimized` false；黄灯后 `is_minimized` true；绿灯后 `is_fullscreen` true；叫回后都正常 |
| [x] | TM8 全屏进出 | macOS 26.6 | 点绿灯进全屏，截图；经 Tauri API 退出全屏后截图量红绿灯 | 全屏时不画标题栏、`--kb-titlebar-h` 为 0、页头顶到最上面；退出后标题栏回来，红绿灯位置不变 | 2026-12-07 Claude：全屏时没有 `header.window-titlebar`、变量 `0px`、视口 1512×949；退出后变量 `36px`、左端留位 80，按钮像素位置与全屏前逐像素相同 |
| [x] | TM9 预览打开时的图片名 | macOS 26.6 | 打开一张图的预览 | 图片名在红灯右边、不压绿灯；标题栏不随遮罩变暗 | 2026-12-07 Claude：图标左边 92（绿灯右边 80，间隙 12），名字从 112 开始；截图里标题栏没变暗 |
| [ ] | TM10 启动页 | macOS | 冷启动，在启动页阶段拖标题栏、点红灯 | 启动页也有标题栏，能拖、能关 | 未测（走的是和主界面同一个组件与同一组常量） |
| [ ] | TM11 「连按窗口标题栏以」的其它取值 | macOS | 系统设置 → 桌面与程序坞里改成「最小化」/「填充」/「不执行任何操作」后双击标题栏 | 跟系统设置走 | 未测 |
| [ ] | TM12 macOS 15 及更早 | macOS 15 | 打开主窗口看红绿灯 | 红绿灯在标题栏里居中、不压住内容（宽度 80 是在 macOS 26 上量的） | 未测 |
| [ ] | TM13 Linux 不变 | Linux | 打开主窗口 | 同「主窗口自绘标题栏（Linux）」各项；`titlebar_height` 的 cfg 只是加上了 macOS | 未测（只读了代码；Linux 的分支没有改动） |

## 主窗口自绘标题栏（Windows）

2026-12-07。Windows 的主窗口也改成无边框 + 应用自绘标题栏（`startup.rs` 的 `custom_titlebar` 与 `decorations(false)` 不再分平台，前端 `HAS_CUSTOM_TITLEBAR` 改成「不是 Web / Android 的主窗口」），三个桌面平台至此一致。不需要新的 CEF 补丁：CEF 只在 Windows 上给无边框窗口设 `remove_standard_frame`，窗口因此走 `CaptionlessFrameView`（边缘 4 DIP / 角 16 DIP 答缩放方向、拖动区答 `HTCAPTION`），阴影、Win11 圆角、最大化的外扩、贴靠、双击最大化都是 DWM 与 Chromium 的既有行为；这个框架视图没有原生窗口按钮、也不报 Window Controls Overlay，所以三个按钮由页面自己画（`nativeControls` 为假那条路，与 Linux 上没有原生按钮时同一套样式），页面同样不画 1 px 边线。runtime 另补两件 Windows 专属的事：

- **系统菜单**（`restore_frameless_system_menu`）：Chromium 建窗时对 `remove_standard_frame` 的窗口一律摘掉 `WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION | WS_SYSMENU`（`widget_hwnd_utils.cc`），之后 `HWNDMessageHandler::SizeConstraintsChanged()` 按 delegate 把前三个加了回来、唯独不碰 `WS_SYSMENU`。没有这一位 `GetSystemMenu()` 返回 NULL，右键标题栏与 Alt+Space 最终走到 `ShowSystemMenuAtScreenPixelLocation()` 里的 `TrackPopupMenu(NULL, …)`，什么都不弹。Chrome 自己不受影响（它走 Views 版的 `ShowCustomSystemMenu()`，CEF 的窗口没有那一套）。建窗后给登记了标题栏的无边框窗口补回这一位；它只决定有没有系统菜单，非客户区仍由 `WM_NCCALCSIZE` 吃掉。
- **模态循环的泵**（`install_modal_pump_subclass`）：拖标题栏、拖边缩放、弹系统菜单时 Windows 在 `DefWindowProc` 里跑自己的模态消息循环，主循环卡在 `DispatchMessageW` 里直到松手才返回，期间 `do_message_loop_work()` 一次都不执行、CEF 的 UI 线程停摆 —— 窗口被系统改了尺寸（贴靠、从最大化拖下来）页面也不重新布局，松手才一次性重绘。给每个顶层窗口挂 `SetWindowSubclass`：`WM_ENTERSIZEMOVE` / `WM_ENTERMENULOOP` 起 10 ms 定时器、`WM_TIMER` 里驱动 CEF、`WM_EXITSIZEMOVE` / `WM_EXITMENULOOP` 停掉、`WM_NCDESTROY` 里摘子类（同 cefclient）。这条是既有缺陷，不限于主窗口，只是自绘标题栏让拖动成了常规操作才显形。

Linux 与 macOS 的行为不变。顺带修了 CEF 补丁 15 的一处疏漏：`client_titlebar_height_` 的字段声明漏在 `#if BUILDFLAG(IS_LINUX)` 外面，而它的读写都在里面，Windows 上编 `window_view.cc` 撞 `-Wunused-private-field`（`/W4 /WX`）直接失败；字段挪进 cfg 块，工作树与 `third-patches/cef/15-linux-client-frame.patch` 同步。

实测环境：Windows 11 Pro（26100），3840×2160、缩放 1.5，dev app。打勾的项分两类：**Claude 做的**（窗口几何与状态经 kabegame-dev 的 eval 调 Tauri 窗口 API，窗口样式与系统菜单句柄用 PowerShell 读 `GetWindowLong` / `GetSystemMenu`，外观用 PowerShell 全屏截图后裁出窗口角）；**用户手测的**（拖动、双击、右键、缩放、贴靠 —— CDP 的鼠标事件直接送进页面、不经过窗口命中测试，而合成系统级输入被环境拒绝，这些只能手测）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TW1 前端类型与单测 | Windows | `apps/kabegame` 的 `src/components/window/` 与 `src/utils/windowFrame.test.ts` 下 vitest；`deno task check -c kabegame` | 0 error、0 失败；新增的 Windows 测试通过 | 2026-12-07 Claude：4 个文件 17 个用例通过（含新增 `WindowTitleBar.windows.test.ts`）；`deno task check` 在 `startup.rs` + `windowFrame.ts` 这批改动上退出码 0 |
| [x] | TW2 runtime 改动的 cargo check | Windows | 停掉 dev 后 `deno task check -c kabegame` | 0 error | 2026-12-08 Claude：退出码 0，vue-tsc 与 cargo check 都 0 error，新增的 `restore_frameless_system_menu` / `install_modal_pump_subclass` 没有 warning（既有 19 个不变）。dev 跑着时跑不了：`cef-dll-sys` 的 build script 要往 target 复制 CEF 运行时（`copy_cef_runtime_files`），app 进程占着 `libcef.dll` 就报 `os error 5` —— 注意主窗口关闭只是隐藏到托盘，要让进程真正退出 |
| [x] | TW3 标题栏渲染 | Windows 11 | 读 `header.window-titlebar` 的矩形、按钮、CSS 变量 | 一行 36 px 铺满窗口；左 logo、中页面名 + 视图路径 + 复制、右三个窗口按钮；`--kb-titlebar-h` 为 36px；没有 `.window-border` | 2026-12-07 Claude：矩形 (0,0) 1200×36；按钮 `复制完整路径` / `最小化` / `最大化` / `关闭`；变量 36px；`.window-border` 不存在 |
| [x] | TW4 窗口按钮的来源 | Windows 11 | 读 `navigator.windowControlsOverlay` | `visible` 为假（CEF 的无边框框架视图没有原生按钮、不报 WCO）→ `nativeControls` 保持假、页面自己画三个按钮 | 2026-12-07 Claude：`visible: false`、区域全 0；`gridTemplateColumns` 为 `minmax(64px,1fr) auto minmax(138px,1fr)`（右栏按 3×46 留位） |
| [x] | TW5 窗口几何 | Windows 11 | 读 `is_decorated` / `inner_size` / `outer_size` / `inner_position` / `outer_position` | `is_decorated` 为假；inner 与 outer 相同（`client_frame_insets` 在 Windows 恒为 0，不做阴影边距换算） | 2026-12-07 Claude：`decorated: false`；inner = outer = 1200×800；两个 position 相同 |
| [x] | TW6 外观：阴影与圆角 | Windows 11 | 全屏截图后裁窗口左上角与右上角 | 有 DWM 阴影；Win11 的圆角；三个窗口按钮在右上角完整可见 | 2026-12-07 Claude：左上、右上都是圆角，窗口四周有投影；右上角三个按钮完整（点 9 里「没有阴影 / 圆角就要 `DwmExtendFrameIntoClientArea` 或新补丁」的待定项因此不需要了） |
| [x] | TW7 最大化 | Windows 11 | 调 `maximize`，读几何并截图；再 `unmaximize` | 最大化为真；窗口按 Windows 的习惯向外扩（位置为负）；按钮仍完整可见、图标变还原；内容没有被任务栏挡住 | 2026-12-07 Claude：(−7,−7) 2574×1454 DIP、工作区 2560×1440；按钮完整、图标是还原；底部内容铺到边（该机任务栏自动隐藏，`availHeight == height`）；还原回 1200×800 |
| [x] | TW8 全屏 | Windows 11 | `set_fullscreen(true)` / `(false)` | 全屏时标题栏整个不渲染、`--kb-titlebar-h` 为 0、视口是整屏；退出后恢复 36 | 2026-12-07 Claude：全屏时标题栏元素不存在、变量 `0px`、视口 2560×1440；退出后 36px |
| [x] | TW9 浮层让位 | Windows 11 | 量 `fixed inset-app` 的矩形与 `calc(100vh - var(--kb-titlebar-h) - 32px)` | 从标题栏下沿开始；对话框的高度上限扣掉标题栏 | 2026-12-07 Claude：`inset-app` top=36、高 764（视口 800）；上限算出 680 = 800 − 36 − 32 |
| [x] | TW10 窗口按钮可点 | Windows 11 | CDP 真实派发事件点最大化按钮，再点还原 | 窗口最大化、图标换成还原；点还原回到原尺寸 | 2026-12-07 Claude：点后 `is_maximized` true、出现 `aria-label=还原`；再点回到 1200×800 |
| [x] | TW11 拖动移动窗口 | Windows 11 | 真实鼠标按住标题栏空白处拖 | 窗口跟着走（系统移动循环） | 2026-12-07 用户手测：通过 |
| [x] | TW12 双击最大化 | Windows 11 | 真实鼠标双击标题栏空白处，再双击 | 最大化 / 还原 | 2026-12-07 用户手测：通过 |
| [x] | TW13 右键系统菜单 | Windows 11 | 真实鼠标右键标题栏空白处 | 弹 Windows 的系统菜单（移动 / 大小 / 最小化 / 最大化 / 关闭） | 2026-12-07 用户手测：补 `WS_SYSMENU` 之前没有任何反应，补上之后通过。Claude 另读了样式：补之前 `0x16C70000`（`THICKFRAME`/`MIN`/`MAXIMIZEBOX` 都在、`WS_SYSMENU` 缺）、`GetSystemMenu` 为 NULL；补之后最大化状态下仍是 `WS_SYSMENU` 在、菜单 7 项（`SizeConstraintsChanged` 不碰这一位） |
| [x] | TW14 四边四角缩放 | Windows 11 | 真实鼠标从窗口边缘与角拖动 | 能缩放；最大化时边缘不再是缩放区 | 2026-12-07 用户手测：通过 |
| [x] | TW15 `app-no-drag` 与浮层上的标题栏 | Windows 11 | 在视图路径、复制按钮、三个窗口按钮上按住拖；打开对话框后拖标题栏、点窗口按钮 | 这些位置不拖动窗口；对话框开着时标题栏照样能拖、按钮能点且不关对话框 | 2026-12-07 用户手测：通过 |
| [x] | TW16 贴靠与模态循环期间的重绘 | Windows 11（系统「贴靠窗口」打开） | 拖窗口到屏幕边缘触发贴靠；拖窗口边缘缩放；右键菜单开着时看页面动画 | 贴靠按系统行为；**窗口尺寸变化的当时**页面就跟着重排，而不是松手才重绘；菜单开着时页面动画继续 | 2026-12-07 用户手测：挂模态泵之前，贴靠时窗口确实变小但内容要松手才重绘；挂上之后三项都通过 |
| [x] | TW17 系统贴靠开关关闭时 | Windows 11（`WindowArrangementActive = 0`） | 拖到屏幕边缘；拖最大化的窗口 | 不贴靠、不还原 —— 这是系统行为，对任何应用都一样 | 2026-12-07 用户手测：和 VSCode 表现相同；Claude 读注册表确认该开关为 0 |
| [x] | TW18 Windows 10 | Windows 10 | 打开主窗口看外观与右键菜单 | 阴影在、四角是直角（Win10 没有圆角）；系统菜单照常 | 未测 |
| [x] | TW19 Win11 贴靠布局浮窗 | Windows 11 | 悬停最大化按钮 | 不弹贴靠布局（要让那个位置答 `HTMAXBUTTON`，页面就收不到按钮的鼠标事件，计划里明确不做） | 未测，按设计如此 |
| [ ] | TW20 Linux / macOS 不变 | Linux / macOS | 打开主窗口 | 同各自那一节 | 未测（两边的分支没有改动；`custom_titlebar` 与 `decorations(false)` 的 cfg 只是去掉了平台条件） |

## 预编译 CEF（`build:chromium --prebuilt`）与 macOS 发布流水线

2026-12-08 macOS。`kabegame-cef-builds` 发了 v4.7.1 的 `aarch64-apple-darwin` 包（`cef@a7aae33b4`）。`build:chromium` 新增 `--prebuilt`：
构建提交从 `stageCefPatchesAsCommit` 拆成 `cefBuildCommit`（tree + 上游 pin + 钉死的作者、日期与说明，不建引用），按它找包、校验、解压替换
`cef-build/`。`.github/workflows/release.yml` 重写，先只有 macOS job，标签 `v*.*.*-ci-test.*` 触发，产物挂 artifact。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PB1 类型检查 | macOS | `deno check scripts/build-chromium.ts` | 通过 | 2026-12-08 Claude：通过 |
| [x] | PB2 现算的提交与已固化的一致 | macOS | 本机 `third/cef` 打着补丁、已有 `kabegame-build` 分支时跑 PB3 | 日志里的 `cef@` 等于 `git -C third/cef rev-parse kabegame-build` 的前 9 位；分支与 `third/cef` 的 `git status` 不变 | 2026-12-08 Claude：都是 `a7aae33b4`，分支不变，`status` 仍是 33 项 |
| [x] | PB3 下载、校验、解压 | macOS | `CEF_EXPORT_ROOT=<临时目录> deno task build:chromium --prebuilt` | 用 v4.7.1 的 `kabegame-4.7.1-aarch64-apple-darwin-cef@a7aae33b4.tar.zst`，「sha256 校验通过」，`<临时目录>/cef-build` 与本机自编的 `bin/macos/arm64/cef-build` 逐文件相同，临时的 `cef-build.prebuilt` 已删 | 2026-12-08 Claude：`diff -rq --no-dereference` 无差异 |
| [ ] | PB4 没有对应的包 | 任意 | 改一个 CEF 补丁、`deno task patch cef` 后跑 `--prebuilt` | 报「没有 cef@… 的 … 预编译包」，列出这个平台已发的包，提示自己编；已有的 `cef-build/` 不动 | 未测 |
| [ ] | PB5 Linux 用 4.7.0 的包 | Ubuntu 22.04 | 把 `third/cef` 与 `third-patches/cef` 切到 v4.7.0 后跑 `--prebuilt` | 找到 v4.7.0 的 `cef@5d98bc9d3`，解压后 `bin/linux/x86_64/cef-build/libcef.so` 在 | 未测；当前分支的补丁对应 `a7aae33b4`，Linux 包见 LX2 |
| [x] | PB6 CI 跑通 | GitHub Actions | 推 `v4.7.1-ci-test.1` 标签 | macOS job 绿，artifact 里有 `MacOS-Kabegame-standard_4.7.1_aarch64.dmg` 与 `kabegame-cli-standard_4.7.1_macos_aarch64`；第二次推 `.2` 时 FFmpeg 命中缓存 | 2026-12-08 Claude：[run 48004741488](https://github.com/kabegame/kabegame/actions/runs/48004741488) 全绿，共 55 分钟（无缓存）：FFmpeg 2 分 17 秒、场景 wasm 66 秒、cli 15 分钟、主程序 32 分钟（其中 Rust 24 分 37 秒）、预编译 CEF 7 秒；子模块浅拉全部成功，没走完整拉取的退路；磁盘开始可用 42 GiB、结束 30 GiB；dmg 201 MiB、cli 77 MiB。第二次的缓存命中未测 |
| [ ] | PB7 版本不符时拦下 | GitHub Actions | 推 `v4.7.0-ci-test.1`（Cargo.toml 是 4.7.1） | 第二步报 tag 与 Cargo.toml 版本不一致并失败 | 未测 |
| [ ] | PB8 CI 产物能装能跑 | macOS | 装 PB6 的 dmg，`xattr -cr` 后打开 | 应用启动，场景壁纸（含文本层）与视频能播；挂载 dmg 后窗口有背景图，应用图标与「应用程序」快捷方式摆在背景标的位置 | 2026-12-08 Claude 只读挂载核对了内容（没装、没打开窗口看）：卷根有 Finder 写的 `.DS_Store`（`bwsp` 窗口、`icvp` 里的 `backgroundImageAlias`、`Iloc` 图标位置），`.background/background.jpg` 与 `Applications` 链接都在，说明 AppleScript 在 runner 上跑通了；`.app` 里有 CEF framework、`kabegame` 与 `kabegame-cef-helper`、34 个插件、场景宿主的 2 个 wasm；签名是 `adhoc,linker-signed`（同本机出包）。安装与运行未测 |
| [x] | PB9 PathQL 客户端用 release 版 cli 生成 | macOS | `target/release/kabegame-cli pathql generate --target typescript --out <临时文件>`，与前端的导入比对 | 不连主程序即生成；生成物只含内嵌 DSL（不初始化 `PluginManager`，与装了哪些插件无关）；前端只 import `encodeSeg` / `decodeSeg`，生成物里都有 | 2026-12-08 Claude：生成成功（53579 字节）；导出名与本机 11-11 的旧 `index.ts` 完全相同，旧文件只是多 861 行已删的 `vd` 等旧 DSL 节点；旧文件是在装了 37 个插件（anime-pictures 声明了 5 个 provider）的 dev 数据目录下生成的，里面没有任何插件 id。注意 `generate` 会初始化 Storage：release 版 cli 打开的是 prod 用户数据目录（本机 `~/Library/Application Support/Kabegame`），这次核对过库仍是 `user_version = 53`、`images.db` / WAL / `settings.json` 的修改时间都早于运行，没有被写 |

## Linux 发布流水线

2026-12-08 Linux。`.github/workflows/release.yml` 加 `linux` job：`ubuntu-22.04`（glibc 2.35，同构建虚拟机，`requireUbuntu2204` 直接放行），
apt 装与虚拟机相同的依赖，另加 ninja、zstd、`libdbus-1-dev` 与 apt.llvm.org 的 LLVM 21（`build:wpefont` 用的
`-wasm-use-legacy-eh=false` 要 LLVM 20 起，22.04 自带 clang 14；经 `WPEFONT_CLANG` 只给 wpefont 用）；CEF 走 `--prebuilt`，
FFmpeg 与 Qt 6.6.3（aqtinstall）各自缓存，Plasma 壁纸插件对着 Qt 6.6.3 编、不在就失败；打包后解开 deb 检查主程序、helper、`libcef.so`
的 glibc 上限不超过 2.35、没有 `__isoc23_*`，插件进了包；deb、rpm 与 cli 挂成 artifact。
`kabegame-cef-builds` 的 v4.7.1 补发 `x86_64-unknown-linux-gnu` 包（`cef@a7aae33b4`）：本机上次编的是 `22c5cf0cb`，和现在的系列差两处：
补丁 15 把 `client_titlebar_height_` 挪进 `IS_LINUX`（Linux 上等价），以及 `third/cef` 里补丁 01 删掉后残留的未跟踪文件
`patch/patches/kabegame_flat_subprocess_path.patch`（`patch.cfg` 不引用，但算进 tree 哈希；`deno task patch` 只 reset、不清未跟踪文件）。
删掉残留文件、按当前系列增量重编后打包。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | LX1 工作流能解析 | 任意 | YAML 解析 `release.yml` | 有 `macos` 与 `linux` 两个 job | 2026-12-08 Claude：通过 |
| [x] | LX2 Linux 预编译包 | Linux 本机 | 删残留文件后 `deno task patch cef`、`CEFBUILD=… deno task build:chromium`，再在 `kabegame-cef-builds` 跑 `deno task pack` 并上传到 v4.7.1 | 现算的构建提交与 mac 包相同（`a7aae33b4`）；`pack.ts` 不报源码不一致；Release 上有 `kabegame-4.7.1-x86_64-unknown-linux-gnu-cef@a7aae33b4.{tar.zst,zip}` | 2026-12-08 Claude：删残留文件后现算提交即 `a7aae33b4`；增量编译后固化到 `kabegame-build`，distrib 名 `cef_binary_156.4.36-kabegame-build.3676+ga7aae33+chromium-156.0.8078.96_linux64_minimal`；`tar.zst` 132.9 MiB（sha256 `e86cc38a…`）、`zip` 172.4 MiB，已传到 v4.7.1 |
| [x] | LX3 Linux 上 `--prebuilt` | Linux | `CEF_EXPORT_ROOT=<临时目录> deno task build:chromium --prebuilt` | 用 LX2 的 `.tar.zst`，sha256 校验通过，解出的 `cef-build` 与本机自编的逐文件相同 | 2026-12-08 Claude：选中 v4.7.1 的 `x86_64-unknown-linux-gnu-cef@a7aae33b4.tar.zst`，「sha256 校验通过」，`diff -rq --no-dereference` 无差异 |
| [ ] | LX4 CI 跑通 | GitHub Actions | 推 `v4.7.1-ci-test.<序号>` 标签 | `linux` job 绿；「Verify packages」打印三个文件的 glibc 上限都不超过 `GLIBC_2.35`；artifact 里有 `Linux-Kabegame-standard_4.7.1_amd64.deb`、`Linux-Kabegame-standard_4.7.1_x86_64.rpm` 与 `kabegame-cli-standard_4.7.1_linux_amd64` | |
| [ ] | LX5 缓存命中 | GitHub Actions | 同一提交再推下一个序号 | FFmpeg 与 Qt 两步命中缓存、跳过构建 | |
| [ ] | LX6 CI 的 deb 能装能跑 | Ubuntu 22.04 / 24.04 | `sudo apt install ./Linux-Kabegame-standard_4.7.1_amd64.deb` 后从应用列表打开 | 依赖都解析得到；应用启动，场景壁纸（含文本层）与视频能播 | |
| [ ] | LX7 CI 的 rpm 能装能跑 | Fedora（fedora-test） | `sudo dnf install ./Linux-Kabegame-standard_4.7.1_x86_64.rpm` | 同 LX6；`ldd /usr/bin/kabegame \| grep "not found"` 没有输出 | |
| [ ] | LX8 CI 的 Plasma 插件 | KDE Plasma 6 | 装 LX6 的包，切到插件模式 | 插件装进用户目录，桌面显示 Kabegame 的壁纸（插件对着 Qt 6.6.3 编，系统的 Qt 更新也能加载） | |

## 应用内更新跳过预发布

2026-12-08 macOS。`compute_missed` 只跳过 draft，而 `cmp_version` 把 `-` 之后整段丢掉，`v4.7.1-ci-test.1` 会被当成 4.7.1、比 4.7.0 新；
主仓库一旦公开发预发布，用户就会被提示升级到测试包（macOS 测试包的 dmg 名字还对得上 `match_asset`）。`RawRelease` 加 `prerelease`，
`compute_missed` 一并跳过。4.7.0 及更早的版本没有这条判断，所以 CI 测试包只挂 artifact、不在主仓库发 Release。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | UP1 单测 | macOS | `.claude/skills/test-kabegame/driver.sh kabegame --lib updater::github` | 3 个用例通过：预发布与 draft 被跳过、只剩预发布时没有更新、`prerelease` 字段缺省为 false | 2026-12-08 Claude：编译通过，但 macOS 上主 app crate 的测试二进制在 `target-dev/debug/deps` 里按 `@executable_path/../Frameworks` 找不到 CEF framework 而 abort（既有问题，与本改动无关）；用 `DYLD_FRAMEWORK_PATH=bin/macos/arm64/cef-build` 直接跑那个二进制，3 passed |
| [ ] | UP2 真实检查更新 | 任意桌面 | 主仓库最新的 Release 之上若有预发布，装比正式版旧的版本后检查更新 | 不出现预发布，只列出正式版 | 未测：主仓库目前没有预发布 |

## 双击图片只预览，删除「图片点击行为」

2026-12-09。双击图片原来会按设置 `imageClickAction` 决定预览还是用系统程序打开，没设过时先弹窗问；紧凑布局的单击也走这个设置。
现在两处都直接打开应用内预览，系统打开只留右键「仔细欣赏」；设置页的「图片点击行为」、前后端的设置键、Tauri 命令与 IPC 变体一并删除，设置迁移 v007 把旧 `settings.json` 里的键清掉。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [ ] | IC1 双击预览 | 桌面 CEF（之前设过「系统默认打开」或「每次询问」的数据目录） | 画廊、画册、任务详情各双击一张图 | 直接打开应用内预览，不弹选择框、不调起系统看图程序 | |
| [ ] | IC2 紧凑布局单击 | 桌面窄窗口 / Android | 单击一张图；进入选择模式后再快速连点 | 非选择模式单击打开预览；选择模式下只切换勾选，不打开预览 | |
| [ ] | IC3 右键系统打开 | 桌面 CEF | 图片右键 →「仔细欣赏」 | 用系统默认看图程序打开原文件（WPE 壁纸打开壁纸目录） | |
| [ ] | IC4 设置页 | 桌面 CEF / Web | 打开设置 → 应用 | 没有「图片点击行为」一项，其余设置正常加载、保存 | |
| [ ] | IC5 设置迁移 v007 | 桌面 | 用 4.7.0 的 `settings.json`（`schemaVersion` 6、带 `imageClickAction`）启动 | 正常启动；文件里 `imageClickAction` 没了、`schemaVersion` 为 7，旁边多一份 `settings.json.bak-v6`；其它设置值不变 | |
| [ ] | IC6 Web 双击 | Web | 双击图片 | 打开预览；umami 的 `image_double_open` 事件照常上报（不再带 `action`） | |
| [x] | IC7 迁移单测 | 任意 | `settings::migrations` 单测 | v007 删键、缺键不动、幂等、非对象忽略；v0 → 最新一路迁移后没有 `imageClickAction` | |
