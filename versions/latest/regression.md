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
| [ ] | RC10 tag 不触发别的流水线 | GitHub Actions | 发布时流水线打出 `v4.7.2` | `release-ci-test.yml` 不被触发（它只认 `v*.*.*-ci-test.*`），`release.yml` 也不再听 tag | 未测 |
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
