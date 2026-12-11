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

## 发布流水线加 Android job

2026-12-10。流水线新增 Android 构建（现在在 `build-android.yml`，见下一节），NDK 钉 29.0.14206865（同开发机），V8 走新加的 `build:v8 --prebuilt`（包在 `kabegame-cef-builds` 的 Release 上，指纹
`rusty_v8@3efdfddc9`），签名从 `ANDROID_KEYSTORE_BASE64` / `ANDROID_KEY_ALIAS` / `ANDROID_KEYSTORE_PASSWORD` 三个 secret 还原，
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
| [x] | RA6b 全新检出演练 | 本机 | 按仓库记录的提交另外检出一份（只拉 job 列的子模块），照 `android` job 的步骤顺序跑：装依赖、打补丁、`--prebuilt`、编安卓 FFmpeg、生成 PathQL 客户端、还原签名、出包、`Verify package` | 全部通过，只出一个 APK，`Remove signing files` 之后不留 keystore | 2026-12-11 Claude：通过，出包约 9 分钟，34 个内置插件。没覆盖到的：runner 的 22.04 系统与 Rust 1.97.1（本机 1.96.1）、装 SDK / apt 包、读 GitHub 的 secret、缓存。当时宿主 cli 用的是 release 版，后来改成 debug 版，见 SP4 |
| [ ] | RA7 Android job 跑通 | GitHub Actions | 打 `v<版本>-ci-test-android.<序号>` 标签 | `Android (arm64)` 绿；`Verify package` 打出发版证书、`libkabegame.so` 与内置插件数；artifact `kabegame-<tag>-android-arm64` 里只有那个 APK | 未测 |
| [ ] | RA8 缓存 | GitHub Actions | main 上跑过一次后再打测试标签 | Android 的 FFmpeg 缓存命中、`Build FFmpeg` 跳过；Rust / Gradle 缓存命中 | 未测；FFmpeg 键带 NDK 版本 |
| [ ] | RA9 覆盖安装 | 真机 | 装着 4.7.1 的 APK，装 CI 出的 APK | 直接覆盖升级、数据还在 | 未测 |
| [ ] | RA10 发布 | GitHub Actions | 发下一个版本 | Release 上有 `Kabegame_<版本>_android-preview.apk`，下载说明表格里有 Android 一行 | 未测 |

## 流水线按平台拆开，测试标签可以只跑一个平台

2026-12-11。`build.yml` 拆成四个 `build-<平台>.yml`，自己只剩按 `inputs.platform` 挑平台；`release-ci-test.yml` 加 `select` job，
从标签 `v<版本>-ci-test[-<平台>].<序号>` 读出平台、顺便核对版本号（四个平台各自的那份核对删掉）。Android 原来要等 Linux job
编好的 cli，单独跑时没有，改成自己编 debug 版。测试标签一律只读缓存：`actions/cache` 拆成 restore + 只在 main 上跑的 save，
`setup-gradle` 用 `cache-read-only`；`setup-msys2` 没有只读的档，测试标签上直接不用它的缓存。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | SP1 拆分没改动步骤 | 本机 | PyYAML 解析，逐步骤比对拆分前后 | 桌面三个平台除了版本核对与缓存步骤，其余步骤与 job 配置都不变；job id 不变（rust-cache 的键含它） | 2026-12-11 Claude：符合；没有跑 actionlint |
| [x] | SP2 读标签 | 本机 | 抽出 `select` 的脚本，喂各种标签名 | `-ci-test.1` → all，`-ci-test-<四个平台>.<n>` → 对应平台；平台名拼错、漏序号、两个平台、版本不符都报错退出 | 2026-12-11 Claude：12 个标签全部符合 |
| [ ] | SP3 只跑一个平台 | GitHub Actions | 打 `v<版本>-ci-test-android.1` | 只有 Android 跑，其余三个显示 skipped，整次运行绿 | 未测 |
| [x] | SP4 Android 自己编 cli | `ubuntu:22.04` 容器 | 只装 `build-android.yml` 列的 apt 包，编宿主 FFmpeg 与 debug 版 cli，再生成 PathQL 客户端、打全部插件包 | 全部成功 | 2026-12-11 Claude：成功，编 cli 约 2 分钟，34 个插件包（Rust 1.96.1，runner 上是 1.97.1） |
| [ ] | SP5 测试标签不存缓存 | GitHub Actions | 打一个测试标签跑完后看 `gh cache list` | 没有这个标签名下的条目 | 未测 |
| [ ] | SP6 发布仍是四个全跑 | GitHub Actions | 发下一个版本 | 四个平台都跑，main 名下存下缓存 | 未测 |

## 安卓换正式签名（密钥轮换）

2026-12-11。原来的发版 key 是一把调试证书（`CN=Android Debug`）。Android 只让同一把 key 的包覆盖升级，所以用 APK Signature Scheme
v3.1 的密钥轮换：`scripts/android-signing.ts` 在 release-plugin 复制 APK 时用新旧两把 key 重签，Android 13 起认新的，12 及以下认旧的。
CI 多三个 secret（`ANDROID_RELEASE_KEYSTORE_BASE64` / `ANDROID_RELEASE_KEY_ALIAS` / `ANDROID_RELEASE_KEYSTORE_PASSWORD`），
`Verify package` 对照入库的 `signing-lineage.bin` 核对两张证书。

| 状态 | 项目 | 环境 | 操作 | 预期 | 备注 |
| --- | --- | --- | --- | --- | --- |
| [x] | KR1 签名链路 | 本机 | 用一次性的假 key（密码带反斜杠、空格、引号、`$`）跑 CI 的还原密钥 → 重签 → 核对 → 清理 | 两把都在时通过；缺 secret、只有旧签名的包都报错；清理后不留 keystore | 2026-12-11 Claude：符合；`zipalign -c -P 16` 通过 |
| [x] | KR2 正式的轮换凭证 | 本机 | 用真 key 生成 `signing-lineage.bin`，出一个 release 包 | `apksigner verify --print-certs`：API 33 起是新证书，24–32 是 `329baf21…2c2a0b` | 2026-12-11 Claude：拿 4.7.1 的 release 包重签，符合；新证书 `7271d43a…485b6f`（RSA 4096）；CI 的 `Verify package` 脚本通过；三个 secret 已设 |
| [ ] | KR3 Android 13 以上覆盖升级 | 真机 | 装着 4.7.1，装新签名的包 | 直接覆盖，数据还在 | 未测 |
| [ ] | KR4 Android 12 及以下覆盖升级 | 真机 / 模拟器 | 同上 | 直接覆盖，数据还在 | 未测 |
| [x] | KR5 私钥没进仓库 | 本机 | `git ls-files '*.jks'`、`git check-ignore` | 没有跟踪任何 `.jks`，新旧两把都被忽略 | 2026-12-11 Claude：符合，git 历史里也没有；`signing-lineage.bin` 不含私钥、要入库 |
