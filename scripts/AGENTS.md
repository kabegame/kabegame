# AGENTS.md

本文件适用于 `scripts/**`，并集中记录仓库顶层命令的详细用法。

## 命令详细指南

所有顶层命令都通过 `scripts/run.ts`（基于 Tapable 的构建系统）执行，并使用 `deno task` 运行（Deno 2.9.0；克隆仓库后，请先运行 `deno install && deno task prepare`）。

### 开发
```bash
deno task dev -c kabegame                  # 启动开发服务器（Vite + Tauri，端口 1420）
deno task dev -c kabegame --mode local     # 开发模式，所有插件均在本地打包
deno task dev -c kabegame --mode android   # Android 开发模式
deno task dev -c kabegame --data prod      # 使用系统数据目录开发（而非仓库内的 .kabegame/debug/）
deno task dev:frontend            # 仅启动前端（不含 Tauri，端口 1420）
```

桌面三平台的 `deno task dev -c kabegame` 统一走 `tauri dev`；`kabegame-cef-helper` bin 在 dev 下由 ComponentPlugin `beforeBuild` 在主程序编译前先行构建（`tauri dev` 走 `cargo run`，无法同调用多编一个 bin）；build 下由 tauri.conf.json 顶层 `bins`（fork patch 09，见 cocs/tauri/TAURI_CLI_FORK.md）驱动 `tauri build` 随主编译一并产出——cargo 收到逐个 `--bin` 而非 `--bins` 全量（cef-example 不进 release），Windows 的 helper 由 NSIS 原生装到安装根（不再 stage 进 resources/bin）。CEF framework 为构建期直链（`third/cef-rs` fork），经 `target/Frameworks` 符号链接（cef-dll-sys 自动创建，指向 `CEF_PATH`）由 dyld 解析；helper 是 exe 旁的扁平 `kabegame-cef-helper`，三平台一致。

场景宿主 `apps/wpe-scene`（P3-0）：桌面 dev / build 不带 `--skip vue` 时由 `WpeSceneHostPlugin` 先构建（宿主的 vite build 与 vitest 开始前先确保 wpesl2wgsl / wpefont 两个 wasm 是最新的并拷进 `src/`，见 `apps/wpe-scene/wasmDeps.ts`）；Android / Web 不构建，Android 还会删掉 `resources/wpe-scene` 的 prod 残留，免得被注入 APK。dev 用 `--mode development` 直接写进 `<target>/debug/resources/wpe-scene`（不经 tauri-build 复制，改宿主后跑 `deno task --cwd apps/wpe-scene build --mode development` 或带同一 mode 的 `watch`、重载 iframe 即生效，不重编 Rust），并删掉 `src-tauri/kabegame/resources/wpe-scene` 的 prod 残留；build 写进 `src-tauri/kabegame/resources/wpe-scene` 随安装包分发。见 `cocs/wpe/scene/HOST.md`「场景宿主」。

Plasma 壁纸插件 `src-tauri/kabegame/packages/kabegame-plasma-wallpaper-plugin/`（Linux 插件模式）：`deno task build:plasma-plugin` 用 cmake 构建 C++ QML 模块、拼出 KPackage 到 `bin/linux/<arch>/plasma-wallpaper-plugin-build/package/org.kabegame.wallpaper`（架构子目录，OSPlugin 清暂存目录时不删）。Linux standard 的 dev / build 由 `PlasmaWallpaperPlugin` 拷进 resources（dev 直接写 `<target>/debug/resources/plasma-wallpaper` 并删掉 prod 残留，build 写 `src-tauri/kabegame/resources/plasma-wallpaper`）；其它平台与 Android 删掉 prod 残留；没有产物只告警。改了插件要加 `REVISION`；用户的 Qt 不能比构建时的旧，出货要对着 Qt 6.6 构建：`--qt <Qt 安装前缀>` 指向 Qt 官方二进制装的 6.6（如 `~/Qt/6.6.3/gcc_64`），不带时用系统 Qt、只适合开发；CMake 构建目录按系统与 Qt 分开（`cmake-r<修订>-<系统>-<Qt>`），见插件 README「构建与分发」。

### 构建
```bash
deno task b                            # 构建全部组件（kabegame + kabegame-cli）
deno task b -c kabegame                    # 仅构建主应用
deno task b -c kabegame --skip cargo       # 仅构建 Vue
deno task b -c kabegame --skip vue         # 仅构建 Cargo
deno task b --release                  # 将产物复制到 release/
deno task b -c kabegame --mode android     # 构建 Android APK/AAB（除非传入 --target/-t，
                                       # 否则 mode-plugin 会注入 --target aarch64；packages/kabegame-android 的 RustPlugin.kt 仅有 arm64 flavor）
deno task build:web                    # Web 发布版（demo.kabegame.com）：宿主机负责构建全部 JS（Vite 的 dist-kabegame-web
                                       # + 插件 .kgpg），docker（linux/amd64）通过 --skip vue 仅构建 Rust。
                                       # 前端输出目录按模式区分，必须保持独立：web →
                                       # dist-kabegame-web/（由 src/web_assets.rs 中的 include_dir! 嵌入），
                                       # desktop/android → dist-kabegame/。共用目录会导致桌面构建在宿主机与
                                       # 容器步骤之间悄然覆盖 Web 包。
                                       # 切勿在 x86_64 模拟容器中执行 JS 构建：Rosetta-for-Linux
                                       # 会在不报错的情况下把所有 V8 double 截断为整数部分（0.96→0），
                                       # 从而悄然破坏 sass/rollup 输出。参见脚本头部和 compose 文件。
                                       # 生产 web 构建的 Vite base 指向 https://cdn.kabegame.com/web/；
                                       # bash scripts/deploy-web.sh 先把 dist-kabegame-web/（除 index.html）
                                       # 传到 OSS 挂载目录、校验入口脚本 MIME，再换二进制。
                                       # 见 cocs/web/CDN_MEDIA.md。
```

对于仅含 Cargo 的 `kabegame-cli` 组件，`deno task b` 默认执行 **debug** 构建；传入 `--release` 才会执行 release 构建。主应用的桌面端/Android 构建始终通过 `tauri build`，无论是否传入 `--release` 都是 release 构建。

`kabegame-cli` 启用了 `kabegame-core` 的 `plugin-runtime`、`ipc-client` 和 `ipc-server` feature。`plugin run <id|path.kgpg>` 优先在同数据目录的主程序中执行（因此 app 模式支持 WebView）；回退本地模式时才在 CLI 进程初始化任务与事件运行时、执行 V8 插件。两种模式都支持已安装 id 与临时 `.kgpg` 路径，并在固定进度条上方渲染任务日志。CLI 没有运行时 `--data` 参数，数据目录只由构建时的 `kabegame_data` cfg 决定：插件开发请用 `deno task b -c kabegame-cli`（不带 `--release` 默认即 `--data dev`）构建并搭配 `kabegame-plugin` skill；需要强制隔离运行时加 `--via local`。参见 `apps/docs/src/content/docs/reference/cli.md` 与 `cocs/cli/CLI_IPC.md`。

在 macOS 上，两个二进制文件都是位于 `target/<profile>` 中的扁平 Cargo 产物；CEF framework 通过 cef-dll-sys 创建的 `target/Frameworks` 符号链接进行解析。裸跑时 Chromium 到 exe 旁找 ANGLE，所以 `OSPlugin` 在 dev / start 前把 `libEGL.dylib`、`libGLESv2.dylib` 软链到 `target/<profile>`（缺了会退回软件合成，WebGL 与 WebGPU 都不可用）；打包版是 `.app`，走 framework 的 `Libraries`。参见 `src-tauri/tauri-runtime-kbcef/README.md`。

### 类型检查
**用 `check-kabegame` skill**（`.claude/skills/check-kabegame/`），不要手敲这些命令。
它包装 `deno task check`，落盘日志并从几百行 warning 里摘出真正的 error：
（vue-tsc 经 node 运行——`deno task` 下 vue-tsc 会退化为原版 tsc、静默漏掉所有 `.vue` 错误，详见该 skill 的 `SKILL.md`。）

```bash
.claude/skills/check-kabegame/driver.sh              # vue-tsc + cargo check
.claude/skills/check-kabegame/driver.sh --skip cargo # 只查前端类型（秒级）
.claude/skills/check-kabegame/driver.sh --skip vue   # 只查 Rust
```

Android（`--mode android --skip vue`）使用 fork 版的 `cargo tauri android check`（NDK
工具链来自 cargo-mobile2，与构建保持一致），需要环境中的 NDK + `deno task build:ffmpeg
--target android` + `bin/android/arm64/rusty_v8-build/` V8 产物；详细信息与注意事项见该 skill 的 `SKILL.md`。

### 测试
统一入口是 **`deno task test -c <组件>`**，同时覆盖后端 cargo test 与前端 vitest，
用 `--skip vue` / `--skip cargo` 各自关掉一侧（与 `deno task check` 同约定）。

**后端**：**用 `test-kabegame` skill**（`.claude/skills/test-kabegame/`），
不要手敲裸 `cargo test`（缺 FFmpeg/CEF 环境变量会编译失败）。

```bash
.claude/skills/test-kabegame/driver.sh kabegame-core --lib kgpg   # 按名过滤 core 单测
.claude/skills/test-kabegame/driver.sh kabegame-cli               # cli 全部测试
```

driver 封装了 `deno task test -c <crate> --skip vue`（crate：kabegame | kabegame-cli |
kabegame-core），剩余参数自动补 `--` 传给 cargo test；全量套件没有既有失败（2026-11-28
Linux 上三个 crate 都是 0 失败），看到失败就是真问题。验证改动按名过滤更快，改到进程级单例的
初始化时跑一遍全量（带 `--no-fail-fast`）。它固定只跑 Rust——把前端混进来会污染它按
`N passed` 累加的汇总。

**前端**（vitest）：

```bash
deno task test -c kabegame --skip cargo             # 依次跑 apps/kabegame 与 apps/wpe-scene 的 Vitest（Android / Web 模式只跑前者）
deno task --cwd apps/kabegame test:watch            # watch 模式，改哪跑哪
```

前端测试覆盖 `apps/kabegame` 应用和独立的纯 TS 场景宿主 `apps/wpe-scene`；
`kabegame-core` 现在只是 Rust crate `src-tauri/kabegame-core`，没有前端那一半。

测试文件就近放（`src/**/*.test.ts`）。应用包的 `vitest.config.ts` 从
`vite.config.pub.ts` 取 `define` / `resolve` / `css`，平台常量由 ModePlugin 注入；
纯 TS 的 `apps/wpe-scene` 用自己的 node 环境配置，不加载 UnoCSS。
新增前端包要接测试时，在 `Component.feTestDirs` 登记目录、给 package.json 补 `test`
脚本，并按实际运行环境配置 `vitest.config.ts`。

### 产物目录隔离（`CARGO_TARGET_DIR`）

| 命令 | cargo 产物目录 |
|---|---|
| `deno task b` | `target/` |
| `deno task dev` / `start` / `check` / `test` | `target-dev/` |
| rust-analyzer（VSCode 后台 `cargo check`） | `target/rust-analyzer/`（`.vscode/settings.json` 的 `rust-analyzer.cargo.targetDir`，**该文件被 gitignore，要各自在本地配**） |

由 `scripts/target-dir.ts` 在 `scripts/run.ts` 的第一个 import 里按命令注入（显式设了
`CARGO_TARGET_DIR` 时一律以它为准），之后统一经 `scripts/paths.ts` 的 `TARGET_DIR` 分发。

**macOS / Linux 靠 tauri 补丁 20**：上游 Tauri 只在 exe 目录形如 `target/<profile>` 或
`target/<triple>/<profile>` 时把它当开发态、用 exe 目录作 resource 目录，否则按安装包去找
`../Resources` / `/usr/lib/<name>`：macOS 上 `pathes` 插件初始化就 panic（`Failed to resolve resource dir: unknown path`），
Linux 不 panic、静默落到 `/usr/lib/<productName>/resources`，症状是场景宿主报 `scene host is not built`。
`third-patches/tauri/20-tauri-utils-cargo-target-dir.patch` 让它也认 `CARGO_TARGET_DIR` 指的目录
（`cargo run` 把这个变量传给 exe）。Windows 不看目录名，只在 Windows 上验不出来；直接从 Finder / 终端裸跑
`target-dev/debug/kabegame` 而不带 `CARGO_TARGET_DIR` 时仍会这样，要经 `deno task dev` / `start`。

**为什么要分开**：cargo 把 build script 读到的环境变量值记进 fingerprint，值一变就
`EnvVarChanged` → build script 重跑 → 依赖它的整个 crate 连同全部 bin 重编重链。而这些命令
注入的环境**本来就不同**（`KABEGAME_DATA` 按 `--release` 取值、`build` 还会往 RUSTFLAGS 加
`-Awarnings`），共用一个 `target/` 时就会来回掀翻：

- `KABEGAME_DATA` → `kabegame` / `kabegame-core` 的 build script → 两个 crate +
  `kabegame.exe` + `kabegame-cef-helper` 全量重编
- `CEF_PATH` → `cef-dll-sys` → `cef` → `tauri-runtime-kbcef` → `kabegame-cef-helper` 重链
- `FFMPEG_INCLUDE_DIR` / `FFMPEG_PKG_CONFIG_PATH` → `rusty_ffmpeg` → `rsmpeg` →
  `kabegame-core` 全量重编

排查时把 `CARGO_LOG=cargo::core::compiler::fingerprint=info` 加到 cargo 环境，日志会直接
报出 `dirty: EnvVarChanged { name, old_value, new_value }` 和 `stale: changed <文件>`。

代价是每个目录各存一份依赖产物（CEF / V8 / FFmpeg 都不小），换来的是「改完代码 → check →
dev」不再每轮全量重编。

**预先构建好的工具不跟着隔离走**。打包 `.kgpg` 用的 `kabegame-cli` 由 `deno task b -c kabegame-cli`
（build 命令）产出，固定在 `target/`；dev / check / test 流程只是拿来用，所以 `target-dir.ts` 在注入
`target-dev` 的同时用 `KABEGAME_CLI` 把它指回 `target/release`（没有就退 `target/debug`）。
`src-crawler-plugins/package-plugin.ts` 默认按 `CARGO_TARGET_DIR` 找 cli——那是给
`CARGO_TARGET_DIR=target-22` 的隔离构建准备的（那种场景下 cli 确实同处一个 target），不指回去的话
dev 启动时的插件打包会报「找不到 cli `target-dev/release/kabegame-cli.exe`」。
`kabegame-plugin` skill 用的也是 `target/debug/kabegame-cli`，路径不变。

反过来，fork 的 `cargo-tauri`（`TauriCliPlugin`）**要**跟着隔离走：它是构建环节的一部分，和主构建
共享依赖产物，各目录内自洽才不会被 `-Awarnings` 之类的差异掀翻，代价只是 `target-dev` 里多编一份。

### 数据目录模式（`--data`）
- `dev`（所有不带 `--release` 的命令的默认值：`dev` / `b` / `start` / `check` / `test`）：使用仓库内的 `.kabegame/debug/data`、`.kabegame/debug/cache` 和 `.kabegame/debug/tmp` 目录——与已安装应用隔离
- `prod`（只在带 `--release` 时成为默认值）：使用系统用户数据目录（Windows 上为 `%LOCALAPPDATA%\Kabegame`，Linux/macOS 上为 `~/.local/share/Kabegame`）
- 默认值按 `--release` 而不是按命令区分，是为了让同一个 cargo profile 下所有命令的 `kabegame_data` cfg 一致：值一变，`kabegame` / `kabegame-core` 的 build script 就 `EnvVarChanged`，两个 crate 连同 `kabegame.exe` / `kabegame-cef-helper` 全量重编
- 开发时使用 `--data prod` 可针对实际安装数据进行测试；release 构建中使用 `--data dev` 可实现 CI/测试隔离
- 由 `src-tauri/{kabegame-core,kabegame}/build.rs` 注入的 `kabegame_data` Rust cfg 控制

### 其他

#### 嵌套 GNOME Shell

`scripts/gnome-nested.sh [WxH ...]` 在当前桌面会话里开一个窗口里的 GNOME Shell（GNOME 49 起 `--devkit`，
要 `mutter-dev-bin`；更早 `--nested`），开发 GNOME 支持时不用注销；每个 `WxH` / `WxH@R` 一块虚拟屏（只对 49+）。
`scripts/gnome-nested.sh run <命令...>` 在开着的嵌套会话里跑程序（例如 `deno task dev -c kabegame`）：换成嵌套会话的
`WAYLAND_DISPLAY` 与会话总线、桌面标识换成 GNOME、去掉 KDE 会话变量与 `DISPLAY`。PipeWire 与宿主会话共用。
多显示器、真实桌面层级与输入仍要在真的 GNOME 会话里验收。

#### 四格漫画合成

`python3 scripts/compose-comic.py TL TR BL BR --output-size 3072x2048 --out comic.png`
按左上、右上、左下、右下顺序把四张图放入 `4koma/template.psd`。
依赖 Pillow 与 psd-tools；`--show-regions` 可查看画格坐标。
模板用顶层 `01`–`04` 图层的边界定义画格，底层背景先按画格挖洞，
再叠加最高画格图层上方的可见装饰（包括 `编号1`–`编号4`），最后统一缩放。
编号等前景装饰应放在全部画格图层上方；合成后的装饰不能再次按画格挖洞。

```bash
deno task format                 # Prettier 格式化前端源码（apps/ 与 packages/ 的代码文件）
                                 # 规则见 .cursor/rules/code-formatting.mdc；packages 范围与排除项
                                 # 见 packages/AGENTS.md
deno task format:check           # 同上但只检查不写入（prettier --check），退出码非 0 即有文件不合规
deno task pathql:generate        # 生成 PathQL 客户端 packages/kabegame-pathql-client/index.ts
                                 # 生成方式与入库边界见 packages/AGENTS.md
deno task patch deno             # 将 third/deno 重置到干净基线，然后应用完整补丁序列
deno task patch deno -r          # 将 third/deno 重置到干净基线
deno task patch --all --check    # 试运行所有由补丁管理器管理的 third-patches/* 序列
deno task patch cef --gen --from 05 --out third-patches/cef/06-xxx.patch
                                 # 把 third/cef 工作树里「系列到 05 之外」的剩余改动导出成新补丁；
                                 # 不 reset、只读工作树（临时 GIT_INDEX_FILE）；省略 --out 写 stdout，
                                 # 省略 --from 取系列最后一个，--from none 以纯净基线为底
deno task build:ffmpeg           # 从源码构建 x264（third/x264）+ FFmpeg libav* 库（本机）
                                 # x264 已内置（无需系统 libx264）；Linux 构建使用
                                 # 执行标准/CLI Cargo 构建前必须先运行此命令。
                                 # 输出：bin/{platform}/{arch}/{FFmpeg,x264}-build/（已被 git 忽略）。
                                 # Linux 上仅允许 Ubuntu 22.04（glibc 最低版本 2.35，
                                 # 参见 cocs/build/LINUX_BUILD_WORKFLOW.md）；可用 KB_ALLOW_HOST_BUILD=1 绕过。
CEFBUILD=~/kabegame-cefbuild deno task build:chromium  # 从 third/cef 构建 CEF/Chromium（耗时数小时）。
                                 # 输出：bin/{platform}/{arch}/cef-build/，mode-plugin 在
                                 # dev/check/test/build 中均会将 CEF_PATH 解析到此处。仅有一个
                                 # 构建配置（官方构建 + PGO）
                                 # workspace（约 60GB，已被 git 忽略）必须位于所有 node_modules 之外：
                                 # Chromium 的树内 TS 构建会向上遍历 node_modules，且不识别仓库
                                 # 边界，因此放在本仓库下的 workspace 会将裸导入解析到
                                 # <repo>/node_modules，并导致 //ui/webui/resources/tools/eslint:build_ts 失败。
                                 # 预检保护会拒绝默认 CHROMIUM_DIR（third/chromium/）；
                                 # 参见 src-tauri/tauri-runtime-kbcef/README.md。请用同卷 mv 移动现有 checkout
                                 # （即时重命名，无需复制 60GB）。
deno task build:chromium --prebuilt  # 不编：按 third/cef 打好补丁的源码算出 cef@<提交>（与真编时固化到
                                 # kabegame-build 分支的提交同一个值，见 cefBuildCommit），从
                                 # kabegame/kabegame-cef-builds 的 Releases 找宿主三元组的同名包，
                                 # 按附件 digest 校验 sha256 后解压替换 bin/{platform}/{arch}/cef-build/。
                                 # 只看提交与三元组、不看包名里的 Kabegame 版本；找不到就报已发的包并提示自己编。
                                 # 包格式按本机有什么工具挑：有 zstd + tar 就取更小的 .tar.zst，否则取内容相同的
                                 # .zip（unzip / bsdtar / Windows 的 Expand-Archive），所以 CI 上不必为它装 zstd。
                                 # 有 GH_TOKEN / GITHUB_TOKEN 就带上（放宽 API 限流）。
                                 # CI 的三个桌面平台用它取 CEF。
deno task build:wpesl2wgsl       # 把 src-tauri/wpesl2wgsl（WPE 着色器 → WGSL）编成 wasm，
                                 # 输出 bin/wasm/wpesl2wgsl/wpesl2wgsl.wasm（已被 git 忽略，与平台无关）。
                                 # 需要 rustup 目标 wasm32-unknown-unknown（缺失时报错并给出 rustup target add 命令）；
                                 # 用根 Cargo.toml 的 [profile.wpesl2wgsl]（按体积优化、panic = abort）。
                                 # 不用手动跑：场景宿主的 vite build 与 vitest 开始前都会跑一次（cargo 增量，最新时约 0.5 s）
                                 # 并拷进 apps/wpe-scene/src/wpesl2wgsl/（apps/wpe-scene/wasmDeps.ts）；构建失败只告警、沿用旧产物。
                                 # 见 cocs/wpe/scene/COMPILE.md「着色器翻译器 `wpesl2wgsl`」。
deno task build:wpefont          # 把 FreeType 2.14.3 + HarfBuzz 15.0.0 + msdfgen v1.13 + 胶水 src-tauri/wpefont/wpefont.c、msdf.cpp（场景文本的
                                 # 字体引擎）编成 wasm32-wasip1 reactor，输出 bin/wasm/wpefont/wpefont.wasm（已被 git
                                 # 忽略，与平台无关，约 1.8 MB）。需要子模块 third/freetype、third/harfbuzz、third/msdfgen（缺失时报错并
                                 # 给出 git submodule 命令，版本不对也报错）；首次运行把 wasi-sdk 34 的 wasi-sysroot 与
                                 # libclang_rt 下到 bin/wasm/wpefont/toolchain/ 并解压（scripts/download.ts 的 fetchPinned：
                                 # SHA-256 校验、已有且摘要对就不下载、可续传；网络不稳时手动把两个 .tar.gz 放进去即可）。
                                 # 要带 wasm32 目标的 LLVM clang 与它调得起的 wasm-ld（编译前预检；Ubuntu 的 clang-N 找 wasm-ld-N，装 lld-N）：WPEFONT_CLANG → PATH 上的 clang →
                                 # macOS Homebrew 的 llvm（Apple clang 没有 wasm 后端，要 brew install llvm lld）。
                                 # 每次全量重编（约 1 分钟），不加改变数值结果的优化开关。
                                 # --if-stale：按输入指纹（本脚本、src-tauri/wpefont/ 的源文件、三个子模块的提交与本地改动，
                                 # 记在 bin/wasm/wpefont/wpefont.wasm.inputs.json）判断，没变就直接退出、不碰工具链。
                                 # 场景宿主的 vite build 与 vitest 开始前都以 --if-stale 跑一次并拷进 apps/wpe-scene/src/wpefont/
                                 # （apps/wpe-scene/wasmDeps.ts）；构建失败只告警、沿用旧产物（可能过旧，文本层报 text:engine）。
                                 # 见 src-tauri/wpefont/README.md。
deno task build:ffmpeg --target android  # 通过环境中的 NDK（NDK_HOME 等）交叉编译 aarch64 FFmpeg
                                 # 输出到已被 git 忽略的 bin/android/arm64/FFmpeg-build/（可通过
                                 # 命令重现，不提交）。执行 Android Cargo 构建/检查前必须先运行此命令。
deno task build:v8               # 从 third/rusty_v8 胖树交叉编译 aarch64-linux-android 的 librusty_v8.a（仅 Linux，
                                 # 首次约 15 GB），导出到 bin/android/arm64/rusty_v8-build/（git 忽略）。其余参数交给 cargo build。
                                 # 见 third-patches/rusty_v8/README.md。
deno task build:v8 --prebuilt    # 不编：按 Cargo.lock 的 v8 版本、仓库记录的 third/rusty_v8 提交与补丁内容算出
                                 # rusty_v8@<指纹>，从 kabegame/kabegame-cef-builds 的 Releases 找
                                 # `*-aarch64-linux-android-rusty_v8@<指纹>.tar.zst`，校验 sha256 后解压替换
                                 # bin/android/arm64/rusty_v8-build/。不用检出 third/rusty_v8，宿主不限 Linux；要 zstd + tar。
                                 # .github/workflows/build-android.yml 用它取 V8。
deno task build:v8 --pack        # 核对胖树检出的是仓库记录的提交、补丁都打着、导出的 .a 与胖树产物相同，
                                 # 再打成 .kabegame/release/kabegame-<版本>-aarch64-linux-android-rusty_v8@<指纹>.tar.zst
                                 # （tar 的排序 / 属主 / 时间钉死），打印 sha256；上传到 kabegame-cef-builds 的 Release 由人来做。
```

### 验证流程
**不要运行 `cargo build` / `tauri build` / `deno task b` 来验证改动**——应调用 **`check-kabegame` skill**（`.claude/skills/check-kabegame/driver.sh`，可使用 `--skip vue` / `--skip cargo` 缩小范围）。对于小型改动，编辑器 lint 诊断同样有效。仅在用户明确要求时才进行构建。注意：应用实例运行时，`check` 会以 `os error 32` 失败（`cef-dll-sys` 的构建脚本会将 CEF runtime 复制到 `target/`）——请先终止 `kabegame.exe`。规则见 `.cursor/rules/verify-by-lint.mdc`。

**调试是例外——应实际运行目标。** Lint 无法证明运行时行为。诊断缺陷时：先测量对象的实际状态，再解释症状；跟踪真实调用链，并在每一环验证实际值（尤其是 Rust↔CEF、前端↔Tauri、主进程↔子进程）；优先采用零成本实验（现有二进制文件 + 环境变量 / Chromium `--disable-features=<Name>` / 现有 `[DEBUG-*]` 日志），而不是编辑代码；SQLite / PathQL 查询可设 `KABEGAME_SQL_DEBUG=1`，在 stderr 查看绑定参数已展开的实际 SQL 与每条耗时；在运行实验之前先写下证伪标准；逐字引用源码，不要在引文内嵌自己的注释。结论的成本越高（修补 vendored 库、重建 Chromium、大规模重构），所需的经验证据就应越充分。规则见 `.cursor/rules/debug-empirically.mdc`。
