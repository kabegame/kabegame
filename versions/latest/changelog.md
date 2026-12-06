# v4.7.1 changelog

## 用户侧

### Added
- 源插件包（.kgpg）可以一次拖入或选择多个：在导入列表里勾选后一起导入，点某一项可以查看它的详情。拖入或从「导入源」选择时，已经安装了同一版本的包会被跳过。
- Linux：Hyprland、Sway、niri、River 等支持 `wlr-layer-shell` 的 Wayland 桌面上，原生模式也能设视频、GIF、网页和场景壁纸，并支持过渡效果与鼠标交互。画面由 Kabegame 自己画到桌面背景层，不需要插件或别的壁纸程序；壁纸只在 Kabegame 运行时显示，每块显示器显示同一画面。
- Linux：标题栏中间在页面名旁边显示当前视图的 PathQL 路径（`images://gallery/…`，画廊、画册、任务详情、畅游图片四个页面有），筛选或排序一变就跟着变；路径长时可以用滚轮横向滚动，旁边的按钮一键复制完整路径，和「用当前视图轮播」用的是同一个路径。

### Changed
- Linux：主窗口不再用系统的标题栏，改成和界面融为一体的自绘标题栏（左上角是应用图标与正在查看的图片名，中间是当前页面，右侧是最小化、最大化、关闭）；拖动、双击最大化、右键窗口菜单和以前一样。开着应用背景时标题栏与侧栏是同一片毛玻璃；全屏时标题栏收起。Windows 与 macOS 不变。
- 拖入文件不再松手就开始导入，而是先打开导入对话框，确认后才开始；窗口里任何位置都能拖入，任务、畅游等页面和打开着的对话框上也可以。拖到画册页时，对话框会预填当前选中的画册（收藏、隐藏与标签目录除外；文件夹画册另外会把文件复制进它的文件夹）。导入对话框开着时继续拖入，新的文件和文件夹会追加到列表里，已经填好的设置不变。
- 源插件包可以拖到任意页面，不再只能拖到「源」页面；和图片混在一起拖入的插件包会被忽略并提示。「源」页面的「导入源」打开的也是这个导入列表，在里面点「选择文件」（可多选）或把包拖进去。
- 全应用的滚动条统一成设置页那种细的、跟随颜色主题的浅色滚动条（以前只有设置页是这样，其它地方是系统默认的灰色滚动条）。
- 「开始收集」各来源的表单统一成同一种布局：上面是这个来源自己的内容（选插件与参数、网页地址、要导入的路径、壁纸来源、Steam 条目），下面是「任务设置」（输出目录、输出画册、并发、空跑、失败重试），最下面是「高级设置」（HTTP 头），每个来源只显示用得上的项。插件来源原来把任务设置放在最上面，现在挪到插件参数下面；「本地 → 文件夹」的标签改成和其它来源一样的上下排列；「网页」原来的「保存到」改叫「任务设置」。
- 「网络 → Steam」可以设置失败重试（拉取中途失败时自动重新提交）。
- 自动配置的编辑框同样改成「插件与参数 → 任务设置 → 高级设置 → 定时」，输出画册也可以选「新建画册」，保存时才创建。

### Fixed
- Linux：KDE Plasma 5 的 Wayland 会话（以及没装 Kabegame Plasma 插件的 Plasma 6）上，原生模式不再把壁纸画成一层盖住桌面图标的画面，恢复成照常设置系统壁纸。
- 「本地 → Wallpaper Engine 壁纸」与「网络 → Steam」选「新建画册」后不再没有名字输入框、提交出一个不存在的画册；插件来源的「保存为配置」选了「新建画册」时会先建好画册，配置里存的是真正的画册。
- 「本地 → 文件夹」的导入任务没能创建时不再照样提示「已添加」。
- 场景壁纸里用了「滚动」效果、往左滚的图层（如「流萤 萤火微光」中下部横穿的音频波形）在 Linux 上不再看不见或被拉成一条粗细均匀的带子；以前用 NVIDIA 显卡时这类图层整层只取到最左边一列，Mac 与 Windows 上正常。
- 场景壁纸里的视频（如「流萤 萤火微光」右侧用视频做的人物）在 Linux 的 NVIDIA 显卡上不再在几张旧画面之间来回闪；带「Video texture controls」脚本的视频每次循环到结尾也不再定格一下。
- 场景壁纸的脚本复制出来的图层，用到 Wallpaper Engine 自带资源或壁纸自己的资源时，不再被错改成创意工坊里的路径：以前会报不支持的特性（如 `model:missing:models/workshop/<编号>/util/solidlayer.json`，看板娘提示一次），复制出来的图层不显示。现在和 Wallpaper Engine 一样，资源在壁纸里、壁纸包里或 Wallpaper Engine 安装目录里都算存在。

## 开发侧

### Added
- 主窗口自绘标题栏（目前只开 Linux）：`tauri_runtime_kbcef::custom_titlebar(label, height)` 按 label 登记，登记过的 webview 把页面的拖动区（CSS `app-region`）经 `on_draggable_regions_changed` 交给 `CefWindow::SetDraggableRegions`；CEF 补丁 13 让 Linux 上无边框的顶层窗口用自定义帧（否则 KWin 仍画服务端标题栏）。CEF 补丁 14 让 X11 上右键标题栏弹窗口菜单前先放掉指针抓取（否则 GNOME Xorg 会话里菜单关闭后整个桌面收不到鼠标）。前端新增 `components/window/WindowTitleBar.vue`、`utils/windowFrame.ts`（`HAS_CUSTOM_TITLEBAR`、`--kb-titlebar-h`、`titlebarHeight`）、`composables/useWindowFrameState.ts`、`components/ui/popper.ts`（`popperCollisionPadding`），UnoCSS 规则 `app-drag` / `app-no-drag` 与快捷方式 `top-app` / `inset-app`，文案命名空间 `window.*`，token `--kb-bg-titlebar`。铺满视口的浮层一律 `fixed inset-app`，见 `cocs/ui/COMPONENT_LIBRARY.md`「窗口标题栏」。
- 通用 Wayland layer-shell 原生壁纸后端（PR #33，`wallpaper/manager/layer_shell/`）：GNOME 与 KDE Plasma 以外、合成器暴露 `zwlr_layer_shell_v1` 的 Wayland 会话，原生后端换成 `LayerShellWallpaperManager`（离屏 CEF 壁纸窗口 + 每个 `wl_output` 一个背景层 surface，dmabuf 优先、`wl_shm` 兜底，`recover_layer_shell` 处理降级与断连）。「自渲染模式」改为按桌面算：后端 `rendered_wallpaper_mode()`、能力表新增 `renderedMode`、前端 `isRenderedWallpaperMode`，WPE / 视频 / GIF 能否显示、轮播过滤与设置项显隐都按它判断。补文档 `cocs/wallpaper/LINUX_LAYER_SHELL.md`，README、文档站壁纸页、多屏文档与 AGENTS.md 同步。
- 自绘标题栏的内容读 `composables/useWindowTitle.ts` 的三个只读值（`windowPreviewName` / `windowPageName` / `windowViewBody`）：`ImageGrid` 经新增的 `useWindowViewBody` 登记自己的 `viewBody`（与 `gridViewKey.path` 同值，非激活或路径无效时为空串），标题栏用 `viewRotationPath()` 得到完整路径；视图路径不进 `document.title`。侧栏顶部的 logo 在画了标题栏时不渲染。新增 `components/window/viewPathTokens.ts` 与文案 `window.copyViewPath` / `window.viewPathCopied`。

### Changed
- `deno task b --release` 复制到 `.kabegame/release/` 的桌面安装包改成 GitHub Release 上的资产名，带系统前缀：`Windows-Kabegame-<mode>_<ver>_x64-setup.exe`、`MacOS-Kabegame-<mode>_<ver>_aarch64.dmg`、`Linux-Kabegame-<mode>_<ver>_amd64.deb`（`scripts/plugins/release-plugin.ts` 的 `releaseAssetFileName`）。4.7.0 起发布时是手动改名的，AUR 的 `packaging/aur/kabegame-bin/PKGBUILD` 与 `aur-publish.yml` 按 Linux 这个名字取 deb；CLI 与 Android apk 的名字不变。应用内更新只认 `-<mode>_` 与结尾，新旧两种名字都能匹配。四份 README 与安装文档的文件名跟着改，安装文档里 CLI 一列原来写错了（`Kabegame-cli-standard_<版本>_x64-setup.exe` 等），改成实际的 `kabegame-cli-standard_<版本>_windows_x64.exe` 等。
- 滚动条改为全局统一（`styles/anime-theme.css`：`:root` 的 `scrollbar-color` 取新 token `--kb-scrollbar-thumb`，`*` 的 `scrollbar-width: thin`），`ScrollArea` 的拇指改用同一个 token（悬停 `--kb-scrollbar-thumb-hover`），两个 token 进颜色主题白名单；删掉设置页的 `.settings-panel` 规则与三处 `[scrollbar-width:thin]`。插件详情的 EJS iframe 是独立文档、全局规则进不去，由 `ImagePluginDescriptionPanel` 在注入的主题样式里写算好的拇指色与 `*{scrollbar-width:thin}`（模板自己的滚动条样式照常覆盖）。要隐藏写 `scrollbar-width: none`，不要再用 `::-webkit-scrollbar`。
- 收集弹窗合成一个组件 `collect/CollectDialog.vue`（删掉 `CollectLocalDialog` / `CollectNetworkDialog`）：按 `openGroup` 显示「本地」或「网络」，来源的标签、主按钮文字、面板与 props 登记在 `SOURCES` 表里，桌面 `Dialog` 与紧凑档 `AndroidDrawer` 经 `createReusableTemplate` 共用正文与底部按钮；`panel.ts` 新增可选的 `secondary`（左下角次要按钮），`CrawlerTaskForm` 改守这个约定（emit `done`、经 `secondary` 交出「保存为配置」）。
- 新增任务通用设置组件 `crawler/TaskCommonSettings.vue`（任务设置 + 高级设置，`hide-output-dir` / `hide-max-downloads` / `hide-retry` / `hide-http-headers`，就地编辑调用方的 reactive `TaskSettings`），收集弹窗五个来源与 `AutoConfigDialog` 共用；新建输出画册收进它的 `ensureOutputAlbum()`，删掉三份各写各的新建画册代码、`WpeImportSaveFields.vue` 与插件表单里 6 对草稿 computed。`composables/taskConfig.ts` 新增 `TaskSettings` / `defaultTaskSettings`，`addWpeImportTask` 与文件夹导入改走 `enqueueTask`。
- dev 探针的 `renderFrame` 新增 `systemFonts`（`apps/wpe-scene/src/dev/probe.ts` → `prepareProbeTexts`），dev 插件的 `renderFrame` 与画面哈希（`scripts/kabegame-dev/scene.ts`、`hash.ts`）把 `wpe_scene_target` 的同一张系统字体表转交过去，探针与宿主读同一组系统字体。以前探针只收 `sceneAssets`、系统字体按 `C:\Windows\Fonts` 拼，Linux / macOS 上用 `systemfont_*` 的文本层在探针里整层不画。
- 场景编译同一次只读一次 WPE `config.json`（`compile/postprocess.ts` 的 `wpeSettingsReader`，编译会话开头建、只交给读设置的几个函数）：后处理、反射、阴影、体积光跟随 WPE 时以前各读一遍，阴影档还可能在选灯与体积光两处各读一遍。
- 场景编译按场景文件表找资源：`wpe_scene_files` 改成按来源分开返回（`project` / `pkg` / `assets`，各带 `dir`，目录不存在时不缓存），宿主把同一份表交给编译 Worker 里的 `SceneFs`（新模块 `compile/fileIndex.ts`）。表里没有的位置不再探（以前每个资源都先 `fetch(file:)` 探一次工程散文件，工坊场景几乎全落空），表里的按真实大小写读（Linux / macOS 上大小写与场景写法不同的文件也读得到），三处表里都没有才按原写法补探一次，没找到的整个会话记着、对象级重编译不再重探。`file:` 闸门对不存在的文件改记 debug 级 `file: not found`（原来是 info 级 `deny file … NotFound`）。dev 插件的 `renderFrame` 不跑脚本时也转交表。
- 场景脚本 `createLayer` / `createModelData` 的 `__workshopId` 改写改查「场景文件表」：新命令 `wpe_scene_files`（只给场景宿主）返回工程散文件、`scene.pkg` 条目与 WPE `assets` 的全部文件，宿主每次加载拉一次，按 `sceneFileKey`（`/` 分隔、ASCII 不分大小写）判断存在；缓存在后端（`kabegame_core::wpe::scene_files`：assets 缓存一次运行，工程目录 LRU 100，都不失效）。删掉编译期名单 `bundle.assetPaths`（只扫脚本字面量、只查 assets，克隆 `getInitialLayerConfig` 得到的路径会漏）、`scriptAssetCandidates`、`SceneFs.existsInAssets` 与片段增量里的 `assetPaths`。dev 探针同宿主：`renderFrame` 带 `scripts` 时，dev 插件按图片 id 取表、经新选项 `sceneFiles` 交给探针。
- 场景宿主（`apps/wpe-scene`）的 vite build 与 vitest 开始前自动重建两个 wasm 依赖并拷进 `src/`（`apps/wpe-scene/wasmDeps.ts`，dev / build、dev 工具的 `buildSceneHost.ts`、手动构建与测试都经过它）：wpesl2wgsl 直接跑 cargo（增量，最新时约 0.5 s），wpefont 用新增的 `build:wpefont --if-stale`（输入指纹记在 `wpefont.wasm.inputs.json`：构建脚本、`src-tauri/wpefont/` 的源文件、三个子模块的提交与本地改动，没变就跳过、不碰工具链）；构建失败只告警、沿用旧产物。原来的 `WpefontPlugin` / `Wpesl2wgslPlugin` 只拷贝、不判断新旧，胶水或翻译器改了以后宿主会一直用旧 wasm（例如缺 P6f 的 `wpefont_msdf` 时带描边的文本层报 `text:engine`、整张退回预览图），已删除。

### Fixed
- `layer_shell::available()` 改为按桌面识别排除 KDE Plasma 与 GNOME（原来只排除「Plasma 6 且有内置插件」与 GNOME）：KWin 也实现了 `zwlr_layer_shell_v1`，Plasma 5 Wayland 与没有内置插件的 Plasma 6 会落到 layer-shell 后端，实测背景层表面盖在 plasmashell 的桌面上面、挡住桌面图标（用 KWin「显示桌面」截图时这个表面会被一起藏起来，别据此判断）。设置页的说明随之改正：layer-shell 桌面上「壁纸模式」用新文案 `wallpaperModeDescLayerShell`（原生模式由 Kabegame 自己渲染、退出后消失），「过渡效果」「暂停壁纸」的说明不再点名窗口模式（五种语言）。
- `wpesl2wgsl` 的 `kb_pow` 照 fxc 处理负底数、整数指数（`src/rewrite.rs` 的 `broadcast_helpers`）：fxc 把常数整数指数展开成乘法，负底数得数学值；WGSL 的 `pow` 底数为负时结果不确定，Vulkan（NVIDIA）上是 NaN，而指数经辅助函数的形参传入后驱动也不能再按常数展开。改为底数为负且指数为整数时按 `|a|^b` 算、奇数次幂补回负号（两层 `mix(x, y, bvec)`，即 WGSL 的 `select`），其余仍是内建 `pow`：底数非负时结果不变，负底数配非整数指数仍是 NaN。起因是 WPE 自带 `effects/scroll` 的 `sign(s) * pow(s, 2.0)`。所有用到 `pow` 的着色器输出的 WGSL 文本都会变（多一次 `pow(abs(a), b)` 与选择）。
- 场景视频播放器（`apps/wpe-scene/src/video/codecPlayer.ts`）的完整跳转改为关掉旧解码器、建新的再 `configure`，不再 `reset()` 复用：N 卡经 `nvidia-vaapi-driver` 硬解时，同一个 `VideoDecoder` reset + configure 之后吐出的帧内容是旧的（输出缓冲复用后画面不再更新）。目标帧已经喂进解码器时（`skipToFed`）不动解码器、只挪时钟，循环结尾脚本 `setCurrentTime(0)` 因此无缝；卡住重置仍走完整跳转。测试替身 `FakeEnv.nextConfigureError` 让下一个建出的解码器 configure 抛错。
- `apps/wpe-scene` 单测的既有失败清零：不设 `KABEGAME_WPE_ROOT` 时的 11 个（手写 bundle / `takeDirty` 期望缺 P11e 的 `textures` / `textureVariants`、按 LWE 手造的 `TEXB0004` 字节、BC7 还在「格式表外照抛」列表里），设了之后才跑的 11 个（文本用例写死 `C:\Windows\Fonts`；3304642534 与 `dino_run` 的过时断言；语料用例的读取上限从固定的 80 MiB / 600 次改成按 pkg 大小与条目数给）。新增 `text/testFonts.ts`：Windows 上仍用 `%WINDIR%\Fonts`，别的平台用一个只有 `arial.ttf`（内容是 WPE `assets/fonts/NotoSans-Regular.ttf`）的临时目录。不设 root、应用管理的 WPE 目录、Steam 库的 WPE 目录三种配置下都是 0 失败。
- Windows 打包收集 CEF 运行时不再要 `dxil.dll`（`scripts/plugins/os-plugin.ts` 的 `WINDOWS_CEF_RUNTIME_FILES`）：CEF 156（Chromium 156.0.8078.96）起上游不再分发它（`a26ddfd27`「win: dxil.dll is no longer distributed」），Windows 出货构建因此在收集这一步报「CEF 运行时缺少文件: dxil.dll」。缺它不影响 WebGPU 走 DXC：Dawn 的 `EnsureDXCLibraries` 只 `LoadLibrary("dxcompiler.dll")`、`CLSID_DxcValidator` 也从它的 `DxcCreateInstance` 取，`dxcAvailable` 在 `DAWN_USE_BUILT_DXC` 下恒为 `true` 且不检查任何文件，DXC 只有显式设了 `DXC_DXIL_DLL_PATH` 才加载外部 `dxil.dll`，`dxcompiler.dll` 的 `DllMain` 不碰它、PE 导入表里也没有它；实测有无 `dxil.dll` 两种配置下取 validator 与 compiler 都是 `S_OK` 且它从未被加载进进程。`.claude/plans/wpe-import/3-scene/phase-compile-cache.md` 里「缺 `dxil.dll` 让 Dawn 退回 FXC」的旧归因随之更正。
- 新库建表改在一个 `BEGIN IMMEDIATE` 事务里判断与创建（`storage/mod.rs` 的 `create_schema_if_new`）：建表是一串逐条执行的 DDL，判断看的 `images` 排在 `tasks` 之后，另一条连接正好在两者之间判断时会把库当成新库再建一遍，报 `table tasks already exists`。同一个测试进程里多个模块并发 `Storage::init_global()` 时偶发（`native_job_only_on_desktop` 等用例轮流挂），两个进程同时首次打开同一个数据目录同理。`Storage::init()` 补收藏 / 隐藏画册与官方插件源三行种子原来先查后插，并发时撞唯一约束，插入改为带 `ON CONFLICT(id) DO NOTHING`（带冲突目标的 `ON CONFLICT` 先于其它唯一约束检查，id 不同、名字相同的仍然报错）。已有数据库的迁移不在事务里，迁移与阻塞回填自己开事务。
- Rust 全量单测清零，Linux 上三个 crate 加 `--no-fail-fast` 都是 0 失败：`replace_image_thumbnail_path` 的用例把旧缩略图放在 `thumbnails_dir` 外，fbbdb331 起这类文件不删（保护 WPE 的 `preview.*`），用例没跟上，改为目录内的删、目录外的保留各测一次；`tests/zz_scratch_albums.rs` 是要 `SNAP_DB` / `PQ_PATH` 的手动探针，不设就 panic，改为默认忽略并删掉没用到的测试数据（13 条 warning）。`test-kabegame` 的 SKILL.md 与 `scripts/AGENTS.md` 去掉过时的「约 20 个既有失败」，driver 在 `--no-fail-fast` 下不再把 `error: N targets failed:` 算成编译错误。顺带删掉没人调用的 `commands/wpe_web.rs` 的 `build_wpe_web_state`（调用方都用 `build_wpe_web_state_with_raw`）。
