# tauri-cli fork（third/tauri + third-patches/tauri）

kabegame 使用自有 fork 的 `cargo-tauri`，替代全局安装版。源码是**上游 tauri monorepo**
（[tauri-apps/tauri](https://github.com/tauri-apps/tauri)，submodule 挂载于 `third/tauri`，
pin tag `tauri-v2.12.4`）的 `crates/tauri-cli` 子 crate，fork 差异以 patch 形式存放于
`third-patches/tauri/`（`01`–`05`、`08`、`09` 为 tauri-cli，`06` 为
tauri-runtime / tauri-runtime-wry，`07` 为 tauri-utils，`10`–`13` 为 tauri），构建前先
`deno task patch tauri` 应用。基线 **Tauri 2.12.4 / tauri-cli 2.12.3**。

> 不再有独立的 `kabegame/tauri-cli` fork 仓或 vendored `third/tauri-runtime` 拷贝：
> 这些子 crate 的改动都在同一条 series 里，submodule 保持上游纯净。见
> [third-patches/tauri/README.md](../../third-patches/tauri/README.md)。整个 tauri 栈经
> root `Cargo.toml` 的 `[patch.crates-io]` 指向 `third/tauri/crates/*`，是单一来源。

## 为什么 fork

Android 上有两个本应独立、却被上游 CLI 捆死在 `tauri.conf.json > identifier` 上的身份：

| | Java/Kotlin 包（namespace） | 安卓 id（applicationId） |
|---|---|---|
| 本质 | 编译期类命名空间 | 安装期应用身份 |
| 决定 | 源码目录 `java/<pkg>`、生成 Kotlin 的 package、JNI 绑定、`BuildConfig`/`R` 所在包 | 设备上装成谁（不同 id 并存）、数据目录、`am start -n` 第一段 |

kabegame 需要 identifier 按 mode 变（dev=`app.kabegame.dev` / prod=`app.kabegame`，真机
dev/prod 并存隔离），而 Java 包/源码树固定 `app.kabegame`。stock CLI 做不到：它按
identifier 派生源码目录（不存在则 `exit(1)`）、生成包名，且 auto-launch 传相对形式
`.MainActivity`（被 `am` 按 applicationId 展开 → 类不存在）。

## fork 相对上游的 patch（tauri-cli 共 8 个：01–05、08、09、22）

1. **`TAURI_ANDROID_PACKAGE` 解耦**（`src/mobile/{mod,android/{mod,dev,run}}.rs`）
   - `get_config`：包/目录改按 `android_package`（env 覆盖，未设或空回退 identifier =
     stock 行为）——源码目录存在性检查、`WRY_ANDROID_PACKAGE`（含 Kotlin 关键字转义）、
     `TAURI_ANDROID_PACKAGE_UNESCAPED`、`WRY_ANDROID_KOTLIN_FILES_OUT_DIR`。
   - dev/run 的 auto-launch 改传全限定类名 `{android_package}.MainActivity`，最终
     `am start -n {identifier}/{android_package}.MainActivity`——第一段仍是按 mode 的
     identifier，第二段是 namespace 派生的真实类（与 AGP `applicationIdSuffix` 同原理）。
   - `ensure_init`（`src/mobile/mod.rs`）:「项目过期」检查用来判断 java 源码目录是否存在的
     路径也改按 `android::android_package(app)` 推导。否则 identifier 按 mode 变
     （`app.kabegame.dev`）时，该检查会误判「你修改了 identifier」并要求删 `gen/android`（本仓库在 `packages/kabegame-android`，见第 8 条）重
     `tauri android init`（真机报 “project directory is outdated because you have modified your identifier”）。
2. **`TAURI_NO_WEBKIT_DEPS` 跳过 webkit 打包依赖**（`src/interface/rust.rs`）
   - 设 `1`/`true` 时不注入 deb `libwebkit2gtk-4.1-0` / rpm `libwebkit2gtk-4.1.so.0`
     （kabegame 是 CEF runtime）；并对 `Depends`/`Requires` 保序去重（config 显式项与
     CLI 注入项此前会重复）。替代了原 os-plugin 对 .deb 的 ar/tar 后处理剥除。
3. **`tauri icon` 的 macOS `.icns` 默认留白（dock 缩入）**（`src/icon.rs`）
   - macOS dock / Finder 图标设计规范要求内容四周留白，而 stock `tauri icon` 的 `icns()`
     直接整帧填充画布。fork 新增 `resize_exact_inset()` + 常量 `MACOS_ICON_CONTENT_SCALE`
     （`84.375`）：把源图缩放到内容框（占画布 84.375%）居中放在透明方形画布上，单边缩入
     ≈ **7.81%**（与 `src-tauri/kabegame/icons/check-icon.py` 实测目标值一致）。
   - **仅** `.icns` 生效；`.ico` / Linux png / Android mipmap 仍整帧填充（各有自身规范）。
     源图应为紧贴边缘、无自带留白的方形图标（kabegame 的 `icons/icon.png`、`icons/dev/icon.png`
     内容占比均 100%）。
   - 用法：`third/tauri-cli/target/release/cargo-tauri icon <方形源.png> -o <输出目录>`。
     dev 图标由 `icons/dev/icon.png` 生成（`icon.icns/ico/32/64/128/128@2x`，`icon.png` 保留
     为 1254px 母版）；`tauri.conf.json.handlebars` 按 `isDev` 选 `icons/dev/` 或 `icons/`；
     安卓 dev 启动器图标另复制生成的 mipmap 到 `packages/kabegame-android/app/src/debug/res/mipmap-*`
     （debug 变体覆盖 `src/main/res`，与 `app.kabegame.dev` / “Kabegame Dev” 标签配套）。
4. **`tauri android check` 子命令**（`src/mobile/android/{mod,check}.rs`）
   - 新增 `Commands::Check(check::Options)` + `src/mobile/android/check.rs`：对 Android target
     跑 `cargo check`，**不产 APK/AAB、不跑 `beforeBuildCommand`/前端**。本质是 `build.rs` 裁到
     `first_target.check(...)`（cargo-mobile2 已内置 `Target::check` / `CargoMode::Check`）为止。
   - 复用 cargo-mobile2 的 NDK `Env`：linker 与 `TARGET_CC`/`TARGET_CXX`/`TARGET_AR`
     （`env.ndk.compiler_path/ar_path`）、`ANDROID_NATIVE_API_LEVEL`（来自 `min_sdk`）全部由
     cargo-mobile2 推导——与 `tauri android build` **完全同源**，因此 kabegame 不再在
     `mode-plugin.ts` 手写 target linker/CC/CXX/AR。ranlib 不在其列（cargo-mobile2 不设），仍由 `mode-plugin.ts`
     的 `RANLIB_aarch64_linux_android` 指到 NDK 的 `llvm-ranlib`，供 vendored 的 OpenSSL 用。
   - 动机：让 `deno task check -c kabegame --mode android` 有一条快速类型/借用检查通道，且交叉工具链
     与真实 build 零漂移。FFmpeg / rusty_v8 / bindgen / `PKG_CONFIG_ALLOW_CROSS` 等 kabegame
     特有 env 仍由 `mode-plugin.ts` 注入,随 cargo-mobile2 的 `Env` 作为进程环境透传。

5. **真机 dev 保留 localhost devUrl（adb reverse 全回环，HMR 全双工）**（`src/mobile/android/dev.rs`）
   - stock 的 `run_dev` 只要检测到**物理设备**（serial 不以 `emulator` 开头）就无条件调
     `use_network_address_for_dev_url`,把 localhost devUrl 改写成**局域网 IP**。fork 直接
     删掉这条触发（无 env 门控,恒定行为）:localhost devUrl 原样保留;显式 `--host` 与
     `0.0.0.0` devUrl 仍强制局域网 IP（这两条是使用者显式要求）。
   - 于是后续 gradle `BuildTask` 调的 `android-studio-script` 走 **stock 原有** localhost
     分支（`adb_forward_port`,含设备探测/等待/去重/重试）,自动
     `adb reverse tcp:1420 tcp:1420`。页面 HTTP 与 Vite HMR WebSocket **全部**经 USB 回环
     直达开发机:全双工,不经设备侧代理（Clash 等会破坏对 LAN IP 的 WS Upgrade 半开握手,
     症状为 HTTP 能通但热更新 WS 不通）,且不依赖局域网 IP（换网络无需重渲染 conf）。
   - 配套（主仓库,非 fork）:`component-plugin.ts` 的 `devServerHost` helper 恒返回
     `localhost`（devUrl/CSP）、`KABEGAME_DEV_SERVER_HOST=127.0.0.1`（debug ingest 同走回环）;
     `vite.config.pub.ts` Android 不再覆盖 `origin`/`hmr`（location 派生默认即 localhost:1420）。
   - 注意:Windows 上 stock `DevHost::default()` 为「强制公网地址」（`options.host.0.is_some()`
     恒真）,此 patch 在 Windows 开发机上不生效——kabegame 桌面开发机为 Linux,如需 Windows
     跑 android dev 再议。模拟器行为与 stock 一致（本就走 localhost 分支）。

6. **多 bin 时只自动打包 default-run**（`src/interface/rust.rs` `get_binaries`,patch **08**）
   - stock `get_binaries` 把所有 `[[bin]]`（按 `required-features` 过滤）+ `src/bin/` 目录
     扫描结果全部塞进打包清单,kabegame 的辅助 bin（`kabegame-cef-helper`，历史上还包括
     现已迁到 Cargo examples 的 `cef-example`）
     因此被装进 deb 的 `/usr/bin`——其中 `/usr/bin/kabegame-cef-helper` 的
     rpath=`$ORIGIN` 在 `/usr/bin` 下解析不到 `libcef.so`,本就不可运行,纯属冗余。
   - fork 行为:收集完成后若 bin 数 > 1 **且** Cargo.toml 声明了 `default-run`,清单只保留
     default-run（主 binary）;辅助 bin 需要随包分发时在 bundle files（deb `files` /
     `macOS.files`）里显式声明——kabegame 的 helper 即显式装到
     `/usr/lib/kabegame/kabegame-cef-helper`（与 `libcef.so` 同目录,rpath 可解析,
     Linux release 的 `helper_path()` 硬编码此路径）,源路径经 handlebars `{{targetDir}}`
     尊重 `CARGO_TARGET_DIR`（component-plugin 注入,见 LINUX_BUILD_WORKFLOW 踩坑）。
   - 无 `default-run` 或单 bin 时与上游行为一致。
   - Tauri 2.12 上游已修复「无 path 的 `[[bin]]` 让 `src/bin` 被漏掉」与「被
     `required-features` 关掉的 bin 被重新加回」；本 patch 在上游完整清单上再做
     default-run 收敛。上游新增的两条 fixture 去掉 `default-run`，fork 另有
     `get_binaries_only_keeps_default_run_for_multiple_bins` 回归测试。

7. **顶层 `bins` 配置驱动桌面编译清单（不再 `--bins` 全量编译）**（`crates/tauri-utils/src/config.rs` + `src/interface/{rust,mod}.rs` + CLI 内嵌 `config.schema.json`（含 schema-generator 同名产物）,patch **09**）
   - 注意:CLI 在 serde 反序列化**之前**先按内嵌 JSON schema 校验 tauri.conf.json,漏改
     schema 会报 `Additional properties are not allowed ('bins' was unexpected)`——两处
     (结构体 + schema)必须同 patch。
   - stock 桌面 `tauri build` 恒定给 cargo 传 `--bins`,package 里全部 bin(历史上含
     `cef-example` 这类不出货的示例；现已迁到 Cargo examples)都被编进 release。fork 给 tauri.conf.json 新增**顶层 `bins: string[]`**
     (tauri-utils `Config` 加字段——`deny_unknown_fields` 下不打 patch 则配置解析直接报错;
     运行时嵌入恒为 `None`,仅 CLI 构建期读取):声明了就逐个翻译成 `--bin <name>` 传给
     cargo（配置内去重）;**未声明回退 `get_binaries()` 的打包清单**
     (经 08 过滤,即仅 default-run 主 bin);清单为空回退上游 `--bins`。仅桌面生效
     (mobile 仍走 `--lib`;`tauri dev` 是 `cargo run`,不经此路径)。
   - 已知边界：不对 `build.runner.args` 里原有的 `--bin` 去重；kabegame 不配置
     runner，因此不影响当前构建。
   - **Windows 打包**:`bins` 里的辅助 bin 以非 main binary 挂进 bundle,NSIS 模板原生装到
     `$INSTDIR` 根(主 exe 旁)、卸载时自动删除——kabegame 的 `kabegame-cef-helper.exe`
     因此不再经 resources/bin stage + installer hook 搬运,Windows build 也不再需要
     ComponentPlugin 预构建。macOS/Linux 安装布局各异(`Contents/MacOS`、
     `/usr/lib/kabegame`),仍由 `macOS.files` / deb `files` 显式声明(08 语义不变)。
   - kabegame 接线:`tauri.conf.json.handlebars` 桌面(非 android)渲染
     `"bins": ["kabegame", "kabegame-cef-helper"]`;ComponentPlugin 仅在 **dev** 预构建
     helper(`cargo run` 无法同调用多编一个 bin)。

8. **`TAURI_ANDROID_PROJECT_DIR`：Android 工程目录可以不在 `gen/android`**（`src/mobile/{mod,android/mod}.rs`、`src/icon.rs`，patch **22**）
   - 上游把 Android Studio 工程写死在 `<tauri 目录>/gen/android`：`get_config` 组 cargo-mobile2 的配置时不填
     `project_dir`，落到它的默认值；另有两处自己拼路径（CLI 与 Gradle 之间传参的 `…/.tauri/cli-options-server.json`、
     `tauri icon` 的安卓图标输出目录）。
   - 补丁让这三处都认环境变量 `TAURI_ANDROID_PROJECT_DIR`（相对 tauri 目录；要在 tauri 目录之内、不含空格，由
     cargo-mobile2 校验）。未设或为空就是上游行为。
   - 本仓库的工程在 `src-tauri/kabegame/packages/kabegame-android`，`scripts/paths.ts` 的 `ANDROID_PROJECT_DIR_REL`
     是唯一来源，`mode-plugin.ts` 在安卓模式下把它设进环境。
   - 其余环节不用改：tauri-build、tauri、wry 与各插件的构建脚本读的是 CLI 按配置算出来的
     `TAURI_ANDROID_PROJECT_PATH` / `WRY_ANDROID_KOTLIN_FILES_OUT_DIR`；`app/build.gradle.kts` 里回到 tauri 目录的
     `../../../` 因为新旧位置深度相同而原样可用。
   - **dev 的文件监听要自己忽略新目录**：tauri-cli 内置忽略 `gen/`，搬出来后 Gradle 的构建产物会被监听到，
     所以 `src-tauri/kabegame/.taurignore` 里有 `./packages/kabegame-android/`。
   - 2026-12-07 验证：`deno task check -c kabegame --mode android` 通过，`gen/` 下没有重新长出 `android`；不带这个变量
     直接跑 fork 的 `cargo tauri android check` 报「Android Studio project directory …/gen/android doesn't exist」（对照）。
     真机 dev 与出包未测。

## 库 crate patch（经 root `[patch.crates-io]` 生效,非 CLI）

- **06 `tauri-runtime` optional webkit**（`crates/tauri-runtime/{Cargo.toml,src/webview.rs}`）
  - `webkit2gtk` 依赖改 optional,藏到新增的 `webkit` feature 后;`webview.rs` 里 Linux/BSD
    的 `webkit2gtk::WebView` 字段用 `#[cfg(all(feature = "webkit", any(linux...)))]` 门控
    （三处）。
  - 动机:kabegame Linux 是 CEF runtime（`tauri-runtime-kbcef`）,不应链接 webkit2gtk;
    不开 feature 即零 webkit 依赖,与 patch 02 的 `TAURI_NO_WEBKIT_DEPS`（打包依赖侧）配套。
  - `crates/tauri-runtime-wry/Cargo.toml` 在 Linux/BSD 上显式开启
    `tauri-runtime/webkit`，使上游 wry runtime 仍可在 monorepo 内构建，同时 CEF 自定义
    runtime 可不开 WebKit。
- **旧 10（静态 vcruntime）已删除（上游已覆盖）**，编号现由下文的 `tauri` 移动端响应 Channel patch 使用
  - Tauri 2.12 起，没有 `STATIC_VCRUNTIME` env 时，`tauri-build` 会读
    `build.windows.staticVCRuntime`，其默认值为 `true`。因此裸 `cargo build` 的
    `kabegame-cef-helper` 也会静态链接 vcruntime，不再需要 fork patch。
- **07 `tauri-utils` 空 glob resources 跳过**（`crates/tauri-utils/src/resources.rs`）
  - resource glob pattern（如 `resources/**/*`）匹配不到任何文件时,stock 直接
    `GlobPathNotFound` 硬错终止构建;patch 改为静默跳过、继续下一个 pattern
    （`ResourcePathsIter::next_pattern`）。
  - 动机:可选资源目录（构建流程里可能尚未生成/为空）不该炸 bundle。
- **10 `tauri` 移动端响应 Channel 不登记**（`crates/tauri/src/ipc/channel.rs`）：每次 IPC 的一次性响应
  Channel 改用不进 `CHANNELS` 表的 `new_unregistered`，详见
  [third-patches/tauri/README.md](../../third-patches/tauri/README.md)。
- **11 `tauri` `clear_js_listeners()`**（`crates/tauri/src/event/listener.rs` + `webview/{mod.rs,webview_window.rs}`）
  - `Listeners::remove_webview_js_listeners` 改 `pub(crate)`，新增公开的 `Webview::clear_js_listeners()` /
    `WebviewWindow::clear_js_listeners()`：丢弃本 webview 里由 JS 注册的全部事件监听（Rust 侧 `listen` 不受影响）。
  - 动机：JS 监听按 webview label 记录、只在销毁 webview 时清理；壁纸窗口在应用页与 WPE 网页壁纸的 `file://` 入口之间
    反复导航，旧文档的监听会一直留在 Rust 侧，之后每个这类事件仍向新文档 eval 投递脚本。补丁 18 起网页壁纸改成 iframe、
    壁纸窗口不再导航（子 frame 的监听随 `SubframeDestroyed` 清理），现在只有壁纸窗口 ping 看门狗整页重载后调用它
    （见 [../wpe/WPE_IMPORT.md](../wpe/WPE_IMPORT.md)「ping 看门狗」）。它清的是整个 webview 的全部 frame。
- **12 `tauri` IPC fetch 固定 `referrerPolicy: 'origin'`**（`crates/tauri/scripts/ipc-protocol.js`）
  - 自定义协议 IPC 的 `fetch` 加 `referrerPolicy: 'origin'`，让 `Origin` 头总是文档 origin。
  - 动机：旧 Windows IPC 端点是 `http://ipc.localhost`，https 页面（畅游站点）按默认
    `strict-origin-when-cross-origin` 发它属于降级，CEF 把 `Origin` 发成 `null`（页面声明 `no-referrer` 时 http 页面也一样），
    Tauri `ipc` handler 回 500「Origin header is not a valid URL」；500 让 fetch 正常 resolve，脚本不回退 `postMessage`，
    该页的 invoke 全部失败。runtime 的 `cef-ipc` 回退 shim（`tauri-runtime-kbcef/src/ipc.rs`）同样设置。
- **13 `tauri` Windows 原生自定义协议**（`crates/tauri/src` 与 `scripts/core.js`）
  - Windows 的应用页与 IPC 分别使用 `tauri://localhost`、`ipc://localhost`；只有 Android 保留
    `http(s)://<scheme>.localhost` 绕行。Windows 的 `use_https_scheme` 不再影响协议地址。
  - 此补丁依赖 Kabegame 的 CEF runtime；打补丁后的 Tauri 在 Windows 上不能配 wry/WebView2。

## 构建系统接线

- `scripts/plugins/tauri-cli-plugin.ts`（`TauriCliPlugin`，注册于 build-system `commonUse`）：
  - `prepareEnv`：`third/tauri/target/release` 前置 `PATH`（`cargo tauri` 命中 fork；产物落
    monorepo workspace 的 `target/`，非子 crate 目录）；设 `TAURI_NO_WEBKIT_DEPS=1`。
  - `beforeBuild`：dev/build 的主组件流程、**以及 android check**（`needsTauriCli` 覆盖
    `isCheck && isAndroid && isMain`）先 `cargo build --release --manifest-path
    third/tauri/crates/tauri-cli/Cargo.toml`（增量，已最新近似 no-op；桌面 check/test/cli/web
    不触发）。**前置**须已 `deno task patch tauri` 应用 series。
- `scripts/build-system.ts` `check()`：android 分支走 `cargo tauri android check --features <...>`
  （`bin: "cargo"`, cwd=appDir），并先 `beforeBuild.call()`（渲染 tauri.conf.json + 确保 fork 已构建；
  os-plugin/mode-plugin 的 beforeBuild 对 check 均 no-op）。桌面/CLI 仍走裸 `cargo check -p`。
- `scripts/plugins/mode-plugin.ts`：android mode `prepareEnv` 设
  `TAURI_ANDROID_PACKAGE=app.kabegame`（固定）；注入 FFmpeg/rusty_v8/bindgen/`PKG_CONFIG_ALLOW_CROSS`
  等交叉 env，但**不**手写 target linker/CC/CXX/AR（由 `tauri android {build,check}` 经 cargo-mobile2 提供）。
- `packages/kabegame-android/app/build.gradle.kts`：`namespace = "app.kabegame"`（固定字面量）；
  `applicationId = tauriIdentifier`（JsonSlurper 读渲染后的 tauri.conf.json，按 mode）。
- 手写 Kotlin（`MainActivity.kt`/`KgpgDocImage.kt`）固定 `package app.kabegame`，正常
  git 跟踪；`src/debug/res/values/strings.xml` 覆盖 debug 安装的应用名为 “Kabegame Dev”。
- root `Cargo.toml`：`exclude` 含 `third/tauri`（monorepo 有自己的 `[workspace]`，其
  `crates/tauri-cli` 是独立二进制工程、`crates/tauri-runtime` 等经 `[patch.crates-io]` 引入，
  均非 kabegame workspace 成员）。
- `src-tauri/kabegame/build.rs`：**JNI 符号包覆盖**（不在 fork 内，在 app 侧）。tao/wry 把
  原生入口导出为 `Java_<domain>_<app_name>_Rust_*`，`<domain>`/`<app_name>` 由 `tauri-build`
  （运行时 crate，非 CLI）拆 `config.identifier`（去尾段→PREFIX、尾段→APP_NAME）派生的两个
  `rustc-env` 决定。identifier 按 mode（dev `app.kabegame.dev`）会得到
  `Java_app_kabegame_dev_Rust_*`，但 Kotlin `Rust` 类在固定 `namespace`（`app.kabegame`）里，
  JVM 解析不到 → `UnsatisfiedLinkError: app.kabegame.Rust.create()`。故在 `try_build` **之后**
  按 `TAURI_ANDROID_PACKAGE` 重新 emit `TAURI_ANDROID_PACKAGE_NAME_APP_NAME`/`_PREFIX`
  （escaping 与 tauri-build 一致：APP_NAME 仅替换 `-`，PREFIX 每词把 `_`/`-` 转 `_1`）；
  cargo 对重复 `rustc-env` 键取**最后一次**，故覆盖 tauri-build 的 identifier 派生值，符号稳定为
  `Java_app_kabegame_Rust_*`（与 applicationId 的 mode 后缀无关）。

## 升级（re-vendor）流程

1. `deno task patch tauri -r` 还原 submodule 到上游纯净树。
2. 把 `third/tauri` submodule bump 到新的上游 tag（选 `tauri`/`tauri-runtime` 版本与 app
   解析一致的），提交新的 submodule 指针。
3. 逐个 `git apply --check third-patches/tauri/NN-*.patch` 核对漂移并修复，逐一核对 patch 点：
   - `mobile/android/mod.rs` 的 `get_config`（identifier→包/目录派生处）
   - `mobile/mod.rs` 的 `ensure_init`（Android「项目过期」检查的 java_folder 派生，应用 `android_package`）
   - `mobile/android/{dev,run}.rs` 的 `"{...}.MainActivity"`（上游已是全限定形式，改喂 `android_package`）
   - `interface/rust.rs` 的 `depends_deb.push("libwebkit2gtk-...")`
   - `icon.rs` 的 `icns()`（`resize_exact_inset` + `MACOS_ICON_CONTENT_SCALE`；
     若需重生成图标，patch 后重建 fork 再跑 `cargo-tauri icon`）
   - `mobile/android/mod.rs` 的 `Commands::Check` 分发 + `mobile/android/check.rs`
     （核对 `crate::build::Options`/`get_app`/`get_config`/`AppInterface::new` 签名与
     cargo-mobile2 `Target::check` 是否漂移；漂移则对照当版 `build.rs` 重裁 `check.rs`）
   - `mobile/android/dev.rs` `run_dev` 开头的网络改写条件（删物理设备触发；确认
     `android_studio_script.rs` 的 localhost `adb_forward_port` 分支仍在）
   - `interface/rust.rs` 的 `get_binaries`（多 bin 收敛 default-run;08）
     ：先核对当版上游的 bin 发现规则和新增测试，再将 default-run 过滤作用于
     完整列表；上游 fixture 若需测原行为，不得被 fork 的 `default-run` 误过滤
   - `interface/{rust,mod}.rs` 与 schema 的顶层 `bins`（09）：确认上游新增的
     `BuildOptions` 字段和 runner args 合并顺序；当前已知不对 runner 里的 `--bin` 去重
   - `tauri-runtime` 的 `Cargo.toml`（`webkit` feature + `webkit2gtk` optional）与
     `webview.rs`（三处 `#[cfg(all(feature = "webkit", any(linux...)))]` 门控），以及
     `tauri-runtime-wry/Cargo.toml` 在 Linux/BSD 开启 `tauri-runtime/webkit`（06）
   - `tauri-utils` 的 `resources.rs` `ResourcePathsIter::next_pattern`（空 glob 静默跳过;07）
     ；若上游新增 `GlobPathNotFound` 断言，应随 patch 语义删除
   - 上游若迁移 edition 2024，patch 中的 `set_var` 需同步改为 `unsafe` 调用；
     `image::resize_exact` 等 API 如改为返回 `Result`，必须同步传递错误
   - Android 构建流程若新增 `check_java_gradle_versions` 模块，或
     `BuildOptions::no_binary_patching` 等字段，要对照当版 `build.rs` 重裁 `check.rs`
   - 核对 `tauri-build` 的 `build.windows.staticVCRuntime` 默认值；上游默认为
     `true` 时不要恢复已删除的旧 10（静态 vcruntime）
   - `tauri` 的 `event/listener.rs` `remove_webview_js_listeners` 与 `js_event_listeners` 结构（11）：
     上游若已提供按 webview 清 JS 监听的公开接口，删掉 11 改用它
   - `tauri` 的 `scripts/ipc-protocol.js` 自定义协议 `fetch` 的 init 对象（12）：上游若已固定 referrer 策略或改为不依赖 `Origin` 头，删掉 12
   - `tauri` 的 `protocol::origin`、`window_origin`、`protocol/isolation.rs` 的 `frame-src`、`is_local_url`、`scripts/core.js` 的 `convertFileSrc`（13）：确认 Windows 仍走原生 scheme，Android 仍走 localhost 绕行
4. 重新生成编号 patch 文件并更新 `third-patches/tauri/README.md`；如新 tag 的 `tauri-utils`
   版本与 crates.io 最新不一致，`cargo update -p tauri-utils --precise <monorepo 版本>` 重钉。
5. 主仓库更新 submodule 指针；跑一次
   `deno task dev -c kabegame --mode android`、`deno task check -c kabegame --mode android --skip vue`
   与 Linux `deno task b` 验证。

## 已知边界

- `tauri android init`（重建 Android 工程）未适配 `TAURI_ANDROID_PACKAGE`——仓库的
  `packages/kabegame-android` 是手工维护 + git 跟踪的，不应 re-init。
- 不经 `deno task` 直接跑 fork 的 `cargo tauri android …`（或从 Android Studio 里直接 Gradle sync / 构建，Gradle 任务会回调
  CLI）时，环境里要带 `TAURI_ANDROID_PROJECT_DIR=packages/kabegame-android`（以及 `TAURI_ANDROID_PACKAGE`），否则 CLI 回退
  `gen/android` 并报「Project directory … does not exist」。
- stock CLI（未设自定义 env 时）的相关路径与上游 2.12.4 一致：`TAURI_ANDROID_PACKAGE`/webkit patch 仅在
  设置 env 的 kabegame 构建流程生效；`android check` 是纯新增子命令，不改动既有命令；`tauri icon`
  的 icns inset 仅影响 `.icns` 输出。桌面三平台构建不受影响。
