# V8 爬虫运行时

V8 后端在桌面 + Android（仅 `aarch64`）均启用，仅 iOS 不支持。运行时用 `deno_core`，采用设备端动态生成的共享 baseline 启动快照缓存（无构建期快照、无 residual 烧录表）；网络全部走宿主 `reqwest`，故不引入 `deno_fetch` / `deno_net` / `deno_tls`（详见「运行时架构与网络」「Android 交叉编译」两节）。

V8 插件导出 `crawl(common, custom)`。宿主能力统一通过全局 `Kabegame.*` 暴露，不再暴露 `__kabegame_*`，也不再提供 `@kabegame/plugin-sdk/host` 模块。

## 全局能力

- Web 平台：`URL` / `URLSearchParams`、`TextEncoder` / `TextDecoder`、`atob` / `btoa`、timer、`crypto`、`fetch` / `Request` / `Response` / `Headers`、`DOMParser`。
- 宿主桥：`Kabegame.to`、`back`、`currentUrl`、`currentHtml`、`currentDocument`、`currentHeaders`、`pluginData`、`setPluginData`、`setHeader`、`requireCookie`、`cefUserAgent`、`getLang`、`delHeader`、`warn`、`addProgress`、`downloadImage`、`createImageMetadata`，以及基于每任务 `PluginVfs` 的 `Kabegame.fs`（`getRoot()` 返回本次任务的虚拟根）与 `Kabegame.ffmpeg`。

### 畅游 Cookie 注入

- `Kabegame.requireCookie(host?): boolean` 让宿主从畅游（surf）持久化记录中读取目标 host 的 Cookie，并写入当前任务的 `Cookie` 请求头，效果等价于 `setHeader("Cookie", ...)`。返回值仅表示是否注入成功，Cookie 明文不会返回给插件脚本。
- 省略 `host` 时从插件 `baseUrl` 解析；也可传入 host 覆盖默认值。
- Cookie 仅来自数据库持久化的 `get_surf_record_by_host` 记录。用户必须先在畅游访问并登录目标站点；无记录或记录中没有 Cookie 时返回 `false`。
- **Android 桌面版网站的记录**：若该记录 `desktop_mode = true`，注入 Cookie 后宿主还会把任务当前的 `User-Agent` 换成同一个桌面 UA（`android_desktop_user_agent()`），让 Cookie 与签发 UA 配对。只替换「缺失或等于系统 WebView 默认 UA」的值——插件先 `setHeader("User-Agent", cefUserAgent())` 再 `requireCookie` 的写法会自动生效；插件写死的 UA 或用户显式填的 UA 不被覆盖。替换时任务日志出现 `taskLogDesktopUaInjected`。
- `Kabegame.cefUserAgent(): string | null` 返回畅游（桌面 CEF）的默认 UA，由 `ops.rs` 的 `cef_user_agent()` 按 Chromium `BuildUserAgentFromOSAndProduct` 公式拼出：平台段取 Chromium 写死的 unified platform（Windows `Windows NT 10.0; Win64; x64` / macOS `Macintosh; Intel Mac OS X 10_15_7` / Linux `X11; Linux x86_64`），版本段 `Chrome/<CEF_CHROME_MAJOR>.0.0.0`；Android 返回宿主登记的系统 WebView 默认 UA（未登记时为 `null`），桌面版网站模式不改变它的返回值——桌面 UA 由 `requireCookie` 在确认记录模式后替换。`CEF_CHROME_MAJOR` 写死，升级 CEF 时手动同步（落后可接受）。用途：Cloudflare `cf_clearance` 绑定签发时的 UA，只注入 Cookie 而 UA 不一致仍会 403。
- `auth.needCookie` 标签负责提示插件需要 Cookie，并引导用户去畅游登录；插件随后调用 `requireCookie()` 取用，形成“标签提示 → 畅游登录 → 插件注入”的闭环。

### 应用界面语言

- `Kabegame.getLang(): "zh" | "en" | "ja" | "ko" | "zhtw"` 返回 `Settings::global().get_resolved_language()` 的结果，与应用 `sync_locale` 使用同一口径；未显式设置时按系统语言解析。
- V8 通过同步 op 在每次调用时读取当前值；WebView 在创建任务窗口时把语言烘焙进 bootstrap，当前页面内同步返回该常量。
- 需要兼容没有此 API 的旧版应用时写成 `Kabegame.getLang?.() ?? "zh"`。插件自有文案推荐交给 `@kabegame/plugin-sdk` 的 `defineI18n`，宿主任务日志则使用独立的 `_i18n` 载荷，二者不要混用。

### 插件私有虚拟文件系统

- `Kabegame.fs` 是 `deno_fs` 的完整 `30_fs.js` API，包含 `open` / `create` 返回的 `FsFile` 句柄、同步与异步文件方法，以及额外的 `getRoot(): string`。它只存在于 `Kabegame` 下，不暴露宿主物理路径。
- 每个任务创建随机 `u64` handle，`getRoot()` 返回 `/{handle}`。插件应从该值拼接 `data`、`cache`、`tmp` 三个可写挂载点，例如 `${Kabegame.fs.getRoot()}/data/state.json`，不要猜测或硬编码 handle。声明了路径类变量的任务还会多一个只读的 `input` 挂载点。
- 三个可写挂载点映射到插件 id 隔离的物理目录：`data` 用于持久数据，应用升级或覆盖安装时保留；`cache` 可被应用或系统清理；`tmp` 当前不会自动清理，插件需要自行删除不再使用的临时文件。卸载插件会 best-effort 删除三类目录；单个目录删除失败只记日志，不阻断卸载。升级不经过卸载流程，因此三类目录都保留。
- `input` 是本次任务的路径类变量，任务冻结时解析：文件变量挂成 `/{handle}/input/<key>/<原文件名>`（合成目录，只含该文件），文件夹变量挂成 `/{handle}/input/<key>/` 整棵子树。`config[key]` 在 `Task::try_new` 里被改写成对应虚拟路径，所以 V8 的 `custom.<key>` 与 WebView 的 vars 拿到的都是虚拟路径。内建插件不参与。Android 只支持 `content://` 文件（`open_fd` + `/proc/self/fd/N`，`OwnedFd` 随 VFS 存活），文件夹变量在冻结时报错。
- 权限分三层：虚拟 `/` 一律拒绝；`/{handle}` 只读；`/{handle}/{data|cache|tmp}/...` 可读写；`/{handle}/input/...` 始终只读（`Access::ReadWrite` 直接拒绝，硬链接也拒绝，复制到 `tmp` 允许）。`resolve()` 统一做词法 normalize、拒绝越界和软链接、校验当前任务 handle；`input` 分支另外拒绝子树内的任何软链接（用户选中路径在冻结时 canonicalize 一次）；`realPath` / `cwd` / `readLink` 等返回路径会反向翻译为虚拟路径。`umask` 是进程级设置，无法由路径沙箱约束，因此始终拒绝。
- handle 只在任务注册期间有效。任务结束后调度器移除 handle 索引，旧虚拟路径无法再解析；插件不得把 `/{handle}/...` 写进持久配置或 metadata。底层 `data` 内容仍可在下一任务通过新的 `getRoot()` 访问。
- `downloadImage()` 接受当前任务的虚拟路径并在宿主侧转换为内部 `task-vfs://` 下载；插件不能直接传 `task-vfs://`。这类入库记录使用占位 URL，不做 URL 去重，仍依靠内容 hash 去重。
- `downloadImage(vfsPath, { relocate: true })`（4.7.0，V8 与 WebView 同形）：不把内容复制进下载缓冲，而是把 VFS 里的文件**或目录**直接交给后处理移到输出目录；去重命中时源被删除，调用之后这个路径不再存在。只在传入 VFS 路径时生效，其余来源忽略该选项。源必须在可写挂载（`data` / `cache` / `tmp`）上，只读的 `input` 移不走；挂载根本身、带 `.` / `..` 的路径、自身或内部含符号链接的源都被拒绝。**目录只能是 Wallpaper Engine 壁纸目录**（带 `project.json`，桌面端），而且必须带 `relocate: true`——不带时按文件读取会失败；这类目录的 metadata 由宿主取 `project.json`，`metadata` / `metadata_id` 被忽略。实现见 [DOWNLOADER_FLOW.md](../downloader-tasks/DOWNLOADER_FLOW.md) §6「`relocate`」。SDK 的 `downloadWpeWallpaper`（`@kabegame/plugin-sdk`）把「逐文件 `fetchToFile` 到 `tmp/wpe/<时间戳-随机>/` → `downloadImage(目录, { relocate: true })`」包成一个函数，并清理 12 小时以上的残留。
- WebView 后端复用同一个 `PluginVfs` 安全边界，但只提供异步文件系统子集，且 `getRoot()` 返回 Promise。`Kabegame.ffmpeg` 的两个高层函数则与 V8 同形。V8 类型包 `@kabegame/types` 仍只声明 V8 的完整 API，不表示两后端其余能力等价。

### 虚拟路径媒体工具 `Kabegame.ffmpeg`

- `Kabegame.ffmpeg.muxStreams(inputs, output): Promise<void>` 对至少两个媒体输入执行 stream-copy 合流；输入和输出都必须是当前任务 VFS 内的虚拟绝对路径。
- `Kabegame.ffmpeg.probe(path): Promise<FfmpegProbeResult | null>` 探测受支持的媒体；无法识别或非视频返回 `null`，成功对象为 `{ isVideo, mimeType, width, height, browserSafe }`。
- 两个函数都只接受虚拟路径，不向 JS 暴露宿主真实路径。路径仍由 `PluginVfs` 做 handle、越界和软链接校验。
- Android 不链接 FFmpeg/rsmpeg，调用会抛出人类可读的不支持错误；插件如需跨平台运行，应让错误自然传播或按业务需要捕获。
- WebView bootstrap 将这两个函数映射到 `crawl_ffmpeg_mux` / `crawl_ffmpeg_probe`；V8 运行时映射到对应 op，API 形状一致。

## 迁移点

- 删除 V8 专属 `fetchJson`；JSON 请求使用 `await (await fetch(url)).json()`。
- `fetch` 会合并当前任务经 `Kabegame.setHeader()` 设置的请求头。
- `fetch` 不按当前页自动解析相对 URL；需要 `new URL(relative, await Kabegame.currentUrl())`。
- SDK 仅保留工具模块（`regex` / `md5` / `url` / `misc` / `types` / `i18n` / `wpe`），不再导出 `host` / `dom`。

## 运行时架构与网络（宿主化）

- **网络全部走宿主 `reqwest`**，V8 侧不做任何 socket/TLS。`fetch` 是 `op_kabegame_fetch`（代理感知、跟随重定向 ≤10），`Kabegame.to`/页面抓取是 `op_kabegame_to`（手动重定向 + 重试），两者都在 `ops.rs` 用 `reqwest` 实现。因此 **不引入 `deno_fetch` / `deno_net` / `deno_tls`**，也就没有 hyper/其自带 TLS 的编译与体积负担。
- **请求头名大小写与 HTTP/2**：Cloudflare 对「桌面 Chrome UA + HTTP/1.1」会直接下发 challenge（403，`cf-mitigated: challenge`），anime-pictures 的 API 即是如此。curl 下头名首字母大写能救回来（`User-Agent` 200、全小写 403），但 reqwest 的 HTTP/1.1 即使首字母大写仍是 403，**真正的放行条件是协商到 h2**。所以 `ops.rs::build_client` 与下载器 `downloader/http.rs::create_client` 都开 `http1_title_case_headers()`，HTTP/1.1 头名一律首字母大写（插件写的 `x-csrf-token` 也会变成 `X-Csrf-Token`；reqwest 0.11 不支持原样保留，hyper 的 `HeaderCaseMap` 是 `pub(crate)`）。`reqwest` 在桌面与 Android 都开 `native-tls-alpn`，握手声明 `h2`，能协商 HTTP/2 的连接按规范用小写头名。注意 Android 虽然列了 `rustls-tls`，但没关默认 feature，`default-tls` 同时启用时 reqwest 默认选 native-tls（vendored OpenSSL），所以 Android 实际也走 native-tls；漏开 ALPN 就只能走 HTTP/1.1。
- 因为不再从 `deno_fetch` 取 `Headers` / `Response`，这两个类在 `prelude.js` 里**自实现**（`Headers` 为大小写不敏感多值 map；`Response` 由宿主返回的 `Uint8Array` 承载 body，支持 `text()`/`json()`/`arrayBuffer()`/`bytes()`，无流式 body / `clone`）。`Request` 仍是归一化 fetch 入参用的最小实现。改这三个类只需改 `prelude.js`。
- 保留的 deno 扩展为 `deno_webidl` / `deno_web`（URL/编码/timer/base64/DOMException）/ `deno_crypto`（`crypto.subtle`）/ `deno_io` / `deno_fs`；`deno_io` 不注册 stdio，`deno_fs` 注入每任务的 `PluginVfs`。`deno_crypto` 的 `00_crypto.js` 是 lazy JS 且创建 cppgc 对象，在 `JsPluginRuntime::new` 里 isolate 建好后用 `loadExtScript` 显式加载并挂全局。
- **不使用 V8 startup snapshot**：桌面、Android 与 CLI 的每个插件任务都通过 `JsRuntime::new` 即时初始化独立 isolate 和全部 extension。应用不生成、读取或校验 `runtime@*.bin`，也没有 snapshot 指纹、后台生成任务、恢复分支和环境变量开关。旧版本留下的缓存文件不会再被访问，可随普通缓存清理。
- **线程模型：每个任务独占一个 current_thread runtime**。调度器用 `spawn_blocking` 把任务交给 `execute_v8_entry`，后者在这条 blocking 线程上新建 `new_current_thread().enable_all()` runtime 并 `block_on` 整个 `run_crawl`。不能借用调用方的多线程 runtime（`Handle::current().block_on`）：deno_core 的 op driver 经 `deno_unsync::spawn` 把 !Send 的 op 轮询任务派到「当前」runtime，前提是 current_thread；多线程下轮询任务落到别的 worker，与 V8 线程并发借用同一个 `RefCell` 提交队列，表现为 `futures_unordered_driver.rs` 报 `RefCell already borrowed` 后任务永久卡住（fetch 的 30s 超时也在被遗弃的 op 里，不会触发），或 panic 发生在不可展开的 V8 回调里导致**整个进程 abort**。该前提由 `deno_unsync` 的 `debug_assert` 表达，但仓库 dev profile 对依赖关了 `debug-assertions`，不会报出。取消 watcher（`terminate_execution`）挂在主 runtime 上：同步 JS 占住线程时任务 runtime 同样无人驱动。op 里只用 `spawn_blocking`（在任务 runtime 的 blocking 池里执行并在 op 内 await），下载经队列交给主 runtime 的常驻 worker、日志走同步 channel，均不依赖任务 runtime 存活。回归用例 `plugin::v8::tests::execute_entry_async_ops_never_lose_wakeups`（多线程 runtime 下 3000 轮 × 32 个并发 `crypto.subtle.digest`）。metadata migration 的 `MigrationEngine` 不注册扩展、没有异步 op，不受此约束，但新增 op 时须按同样方式改造。
- `deno_crypto` 的 `Crypto` / `SubtleCrypto` / `CryptoKey` 是 cppgc 对象；`00_crypto.js` 在 isolate 建成后执行并挂载 globals。扩展 JS 继续以 `IncludedInBinary` 内嵌，确保 Android 交叉编译产物不依赖构建机路径；仍无 residual 表或 `build.rs` 快照步骤。

## Android 交叉编译

- 依赖门控：`deno_*`、`sys_traits`、`tokio-util` 是 `plugin-runtime` feature 的 optional dependencies，并继续用 `cfg(not(target_os = "ios"))` 覆盖桌面 + Android。主 app 显式启用 `plugin-runtime`；命令行是主程序的 `--cli` 模式（`src-tauri/kabegame/src/cli/`），没有单独的 crate，local 模式同样在命令行进程里跑 V8 插件。`reqwest` 桌面与 Android 实际都用 `native-tls` + `native-tls-alpn`（Android 列出的 `rustls-tls` 因默认 `default-tls` 同时启用而不会被选中）。`plugin/v8.rs`、metadata migration 与 `task_scheduler.rs` 的 V8 调度分支都受该 feature 门控。
- **`deno_core` 来源（桌面 + Android 通用）**：`[patch.crates-io] deno_core` 指向 `third/deno/libs/core`——上游 `denoland/deno` monorepo submodule，pin `v2.9.0`（其 `libs/core` 与 crates.io `deno_core` 0.405.0 逐字节一致，无版本漂移；deno_core 只在 CLI release 时 bump，升级即换到 `libs/core` 版本匹配的 tag）。kabegame 对 deno_core 的 4 个 patch（扩展 JS 内嵌、共享 V8 platform 初始化、Android Bionic `__errno`，以及对内嵌行为追加 `embed_ext_sources` feature 门控）存于 `third-patches/deno/`，全部只作用于 `libs/core`；**任何 cargo 构建前须先 `deno task patch deno`**。构建编排一律使用官方 Deno CLI 二进制，这组 patch 与 CLI 行为无关。`serde_v8`/`deno_ops` 作为 monorepo path 依赖单份解析（kabegame 图里只有 deno_core 引用它们，故无 path-vs-registry 重复）。详见 [../../third-patches/deno/README.md](../../third-patches/deno/README.md)。
- **仅编译 `aarch64`**：V8 静态库体积大，只支持一个 ABI；`RustPlugin.kt` 默认 ABI/arch/target 收敛到 `arm64-v8a` / `arm64` / `aarch64`。其它 ABI 需显式传 `-PabiList/-ParchList/-PtargetList` 并自备对应产物。
- **自建产物（官方无 Android 预编译）**：`rusty_v8` 自 v0.102.0（2024 年中）起不再发布 Android 预编译静态库，且 crates.io 的 v8 包内也没有 Android 版 `src_binding_*.rs`——两个产物都缺。因此需一次性自建，放在 **`bin/android/arm64/rusty_v8-build/`**（**gitignore、不入库，由 `deno task build:v8` 复现**）：
  - `librusty_v8_simdutf_release_aarch64-linux-android.a`（直接放 `.a`；该目录已 gitignore 不入库，无需 gzip 压缩，`copy_archive` 原样拷贝）
  - `src_binding_simdutf_release_aarch64-linux-android.rs`
  - 注入：`scripts/plugins/mode-plugin.ts` 的 `prepareEnv` 在 android mode 下设 `RUSTY_V8_ARCHIVE` / `RUSTY_V8_SRC_BINDING_PATH` 指向上述文件（缺失时报错，提示跑 `deno task build:v8`）。**不要**放 `bin/linux/`——那是 os-plugin 构建期清空生成、且整目录进 deb 的。
  - **复现（仅 Linux）：`deno task build:v8`**（`scripts/build-v8.ts`）。构建树 = `third/rusty_v8` 子模块本身（denoland/rusty_v8，pin `v149.4.0` = Cargo.lock 的 v8）——一棵**就地复用的胖树**：nested submodules（v8/build/third_party/*）与已编译的 `target/` 都在其中，故增量复用、不重新拉取、不从零重编。脚本幂等应用 kabegame 补丁（`third-patches/rusty_v8/` 顶层 `*.patch`，均 `git -C third/rusty_v8 apply`：`01` → `build.rs` ninja jobserver 修复；`02` → `build/config/android/BUILD.gn` 的 NDK 字面量，路径带 `build/` 前缀故 git apply 跨进嵌套 build 子模块；**由 build-v8.ts 应用，不走 `deno task patch`**——patch-manager 只对纯净树 forward、对脏树 reverse，本胖树常驻脏态被跳过），首次拉取嵌套子模块时另做 3 处非 diff fixup（simdutf checkout / host sysroot / android_toolchain ndk symlink），再 `V8_FROM_SOURCE=1 cargo build --release --target aarch64-linux-android --features simdutf`（feature 必须与 deno_core 对 v8 的一致），最后把静态库 `.a` 拷到 `bin/android/arm64/rusty_v8-build/`（裸 `.a`，不 gzip）+ 复制 bindgen 生成的 `src_binding.rs`。build.rs 在 V8_FROM_SOURCE 下总会跑 bindgen，故需 **clang 19+ 的 libclang**——脚本自动探测 llvm-19 设 `LIBCLANG_PATH`。bindgen 继承 cargo TARGET 以 `--target=aarch64-linux-android` 解析，而 build.rs 只在 target_os 为 linux/macos 时补 sysroot、android 分支不补，于是 clang 拿宿主 glibc 头解析 aarch64 目标——宿主 x86_64 头的 `#ifdef __x86_64__` 在 aarch64 下不成立（`bits/wordsize.h` 误判 `__WORDSIZE=32` → 拉 `gnu/stubs-32.h`……一路错位）。脚本据此设 `BINDGEN_EXTRA_CLANG_ARGS=--sysroot=third/rusty_v8/third_party/android_ndk/.../sysroot`（NDK Bionic aarch64 sysroot，与 --target 相符）。binding 对 64 位目标架构无关（aarch64 与 x86_64 逐字节一致），故 Bionic 头解析出的产物通用，缺失才回退 v8 crate registry 预置版。（NDK 由 build.rs 首次构建时下载；复用树里已就绪，全新 re-vendor 首跑若尚无 sysroot 则再跑一次。）首次从源码构建需 ≥15 GB 磁盘、可联网；GN/NINJA 复用 `third/chromium` 的 chromium 树二进制（可用同名 env 覆盖）。注意：`v8` crate **不**经 `[patch.crates-io]` 指向该子模块——git 仓缺 `gen/` 预生成 binding（只在发布版里），patch 会逼所有平台（含桌面）自备 binding；子模块仅作 build-v8.ts 的可复现源。详见 [../../third-patches/rusty_v8/README.md](../../third-patches/rusty_v8/README.md)。
- **预编译包**：`deno task build:v8 --prebuilt` 不编，按 Cargo.lock 的 v8 版本、仓库记录的 `third/rusty_v8` 提交（gitlink，不用检出子模块）与 `third-patches/rusty_v8` 各补丁内容算出 `rusty_v8@<指纹>`，从 `kabegame/kabegame-cef-builds`（与预编译 CEF 同一个仓库，`scripts/prebuilt-releases.ts`）的 Releases 下 `*-aarch64-linux-android-rusty_v8@<指纹>.tar.zst`、校验 sha256 后解压替换 `bin/android/arm64/rusty_v8-build/`，宿主不限 Linux。发包在编过 V8 的 Linux 上 `deno task build:v8 --pack`（核对胖树检出的提交、补丁、导出的 `.a` 与胖树产物逐字节相同后打包到 `.kabegame/release/`），再人工上传。CI 的 Android 构建（`.github/workflows/build-android.yml`）只走这条路，升级 v8 或改补丁后没发新包时它会停在这一步、报出要找的指纹。
- 前置校验（打包前必须确认）：`bin/android/arm64/rusty_v8-build/` 产物版本与 Cargo.lock 的 v8 版本一致；NDK 的 `libc++_shared.so` 随 APK 打包（V8 静态库需链接 libc++）；`minSdk` 与产物兼容（NDK r26c / android24 clang）。
- 平台差异：Android **无 WebView 爬虫后端**（那条路径依赖桌面 CEF，仍 `cfg(not(target_os = "android"))`）；Android 侧 JS 插件只走 V8 后端。

## 任务级 dry-run 可见性

V8 入口 `crawl(common, custom)` 的冻结 `common` 对象包含 `isDryRun: boolean`。插件通常无需据此跳过
`downloadImage`，宿主会统一短路下载与 metadata 写入；该字段用于插件在空跑时执行额外结构校验或输出诊断。
