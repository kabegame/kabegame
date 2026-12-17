# v4.7.2 regression

## 发布流水线自己推 main

2026-12-09。v4.7.1 发布时构建、建 Release、changelog 归档都成功，最后一步合并 `main` 被仓库 ruleset `main-protect` 拒掉
（规则 `update` = Restrict updates，bypass 名单当时只有 OrganizationAdmin）。新建专用 GitHub App `kabegame-release-bot`
（权限 `contents: write` + `pull_requests: write`，App ID 6133201），把它加进 bypass 名单，`release.yml` 的 publish job 用
`actions/create-github-app-token` 换出安装 token，建 Release 与两次 `git push` 都用它。同时 `aur-publish.yml` 去掉
`release: published` 触发器，只留 `workflow_call`（由 `release.yml` 显式调用）与 `workflow_dispatch`——接力顺序写死，
不依赖事件。顺带把三步都改成幂等。v4.7.1 这次的 `main` 合并是人工用 PR #35 收的尾。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RB1 bypass 名单 | GitHub | 读 `repos/kabegame/kabegame/rulesets/13458681` | 名单里有 `Integration 6133201`，四条规则（`deletion` / `non_fast_forward` / `update` / `creation`）一条不少 | 2026-12-09 Claude：已加；名单另有 OrganizationAdmin 与 RepositoryRole 5 |
| [x] | RB2 App 的权限 | GitHub | 读 `orgs/kabegame/installations` | 只有 `contents: write`、`pull_requests: write`、`metadata: read` | 2026-12-09 Claude：符合 |
| [x] | RB3 workflow 可解析 | 本机 | PyYAML 解析改完的 `release.yml` | `publish` 的步骤顺序、`existing` / `release` 两步的 `if`、`publish-aur` 的 `needs` 与 `if` 都正确 | 2026-12-09 Claude：通过；换行仍是 LF |
| [ ] | RB4 流水线自己推 main | GitHub Actions | 发下一个版本 | 打 tag 与归档提交都成功，归档提交的作者是 `kabegame-release-bot[bot]` | 未测，要等下一次发版。合并 `main` 那一步已随触发器改造删除，见下一节 |
| [ ] | RB5 重跑幂等 | GitHub Actions | 对已经发布完的版本重跑 publish job | 打 tag / 建 Release / 归档三步各自打印 `already … - nothing to …` 并跳过，job 绿；Release 的 asset 不丢 | 未测 |
| [ ] | RB6 AUR 只跑一次 | GitHub Actions | 发布后看 `aur-publish.yml` 的运行记录 | 只有一条，由 `release.yml` 的 `workflow_call` 触发 | 未测。`aur-publish.yml` 已经没有 `release` 触发器，所以 App token 建的 Release 发出 `release: published` 也不会多跑一条 |
| [ ] | RB7 协作者仍推不动 main | GitHub | 以 write 权限（非 admin）的账号直推 `main` | 仍被 `GH013` 拒 | 未测。bypass 只给了这个 App，没有放宽到角色 |
| [ ] | RB8 App token 过期 | GitHub Actions | 看 publish job 日志 | token 一小时内有效，整个 job 在 `timeout-minutes: 30` 内跑完 | 未测，正常情况不会踩到 |

## 发布触发器从 tag 换成 push main

2026-12-10。起因是查 Windows job 为什么要 1 小时：`Build Kabegame` 里有 3–5 分钟在重编 fork 的 `cargo-tauri`
（`TauriCliPlugin.beforeBuild`），而它每次都从零编。再往下查发现**整条流水线的缓存从来没命中过**——`Cache Rust`
的日志是 `No cache found.`，ffmpeg 与 Qt 同样。

**根因**：GitHub 的缓存按 ref 隔离。`release.yml` 与 `release-ci-test.yml` 都只由 tag 触发，缓存写进
`refs/tags/<tag>` 作用域；每个版本的 tag 只跑一次，那份缓存再没有第二个 run 读得到。而默认分支的作用域是空的，
因为仓库里**一条跑在 `main` 上的 workflow 都没有**。16 条缓存共 11.17 GB，已超过仓库 10 GB 上限、在互相挤掉。

**实验**：建了一次性仓库 `kabegame/ci-cache-scope-probe`（private），用 16 个 run 把规则跑出来。结论：

| run 的 ref | 读 `main` 作用域 | 写缓存 | 写进哪个作用域 |
| --- | --- | --- | --- |
| `push` → `main` | 命中 | 可以 | `refs/heads/main`（所有 ref 都读得到） |
| `push` → 普通分支 | 命中 | 可以 | `refs/heads/<分支>`（只有自己读得到） |
| `push` → tag | 命中 | 可以 | `refs/heads/refs/tags/<tag>`（只有同一个 tag 读得到 = 实际没人读得到） |
| `pull_request` closed | 命中 | **不行** | — `cache write denied: token has no writable scopes` |
| `pull_request_target` closed | 命中 | **不行** | 同上 |

两处与直觉不同、值得记住：`pull_request` 的 **closed** 事件 `GITHUB_REF` 是 `refs/heads/main`（不是
`refs/pull/<n>/merge`），`GITHUB_REF_TYPE` 是 `branch`，`pull_request_target` 与它完全一致；但两者都只有只读的
cache token，所以「用 PR 合并关闭触发」拿不到可写的缓存。`restore-keys` 的前缀回退同样受作用域限制，绕不过去。

**改法**：`release.yml` 的触发器改成 `push: branches: [main]`，tag 从触发器变成产物。新增 `gate` job 判断这次推送
算不算发布（判据：`Cargo.toml` 版本对应的 tag 还不存在），算才构建；publish job 自己打 tag、建 Release、把归档提交
推回 `main`，「合并版本分支到 main」那一步随之删除。`build.yml` 的 tag 改成显式入参 `inputs.tag`（原来读
`github.ref_name`，只在 tag 触发时才对），两个调用方各自传。三个 `Cache Rust` 加
`save-if: github.ref == 'refs/heads/main'`——不加的话 ci-test 标签仍会写满配额、把 main 的那份挤掉。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RC1 缓存作用域规则 | `ci-cache-scope-probe` | 16 个 run 跑上表的矩阵 | 与上表一致 | 2026-12-10 Claude：全部符合；`gh cache list` 的 ref 列可直接看出作用域 |
| [x] | RC2 PR 事件不能写缓存 | 同上 | 一次 PR 合并同时触发 `pull_request` 与 `pull_request_target`，各写一个独有 key | 两个 key 都没出现在缓存列表里，日志有 `token has no writable scopes` | 2026-12-10 Claude：符合 |
| [x] | RC3 四个 workflow 可解析 | 本机 | PyYAML 解析四个 workflow | `release.yml` 四个 job 与依赖链正确；`build.yml` 有 `inputs.tag`；两个调用方都传了 tag | 2026-12-10 Claude：通过；`github.ref_name` 在 build.yml 里只剩注释，换行仍是 LF |
| [ ] | RC4 普通合并不触发发布 | GitHub Actions | 往 `main` 合一个不动版本号的 PR | 只有 `gate` job 跑，几秒结束、判 `release=false`，不构建 | 未测 |
| [ ] | RC5 发布全流程 | GitHub Actions | `deno task set-version v4.7.2` 后把版本分支合进 `main` | gate 判 `release=true` → 构建 → 打 `v4.7.2` → 建 Release → 归档提交推回 `main` | 未测，要等 4.7.2 发版 |
| [ ] | RC6 归档提交不递归 | GitHub Actions | 看归档提交推回 `main` 触发的那次 run | `gate` 判 `release=false`（tag 已存在），几秒结束 | 未测 |
| [ ] | RC7 缓存真的命中 | GitHub Actions | 发布一次之后再打一个 ci-test 标签 | `Cache Rust` 不再是 `No cache found`，`Build Kabegame` 明显变快 | 未测。这是整件事的目的 |
| [ ] | RC8 配额不再超限 | GitHub | 发布后看 `gh cache list` | 只有 `refs/heads/main` 作用域的条目，总量在 10 GB 以内 | 未测 |
| [ ] | RC9 版本号误改的护栏 | GitHub Actions | 改了 `Cargo.toml` 版本但 `versions/latest/changelog.md` 标题没跟上，合进 main | gate 报错退出，不静悄悄跳过 | 未测 |
| [ ] | RC10 tag 不触发别的流水线 | GitHub Actions | 发布时流水线打出 `v4.7.2` | `release-ci-test.yml` 不被触发（它只认 `v*.*.*-ci-test*`），`release.yml` 也不再听 tag | 未测 |
| [x] | RC11 主仓 push 不再自动打 tag | 本机 | 看 `.husky/` 与 `scripts/git/` | 主仓没有 `pre-push` 钩子，`scripts/git/ensure-tag.mjs` 已删；`.husky/post-merge`（third-patches 重同步）保留 | 2026-12-10 Claude：已删。原钩子跑的是插件子仓那份脚本、从主仓根读 `package.json` 的 `version`（不存在），一直是 no-op + 警告；但根 `package.json` 一旦加上 `version` 就会抢在合并前打 tag，让 gate 永远判成「不是发布」。插件子仓 `src-crawler-plugins/.husky/pre-push` 未动 |

## 场景壁纸找不到 WPE 安装目录时提前退回

2026-12-11。场景壁纸的目标没有 `sceneAssets`（后端没找到 WPE 安装目录，或设置里的目录失效）时，以前照常挂宿主进编译，
编到第一个读不到的着色器才退回，原因里混着 `shader:<名>:missing`，还给出没用的「我就要看」。现在应用页 `WpeWallpaperContent`
拿到目标就判、不挂宿主；宿主 `reload()` 取到目标先判、不进编译。原因沿用编译期已有的 `assets:missing`，覆盖层把它显示成
「找不到 Wallpaper Engine 目录」，强制渲染的提示换成「打开设置」（预览是链接、桌面是指路文字），打开后定位到那一项；改了目录后
预览与桌面自动重新加载。「Wallpaper Engine 目录」一行顺带移出跟「打开壁纸」置灰的范围，否则关着壁纸时打开设置也改不了。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WA1 宿主不进编译 | 单测 | `apps/wpe-scene` 的 `host.test.ts`「找不到 WPE 安装目录」 | `wpe_scene_target` 回空 `sceneAssets` 时报 `fallback(["assets:missing"])`，编译一次都没调；之后回非空时重新取目标、照常 ready | 2026-12-11 Claude：通过；其余宿主单测的目标 mock 改成非空 `sceneAssets` 后全部通过（216） |
| [x] | WA2 应用页不挂宿主 | 单测 | `WpeWallpaperContent.test.ts` | 给的目标与按 id 取到的目标没有 `sceneAssets`：直接 `fail(["assets:missing"])`，没挂 `WpeSceneView`，没起 30 s 计时 | 2026-12-11 Claude：通过 |
| [x] | WA3 文案与补救 | 单测 | `WpeLoadingOverlay.test.ts`、`ImageContent.wallpaper.test.ts` | 原因显示成 `gallery.wpeSceneEngineMissing`；`assets:missing` 给「打开设置」而不是「我就要看」，预览是链接、桌面是文字、应用背景没有 | 2026-12-11 Claude：通过 |
| [x] | WA4 预览真机 | macOS / Windows dev | 清空设置「Wallpaper Engine 目录」并让自动查找找不到（挪走 Steam 库或拉取的本体），打开一张场景的预览 | 很快停在清晰的预览图上，正中红字「找不到 Wallpaper Engine 目录」，下面是「打开设置」，没有「我就要看」，日志没有编译相关的输出 | 2026-12-11 Claude macOS dev：符合（把识别标志 `assets/shaders/common.h` 临时改名来模拟，场景 9010，预览里没有 iframe） |
| [x] | WA5 桌面真机 | Windows / macOS dev，窗口模式 | 同上条件下把场景设为壁纸 | 桌面停在预览图，正中是原因与「可以在壁纸设置 -> Wallpaper Engine 目录里指定」，壁纸窗口没有场景宿主 iframe | 2026-12-11 Claude macOS dev 窗口模式：符合（iframe 0 个）。Windows 未测 |
| [x] | WA6 指定目录后自动恢复（真机） | dev | WA4、WA5 的状态下在设置里指定目录，不关预览、不换壁纸 | 预览与桌面都回到加载进度、然后正常渲染 | 2026-12-11 Claude macOS dev：预览在设置里点「恢复默认」后自动查找到目录，约 1.5 s 重新渲染出来；桌面指定目录后同样恢复 |
| [x] | WA7 有目录不受影响 | dev | 正常有 WPE 目录时打开几张场景 | 加载进度、编译与首帧同以前 | 2026-12-11 Claude macOS dev：9002 / 9004 / 9008 / 9011 四张约 1.2–1.5 s 出画面 |
| [x] | WA8 失败原因在正中 | 单测 | `WpeLoadingOverlay.test.ts`、`ImageContent.wallpaper.test.ts` | 进度覆盖层收起后留下的原因块（`variant="caption"`，原 `placement="bottom"`）以中心对中、以中心为原点反向缩放，不模糊、没有进度条 | 2026-12-11 Claude：通过（用户定由底部改到正中） |
| [x] | WA9 失败原因在正中（真机） | dev | 预览一张显示不了的场景（不支持项或找不到目录），再在桌面设成壁纸 | 红字变红走满后，原因块留在缩略图正中；预览放大、缩小时大小不变；「我就要看」仍点得到 | 2026-12-11 Claude macOS dev：在正中，预览放大 1.5 倍后提示块屏幕尺寸不变（201×89），放大后「打开设置」点得到。「我就要看」没有合适的场景，未测 |
| [x] | WA10 打开设置并定位 | 单测 | `useSettingFocus.test.ts`、`useSettingsEntry.test.ts` | 切到所在分区、滚到中间、高亮一次；等弹窗弹出动画播完才滚；不认识的锚点不理；系统开了减少动态效果时不做平滑滚动；等待期间关掉的不再动 | 2026-12-11 Claude：通过 |
| [x] | WA11 改目录后自动重试 | 单测 | `ImageContent.wallpaper.test.ts`、`WpeWallpaperContent.test.ts` | 只在 `assets:missing` 期间盯 `wpeEngineDir`，变了就重挂、回到加载初态；恢复后不再盯。给的目标缺 `sceneAssets` 时按 id 重新取 | 2026-12-11 Claude：通过；应用页单测共 1338 个全过 |
| [x] | WA12 打开设置（真机） | dev | WA4 的预览里点「打开设置」 | 设置弹窗叠在预览上、预览不关；停在「壁纸设置」，滚到「Wallpaper Engine 目录」并高亮约 3 秒；关掉设置回到原来的预览。从侧栏正常打开设置不会定位 | 2026-12-11 Claude macOS dev：符合。第一次测出滚动停早（1482 / 1533，弹窗弹出动画的缩放所致）与高亮偏短，已修；修后滚到底 1533、那一行完整可见，停稳后高亮还保持约 1 s 再淡出。⌘, 正常打开不滚不高亮 |
| [x] | WA13 关着壁纸也能改目录 | dev | 关掉「打开壁纸」，看设置的壁纸分区 | 「Wallpaper Engine 目录」可以点，其余照旧置灰 | 2026-12-11 Claude macOS dev：符合（另有 18 行置灰） |

## dev 命令框架与 kabegame-dev 读写设置

2026-12-11。kabegame-dev MCP 以前往主窗口塞临时 JS（从 DOM 往上扒 Vue 内部找预览弹窗、拼 iframe 等）。现在这些事由前端用
`listenDevCmd` 挂成具名命令（只有 dev 构建才挂），vite 一侧只发同一句 `window.__kabegameDevCmd(名字, 参数)`；MCP 工具与 REST 的
接口不变。另加 `settings_get` / `settings_set`。没迁的两处：`click` / `text` / 按选择器截图（要能指向没有我们前端的页面）、场景宿主
（已有自己的 dev 探针）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | DC1 框架 | 单测 | `apps/kabegame` 的 `api/devCmd.test.ts`；`deno test -A --no-check scripts/kabegame-dev/` | 不是 dev 构建什么都不挂；按名字分发、错误原样；没挂与处理出错分得开；换页时旧页面后注销不误摘 | 2026-12-11 Claude：通过；vite 插件 28 组 143 步全过 |
| [x] | DC2 读写设置 | 单测 | `services/devSettings.test.ts`、`mcp.test.ts` | 读写形状一致；键名 / 类型不对一个都不写；中途被拒停下并给出已写成的；还原次序相反；没等到事件不锁界面 | 2026-12-11 Claude：通过。MCP 一侧 `hashCompare.test.ts` 有一条 Windows 路径用例在 macOS 上失败，不含本次改动同样失败 |
| [x] | DC3 读写设置（真机） | macOS dev | `settings_get`；`settings_set` 改帧率、音量（给 5）、网格列数、显示器模式 + 目标样式，再照 `restore` 改回；键名错、值被拒、目标不活跃各一次 | 立即生效、音量落成 1、改回后与原来一致；三种错误各报各的原因 | 2026-12-11 Claude：符合，一次 20–40 ms |
| [x] | DC4 迁移的工具（真机） | macOS dev | `invoke`（含不存在的命令）、`app_state`、`host_open` / `host_close`（屏外与主窗口预览）、`render_scene`、`open_image_preview`（含开着宿主、图片不存在） | 和迁移前一样 | 2026-12-11 Claude：符合；收尾后预览关、路由回 `/gallery`、没有残留宿主 |
| [x] | DC7 命令类型同步 | 本机 | 依次改坏 `kabegame-dev-mcp-bridge` 里的返回值字段、参数名、命令名，跑 `vue-tsc` 与 `deno check` | 前端与工具两边都报错 | 2026-12-11 Claude：三种都被拦住，改回后两边 0 error |
| [ ] | DC5 安卓 | Android dev | `status`、`invoke`、`app_state`、`settings_get` | 和桌面一样 | 未测：没有连着的设备 |
| [ ] | DC6 release 不挂 | release 构建 | 控制台看 `window.__kabegameDevCmd` | `undefined` | 未测，由 `IS_DEV` 门控（DC1 的单测覆盖） |
## 发布流水线加 Android job

2026-12-10。流水线新增 Android 构建（现在在 `build-android.yml`，见下一节），NDK 钉 29.0.14206865（同开发机），V8 走新加的 `build:v8 --prebuilt`（包在 `kabegame-cef-builds` 的 Release 上，指纹
`rusty_v8@3efdfddc9`），签名从仓库 secret 还原，
只出 APK（`-- --apk`），出包后核对签名证书 SHA-256、`libkabegame.so` 与内置插件。`release.yml` 的 publish 要求 APK 也在、下载说明表格多一行；
两个调用方改成 `secrets: inherit`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | RA1 打 V8 预编译包 | 本机 | `deno task build:v8 --pack` | 核对通过，出 `kabegame-4.7.1-aarch64-linux-android-rusty_v8@3efdfddc9.tar.zst`，包里只有 `rusty_v8-build/` 下两个文件 | 2026-12-10 Claude：20.8 MiB；胖树检出 = gitlink dd1b4e9c（v149.4.0），两个补丁已打，导出的 `.a` 与胖树产物逐字节相同 |
| [x] | RA2 没有包时的报错 | 本机 | 上传前跑 `deno task build:v8 --prebuilt` | 退出码 1，报要找的 `*-aarch64-linux-android-rusty_v8@3efdfddc9.tar.zst` 与「还没发过」 | 2026-12-10 Claude：符合 |
| [x] | RA3 下载预编译包 | 本机 | 上传后 `deno task build:v8 --prebuilt` | 校验 sha256、解压替换 `bin/android/arm64/rusty_v8-build/`，两个文件与原来的逐字节相同 | 2026-12-11 Claude：包已传到 `kabegame-cef-builds` 的 v4.7.1 Release；下载回来 sha256 校验通过，`diff -r` 相同 |
| [x] | RA4 CEF `--prebuilt` 未受重构影响 | 本机 | `CEF_EXPORT_ROOT=<临时目录> deno task build:chromium --prebuilt` | 找到 `cef@a7aae33b4` 的 Linux 包、sha256 校验通过、解压出 `cef-build/` | 2026-12-10 Claude：符合；`deno check` 三个脚本通过 |
| [x] | RA5 签名 secret | 本机 + GitHub | 从本机 keystore 灌三个 secret；把 job 里「Set up release signing」的脚本用同样的值在临时目录跑一遍 | 还原出的 `kabegame.jks` 与本机逐字节相同，`keystore.properties` 三行相同 | 2026-12-10 Claude：符合；证书 SHA-256 `329baf21…2c2a0b` 与 4.6.1、4.7.1 发布的 APK 一致 |
| [x] | RA6 workflow 可解析 | 本机 | PyYAML 解析四个 workflow | `build.yml` 有 `macos` / `linux` / `android` / `windows` 四个 job | 2026-12-10 Claude：通过 |
| [x] | RA6b 全新检出演练 | 本机 | 按仓库记录的提交另外检出一份（只拉 job 列的子模块），照 `android` job 的步骤顺序跑：装依赖、打补丁、`--prebuilt`、编安卓 FFmpeg、生成 PathQL 客户端、还原签名、出包、`Verify package` | 全部通过，只出一个 APK，`Remove signing files` 之后不留 keystore | 2026-12-11 Claude：通过，出包约 9 分钟，34 个内置插件。没覆盖到的：runner 的 22.04 系统与 Rust 1.97.1（本机 1.96.1）、装 SDK / apt 包、读 GitHub 的 secret、缓存。当时还要编宿主 cli、生成 PathQL 客户端、自己打插件包，现在都不做了，见末尾「前端去掉生成的 PathQL 客户端」一节 |
| [x] | RA7 Android job 跑通 | GitHub Actions | 打 `v<版本>-ci-test-android.<序号>` 标签 | `Android (arm64)` 绿；`Verify package` 打出发版证书、`libkabegame.so` 与内置插件数；artifact `kabegame-<tag>-android-arm64` 里只有那个 APK | 2026-12-11 第一次试跑（`v4.7.1-ci-test-android.1`）停在 `Build Kabegame`：编 vendored OpenSSL 时找不到 `aarch64-linux-android-ranlib`，`make install_dev` 失败。已修，见 PC8，还没重跑。2026-12-11 Claude：第二次试跑（`v4.7.1-ci-test-android.2`，run 48792740606）通过，没有缓存、全程 28 分钟，APK 129.9 MB，内置插件 34 个，新旧两张证书都对 |
| [ ] | RA8 缓存 | GitHub Actions | main 上跑过一次后再打测试标签 | Android 的 FFmpeg 缓存命中、`Build FFmpeg` 跳过；Rust / Gradle 缓存命中 | 未测；FFmpeg 键带 NDK 版本 |
| [ ] | RA9 覆盖安装 | 真机 | 装着 4.7.1 的 APK，装 CI 出的 APK | 直接覆盖升级、数据还在 | 未测 |
| [ ] | RA10 发布 | GitHub Actions | 发下一个版本 | Release 上有 `Kabegame_<版本>_android-preview.apk`，下载说明表格里有 Android 一行 | 未测 |

## 流水线按平台拆开，测试标签可以只跑一个平台

2026-12-11。`build.yml` 拆成四个 `build-<平台>.yml`，自己只剩按 `inputs.platform` 挑平台；`release-ci-test.yml` 加 `select` job，
从标签 `v<版本>-ci-test[-<平台>].<序号>` 读出平台、顺便核对版本号（四个平台各自的那份核对删掉）。Android 原来要等 Linux job
编好的 cli 来打插件包，单独跑时没有，现在插件包从插件仓库的 Release 下载，用不着 cli（见末尾一节）。测试标签一律只读缓存：`actions/cache` 拆成 restore + 只在 main 上跑的 save，
`setup-gradle` 用 `cache-read-only`；`setup-msys2` 没有只读的档，测试标签上直接不用它的缓存。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SP1 拆分没改动步骤 | 本机 | PyYAML 解析，逐步骤比对拆分前后 | 桌面三个平台除了版本核对与缓存步骤，其余步骤与 job 配置都不变；job id 不变（rust-cache 的键含它） | 2026-12-11 Claude：符合；没有跑 actionlint |
| [x] | SP2 读标签 | 本机 | 抽出 `select` 的脚本，喂各种标签名 | `-ci-test.1` → all，`-ci-test-<四个平台>.<n>` → 对应平台；平台名拼错、漏序号、两个平台、版本不符都报错退出 | 2026-12-11 Claude：12 个标签全部符合 |
| [x] | SP3 只跑一个平台 | GitHub Actions | 打 `v<版本>-ci-test-android.1` | 只有 Android 跑，其余三个显示 skipped，整次运行绿 | 2026-12-11 Claude：`v4.7.1-ci-test-android.2` 只跑 Android，另外三个 skipped，整次绿 |
| [x] | SP4 Android 不等别的 job | 本机 | 看 `build-android.yml` | 没有 `needs`，也不下载别的 job 的 artifact；插件包来自插件仓库的 Release | 2026-12-11 Claude：符合；下载插件包的验证见 PC6、PC7 |
| [x] | SP5 测试标签不存缓存 | GitHub Actions | 打一个测试标签跑完后看 `gh cache list` | 没有这个标签名下的条目 | 2026-12-11 Claude：`v4.7.1-ci-test-android.2` 跑完后缓存列表里没有它的条目 |
| [ ] | SP6 发布仍是四个全跑 | GitHub Actions | 发下一个版本 | 四个平台都跑，main 名下存下缓存 | 未测 |

## 安卓换正式签名（密钥轮换）

2026-12-11。原来的发版 key 是一把调试证书（`CN=Android Debug`）。Android 只让同一把 key 的包覆盖升级，所以用 APK Signature Scheme
v3.1 的密钥轮换：`scripts/android-signing.ts` 在 release-plugin 复制 APK 时用新旧两把 key 重签，Android 13 起认新的，12 及以下认旧的。
CI 多两个 secret（`ANDROID_RELEASE_KEYSTORE_BASE64` / `ANDROID_RELEASE_KEYSTORE_PASSWORD`；别名写在 `build-android.yml` 里，
存成 secret 会让日志里的 `kabegame` 全变成 `***`），
`Verify package` 对照入库的 `signing-lineage.bin` 核对两张证书。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | KR1 签名链路 | 本机 | 用一次性的假 key（密码带反斜杠、空格、引号、`$`）跑 CI 的还原密钥 → 重签 → 核对 → 清理 | 两把都在时通过；缺 secret、只有旧签名的包都报错；清理后不留 keystore | 2026-12-11 Claude：符合；`zipalign -c -P 16` 通过 |
| [x] | KR2 正式的轮换凭证 | 本机 | 用真 key 生成 `signing-lineage.bin`，出一个 release 包 | `apksigner verify --print-certs`：API 33 起是新证书，24–32 是 `329baf21…2c2a0b` | 2026-12-11 Claude：拿 4.7.1 的 release 包重签，符合；新证书 `7271d43a…485b6f`（RSA 4096）；CI 的 `Verify package` 脚本通过；三个 secret 已设 |
| [ ] | KR3 Android 13 以上覆盖升级 | 真机 | 装着 4.7.1，装新签名的包 | 直接覆盖，数据还在 | 未测 |
| [ ] | KR4 Android 12 及以下覆盖升级 | 真机 / 模拟器 | 同上 | 直接覆盖，数据还在 | 未测 |
| [x] | KR5 私钥没进仓库 | 本机 | `git ls-files '*.jks'`、`git check-ignore` | 没有跟踪任何 `.jks`，新旧两把都被忽略 | 2026-12-11 Claude：符合，git 历史里也没有；`signing-lineage.bin` 不含私钥、要入库 |

## 前端去掉生成的 PathQL 客户端，Android 流水线不再编 cli

2026-12-11。前端从 `@kabegame/pathql-client` 只用了 `encodeSeg` / `decodeSeg`，移到 `apps/kabegame/src/utils/pathqlSegment.ts`，包、
`scripts/generate-pathql-client.ts` 与四条流水线的 `Generate PathQL client` 一起删掉。Android 流水线因此只剩打插件包还要 cli，改成从
`kabegame/crawler-plugins` 的 Release 下载 `.kgpg`，宿主的 FFmpeg 与 cli 都不编了。顺带修掉第一次试跑时 OpenSSL 找不到 ranlib 的失败。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PC1 路径段转义 | 本机 | `deno task test src/utils/pathqlSegment.test.ts`（在 `apps/kabegame`） | 与 Rust 侧 `escape_path_segment` / `unescape_path_segment` 的用例输入输出相同，往返一致 | 2026-12-11 Claude：19 条通过 |
| [x] | PC2 前端单测与类型 | 本机 | `apps/kabegame` 全部 vitest；`check-kabegame` skill 加 `--skip cargo` | 全过 | 2026-12-11 Claude：134 个文件 1355 条通过；vue-tsc 0 错误 |
| [x] | PC3 依赖锁 | 本机 | `deno install` 后再 `deno install --frozen` | 都成功，`deno.lock` 没有变化，`node_modules` 里不再有 `@kabegame/pathql-client` | 2026-12-11 Claude：符合 |
| [x] | PC4 没有残留引用 | 本机 | 全仓搜 `pathql-client`、`pathql:generate` | 只剩历史记录（`versions/`、`.claude/plans/`）与 CLI 自己的文档 | 2026-12-11 Claude：符合 |
| [x] | PC5 流水线只少该少的步骤 | 本机 | PyYAML 解析，逐步骤与 HEAD 比对 | 桌面三个平台只少 `Generate PathQL client`；Android 另少宿主 FFmpeg 两步与 `Build kabegame-cli`，多 `Download plugin packages` | 2026-12-11 Claude：符合；没有跑 actionlint |
| [x] | PC6 下载插件包 | 本机 | 抽出 `Download plugin packages` 的脚本，在 gitlink 与主仓相同的临时仓库里跑 | 找到 v4.7.0，下载 34 个 `.kgpg`，不含 `index.json` | 2026-12-11 Claude：符合；`index.json` 里的版本与该提交的插件源码一致 |
| [x] | PC7 插件仓库没发版 | 本机 | 同上，gitlink 换成没有 tag 指向的提交 | 退出码 1，说明插件仓库的这个提交还没发版 | 2026-12-11 Claude：符合 |
| [x] | PC8 OpenSSL 用 NDK 的 ranlib | 本机 | 清掉安卓的 `openssl-sys` 后 `deno task check -c kabegame --mode android` | 编过，`openssl-sys` 的构建输出里 ranlib 是 NDK 的 `llvm-ranlib` | 2026-12-11 Claude：符合 |
| [ ] | PC9 用到转义的页面 | 桌面 | 画廊搜带 `/`、开头是 `~` 的词；打开任务详情、运行配置详情与其关联任务、任务抽屉里搜索 | 结果与改之前相同 | 未测 |
| [ ] | PC10 流水线 | GitHub Actions | 打一个全平台的测试标签 | 四个平台都绿；Android 的 `bundled plugins` 是 34 | 未测 |

## 插画全平台改用 WebP

2026-12-11。五张插画（看板娘站立 / 挥手、图片丢失、空画册、畅游 logo）桌面与 Android 原来用 PNG 原图，共 7.5 MB；Web 版早有按显示
尺寸 3 倍压缩的 WebP，共 245 KB。改成全平台都用 WebP，删掉 PNG 原图与 `vite.config.ts` 里只为二选一存在的 `dropUnreferencedSrcAssets`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | IL1 画质 | 本机 | 同尺寸并排比对 PNG 与 WebP | 看不出差别；WebP 正好是界面显示尺寸的 3 倍 | 2026-12-11 Claude：符合 |
| [x] | IL2 产物 | 本机 | Android 模式与 Web 模式各跑一次 vite build | 产物里五张都是 WebP，没有这几张的 PNG | 2026-12-11 Claude：符合，两种模式都能构建；vue-tsc 0 错误 |
| [ ] | IL3 界面 | 桌面 / Android | 看看板娘（含挥手）、空画册、丢失图片的占位、没有记录时的畅游页 | 五张都正常显示，看板娘背景透明 | 未测 |

## 打包插件不再依赖 kabegame-cli

2026-12-12。主程序的 `dev` / `b` / `build:web` 都要在编译前先打插件包，原来靠 `kabegame-cli plugin pack`，所以得先编一遍它。改成
`src-crawler-plugins/package-plugin.ts` 自己校验清单、写出 `.kgpg`；`kabegame-cli plugin pack` 不动，留给插件作者用。这是去掉单独的
`kabegame-cli` 的第一步，计划见 `.claude/plans/cli-remove/`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | PP1 与 CLI 等价 | 本机 | 打包脚本与 4.7.1 的 `kabegame-cli` 各打一遍 34 个插件，解开比对 | 条目、内容、头部前 64 字节逐字节相同；同一插件打两遍产物逐字节相同 | 2026-12-11 Claude：34 个全部符合；2026-12-12 内联进脚本后重打，34 个包与当时逐字节相同 |
| [x] | PP2 应用能读 | 本机 | 34 个新包逐个 `kabegame-cli plugin run <包> --print-config --via local` | 都能读出清单 | 2026-12-11 Claude：28 个打印出配置；另 6 个读完清单后因缺必填变量（3 个）或是 WebView 后端（3 个）停下，符合预期 |
| [x] | PP3 图标 | 本机 | 并排比对 8 个小图标插件新旧包头部里的图标 | 看不出差别 | 2026-12-11 Claude：符合；不到 128 px 的图标放大算法与原来不同，像素值有差 |
| [x] | PP4 打包脚本 | 本机 | `deno task package` 的全部、单个、`--only` 三种用法 | 产物齐全，`--only` 照旧清掉别的包 | 2026-12-12 Claude：符合，全部一遍 34 个成功 |
| [x] | PP5 校验 | 本机 | 用临时插件目录逐条喂不合规的清单（版本、路径越界、图片没声明、`when` 成环等 28 种） | 全部拒绝并说明原因 | 2026-12-12 Claude：28 种全部拒绝；图片路径归一化的 24 个用例与 Rust 一致 |
| [x] | PP6 前端 | 本机 | vue-tsc 与应用的 vitest | 全过 | 2026-12-12 Claude：vue-tsc 0 错误；136 个文件 1368 条通过 |
| [ ] | PP7 dev 启动 | 桌面 | 删掉 `target/*/kabegame-cli` 后 `deno task dev -c kabegame` | 正常启动，「源」页面插件与图标都在，文档里的图片正常 | 未测 |
| [ ] | PP8 出包 | Ubuntu 22.04 虚拟机 / CI | 不编 cli 直接 `deno task b -c kabegame --release` | 正常出包，装好后内置插件齐全 | 未测 |
| [ ] | PP9 快捷预览的 banner 图 | 桌面 / Android | 「源」页面右键插件卡片、收集弹窗的插件下拉里悬停（Android 为长按），再打开插件详情 | 有 banner 图的插件三处都出走马灯；商店里没装的不出图；切换插件不串图 | 未测；2026-12-12 起三处共用 `useBannerPreviewImages` |

## 删掉没人用的 windowState 设置

2026-12-12。主窗口每次居中弹出，`windowState` 从来没有写入方，前端登记的 `set_window_state` 后端也没有。整条链路删掉：命令、core 的设置键
与类型、app IPC 的 `SettingsGetWindowState`、前端设置项、五种语言的文案。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WS1 编译与单测 | 本机 | `check-kabegame` skill；应用的 vitest；`kabegame-core --lib settings` | 全过 | 2026-12-12 Claude：vue-tsc 与 cargo 0 错误；136 个文件 1368 条、core 58 条通过 |
| [x] | WS2 没有残留引用 | 本机 | 在 `apps`、`packages`、`src-tauri`、`src-crawler-plugins`、`scripts`、`cocs` 里搜 `window_state` / `windowState` | 一处都没有 | 2026-12-12 Claude：符合 |
| [x] | WS3 旧设置文件 | 桌面 | 用带 `"windowState": null` 的 `settings.json` 启动，改一项设置 | 正常启动，其它设置不变；保存后文件里没有 `windowState` | 2026-12-12 Claude：Linux dev 上符合，其余键与值都没变 |

## 本地导入里 WPE 来源的说明文字

2026-12-12。`gallery.wpeScanHint` 还写着场景壁纸「暂时只能渲染一小部分」，早已不符，改成「支持视频、网页与场景壁纸。如果场景壁纸显示缩略图，
请从窗口右上角打开 GitHub，截图提 issue 给我们」。只改五种语言的文案，键名不变。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | WH1 中文文案 | 桌面 | 打开「从本地导入」，切到「Wallpaper Engine 壁纸」 | 顶部说明是新文案，排版正常，不和「重新扫描」按钮挤在一起 | 2026-12-12 Claude：Linux dev 上符合，两行 |
| [x] | WH2 其它语言 | 桌面 | 界面语言依次切成英、日、韩、繁中，看同一处 | 都是新文案，长一点的换行正常 | 2026-12-12 Claude：Linux dev 上只切页面的语言、没改设置，四种都符合（英、日四行，韩三行，繁中两行） |

## 命令行并入主程序

2026-12-12。去掉 `kabegame-cli` 这个单独的程序，命令行由主程序提供：第一个参数是 `--cli` 时，`kabegame` 在单实例转发与 CEF 初始化之前
就转去当命令行用。代码搬进 `src-tauri/kabegame/src/cli/`，子命令、参数、输出、退出码与 IPC 协议都不变。仓库内开发用 `deno task cli`。
计划见 `.claude/plans/cli-remove/`；`kabegame-cli` 薄封装与 Windows 终端见下一节，流水线、文档是后面几期。

下面的「沙盒」是把 dev 主程序硬链接进一个假的仓库根里跑，数据、图片、临时目录都落在里面，不碰真实数据。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CM1 编译 | 本机 | 桌面 `check-kabegame` skill 加 `--skip vue`；Web 与 Android 各 check 一遍 | 全过 | 2026-12-12 Claude：三种都是 0 错误。Android 那遍跳过了渲染 `tauri.conf.json`（会让正开着的 dev 应用换成安卓配置重启），改用 `TAURI_CONFIG` 传安卓的配置 |
| [x] | CM2 单测 | 本机 | `test-kabegame` skill：`kabegame --lib cli::`、`kabegame-core --lib logging::`；`pathql-rs` 的 `client_codegen_snapshot` | 全过，命令行的条数与搬之前相同 | 2026-12-12 Claude：27 条（搬之前也是 27）、10 条、2 条，都通过 |
| [x] | CM3 构建脚本的提示 | 本机 | `deno task b --help`、`deno task check -c kabegame-cli` | 组件只有 `kabegame`；后者说没有这个组件 | 2026-12-12 Claude：符合 |
| [x] | CM4 与旧 CLI 一致 | 沙盒 | 与 4.7.1 的 `kabegame-cli` 同样的命令各跑一遍：全部子命令的 `--help`、`plugin new`（两种后端）/ `pack` / `import`、`plugin run` 的 `--print-config` 与 `--dry-run`、同一份库上的 9 条 `pathql query`、`pathql generate` | 输出与退出码相同，只差程序名 | 2026-12-12 Claude：符合；`plugin pack` 的产物逐字节相同，`pathql query` 的 JSON 逐字节相同 |
| [x] | CM5 任务类命令 | 沙盒 | `plugin run` 真跑（本机起一个图片服务器）、`--freeze-template`、`--max-downloads`；`data import-image` 带与不带 `--album` | 图片入库；模板冻结进 metadata；`--album` 的图进了那个画册 | 2026-12-12 Claude：符合 |
| [x] | CM6 `--via` | 沙盒 / dev 应用 | `plugin run --print-config` 三个值各一遍；主程序关着时 `--via app`；数据目录与主程序不同时 | `auto` / `app` 由主程序执行，`local` 在本进程；连不上时 `--via app` 报错退出码 1，`auto` 退回本地 | 2026-12-12 Claude：符合；`log tail`、`task concurrency` 对 `--via local` 照旧拒绝 |
| [x] | CM7 主程序开着 | dev 应用 | `plugin run --dry-run`、`task concurrency`、`log tail`；strace 看连了哪些 socket | 由主程序执行；不碰 X11 / Wayland，主窗口不被唤到前台 | 2026-12-12 Claude：符合，整个进程只连了主程序的 IPC socket |
| [x] | CM8 主程序关着、没有显示环境 | 沙盒 | 去掉 `DISPLAY`、`WAYLAND_DISPLAY` 跑全部命令 | 正常；没有窗口，没有多出 `kabegame-cef-helper` | 2026-12-12 Claude：符合 |
| [x] | CM9 在哪个目录跑 | 本机 | 在仓库外的目录用 `deno task --cwd <仓库> cli` 跑 `plugin new demo`、`plugin pack --plugin-dir … --output demo.kgpg` | 相对路径按所在的目录算 | 2026-12-12 Claude：符合；`--config <仓库>/deno.json` 与直接 `deno run -A <仓库>/scripts/run.ts cli` 也一样 |
| [x] | CM10 帮助与退出码 | 本机 | `deno task cli --help`、`plugin run --help`、不带子命令、参数写错、命令失败、`--version` | 用法写成 `kabegame-cli …`；不带子命令与参数写错 2，命令失败 1 | 2026-12-12 Claude：符合；路径参数里有非 UTF-8 字符时正常报错，不崩。改成薄封装之后重跑一遍，`--version` 打印 `kabegame-cli 4.7.1`，与 4.7.1 的 CLI 相同 |
| [x] | CM11 标准输出干净 | 本机 | `deno task cli pathql query … 2>/dev/null` 交给 JSON 解析器 | 能解析 | 2026-12-12 Claude：符合，构建系统的日志都在标准错误 |
| [x] | CM12 Ctrl+C | 沙盒 / dev 应用 | 伪终端里 `plugin run` 跑到一半按 Ctrl+C，本地与经主程序各一遍；另一遍先把主程序进程 SIGSTOP 住再按 | 任务在库里是 `canceled`、退出码 1；提示符在程序退出之后才回来 | 2026-12-12 Claude：符合，SIGSTOP 住的 3 秒里提示符没有回来 |
| [x] | CM13 不多编一遍 | 本机 | `deno task dev` 编完后跑 `deno task cli`；反过来用同样的环境变量重放 dev 的两条 cargo 命令 | 主 crate 都不重编 | 2026-12-12 Claude：符合，`deno task cli --version` 一次 0.4 秒 |
| [x] | CM14 找不到仓库根 | 本机 | dev 主程序放到仓库外跑 `--cli pathql query` | 报错退出码 1，不去读系统用户数据目录 | 2026-12-12 Claude：符合 |
| [ ] | CM15 不带 `--cli` 启动 | 桌面 | 正常启动、`--minimized` 自启动、双击 `.kgpg`、已经开着时再启动 | 与以前相同 | 未测；dev 应用改完后能正常启动 |
| [ ] | CM16 Web 版带 `--cli` | Web | 启动 Web 版时第一个参数给 `--cli` | 报「此构建不包含命令行」，退出码 2，服务器没起来 | 未测，只过了编译 |
| [ ] | CM17 macOS / Windows | 真机 | `deno task cli` 跑 `--version`、`plugin run`、Ctrl+C | 与 Linux 相同 | 未测；Windows 发布版的终端见下一节 |
| [ ] | CM18 出包 | Ubuntu 22.04 虚拟机 / CI | `deno task b --release` | 只出安装包，没有单独的 `kabegame-cli-*`；装好后 `kabegame-cli --version` 打印版本 | 未测 |

## `kabegame-cli` 薄封装

2026-12-12。`kabegame-cli` 这个名字保留，但只是装在主程序旁边的一层薄封装（`src-tauri/kabegame/src/bin/kabegame-cli.rs`），等同于
`kabegame --cli`：Linux / macOS 上把自己替换成主程序；Windows 上是控制台程序，启动主程序、等它结束、返回它的退出码，终端才会等它。
Windows 的主程序是图形程序，进入命令行模式时还要接上启动它的终端（`src/cli/console.rs`），才有输出、收得到 Ctrl+C。安装位置：
Windows 与 `kabegame.exe` 同目录，Linux `/usr/bin/kabegame-cli`，macOS `Kabegame.app/Contents/MacOS/kabegame-cli`。
计划见 `.claude/plans/cli-remove/p3-windows.md`。

开发机上没有 Windows：Windows 的几条只做了类型检查和 wine 里的测试，真机等流水线跑，每一条都要在 cmd、Windows PowerShell 5、
PowerShell 7 里各跑一遍。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | KC1 编译与单测 | 本机 | `check-kabegame` skill 加 `--skip vue`；`test-kabegame` skill：`kabegame --lib cli::` | 0 错误；27 条通过 | 2026-12-12 Claude：符合 |
| [x] | KC2 Windows 类型检查 | 本机 | 临时 crate 引入 `console.rs` 与 `kabegame-cli.rs`，`cargo check --target x86_64-pc-windows-msvc`，debug 与 release 各一遍 | 0 错误、0 警告 | 2026-12-12 Claude：符合；`windows-sys` 与仓库同为 0.52.0 |
| [x] | KC3 打包配置 | 本机 | 按 Windows、macOS、Linux、Android 各渲染一次 `tauri.conf.json.handlebars` | 三个桌面平台的 `bins` 都有 `kabegame-cli`；macOS 的 `files` 有 `MacOS/kabegame-cli`，deb 与 rpm 的有 `/usr/bin/kabegame-cli`；Android 没有 `bins` | 2026-12-12 Claude：符合 |
| [x] | KC4 封装（Linux） | 本机 | `deno task cli`（经 `target-dev/debug/kabegame-cli`）跑 `--version`、帮助、不带子命令、命令失败、`pathql query`；经别处的软链调用；把它单独拷到别处调用；去掉显示环境调用 | 版本、帮助、退出码与输出都和直接跑 `kabegame --cli` 相同；软链调用找得到主程序；单独拷走时报出要找的完整路径、退出码 1 | 2026-12-12 Claude：符合；封装只依赖 libc，4.7 MB（debug） |
| [x] | KC5 主程序接上终端 | wine | 假主程序编成图形程序、引入同一份 `console.rs`，直接从终端跑、`> out.txt` 跑 | 终端里有输出；文件里是完整输出，stderr 还在终端上 | 2026-12-12 Claude：符合；不放回原来的句柄时文件是空的 |
| [x] | KC6 Windows 上的等待与 Ctrl+C | wine | 当时的 `bin\kabegame.exe` 启动器（与现在 `kabegame-cli.exe` 的命令行那一支相同）：带空格、引号、`&`、`%`、结尾反斜杠、空串、中文的参数；指定退出码；按 Ctrl+C | 参数原样传到，退出码一致；Ctrl+C 之后主程序收尾完提示符才回来 | 2026-12-12 Claude：符合；去掉 Ctrl+C 的处理，提示符会提前回来 |
| [x] | KC7 等命令结束 | Windows 安装版 | `<安装目录>\kabegame-cli --version` | 输出完才回到提示符 | 2026-12-12 `v4.7.2-ci-test-windows.1`：符合：cmd 里重定向到文件后立刻读得到版本，PowerShell 7 / 5 里退出码与输出都对 |
| [ ] | KC8 跑任务 | Windows 安装版 | `plugin run`，跑到一半按 Ctrl+C | 进度条正常刷新，中文不乱码；任务是 `canceled`，提示符正常回来 | 未测 |
| [x] | KC9 退出码 | Windows 安装版 | 一条失败的命令、一条参数写错的命令，看 `%ERRORLEVEL%` / `$LASTEXITCODE` | 分别是 1、2 | 2026-12-12 `v4.7.2-ci-test-windows.1`：三种终端里都是：不带子命令 2，`plugin run` 一个不存在的 `.kgpg` 1 |
| [x] | KC10 重定向与管道 | Windows 安装版 | `> out.txt`、`\| more`，经 `kabegame-cli` 各一遍；cmd 里另外直接跑 `kabegame --cli` | 都拿得到完整输出。PowerShell 里直接跑图形程序的主程序拿不到输出（`v4.7.2-ci-test.2` 实测），这是 `kabegame-cli` 存在的原因，不算失败 | 2026-12-12 `v4.7.2-ci-test-windows.1`：符合：经 `kabegame-cli` 的重定向与管道在三种终端里都拿得到输出；cmd 里直接跑 `kabegame --cli` 重定向到文件也拿得到。PowerShell 里直接跑主程序拿不到（`v4.7.2-ci-test.2`），预期 |
| [ ] | KC11 特殊字符 | Windows 安装版 | 参数里带空格、引号、`&`、`%` | 原样传到 | 2026-12-12 `v4.7.2-ci-test-windows.1`：空格、`&`、`%` 在三种终端里都原样传到，路径一字不差；双引号没测（Windows 的路径不能带它，Windows PowerShell 5 也会改掉参数里的双引号） |
| [ ] | KC12 安装与卸载 | Windows 安装版 | 全新安装、覆盖安装、卸载；双击主程序 | 安装目录里有 `kabegame-cli.exe`、覆盖装后可用，卸载后没有残留；双击主程序没有黑窗口闪过 | 2026-12-12 `v4.7.2-ci-test-windows.1`：全新安装与静默卸载符合（`kabegame-cli.exe` 在 `kabegame.exe` 旁边，卸载后安装目录整个没了）；覆盖安装与双击主程序要人看，未测 |
| [ ] | KC13 Linux / macOS 安装包 | CI / 真机 | 装好 deb、rpm、dmg 后，去掉显示环境跑 `kabegame-cli --version`；macOS 从 `/usr/local/bin` 的软链调用 | 打印版本 | 2026-12-12 流水线：解开的 deb 里（`v4.7.2-ci-test.2`）与挂上的 dmg 里（`-macos.1`）`kabegame-cli --version` 都打印版本；真正装上 deb / rpm / dmg 之后跑、macOS 经软链调用，未测 |

## 流水线检查命令行

2026-12-12。`kabegame-cli` 改成随安装包装在主程序旁边之后，三个桌面平台的流水线不再单独编它（「Build kabegame-cli」删掉），
artifact 里也不再有 `kabegame-cli-*`。它藏在包里，坏了不会在构建时暴露，所以各平台的检查改查包里的封装：Linux 在解开的 deb 里跑
`--version`、rpm 查有 `/usr/bin/kabegame-cli`；macOS 挂上发出去的 dmg、从里面的 `.app` 跑 `--version`；Windows 查安装包清单，
再把安装包静默装到临时目录，用装好的 `kabegame-cli.exe` 在 PowerShell 7、Windows PowerShell 5、cmd 里各跑一遍，最后静默卸载
（`.github/scripts/windows-cli-check.ps1` 与 `.cmd`）。Release 的下载表格去掉命令行那一行；AUR 的 `PKGBUILD` 与 `aur-publish.yml` 认得
`/usr/bin/kabegame-cli`。计划见 `.claude/plans/cli-remove/p4-release.md`。

本机没有 PowerShell、`rpm`、`bsdtar`、`shellcheck`、`actionlint`，也不下载：`.ps1` 只审读过；Linux、macOS、AUR 那几段用假的包或假的工具在本机模拟，
cmd 那一份在 wine 的 cmd 里跑（wine 的 cmd 不是真的 cmd，只证明写法与判断逻辑）。真跑要推测试标签，Windows 那几步通过后，上一节的
KC7、KC9、KC10、KC11（双引号除外）可以照流水线的结果勾上，KC12 只覆盖全新安装与卸载，KC13 只覆盖 deb 与 `.app` 没装的时候。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CI1 workflow 可解析 | 本机 | PyYAML 解析 `.github/workflows/` 下全部文件，列出 Windows、macOS、Linux job 最后几步的名字、`id`、`shell`、`if` | 都能解析；Windows 的安装、三种终端、卸载依次排在「Verify packages」之后、「Upload artifacts」之前，后四步都是 `!cancelled() && steps.cli-install.outcome == 'success'` | 2026-12-12 Claude：符合 |
| [x] | CI2 bash 语法 | 本机 | 全部 workflow 里 shell 为 bash 的 `run:`（`${{ }}` 换成占位）逐个 `bash -n`；`PKGBUILD` 也 `bash -n` | 0 错误 | 2026-12-12 Claude：60 段全部通过；shellcheck 与 actionlint 本机没有，未跑 |
| [x] | CI3 Linux 检查 | 本机 | 抽出 `build-linux.yml`「Verify packages」的脚本，在假仓库里跑：deb 用 `dpkg-deb -b` 现做（`usr/bin/kabegame-cli` 软链到 `target-dev/debug/kabegame-cli`，其余软链到 4.7.1 的 deb 解出来的文件），`rpm` 换成只会 `-qlp` 的假命令；当前 shell 里有 `DISPLAY` 与 `WAYLAND_DISPLAY` | 打印 `usr/bin/kabegame-cli --version: kabegame-cli 4.7.1`，退出 0；deb 里没有封装、rpm 里没有封装、`Cargo.toml` 的版本对不上、封装是新 glibc 编的，各自报对应的 `::error::` 并退出 1 | 2026-12-12 Claude：符合；封装经 `env -u` 去掉显示环境照样打印版本，dev 封装只要 `GLIBC_2.34` |
| [x] | CI4 macOS 检查 | 本机 | 抽出 `build-macos.yml`「Verify kabegame-cli」的脚本，假的 `Kabegame.app/Contents/MacOS/kabegame-cli` 软链到 dev 封装；分别不设、设相对、设绝对的 `CARGO_TARGET_DIR`，以及没有 `.app` | 找得到的打印版本、退出 0；找不到的报出完整路径、退出 1 | 2026-12-12 Claude：符合；bash 5 上跑的，macOS 的 bash 3.2 没试，脚本里没用 3.2 不支持的写法 |
| [x] | CI5 cmd 那一份 | wine 10 | 用 rust-lld 现编一个不链运行库的假 exe（照真程序的 `--version`、不带子命令、`plugin run` 报错与退出码），放成 `kabegame-cli.exe` 与 `kabegame.exe`，新建的 wine 前缀里 `cmd /c windows-cli-check.cmd` | 六项全部 `ok`，退出 0；版本给错、报错里的路径多一个双引号、少了 `kabegame.exe`、不带参数，各自报错并退出 1 / 2 | 2026-12-12 Claude：符合；wine 的 `findstr` 不认 `/L`、`/B`（打印一行提示但照样找到），真的 cmd 认得 |
| [x] | CI6 PE 子系统 | 本机 | 用 `.ps1` 里同样的偏移（`e_lfanew + 4 + 20 + 68`）读上面两个假 exe（控制台、图形各编一个）与 wine 自带的 `cmd.exe`、`notepad.exe` | 3、2、3、2 | 2026-12-12 Claude：符合 |
| [x] | CI7 AUR 检查 | 本机 | 抽出 `aur-publish.yml` 查 deb 内容的那一段，`bsdtar` 换成吐清单的函数；给全的清单与缺 `usr/bin/kabegame-cli` 的清单 | 前者通过；后者报 `Missing usr/bin/kabegame-cli` 并退出 1 | 2026-12-12 Claude：符合 |
| [x] | CI8 没有旧文件名 | 本机 | `grep -rn kabegame-cli-standard .github scripts` | 没有结果 | 2026-12-12 Claude：符合；`scripts/AGENTS.md` 里还有 `deno task b -c kabegame-cli` 的说明，归文档那一期 |
| [x] | CI9 `.ps1` 语法 | Windows | 用 Windows PowerShell 5.1 与 PowerShell 7 解析 `windows-cli-check.ps1` | 都能解析 | 2026-12-12 `v4.7.2-ci-test-windows.1`：Windows PowerShell 5.1.26100 与 PowerShell 7.6.10 都解析、跑完了整个脚本 |
| [x] | CI10 Linux job | CI | 推 `v4.7.1-ci-test-linux.<n>` 或全平台标签，看「Verify packages」 | 打印 `usr/bin/kabegame-cli: GLIBC_2.xx`（不超过 2.35）、`usr/bin/kabegame-cli --version: kabegame-cli <版本>`，rpm 那一行通过 | 2026-12-12 `v4.7.2-ci-test.2`：符合：`usr/bin/kabegame-cli` 是 GLIBC_2.34，主程序 2.35，`--version` 打印 `kabegame-cli 4.7.2`，rpm 里有 `/usr/bin/kabegame-cli` |
| [x] | CI11 macOS job | CI | 同上，看「Verify kabegame-cli」 | `Contents/MacOS` 里有 `kabegame`、`kabegame-cef-helper`、`kabegame-cli`，打印版本 | 2026-12-12 `v4.7.2-ci-test-macos.1`：符合：挂上 dmg 后 `Contents/MacOS` 里有 `kabegame`、`kabegame-cef-helper`、`kabegame-cli`（365 KB），`--version` 打印 `kabegame-cli 4.7.2`。`v4.7.2-ci-test.2` 时检查去找 `target/…/bundle/macos/Kabegame.app`，只打 dmg 时它已被 tauri 删掉，改成挂 dmg |
| [x] | CI12 Windows 安装包 | CI | 同上，看「Verify packages」与「Install for the command-line check」 | 清单里有 `kabegame-cli.exe`；装好后两个 exe 都在安装根、没有 `bin\`，子系统分别是 2、3 | 2026-12-12 `v4.7.2-ci-test.2`：符合：清单里有 `kabegame-cli.exe`；装好后两个 exe 都在安装根、没有 `bin\`，子系统 2、3；runner 上有 WebView2（158.0） |
| [x] | CI13 PowerShell 7 | CI | 看「Verify the command line (PowerShell 7)」 | 五项全部（不查直接跑主程序） `ok` | 2026-12-12 `v4.7.2-ci-test-windows.1`：五项全部 ok。`v4.7.2-ci-test.2` 时还查了「直接跑主程序」：PowerShell 对图形程序拿不到输出、文件是空的，那正是要用 `kabegame-cli` 的场合，已改成只在 cmd 里查 |
| [x] | CI14 Windows PowerShell 5 | CI | 看「Verify the command line (Windows PowerShell 5)」 | 第一行是 `powershell: PowerShell 5.1… (Desktop)`，五项全部（不查直接跑主程序） `ok` | 2026-12-12 `v4.7.2-ci-test-windows.1`：五项全部 ok，PowerShell 5.1.26100 |
| [x] | CI15 cmd | CI | 看「Verify the command line (cmd)」 | 六项全部 `ok` | 2026-12-12 `v4.7.2-ci-test.2` 与 `v4.7.2-ci-test-windows.1`：六项全部 ok，包括直接跑主程序重定向到文件 |
| [x] | CI16 卸载 | CI | 看「Uninstall after the command-line check」 | 两个 exe 消失，最好整个安装目录都没了；别的残留只出 warning | 2026-12-12 `v4.7.2-ci-test.2` 与 `v4.7.2-ci-test-windows.1`：两个 exe 消失，整个安装目录也没了，没有 warning |
| [x] | CI17 artifact | CI | 下载三个桌面平台的 artifact | 没有单独的 `kabegame-cli-*`；deb、rpm、dmg 里的 `.app`、Windows 安装包里都有 `kabegame-cli` | 2026-12-12：`v4.7.2-ci-test.2`（Linux）、`-windows.1`、`-macos.1` 的发布目录里都只有安装包，没有 `kabegame-cli-*`；deb、rpm、dmg 里的 `.app`、Windows 安装包里都有 `kabegame-cli`（见 CI10–CI12） |
| [ ] | CI18 Release 页与 AUR | GitHub | 下一次正式发版 | 下载表格没有命令行那一行；AUR 发布那一步通过，装好的包里有可执行的 `/usr/bin/kabegame-cli` | 未测，要等发版 |


## 命令行的文档与技能

2026-12-15。命令行并入主程序的最后一期：文档里不再有单独下载命令行的说明，改成「装了 Kabegame 就有」，写清三个平台装在哪、
怎么放进 `PATH`（Windows 用 PowerShell 读出用户级 `Path` 再追加，macOS 软链到 `/usr/local/bin`），`kabegame --cli` 也行但 Windows
终端里直接跑主程序拿不到退出码，仓库内用 `deno task cli`。开发文档（`AGENTS.md`、`scripts/AGENTS.md`、`cocs/`）改指
`src-tauri/kabegame/src/cli/` 与 `src/bin/kabegame-cli.rs`；`kabegame-plugin` 技能的 `run-cli.sh` 与插件仓库 `run-crawler-plugin` 的
driver 先 `deno task cli --version` 编好、再直接运行 `target-dev/debug/kabegame-cli`，`--release` 用 `PATH` 里安装版的 `kabegame-cli`。
计划见 `.claude/plans/cli-remove/p5-docs.md`。本机装的是 4.7.1（没有 `kabegame-cli`），安装版那几条要等 4.7.2 的安装包。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | CD1 旧说法清理 | 本机 | 两条 `git grep`：主仓库（排除 `versions/v*` 与 `.claude/plans/*`）搜旧的单独下载资产名、旧 crate 路径、改名前的 `init_*_for_web`、旧构建组件与已删的 guest 构建脚本；插件仓库（排除 `plugins/*`）搜数据目录参数、旧构建组件与 `target/{debug,release}` 下的旧 CLI 路径 | 除 `versions/latest/` 里描述历史改动的句子外没有结果 | 2026-12-15 Claude：符合；只剩 `versions/latest/` 的 P2 changelog 一行与 CM3、CI8 两条回归记录 |
| [x] | CD2 剩下的 `kabegame-cli` | 本机 | `git grep -n kabegame-cli` 全看一遍 | 只剩命令名用法、安装位置与历史记录，没有「单独下载」的说法 | 2026-12-15 Claude：符合；只有命令行参考里一句「以前单独下载的仍能用、建议换掉」 |
| [x] | CD3 `deno task cli` | 本机 | `deno task cli --version` | 很快，打印 `kabegame-cli 4.7.2` | 2026-12-15 Claude：符合，1.1 s（没有要重编的） |
| [x] | CD4 `run-cli.sh` | 本机 | `.claude/skills/kabegame-plugin/scripts/run-cli.sh konachan --secs 25 --var start_page=1 --var end_page=1` | 摘要写明用的是 `target-dev/debug/kabegame-cli`；限时后 SIGINT 让任务变成 `canceled`；摘要从 dev 库读到任务 | 2026-12-15 Claude：符合；任务 `418b9aff-5352-45e7-b989-ce4cf7a63d08`（`konachan-test`，`canceled`，新下载 1） |
| [x] | CD5 `run-crawler-plugin` driver | 本机 | 插件仓库里 `deno run -A .claude/skills/run-crawler-plugin/driver.mjs konachan --output-dir <临时目录> --timeout 20 --var start_page=1 --var end_page=1`；另跑一次 `--no-repack --print-config` | 先 `deno task cli --version`，再跑 `target-dev/debug/kabegame-cli plugin run konachan --plain …`；超时先 SIGINT，任务 `canceled`，退出码 124 | 2026-12-15 Claude：符合；任务 `280596d5-c4c7-4465-bd53-692f333b3af1`（`konachan`，`canceled`，下了 7 张到临时目录）；`--print-config` 通过 |
| [x] | CD6 driver 的参数 | 本机 | driver 带 `--data dev`；带 `--release`（`PATH` 里没有安装版） | 前者报未知选项并说明没有数据目录参数；后者提示安装 Kabegame 并按文档放进 `PATH` | 2026-12-15 Claude：符合，都是退出码 1 |
| [x] | CD7 check / test driver | 本机 | `check-kabegame` driver 的 `-c` 与 `--component=` 给已删的 `kabegame-cli`；`test-kabegame` driver 带 `kabegame-cli` | 都在跑 deno 之前退出码 2，并给出替代写法 | 2026-12-15 Claude：符合 |
| [x] | CD8 帮助页文案 | 本机 | 帮助页早已下架，五种语言的 `help.json` 整个删掉、各语言 `index.ts` 不再导入 `help`；`git grep` 查 `help.` 键与 `help.json`；`check-kabegame` skill 加 `--skip cargo` | 应用里没有引用；vue-tsc 0 个 error | 2026-12-15 Claude：符合（起初只删命令行一段，随后按用户要求删掉整个命名空间） |
| [x] | CD9 文档站 | 本机 | `apps/docs` 里 `astro build --outDir <临时目录>` | 构建通过；`/reference/cli/#启动与定位`、`/dev/packaging/#准备-kabegame-cli`、`/guide/installation/#首次启动后的数据目录`、更新日志的 4.7.2 节都在 | 2026-12-15 Claude：符合；第一次构建对改过的 6 页报 `Duplicate id`（内容缓存），第二次没有 |
| [ ] | CD10 安装版 `--release` | 装了 4.7.2 的桌面 | `run-cli.sh <插件> --release`、driver 带 `--release` 各跑一次 | 用 `PATH` 里的 `kabegame-cli`、库在系统数据目录；driver 按路径运行刚打的 `.kgpg` | 未测：本机装的是 4.7.1，没有 `kabegame-cli` |
| [ ] | CD11 照文档走一遍 | 装了 4.7.2 的桌面 | 照 `dev/overview.mdx` 从 `kabegame-cli plugin new` 走到 `plugin import` | 除了 npm 依赖不用下载别的；应用里看得到装好的插件 | 未测：要 4.7.2 安装包，模板要求的 npm 包 `^4.7.2` 也要能装上 |
| [ ] | CD12 Windows 加 `PATH` | Windows | 照 `reference/cli.md` 在 PowerShell 里执行那四行，重开终端跑 `kabegame-cli --version`；再执行一次 | 能用；第二次不重复追加 | 未测 |
| [ ] | CD13 macOS 软链 | macOS | 照文档 `ln -sf` 到 `/usr/local/bin`，跑 `kabegame-cli --version` | 打印版本 | 未测（P3 测过经软链能找到主程序） |

## 任务栏进度与角标

2026-12-12。主窗口的任务栏按钮（Windows）/ 启动器图标（Linux）/ Dock 图标（macOS）显示开始最早、还没结束（`running` /
`waiting_downloads`）的那个任务的进度，还没报过进度时 Windows 走马灯、Linux / macOS 不显示；Linux / macOS 另显示在跑的任务数，
只有一个时不显示。应用侧 `taskbar_progress.rs` 只吃全局事件广播器的任务事件；runtime 的 `taskbar.rs` 实现 Tauri 原来是空的
`set_progress_bar` / `set_badge_count` / `set_badge_label`。见 `cocs/downloader-tasks/TASKBAR_PROGRESS.md`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | TB1 选任务的规则 | 本机 Linux | `test-kabegame/driver.sh kabegame taskbar_progress` | 2 passed：pending 不算、开始最早的胜出（同时开始按 id）、只有进度的差量、`waiting_downloads` 仍算、结束后换下一个、删除出表 | 2026-12-12 Claude：通过 |
| [x] | TB2 Linux 编译 | 本机 Linux | `check-kabegame/driver.sh --skip vue` | 0 error，新代码没有 warning | 2026-12-12 Claude：通过 |
| [x] | TB2b Windows / macOS 分支编译 | 本机 Linux 交叉 | 对 `x86_64-pc-windows-msvc`、`x86_64-apple-darwin` 各跑 `cargo check -p tauri-runtime-kbcef --target <target> --features cef/dox`（`dox` 让 cef-dll-sys 不找 CEF 运行时，单独的 `CARGO_TARGET_DIR`） | 0 error，新代码没有 warning | 2026-12-12 Claude：两个 target 都通过；往 macOS 分支临时塞类型错误能被报出来，确认真的编到了。只查了 runtime crate，应用 crate 的 `taskbar_progress.rs` 在两个平台上没编过 |
| [x] | TB2c LauncherEntry 信号格式 | 本机 KDE Plasma 6.6 | 用同一段发信号代码、同一个 zbus 5.13.2 写个小程序，`dbus-monitor` 抓 | 两个参数 `s` + `a{sv}`，`progress` 为 double、`count` 为 int64，与 Unity LauncherEntry 协议一致 | 2026-12-12 Claude：符合（用假的 desktop 文件名，不影响任务栏） |
| [x] | TB3 KDE 进度条 | KDE Plasma（装了正式版，有 `Kabegame.desktop`） | 跑一个会报进度的任务（如本地导入一个文件夹） | 任务栏上 Kabegame 图标出现进度条并随进度前进，任务结束后消失 | 未测。可先 `dbus-monitor --session "interface='com.canonical.Unity.LauncherEntry'"` 看信号：`app_uri` 是 `application://Kabegame.desktop`，带 `progress` / `progress-visible`。2026-12-12 用户（KDE Plasma 6.6 Wayland，dev 版）：启动任务 A 后出现进度 |
| [x] | TB4 KDE 角标 | 同上 | 同时跑两个任务，再等其中一个结束 | 图标上先显示 2，剩一个时数字消失 | 2026-12-12 用户（同 TB3）：启动 B 后出现数字；剩一个时数字是否消失没有说 |
| [ ] | TB5 KDE 不报进度的任务 | 同上 | 跑一个插件不报进度的任务 | 不显示进度条（Linux 没有走马灯） | 未测 |
| [x] | TB6 换任务 | 任一平台 | 先后开始 A、B 两个任务，A 先结束 | 进度条先跟 A，A 结束后换成 B | 2026-12-12 用户（同 TB3）：A 结束后进度换成了 B 的 |
| [ ] | TB7 退出后清掉 | KDE Plasma | 有任务在跑时退出应用 | 图标上的进度与数字随之消失（接收方按总线名字清） | 未测 |
| [ ] | TB8 GNOME | GNOME（原生 Shell）/ Ubuntu Dock | 跑任务 | 原生 Shell 不显示（预期）；Ubuntu Dock / Dash to Dock 显示进度与数字 | 未测 |
| [ ] | TB9 最小化启动 | 任一平台 | `--minimized` 启动、有任务在跑时从托盘打开主窗口 | 2 s 内主窗口的任务栏 / 图标出现进度 | 未测 |
| [ ] | TB10 Windows 进度与走马灯 | Windows 11 | 跑会报进度的任务、再跑不报进度的任务 | 任务栏按钮上绿条随进度前进；不报进度时是走马灯；结束后消失；没有数字角标 | 未测。runtime 的 Windows 分支已交叉 check（TB2b） |
| [ ] | TB11 Windows 隐藏再显示 | Windows 11 | 任务进行中关闭主窗口到托盘，再从托盘打开 | 重新出现的任务栏按钮上仍有进度（`TaskbarButtonCreated` 补设） | 未测 |
| [ ] | TB12 macOS Dock | macOS | 跑一个、再跑两个任务 | Dock 图标底部出现进度条随进度前进，两个任务时角标为 2，结束后都消失 | 未测。runtime 的 macOS 分支已交叉 check（TB2b） |

## 两个 npm 包自动发布，发版 gate 查子仓库 tag

2026-12-12。`@kabegame/types` 与 `@kabegame/plugin-sdk` 以前手动 `npm publish`，4.7.0、4.7.1 都漏发，npm 上只到 4.6.0，
`kabegame-cli plugin new` 生成的模板要的 `^<应用版本>` 装不上。两个子仓库各加 `.github/workflows/publish.yml`：推到 `main` 时
npm 上没有 `package.json` 的版本，就预检、用 npm trusted publishing（OIDC，仓库里没有 npm token）发布，npm 上看得到之后才打
`v<版本>` tag；已经有了就什么都不做，有版本没 tag 时按来源证明（provenance）里的提交补打。types 的预检是把 `npm pack` 出的包
装进临时项目、按插件模板的编译选项编几行；plugin-sdk 从 npm 装同版本的 types、构建、对 `test-d/smoke.ts` 做类型检查；两个都查
包里的文件（入口都在、没有 `src/` / `test-d/` / `node_modules`、有 README）。主仓库 `release.yml` 的 gate 查三个子模块记录的
提交上的 tag（两个 npm 包要正好是 `v<应用版本>`，插件仓库有就行），不查 npm。`deno task set-version` 接受 `v` 开头的版本号、
跑完打印发版步骤。计划见 `.claude/plans/npm-publish/README.md`。

本机模拟：在临时克隆里照 workflow 的顺序跑每个 `run:`（`npm publish` 换成 `--dry-run`，推 tag 改推本地裸仓库，npm 不带任何凭证），
读 registry 与 GitHub 的 tag 用真实的。没有 `actionlint` / `shellcheck`，未跑。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | NP1 workflow 可解析 | 本机 | PyYAML 解析两个子仓库的 `publish.yml` 与改过的 `release.yml`，每段 `run:`（`${{ }}` 换成占位）`bash -n` | 都能解析，0 错误，LF 换行 | 2026-12-12 Claude：通过 |
| [x] | NP2 types 预检 | 本机（模拟） | 按步骤跑 types 的 workflow | gate 判发布（npm latest 4.6.0、没有 v4.7.2 tag）；4.7.2 > 4.6.0；包里 11 个文件、3 个入口都在；装包后插件式类型检查通过；dry-run 显示 `latest` 与 public access；打出附注 tag `v4.7.2` 指向当前提交 | 2026-12-12 Claude：符合 |
| [x] | NP3 plugin-sdk 顺序护栏 | 本机（模拟） | types 4.7.2 还没发时跑 plugin-sdk 的 workflow | 装依赖那一步 `ETARGET`，`::error::` 让先发 kabegame-types | 2026-12-12 Claude：符合 |
| [x] | NP4 plugin-sdk 预检 | 本机（模拟） | 把装依赖的来源换成 NP2 打出的 types 包再跑 | 装到 types 4.7.2、构建、smoke 通过；包里 35 个文件、26 个入口都在；dry-run 通过；打出 `v4.7.2` | 2026-12-12 Claude：符合 |
| [x] | NP5 预检拦得住坏包 | 本机 | 包里多出 `src/`、`test-d/`、`exports` 指向不存在的文件；types 的 `Kabegame` 变成 `any`、`files` 漏掉 lib 文件；smoke 加一行类型错误 | 各自报错、退出非 0 | 2026-12-12 Claude：符合 |
| [x] | NP6 gate 的分支 | 本机（origin 换成本地裸仓库） | 已发布已打 tag / 已发布没 tag 也没来源证明 / 没发布但 tag 在别的提交 / 没发布 tag 在本提交 / 预发布版本号 / 不在 main / 没发布但不高于 latest | 什么都不做 / 报错让手动打 tag / 报错 / 继续发布 / 报错 / 报错 / 版本那一步报错 | 2026-12-12 Claude：符合；附注 tag 取的是 `^{}` 那一行 |
| [x] | NP7 按来源证明补 tag | 本机 | 用真实带 provenance 的 `sigstore@5.0.2` 跑读来源提交的那段脚本 | 仓库对得上（不分大小写）时输出提交，对不上时报错 | 2026-12-12 Claude：符合。整条补 tag 的路径要等真发过一版才能端到端看 |
| [x] | NP8 发版 gate：现状 | 本机 | 在主仓库按当前 HEAD 跑 gate 的脚本（只读） | 两个 npm 包报「没有 tag v4.7.2」，插件仓库 `v4.7.1.1` 通过，gate 失败、不写 `release=true` | 2026-12-12 Claude：符合 |
| [x] | NP9 发版 gate：指向不对 | 本机（临时仓库） | gitlink 指向 tag 以外的提交、插件仓库指向没有 tag 的提交、某个路径不是子模块；再造三项都对的情况 | 前者三条 `::error::` 一起报出、gate 失败；后者 `release=true` | 2026-12-12 Claude：符合；轻量 tag 与附注 tag 都认 |
| [x] | NP10 set-version | 本机（临时副本） | `deno run -A scripts/set-version.ts v4.7.3`、`sync`；`deno check` | 接受 `v` 开头（原来报 `Version must be in format x.y.z`）；改的文件与原来相同；打印四步发版步骤；类型检查通过 | 2026-12-12 Claude：符合 |
| [x] | NP11 配 trusted publisher | npmjs.com | 两个包各配一次（计划点 4 的表） | 字段与仓库、`publish.yml` 一致，Allowed actions 勾了 `npm publish` | 2026-12-12 用户配好，两个包随后都经 trusted publishing 发布成功 |
| [x] | NP12 第一次真发 types | GitHub Actions | 推 types 的 main（带版本提交） | npm 上出现 4.7.2、带 provenance；仓库多了 `v4.7.2` tag | 2026-12-12 用 4.7.1 做的第一次（给已发布的 4.7.1 应用补上 npm 包）：types 的 Publish 一次通过，npm 上有 4.7.1、带 SLSA v1 provenance、`latest` 是 4.7.1，仓库有 `v4.7.1` tag。4.7.2 等发版时再验 |
| [ ] | NP13 版本不变再推 | GitHub Actions | 再推一个不改版本的提交 | 在「Decide whether to publish」结束，打印 `nothing to do` | 未测 |
| [x] | NP14 plugin-sdk 真发 | GitHub Actions | types 发完后推 plugin-sdk 的 main | 装到 types 4.7.2；npm 上出现 4.7.2、带 provenance；`v4.7.2` tag | 2026-12-12 用 4.7.1 做的第一次：第一遍推上去的提交里 `package.json` 还是 4.7.2，流水线在装依赖时找不到 `@kabegame/types@4.7.2` 报 ETARGET（顺序保护起作用）；推上改回 4.7.1 的提交后通过，npm 上有 4.7.1、带 provenance，`v4.7.1` tag 指向发布的提交。4.7.2 等发版时再验 |
| [ ] | NP15 发版 gate 通过 | GitHub Actions | 主仓库更新三个子模块指针后合进 `main` | gate 三项 `ok`，进入构建 | 未测，要等 4.7.2 发版 |
| [ ] | NP16 模板装得上依赖 | 本机 | 发布后用 `kabegame-cli plugin new` 生成 V8 插件，`npm i && npm run build` | 装到两个包的 4.7.2，构建通过 | 未测 |

## Android：每个畅游站点一个任务，畅游页能自己当入口

2026-12-16。`SurfActivity` 单独成任务、按站点可以同时开多个；主界面与畅游互相独立；系统拉起的 Activity 带着 wry id 请求窗口，
Rust 按 id 绑定（tao 补丁 01、tauri 补丁 23），快捷方式直接进畅游，进程回收后的卡片原地恢复（取代 2026-12-12 换进程重启的做法）；
tao 补丁 02 根治 JNI 局部引用残留。见 `cocs/surf/ANDROID_SURF.md`，方案与实验记录见 `.claude/plans/android-surf-tasks/README.md`。

没有图标可点时用命令模拟快捷方式：`adb shell am start -n app.kabegame.dev/app.kabegame.SurfEntryActivity -a app.kabegame.action.OPEN_SURF
--es host <站点>`。模拟回收：打开畅游 → Home → `adb shell run-as app.kabegame.dev kill -9 $(adb shell pidof app.kabegame.dev)`
（`am kill` 在进程还不是 cached 时杀不掉）→ 最近任务里点卡片。「真机」均为 ColorOS、dev 包。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | ST1 编译 | 本机 | `deno task check -c kabegame`（桌面、`--mode android`）；Gradle `:app:compileUniversalDebugKotlin`、`:app:processUniversalDebugMainManifest`；`deno task patch tao --check`、`tauri --check` | 全过 | 2026-12-16 Claude：通过 |
| [x] | ST2 各自一张卡片 | 真机 | 打开两个站点，看最近任务 | 各有一张卡片，标题是站点名；改名后标题跟着变 | 2026-12-12 Claude：通过，字体缩放重建后标题还在 |
| [ ] | ST3 卡片图标 | 真机 | 打开能抓到 favicon 的站点 | 卡片图标是站点图标 | 未测：测试时设备上抓不到 favicon |
| [x] | ST4 划掉畅游卡片 | 真机 | 开两个站点，划掉一个 | 只关掉这个，前端的「关闭畅游」消失，另一个不受影响 | 2026-12-12 Claude：通过；ColorOS 打开最近任务就冻结应用，状态到解冻后才更新 |
| [x] | ST5 返回键 | 真机 | 从主界面打开畅游，退到头；从最近任务切进去再退到头 | 卡片消失；前者回主界面，后者回桌面 | 2026-12-12 Claude：通过 |
| [x] | ST6 回到 Kabegame | 真机 | 畅游「更多 → 回到 Kabegame」 | 主界面到前台，畅游卡片还在 | 2026-12-12 Claude：通过 |
| [x] | ST7 划掉主界面再打开 | 真机 | 畅游开着时划掉主界面，从桌面打开应用 | 主界面很快出来，畅游的卡片和会话都在 | 2026-12-16 Claude：通过，进程不换、0.08 s 建好 `main`（早先「主界面结束就关掉畅游」的写法要等约 10 s） |
| [x] | ST8 冷启动点快捷方式 | 真机 | 应用没在跑时点 | 直接进畅游，不出主界面 | 2026-12-16 Claude：通过，命令模拟，约 1.4 s 出页面 |
| [x] | ST9 站点已开时点快捷方式 | 真机 | 在站点里进到子页面，切走后点它的快捷方式 | 切过去，页面不动，不多卡片 | 2026-12-16 Claude：通过，命令模拟 |
| [x] | ST10 冷启动连点两个站点 | 真机 | 应用没在跑时快速连点两个站点的快捷方式 | 两张卡片，切过去各是各的站点 | 2026-12-16 Claude：跳板加 `documentLaunchMode="always"` 后通过，之前第二个会丢 |
| [x] | ST11 没有记录的站点 | 真机 | 用命令打开一个没有记录的 host | 一闪而过，不留空白卡片，日志有 warn | 2026-12-16 Claude：通过，之后打开主界面正常 |
| [x] | ST12 旧快捷方式 | 真机 | 装过旧版本、桌面上有它的快捷方式；打开一次应用再点 | 只出畅游；名称与图标不变 | 2026-12-16 Claude：系统记录里已改指跳板，名称与图标文件都在；发旧 intent 能打开。没有用手点过图标，Android 10 及以下未测 |
| [x] | ST13 回收后点卡片 | 真机 | 停在子页面，按上面模拟回收后点卡片 | 原地回到那个子页面，不出主界面 | 2026-12-16 Claude：通过，约 1.4 s |
| [x] | ST14 回收后混用 | 真机 | 回收后恢复一个、再打开主界面、再从快捷方式开另一个，最后点另一个的旧卡片 | 各自正确；旧卡片切到已开的那个后消失 | 2026-12-16 Claude：通过 |
| [x] | ST15 由畅游启动后的插件 | 真机 | 从快捷方式冷启动，再打开主界面、关掉那个畅游，试选文件、分享、电池优化 | 都能用 | 2026-12-16 Claude：通过。通知权限没有单独测 |
| [x] | ST16 关掉最后一个畅游后马上打开应用 | 真机 | 只开着一个畅游，退出后 0.05–2 s 内打开主界面 | 主界面马上出来，没有长时间停顿 | 2026-12-16 Claude：扫了 15 种间隔，最慢约 0.5 s 建好 `main` |
| [x] | ST17 配置变化重建 | 真机 | 主界面与畅游开着时改 `font_scale` 再改回 1.0 | 都照常可用，会话还在，没有多出窗口 | 2026-12-16 Claude：通过 |
| [x] | ST18 内存残留 | 真机 | 开关畅游 9 次，强制 GC 后看 `dumpsys meminfo` 的 Activities；再让主界面重建几次 | 只剩主界面 1 个；重建后固定多 1 个，不增长 | 2026-12-16 Claude：通过 |
| [x] | ST19 外部冒充 | 真机 | `adb shell am start -n app.kabegame.dev/app.kabegame.SurfActivity --ei __wryActivityId 5` | 系统拒绝 | 2026-12-16 Claude：通过，`SecurityException` |
| [ ] | ST20 WebView 爬虫 | 真机 | 主界面开着时跑一个 WebView 后端的任务 | 和以前一样能跑完，结束后没有残留的 Activity | 未测（爬虫宿主也经过 tao 补丁） |
| [ ] | ST21 两个站点的下载互不串 | 真机 | 两个站点各做一键下载、页面下载、切换桌面版网站 | 各自生效 | 未测 |
| [ ] | ST22 桌面同时开两个站点 | 桌面 | 开两个畅游窗口，看站点列表；关掉一个 | 两条都显示「关闭畅游」，关掉一个后另一个仍显示 | 未测 |

## 畅游按记录打开只切过去，任务面板边距

2026-12-17。新命令 `surf_open_record(host)`（桌面、安卓）：站点已经开着时只切过去、不导航，没开着从记录的 `rootUrl` 开始；
`surf_start_session(url)` 仍会导航。记录箭头、历史候选、站点图片页的「打开畅游」改用前者，只是切过去时不再提示「已启动畅游会话」；
桌面窗口最小化时先还原。紧凑布局的任务抽屉去掉 `AndroidDrawer` 正文自带的 `2em` 边距（`flush`）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SR1 编译 | 本机 | `deno task check -c kabegame`，再加 `--mode android` | 全过 | 2026-12-17 Claude：通过 |
| [x] | SR2 箭头（安卓） | 真机 | 站点里进到子页面，回主界面点它记录的箭头 | 切过去，仍在子页面、没有重新加载，不多卡片 | 2026-12-17 Claude：通过 |
| [x] | SR3 输入地址（安卓） | 真机 | 站点开着时打开它的另一个地址 | 切过去并跳到这个地址 | 2026-12-17 Claude：通过，经 `surf_start_session` |
| [x] | SR4 没开着时按记录打开 | 真机 | 关掉站点后按记录打开 | 从记录的 `rootUrl` 开始 | 2026-12-17 Claude：通过，经 `surf_open_record` |
| [x] | SR5 箭头（桌面） | 桌面 | 同 SR2；再把畅游窗口最小化后点一次 | 窗口到前台（最小化的会还原），页面不变，不提示「已启动」 | 2026-12-17 用户：通过 |
| [x] | SR6 输入地址（桌面） | 桌面 | 同 SR3 | 窗口到前台并跳到这个地址 | 2026-12-17 用户：通过 |
| [x] | SR7 另外两个入口 | 桌面 / 安卓 | 站点开着时点输入框里的历史候选、站点图片页的「打开畅游」 | 同 SR2 | 2026-12-17 用户：通过 |
| [x] | SR8 任务面板边距 | 真机 | 打开任务面板 | 两个面板离屏幕左右各 10px；收集弹窗的边距不变 | 2026-12-17 Claude：任务面板量到左右各 10px；收集弹窗没改，未看 |

## 从畅游快捷方式启动后的返回键

2026-12-17。Tauri 的 `AppPlugin` 只在进程里第一个 Activity 上挂返回键回调。从快捷方式冷启动时那是畅游页：主界面没有回调，一按返回就被系统结束；
畅游页的返回键被转给主界面。tauri 补丁 24 改成每个 Activity 各挂一个，`exit` 改为结束当前的主界面。见 `cocs/surf/ANDROID_SURF.md`「返回键」。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | BK1 主界面返回 | 真机，杀掉应用后点畅游快捷方式，再从「更多」菜单回到 Kabegame | 进站点图片页按返回 | 回到上一页，主界面不退出 | 2026-12-17 Claude：通过，经「更多」菜单点回去；修复前复现：主界面被结束、落回畅游页 |
| [x] | BK2 主界面弹层 | 同 BK1 | 打开任务面板按返回；在根页面按返回 | 先关面板；根页面弹出退出确认，再按一次关掉确认 | 2026-12-17 Claude：通过 |
| [x] | BK3 畅游页返回 | 同 BK1，主界面停在二级页面，切回畅游 | 页面里点进一层后按返回，退到头再按 | 先页内后退，退到头关闭畅游；主界面停在原来的页面 | 2026-12-17 Claude：通过；修复前复现：畅游不动，主界面反而后退一页 |
| [x] | BK4 主界面重开后 | 真机，先开主界面再开畅游，划掉主界面后重新打开 | 同 BK1、BK2 | 返回键正常 | 2026-12-17 Claude：通过 |
| [x] | BK5 确认退出 | 同 BK1 | 根页面按返回，点确认退出 | 主界面关闭，畅游还在 | 2026-12-17 Claude：通过 |
| [x] | BK6 普通启动 | 真机，直接打开应用 | 二级页面、弹层、根页面各按返回 | 和以前一样 | 2026-12-17 Claude：通过 |
| [x] | BK7 爬虫页面显示时 | 真机，跑一个 WebView 插件并显示它的页面 | 按返回 | 收起爬虫页面，主界面不后退 | 未测 |

## 用畅游打开别的应用里的链接

2026-12-17。跳板加 `activity-alias` `SurfLinkEntry`，接 http / https 的 `VIEW` 与 `text/plain` 的 `SEND`，都按地址打开。
分享文字里取第一个网址，没有时弹 Toast。见 `cocs/surf/ANDROID_SURF.md`「打开网址与分享链接」。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | LK1 取网址 | 单测 | `./gradlew :app:testArm64DebugUnitTest --tests 'app.kabegame.SurfEntryTest'` | 中文混排、全角标点、末尾标点、括号、多个网址、没有网址都正确 | 2026-12-17 Claude：5 个通过 |
| [x] | LK2 冷启动分享 | 真机，应用没在运行 | 分享「文字 + 网址，+ 中文」 | 只打开畅游，地址不多不少，主界面不出现 | 2026-12-17 Claude：通过，用 `am start` 发 `SEND` |
| [x] | LK3 站点已经开着 | 同上 | 再分享同一站点的另一个地址 | 切到已开的那个并跳过去，不多卡片 | 2026-12-17 Claude：通过 |
| [x] | LK4 打开网址 | 真机 | 用 Kabegame 打开 http 与 https 地址 | 打开对应站点；另一个站点另开一张卡片 | 2026-12-17 Claude：通过，用 `am start` 发 `VIEW` |
| [x] | LK5 分享里没有网址 | 真机 | 分享一段纯文字 | 提示没有网址，不留空白卡片 | 2026-12-17 Claude：通过，日语系统 |
| [x] | LK6 从 Chrome 分享 | 真机 | Chrome 菜单 → 分享 → Kabegame，再按返回 | 分享面板里只有一个 Kabegame；打开当前网页；返回后回到 Chrome | 2026-12-17 Claude：通过，ColorOS 上是浮窗 |
| [x] | LK7 在浏览器打开 | 真机，默认浏览器是 Chrome | 畅游「更多」菜单 → 在浏览器打开 | 直接用 Chrome 打开 | 2026-12-17 Claude：通过 |
| [ ] | LK8 自己是默认浏览器 | 真机 | 把 Kabegame 设成默认浏览器，点别的应用里的链接；再用畅游的「在浏览器打开」 | 链接进畅游；后者弹出选择器，里面没有 Kabegame | 未测，要改手机的默认浏览器 |
| [x] | LK9 `.kgpg` 关联不受影响 | 真机 | 查能打开 `.kgpg` 的应用 | Kabegame 只有主界面一个 | 2026-12-17 Claude：通过，`cmd package query-activities` |
| [x] | LK10 构建后 manifest 不变 | 本机 | 跑一次安卓 dev 或构建，看 `AndroidManifest.xml` 的 diff | 文件关联只在 `MainActivity` 里 | 2026-12-17 Claude：通过，dev 重编多次后标记仍只有一对 |

## 整理：先清无效再去重，接通安卓

2026-12-17。去重改为在整张表里留第一条源文件还能用的；安卓初始化 `OrganizeService`、注册整理命令，`content://` 经
`readContentHeads` 批量检查。状态先清再发完成事件，panic 按失败收尾。隐藏图片清理的收尾同样改。见 `cocs/storage/ORGANIZE.md`。

安卓与桌面的真机用例会真的删记录，先备份数据库，或只用测试图。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | OG1 删除规则 | 单测 | `driver.sh kabegame-core --lib storage::organize` | 该留的那条失效时留还能用的；范围外的失效记录不影响范围内；整组失效；WPE 不参与；认不出的只在勾选时删 | 2026-12-17 Claude：20 个通过 |
| [x] | OG2 运行状态 | 单测 | 同上 | 同时只能有一次；结束后能再开始，上次的取消不带过来 | 2026-12-17 Claude：通过 |
| [x] | OG3 编译 | 本机 | `deno task check -c kabegame`，再加 `--mode android`；picker 的 Kotlin 编译；整理的前端单测 | 全过 | 2026-12-17 Claude：通过 |
| [ ] | OG4 去重加清除失效 | 桌面 dev | 两条同哈希的记录，删掉较新那条的文件，默认选项整理 | 只剩较旧的一条，图还能看 | |
| [x] | OG5 完成后马上再来 | 安卓真机 | 收到整理 / 隐藏清理的完成事件时立刻拉快照、再开始一次 | 快照已是空闲，能开始 | 2026-12-17 Claude：两个服务都通过；隐藏清理另有单测 |
| [x] | OG6 启动无 panic | 安卓真机 | 打开应用看日志 | 没有 `OrganizeService not initialized` | 2026-12-17 Claude：通过 |
| [ ] | OG7 忙碌卡片 | 安卓真机 | 清空较多隐藏图片 | 出现进度卡片，完成后消失 | 2026-12-17 Claude：快照已能正常返回、清理两张测试图成功；太快没看到卡片 |
| [x] | OG8 失效判断 | 安卓真机 | 从媒体库彻底删掉一张单独的图和一组重复里较新的那张，勾「去重」与「清除失效图片」整理 | 两条失效记录被删，重复里还在的那张留下 | 2026-12-17 Claude：通过 |
| [x] | OG8b 回收站里的图 | 安卓真机 | 把应用自己存的图移进系统回收站后清除失效 | 仍能显示，不算失效 | 2026-12-17 Claude：通过 |
| [x] | OG9 移除无法识别 | 安卓真机 | 只勾这一项整理 | 正常的图片、视频都不被删 | 2026-12-17 Claude：通过，6 个测试图片 / 视频，和「清除失效图片」一起勾 |
| [x] | OG10 补缩略图 | 安卓真机 | 删掉一张大图、一个视频的缩略图文件后整理 | 图片恢复缩略图，视频是 GIF；过程中界面不卡 | 2026-12-17 Claude：通过，大图 512×384、视频 GIF；再跑一次不重做。测出大图缩略图一直失败（Kotlin 返回 `{}`）与尺寸超限，已修 |
| [x] | OG11 删除源文件 | 安卓真机 | 几组相同的测试图，勾去重与「同时永久删除源文件」 | 多余的从手机里删除，留下的都在；自己存的图不弹授权 | 2026-12-17 Claude：通过，删 5 留 5 |
| [ ] | OG11b 别的应用的媒体 | 安卓真机 | 图库里有从相册导入的图时同 OG11 | 整次只弹一次授权 | 未测 |
| [x] | OG12 弹窗选项 | 安卓真机 | 打开整理 | 没有「补充兼容格式」；删除源文件写明永久删除 | 2026-12-17 Claude：通过，日语界面 |

## 安全区与安卓的应用日志界面

2026-12-17。`tokens.css` 加 `--kb-safe-*`（先取原生写入的 `--sat` 等，再取 `env()`），`Toaster`、`Sheet`、`Dialog` 的 `fullscreen` 改用它。
应用日志紧凑档：筛选占满行宽，列表撑满余下高度，每条两行；列表挂上时也会滚到底。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SA1 顶部提示 | 安卓真机 | 日志里点复制 | 提示在状态栏下面 | 2026-12-17 Claude：通过 |
| [x] | SA2 日志界面 | 安卓真机 | 打开应用日志，点一条看详情，点搜索框弹键盘 | 标题与 × 不压状态栏；整页不滚，只有列表滚；详情里时间、模块名完整 | 2026-12-17 Claude：通过，正文区内容高度等于可视高度 |
| [x] | SA3 打开时停在最新 | 安卓真机 | 关掉再打开应用日志 | 「自动滚动」开着，列表停在底部 | 2026-12-17 Claude：通过 |
| [x] | SA4 底部弹层 | 安卓真机 | 打开整理 | 底部按钮在手势条上方 | 2026-12-17 Claude：通过 |
| [x] | SA7 工具箱 | 安卓真机 | 关掉看板娘后点底部的工具箱 | 「应用」组只有设置，没有畅游 | 2026-12-17 Claude：通过 |
| [ ] | SA5 桌面日志界面 | 桌面 dev | 打开应用日志 | 和以前一样一条一行；打开时停在最新 | 未测 |
| [ ] | SA6 插件导入列表 | 安卓真机 | 打开插件导入（全屏对话框） | 标题与 × 不压状态栏 | 未看，和日志用同一个 `Dialog` |

## 设置统一成弹窗

2026-12-17。删掉 `/settings` 路由页（旧地址跳到画廊）和紧凑布局的两级分类；安卓与紧凑布局用同一个 `SettingsDialog`，铺满屏幕，
分类标签在顶部。分区之间的 24px 间距一并去掉（同时只显示一个分区，它让第二个起的分区标题往下偏）。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | ST1 打开与切换 | 安卓真机 | 打开设置，点顶部各标签 | 铺满屏幕，切到对应分类；放不下时选中的标签滚进可见范围 | 2026-12-17 Claude：通过 |
| [x] | ST2 关闭 | 安卓真机 | 按返回键；再打开点 × | 只关设置，停在原来的页面 | 2026-12-17 Claude：通过 |
| [x] | ST3 记住分类 | 安卓真机 | 关掉再打开 | 停在上次的分类 | 2026-12-17 Claude：通过 |
| [x] | ST4 旧地址 | 安卓真机 | 停在 `/settings` 时重新加载 | 跳到画廊 | 2026-12-17 Claude：通过 |
| [x] | ST5 定位到设置项 | 单测 | `vitest run src/composables/settings` | 切到分区、滚动并高亮 | 2026-12-17 Claude：通过；桌面真机未测 |
| [ ] | ST6 桌面弹窗 | 桌面 dev | 打开设置，切换分类，把窗口缩窄 | 和以前一样；切分类时标题不再上下跳 | 未测 |
| [ ] | ST7 弹层叠放 | 安卓真机 | 设置里打开选择框、颜色主题等弹层，按返回 | 先关弹层，再关设置 | 未测 |

## 安卓：从文件夹导入的视频

2026-12-17。从文件夹（SAF）选来的文件只有系统开好的 fd 能读，按 `/proc/self/fd/N` 重开报 `EACCES`。新增 `media::open`，FFmpeg、色盘抽帧、
图片兼容副本都经它打开：重开被拒时用那个 fd 本身。见 `cocs/downloader-tasks/VIDEO_INGEST.md`。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | FD1 不能重开的 fd | 单测（Linux） | `driver.sh kabegame-core --lib media::` | 收回文件权限、fd 已读到末尾，仍抽得出同样的帧，连开两次都行 | 2026-12-17 Claude：通过 |
| [x] | FD2 补已有的视频 | 安卓真机 | 对从文件夹导入的 5 个视频整理，勾补充缩略图、重新计算代表色 | 都有 GIF 缩略图与代表色，其它图不变 | 2026-12-17 Claude：通过 |
| [ ] | FD3 新导入 | 安卓真机 | 再从文件夹导入视频、GIF、超大图 | 入库时就有缩略图、代表色，超大图有兼容副本 | 未测 |
| [ ] | FD4 应用自己下载的视频 | 安卓真机 | 下载一个视频 | 和以前一样 | 未测 |

## Linux 场景壁纸的 WebGPU：选卡对齐、AMD 放行与插件模式黑屏

2026-12-15。计划见 `.claude/plans/linux-webgpu-adapter/README.md`。三类报告：NVIDIA 混合显卡笔记本（niri）默认拿不到适配器、用开关绕过门控后十几秒内设备丢失；
AMD 单卡（KDE 插件模式）默认拿不到适配器；AMD RX 7900 GRE 在插件模式下场景能渲染但桌面全黑。

- Kabegame：`main` 里按合成器的主显示设备写 `MESA_VK_DEVICE_SELECT=<vid>:<did>!`，让 Chromium 与 Dawn 的 Vulkan 设备和 GL 在同一块卡上（`linux_gpu.rs`，合成器设备探测与插件模式推流共用）；
  场景宿主设备丢失后的重建在取设备时失败，退回原因保留丢失原因（`mergeLostReasons`）；插件模式零帧看门狗（开始推流 5 s 内一帧都没收到就关共享纹理、重建壁纸窗口）。
- CEF 补丁（要重编 CEF）：17 先认 active GPU 再记驱动版本（CL 8605410）；18 第 186 条放行 AMD + Mesa ≥ 22；19 帧池分配失败打普通日志。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [ ] | WG1 混合显卡默认渲染场景 | Linux Wayland，NVIDIA 独显 + 核显笔记本，合成器在独显上 | 不加任何参数启动（补丁 17、18 的 CEF），预览与桌面各开一张场景 | 日志 `Vulkan 设备对齐合成器的主显示设备 /dev/dri/renderD…：MESA_VK_DEVICE_SELECT=10de:…!`；场景开始渲染、不再设备丢失；gpu 报告里核显那条不带 NVIDIA 驱动版本，判定不命中第 47、186 条 | 真机未测，等报告者。补丁 17 之前要加 `--enable-features=ForceEnableWebGpuInterop`。2026-12-16 Claude：虚拟机复刻通过（CachyOS，PCI 地址照报告者：4070 在 `01:00.0`、virtio-gpu 在 `05:00.0` 且是 boot_vga 充当核显，niri 在 4070 上合成，22.04 构建的 4.7.2 deb）：默认参数 `requestAdapter()` 拿到 `nvidia/lovelace`，日志 `Vulkan 设备对齐合成器的主显示设备 /dev/dri/renderD129：MESA_VK_DEVICE_SELECT=10de:2786!`、GPU 进程环境里有它，virtio 那条驱动字符串为空，GL 收集之后的判定没有任何命中，桌面场景开始渲染（dmabuf）。旧 4.7.1 同环境是 `null`、virtio 带 NVIDIA 字符串、命中 #47 #56 #134 #186。主窗口预览没单独开；虚拟机里只有一块 Vulkan 设备，「不再设备丢失」要真机验证 |
| [ ] | WG2 AMD 单卡默认渲染场景 | Linux，AMD 独显（Mesa ≥ 22），KDE 插件模式 | 不加任何参数启动（补丁 18 的 CEF） | `requestAdapter()` 拿到适配器，主窗口与桌面都显示场景 | 未测，等 #39 与第三位用户 |
| [x] | WG3 单卡不写变量 | 本机 Linux（只有 4090 D 的 `renderD128`，4070 直通给了虚拟机） | `decide` 单测：一块 PCI 显卡时不连合成器、不写变量 | 跳过，原因「只有 1 块 PCI 显卡」 | 2026-12-15 Claude：单测通过；真机日志未看（没起 dev） |
| [x] | WG4 用户自设选卡变量时不覆盖 | 单测 | `decide`：设了 `MESA_VK_DEVICE_SELECT` / `DRI_PRIME` / `__NV_PRIME_RENDER_OFFLOAD` / `VK_ICD_FILENAMES` / `VK_DRIVER_FILES` 任一（非空） | 跳过，原因「已设 …」；空值不算 | 2026-12-15 Claude：单测通过 |
| [x] | WG5 对齐的其它分支 | 单测 | `decide`：两卡对齐到合成器那块、两块同型号、合成器节点不在 PCI 列表、取不到合成器、`KABEGAME_VK_ALIGN=0`、`KABEGAME_OZONE_PLATFORM=x11` | 两卡时写 `<vid>:<did>!`，其余跳过 | 2026-12-15 Claude：单测通过 |
| [ ] | WG6 插件模式零帧自动降级 | Linux KDE 插件模式，AMD RX 7900 GRE（3440×1440） | 不设 `KABEGAME_PIPEWIRE_RENDER_NODE` 启动 | 日志出现「壁纸窗口 … 开始推流后 5 s 内没有收到一帧 … 改走共享内存并重建壁纸窗口」，约 5 s 后桌面出画面 | 未测，等第三位用户 |
| [ ] | WG7 正常机器不触发看门狗 | 本机 KDE 插件模式（dmabuf 推流） | 切到插件模式、换几张壁纸、锁屏再解锁 | 日志没有零帧看门狗的 warn，推流一直是 dmabuf | 未测（没起 dev） |
| [x] | WG8 看门狗判定 | 单测 | `first_frame_missing`：收到过帧、期间停过推流 | 只有「一帧都没有且一直在推」时降级 | 2026-12-15 Claude：单测通过 |
| [x] | WG9 设备丢失的退回原因 | 单测 | `mergeLostReasons`：丢失后重建在取适配器 / 建设备失败、在别处失败、没有丢失过 | 只有第一种把 `webgpu:device-lost:…` 放在前面 | 2026-12-15 Claude：单测通过 |
| [ ] | WG10 设备丢失的退回原因（真机） | 混合显卡笔记本 | 旧 CEF + `--enable-features=ForceEnableWebGpuInterop`、`KABEGAME_VK_ALIGN=0` 复现设备丢失 | 退回原因里能看到 `webgpu:device-lost:…`，后面是 `webgpu:no-adapter` | 未测，等报告者 |
| [ ] | WG11 分配失败有日志 | 第三位用户的机器（补丁 19 的 CEF） | 不设 `KABEGAME_PIPEWIRE_RENDER_NODE`，抓 stderr / 日志 | 能看到 `Failed to allocate shared image for frame: visible_size=…, si_format=…, buffer_usage=…, usage=…` | 未测 |
| [x] | WG12 CEF 补丁序列 | 本机 | `deno task patch cef --check`；内层三个补丁对 Chromium `156.0.8078.96` 的原文件 `git apply -p0 --ignore-whitespace` | 全部无模糊应用；19 在 `osr_win_remove_keyed_mutex_2575` 之后、之前都能应用 | 2026-12-15 Claude：通过 |
| [x] | WG13 补丁后的 CEF 构建 | 本机（宿主） | `deno task build:chromium` | 能编过，`software_rendering_list.json` 经 `process_json.py` 校验通过 | 2026-12-16 Claude：在宿主增量编译通过（Chromium 构建不受只在 22.04 出包的限制），三个内层补丁 `successfully applied`，导出的 release `libcef.so` 带补丁 19 的两条日志字符串；22.04 虚拟机用它打出 4.7.2 deb |
| [x] | WG14 合成器那块卡做不了 interop 时没有副作用 | 虚拟机（CachyOS，niri 在 virgl 上合成，4070 直通，4.7.2 deb） | 不加任何参数启动 | 点 1 照样对齐到合成器那块卡（`MESA_VK_DEVICE_SELECT=1af4:1050!`）；场景退回预览图（virgl 的 GL 没有 `GL_EXT_memory_object_fd` / `GL_EXT_semaphore_fd`，interop 起不来，`webgpu:no-adapter`）；GPU 进程不崩，主窗口与桌面正常显示 | 2026-12-16 Claude：通过，截图主窗口正常、桌面是场景预览图。virgl 的渲染器串带宿主 `NVIDIA GeForce RTX 4090 D`，Chromium 把 4070 认成 active、驱动版本记成 Mesa 26.3.2，只在虚拟机里出现 |

## 标题栏的 QQ 群按钮

2026-12-15。中文界面（简体、繁体）下，标题栏右上角 GitHub 图标左边加一个 QQ 群按钮，点开弹出群二维码（从群名片截图里抠出中间的灰底卡片，
`src/assets/qq-group-qrcode.webp`）、一行提示「如果你遇到任何问题可加群得到快速解决」和底部的「我知道啦」。对话框不用 `ui/Dialog`：它在 setup 里调
`useI18n()`，启动页不装 i18n 会抛错，`QqGroupDialog.vue` 照它的外观直接用 Reka 原语写。原图移到被忽略的 `ignore/qq-group-qrcode.jpg`，不打进安装包。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | QQ1 只在中文界面显示 | 单测 | 分别在 en / ja / ko / zh / zhtw 下挂标题栏 | 只有 zh、zhtw 有 QQ 按钮、排在 GitHub 左边，右栏最小宽度从 174px 变成 206px；按钮是 `app-no-drag` | 2026-12-15 Claude：`WindowTitleBar.test.ts` 通过 |
| [x] | QQ2 弹窗开关 | 单测 | 点 QQ 按钮、再点一次；再打开后点「我知道啦」；切到英文 | 对话框经 Portal 挂到 body、带提示和二维码；再点按钮、点「我知道啦」都关掉；切英文后按钮消失 | 2026-12-15 Claude：通过 |
| [x] | QQ3 类型检查 | 本机 | `vue-tsc --noEmit` | 无错误 | 2026-12-15 Claude：通过 |
| [ ] | QQ4 真机外观 | 三个桌面平台 dev | 中文界面点 QQ 按钮 | 按钮与 GitHub 同大小、悬停底色一致；对话框居中在标题栏下面，二维码清晰、四角圆角透明、手机能扫出群 | 未测，dev 没在跑 |
| [ ] | QQ5 启动页 | 桌面 dev（中文） | 启动页还没进主界面时点 QQ 按钮 | 正常弹出、不报 `Must be called at the top of a setup function`（没装 i18n） | 未测 |
| [ ] | QQ6 切语言 | 桌面 dev | 设置里从中文切到英文、再切回来 | 按钮随语言出现 / 消失，右栏不挤压中间的路径胶囊 | 未测 |
| [ ] | QQ7 和其它对话框叠放 | 桌面 dev（中文） | 开着别的对话框时点 QQ 按钮 | QQ 对话框盖在上面，原对话框不被关掉（标题栏带 `data-kb-persistent`）；关掉 QQ 对话框后原对话框还在 | 未测 |

