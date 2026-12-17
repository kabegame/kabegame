# 桌面三平台动态库随包打包

## 目的

让 release 安装包自带 FFmpeg/x264 等运行时动态库,避免在最终用户机器上出现 `libx264.so.163: cannot open shared object file` 或 macOS `Library not loaded` 类错误。

三个平台的策略统一为:**从开发机/构建机的系统位置(apt/brew/MSYS2)收集 SONAME 实文件 → 暂存到 `bin/{platform}/` → 由 Tauri 打入安装包 → 二进制通过 rpath / @executable_path 解析**。

## 三平台暂存目录

| 平台 | 暂存目录 | git 跟踪 | 内容 |
|---|---|---|---|
| Windows | `bin/windows/` | 否 | av*/swscale-*/swresample-* 由 os-plugin 在 build 期从 `bin/windows/x86_64/FFmpeg-build/install/bin` 收集(`.gitignore` 已忽略)。x264 静态嵌入 avcodec-\*.dll、libwinpthread 静态嵌入 avutil-\*.dll(见 `scripts/build-ffmpeg.ts`),均无需单独收集/打包。**x264 这条是由校验保证的,不是自然成立的**:见下「Windows 的 x264 必须静态嵌入」|
| Linux | `bin/linux/` | 否 | FFmpeg、x264 均静态链接；仅保留 `KABEGAME_BUNDLE_LIBS_EXTRA` 指定的额外动态库 |
| macOS | `bin/macos/` | 否 | 仅保留 `KABEGAME_BUNDLE_LIBS_EXTRA` 逃生口；x264 已静态嵌入 FFmpeg,不随包分发任何 brew dylib |

收集逻辑集中在 [scripts/plugins/os-plugin.ts](../../scripts/plugins/os-plugin.ts) 的 `OSPlugin.bundleLibs()`,挂在 `beforeBuild` hook,**只在 `deno task b` build 期、main 组件、非 android/web 时触发**。FFmpeg 编解码依赖已进入二进制，不再收集对应 `.so`。

## 运行时解析约定

| 平台 | 解析机制 | 二进制位置 | 库位置 |
|---|---|---|---|
| Windows | DLL 与 .exe 同目录(MS 默认搜索) | `$INSTDIR\kabegame.exe`、`$INSTDIR\kabegame-cef-helper.exe`、`$INSTDIR\kabegame-cli.exe` | `$INSTDIR\*.dll` |
| Linux | ELF `DT_RUNPATH`（主程序为 `$ORIGIN/../lib/kabegame`，helper 为 `$ORIGIN`） | `/usr/bin/kabegame`、`/usr/bin/kabegame-cli`、`/usr/lib/kabegame/kabegame-cef-helper` | `/usr/lib/kabegame/lib*.so.*` |
| macOS | Mach-O 依赖记录改写为 `@executable_path/{相对路径}/lib*.dylib` | `Kabegame.app/Contents/MacOS/Kabegame`、`Kabegame.app/Contents/MacOS/kabegame-cef-helper`、`Kabegame.app/Contents/MacOS/kabegame-cli` | `Kabegame.app/Contents/Frameworks/lib*.dylib` |

### Linux rpath

[src-tauri/kabegame/build.rs](../../src-tauri/kabegame/build.rs) 在 `CARGO_CFG_TARGET_OS == linux` 下注入:

```rust
println!("cargo:rustc-link-arg-bin=kabegame=-Wl,-rpath,$ORIGIN/../lib/kabegame");
println!("cargo:rustc-link-arg-bin=kabegame-cef-helper=-Wl,-rpath,$ORIGIN");
```

`$ORIGIN` 是 ELF 动态加载器变量,指向可执行文件所在目录。主程序从 `/usr/bin` 跨到 `/usr/lib/kabegame`；helper 本身就在该目录，因此使用 `$ORIGIN`。命令行是主程序的 `--cli` 模式，用的就是主程序这一份 rpath；`/usr/bin/kabegame-cli` 是只依赖 libc 的薄封装（`src-tauri/kabegame/src/bin/kabegame-cli.rs`，`exec` 成同目录的 `kabegame`），不链接 FFmpeg / CEF，不需要 rpath。

### macOS rpath + 弱链接

build.rs 在 macOS 注入 `-Wl,-rpath,@executable_path/../Frameworks`(对位于 `Contents/MacOS/` 的二进制有效)。x264 已静态嵌入 FFmpeg,二进制无 brew dylib 硬依赖。

无 brew dylib 捆绑 → 无 `install_name_tool` 改写 Mach-O → Apple Silicon linker 的 ad-hoc 签名天然有效 → 无需事后 `codesign` 重签。CEF 框架与 helper 在 `tauri build` 打 dmg 前经 Tauri 原生 `macOS.frameworks` / `macOS.files` 拷入,签名保原样,全程无签名重做。

## CEF runtime 随包打包

CEF/Chromium 运行时(约 200MB)不走系统收集,来源是 `CEF_PATH` 指向的自编发行版目录
(回退:`bin/{platform}/{arch}/cef-build`,dev/check/test/build 共用同一份 —— 只有一套
构建档位 official build + PGO,曾经的 dev/prod variant 已删除)。

**编译产物不落在 `bin/`,是拷过去的。** 编译发生在仓库外的 `CEFBUILD` 工作区
(默认 `~/kabegame-cefbuild`),`exportCefRuntime()` 再 `cpSync` 到 `bin/{platform}/{arch}/cef-build`:

| 平台 | runtime 取自 | 落到 `cef-build` 的形态 |
|---|---|---|
| macOS | `out/{gnOut}/` 的 **GN 输出** framework(不是 distrib) | 保持 framework 目录结构 |
| Linux/Windows | distrib 的 `Release/` + `Resources/` | **拍扁**到根层(cef-dll-sys 要扁平 runtime) |

headers / cmake / libcef_dll / CREDITS.html 三平台都取 distrib(`findDistrib()` 定位)。

从 `cef-build` 到最终产物,**Linux/Windows 两跳、macOS 一跳**:

| 平台 | 收集函数(os-plugin) | 暂存位置 | 安装位置 | 搬运机制 |
|---|---|---|---|---|
| Linux | `collectLinuxCefLibs()` | `bin/linux/`(含 `locales/`) | `/usr/lib/kabegame/` | deb `files` 注入(component-plugin 递归扫描 bin/linux) |
| Windows | `collectWindowsCefRuntime()` | `src-tauri/kabegame/resources/cef/`(含 `locales/`) | `$INSTDIR\` 与 `$INSTDIR\locales\` | 随 `resources/**/*` 进 NSIS 包,POSTINSTALL hook(`packaging/windows/nsis/installer-hooks.nsh`)move 到位 |
| macOS | 无(不逐文件收集) | 无 | `Contents/Frameworks/` | Tauri 原生 `macOS.frameworks` **整目录**拷贝 |

- 清单常量:`CEF_RUNTIME_FILES`(Linux)/ `WINDOWS_CEF_RUNTIME_FILES`(Windows)。
- **locale 白名单:`scripts/cef-locales.ts` 是单一来源**(en/ja/ko/zh_CN/zh_TW,`en` 必留作回退)。CEF 的 locale 是 Chromium 自身 UI 文案,与 app 的 Vue i18n 无关;自编发行版带全量 228 个共 ~52MB。
  - **裁剪在导出期**:`exportCefRuntime()` 的 `copyRuntimeTree()` 拷贝途中就跳过非白名单条目,于是 `cef-build` 本身就是瘦的(macOS framework 304M → 256M),后续所有消费者(dev 直链、打包收集、Tauri 拷贝)自动受益。同一份白名单两种排布:Linux/Windows 是扁平 `locales/<locale>.pak`(**连字符**),macOS 是 framework 内 `Resources/<locale>.lproj/locale.pak`(**下划线**)。`.pak` 的判断限定在 `locales/` 目录内,否则会误伤同层的 `resources.pak` / `chrome_100_percent.pak`。
  - macOS 一并保留 `_FEMININE`/`_MASCULINE`/`_NEUTER` 差分包 —— Chromium 性别化翻译,各只有 18 字节。
  - os-plugin 的 Linux/Windows 收集仍按同一份白名单挑一次:对自编目录是幂等的重复工作,留着给「`CEF_PATH` 指向未经裁剪的目录」兜底。**macOS 没有这层兜底**(没有逐文件收集那一跳),完全依赖导出期裁剪 —— 这也是历史上 228 个 `.lproj` 会原样进 dmg 的原因。
  - 改白名单后**必须重跑 `deno task build:chromium`** 才对已有 `cef-build` 生效(不重编 Chromium,只重走导出)。裁剪不影响签名:自编 framework 是 linker-signed adhoc,`Sealed Resources=none`,签名只覆盖 Mach-O。也不会触发 cef-dll-sys 的「下载官方无 H.264 CEF」回退 —— `check_archive_json` 只校验 `archive.json` 里的版本号,不看文件清单。
- Windows 必须搬到 exe 同目录:`libcef.dll` 是 load-time 链接,CEF 要求 dll/pak/dat/locales 与 exe 同层;NSIS 现有 `resources\bin\*.dll` move loop 只搬 DLL,CEF 用独立的 `resources\cef` move 段(含非 DLL 文件与 locales 子目录),卸载时在 PREUNINSTALL 里显式删除非 DLL 残留(icudtl.dat、*.pak、locales/ 等)。
- Windows exe 还必须内嵌含 `<compatibility>` supportedOS 的 application manifest,否则 GPU 进程崩溃循环 —— 见 [tauri-runtime-kbcef README](../../src-tauri/tauri-runtime-kbcef/README.md) 的 Windows 注意事项。
- 运行时资源定位:dev 下 cef-dll-sys build.rs 已把 runtime 拷进 `target/{debug,release}/`;安装态 Linux 走 `<exe>/../lib/kabegame`,Windows 走 CEF 默认(exe 同目录)。

## Tauri 配置如何感知动态库

[scripts/plugins/component-plugin.ts](../../scripts/plugins/component-plugin.ts) 在渲染 `tauri.conf.json.handlebars` 前,扫描 `bin/{linux,macos}/` 并向 `templateCtx` 注入:

- `linuxBins`:`bin/linux/` 下所有文件相对路径组成的字符串数组(如 `["libx264.so.163", ...]`),模板用 `{{#each linuxBins}}` 遍历生成 deb files entries。
- `macosFrameworks`:CEF framework 绝对路径组成的字符串数组(如 `["<CEF_PATH>/Chromium Embedded Framework.framework"]`,build 期注入；dev/check 为 `[]`),模板用 `{{#each macosFrameworks}}` 拼出 frameworks 数组。
macOS 的 CEF helper **不经模板变量注入**:三平台统一为 exe 旁的单一扁平 `kabegame-cef-helper`(无 `.app` 变体,见 `src-tauri/tauri-runtime-kbcef/README.md` 的「CEF fork 与 patch」)。build 下三平台由 `tauri.conf.json` **顶层 `bins` 配置**(fork patch 09,见 [../tauri/TAURI_CLI_FORK.md](../tauri/TAURI_CLI_FORK.md))驱动:`tauri build` 把清单逐个 `--bin` 传给 cargo(不再 `--bins` 全量编译,Cargo examples 不进 release),helper 随主编译一并产出;macOS 模板把 release 产物映射到 `Contents/MacOS/`,Linux 映射到 `/usr/lib/kabegame/`,**Windows 则由 NSIS 原生把 `bins` 里的辅助 bin 装到 `$INSTDIR` 根(主 exe 旁)并随卸载删除**——不再预构建、不再 stage 进 `resources/bin`、installer hook 不再搬运 helper。dev 仍由 ComponentPlugin `beforeBuild` 预构建(`tauri dev` 走 `cargo run`,无法同调用多编 bin)。

命令行薄封装 `kabegame-cli`(`src-tauri/kabegame/src/bin/kabegame-cli.rs`,等同于 `kabegame --cli`)与 helper 同路:列在顶层 `bins` 里随 `tauri build` 一并编出,再由各平台的映射装到主程序旁边——macOS `macOS.files` 的 `MacOS/kabegame-cli`(即 `Kabegame.app/Contents/MacOS/kabegame-cli`),Linux deb 与 rpm `files` 的 `/usr/bin/kabegame-cli`(与 `/usr/bin/kabegame` 同目录,AUR 包直接沿用 deb 的文件),Windows 由 NSIS 原生装到 `$INSTDIR\kabegame-cli.exe`(默认 `%LOCALAPPDATA%\Kabegame`,安装器不改 `PATH`)。它找主程序靠「自己所在的目录」(Unix 上先 `canonicalize`,软链到 `/usr/local/bin` 也能找到),所以三处都必须与主程序同目录。dev 下 `deno task cli` 用裸 cargo 同时编 `kabegame` 与 `kabegame-cli` 两个 bin。

`tauri.conf.json.handlebars` 用 `{{#each linuxBins}}` 遍历注入 files entries,渲染出的 `tauri.conf.json`:

```jsonc
"linux": {
  "deb": {
    "depends": ["libayatana-appindicator3-1"],
    "files": {
      "/usr/bin/kabegame-cli": "../../target/release/kabegame-cli",
      "/usr/share/mime/packages/kabegame-kgpg.xml": "./packaging/linux/common/kabegame-kgpg.xml",
      "/usr/share/icons/.../application-x-kabegame-kgpg.png": "./icons/icon.png",
      "/usr/lib/kabegame/libx264.so.163": "../../bin/linux/libx264.so.163"
    }
  }
},
"macOS": {
  "minimumSystemVersion": "11.0",
  "frameworks": ["<repo>/bin/macos/arm64/cef-build/Chromium Embedded Framework.framework"],
  "files": {
    "MacOS/kabegame-cef-helper": "../../target/release/kabegame-cef-helper",
    "MacOS/kabegame-cli": "../../target/release/kabegame-cli"
  },
  "dmg": { "background": "packaging/macos/dmg/background.jpg" }
}
```

## Windows 的 x264 必须静态嵌入

Windows 的 libav* 是 DLL(见本文「三平台暂存目录」),但 x264 必须**静态**嵌进 `avcodec-*.dll`:
随包分发的只有 6 个 `av*`/`sw*` DLL,一旦 x264 成了动态依赖,产物就多一条 `libx264-165.dll`
的 load-time 依赖,而它只存在于构建机的 MSYS2 里,最终用户启动即失败(4.7.0 的事故,
见 [versions/latest/regression.md](../../versions/latest/regression.md))。

这件事**不会自然成立**,它要同时满足两个条件,`scripts/build-ffmpeg.ts` 里各有对应处理:

| 风险 | 为什么 | 处理 |
|---|---|---|
| PKG_CONFIG_PATH 被 login shell 重写 | 所有 bash 调用都用 `-lc`(要 MINGW64 的工具链),MSYS2 `/etc/profile` 第 53 行无条件把它设成 `/mingw64/lib/pkgconfig:...` | `MsysBridge.exportPrelude()` 在 script 内 profile 之后重新 `export` |
| MSYS 风格路径对原生 pkgconf 无效 | configure 用的 `/mingw64/bin/pkg-config` 是原生 Win32 程序,`/d/…` 条目被静默忽略,随后回落到它的内置默认搜索路径 → 命中系统 x264 | `pkgConfigPath()` 产出 Windows 风格正斜杠路径,并用 `;` 分隔(盘符自带冒号) |

命中系统包的指纹是 `.pc` 里的 `-DX264_API_IMPORTS`(把 x264 API 声明成 `__declspec(dllimport)`),
它会出现在 `ffbuild/config.mak` 的 `CFLAGS` 里。两道校验分别守输入与产物:

- `validateWindowsX264PkgConfig()` —— configure **之前**,确认 pkg-config 解析到的 `-L` 指向
  `x264-build/install/lib`(那里只有 `libx264.a`)且不带 `-DX264_API_IMPORTS`;把失败挡在十几分钟编译之外。
- `validateWindowsNoX264Dll()` —— 构建**之后**,用 `objdump -p` 读产物 PE 导入表,出现 `libx264*` 即 `die`。
  这是 Windows 侧等价于 Linux 的 `validateLinuxStaticLink()` 的检查,此前缺失,事故因此一路漏到发版。

## 升级与运维

- **升级 FFmpeg/x264 主版本**:重新运行 `deno task build:ffmpeg`；下次 Rust 构建会重新读取 `libav*.pc` 并静态链接更新后的库。
- **系统 x264 版本变化**:重新运行 `deno task build:ffmpeg` 后重建即可，不需要收集 SONAME 动态库。
- **覆盖额外库**:设 env `KABEGAME_BUNDLE_LIBS_EXTRA="/path/to/extra.so,/another.so"`,会被复制到 `bin/{linux,macos}/`(Windows 暂不支持此 env,有需要可扩展)。

## 维护清单(改动牵涉的文件)

| 文件 | 角色 |
|---|---|
| `scripts/plugins/os-plugin.ts` | 主入口 `bundleLibs` + 平台收集 + `verifyFFmpegBuildArtifacts` + macOS helper 运行前检查 |
| `scripts/plugins/component-plugin.ts` | 渲染 tauri.conf 前注入 `linuxBins` / `macosFrameworks`;dev 预构建 `kabegame-cef-helper` |
| `scripts/plugins/mode-plugin.ts` | dev/start 时 Windows PATH 注入(`OSPlugin.binDir`);copyBin 已并入 OSPlugin |
| `scripts/build-ffmpeg.ts` | 只编 FFmpeg + 生成 MSVC 导入库;**不再**复制 DLL 到 bin/ |
| `scripts/build-chromium.ts` | 编 CEF/Chromium(仓库外 CEFBUILD 工作区)+ `exportCefRuntime()` 拷到 `cef-build`,途中按 locale 白名单裁剪 |
| `scripts/cef-locales.ts` | CEF locale 白名单单一来源(pak / lproj 两种排布),导出期与打包期共用 |
| `scripts/paths.ts` / `scripts/utils.ts` | 路径命名公式(`repoBuildDir`,CEF 走 `repoBuildDir("cef")`)与通用工具;Windows DLL 复制函数已迁到 os-plugin |
| `src-tauri/kabegame/build.rs` | Linux `$ORIGIN/../lib/kabegame` + macOS `@executable_path/../Frameworks` rpath |
| `src-tauri/kabegame/tauri.conf.json.handlebars` | Linux deb / rpm files + macOS frameworks 动态注入点;顶层 `bins` 与 macOS `files`、deb / rpm `files` 把 `kabegame-cli` 装进三个平台的安装包 |
| `src-tauri/kabegame/packaging/windows/nsis/installer-hooks.nsh` | Windows 安装期把 resources/bin DLL 与 resources/cef CEF runtime 搬到 $INSTDIR;卸载期清理;helper 不经此搬运(顶层 bins 由 NSIS 原生安装) |
| `.gitignore` | `/bin/linux/`、`/bin/macos/`、`/bin/windows/av*-*.dll`、`src-tauri/kabegame/resources/cef/` 等 |
