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
