# v4.7.2 changelog

## 用户侧

### Added

### Changed

- 网页 / 场景壁纸显示不了时，红字原因改到缩略图正中显示（原来在底部）。
- 场景壁纸找不到 Wallpaper Engine 目录时不再尝试加载，直接停在预览图上并提示「找不到 Wallpaper Engine 目录」，不再给没有用的「我就要看」；预览里点「打开设置」会打开设置、滚到并高亮「Wallpaper Engine 目录」，指定目录后预览与桌面自动重新加载。
- 「Wallpaper Engine 目录」不再跟着「打开壁纸」一起置灰：关着桌面壁纸时，预览场景也用得到它。

### Fixed

## 开发侧

### Added

- kabegame-dev MCP 加 `settings_get` / `settings_set`：快捷读写应用设置（后端设置、前端本地偏好、壁纸目标），写完给出改回去要传的值。
- dev 命令框架 `listenDevCmd`（`apps/kabegame/src/api/devCmd.ts`）：前端像 `listen` 一样登记命令，开发工具经 CDP 按名字调、等返回，只有 dev 构建才挂。kabegame-dev 原来往主窗口塞的临时 JS（调应用命令、页面状态、预览、屏外宿主）都改走它，工具与 REST 的接口不变。命令的类型在新的共享包 `packages/kabegame-dev-mcp-bridge`，前端与工具两边对不上就编译不过。

### Changed

- 发布流水线的 publish job 三步（建 Release、changelog 归档、合并 `main`）改成幂等，中途哪一步挂掉都可以直接 re-run 补完，不用人工收尾。
- `aur-publish.yml` 去掉 `release: published` 触发器，只留 `workflow_call`（由 `release.yml` 在 publish 之后显式调用）与 `workflow_dispatch`，接力顺序写死。
- 发布流水线的触发器从「打 tag」改成「推到 `main`」，tag 由流水线自己打；新增 `gate` job 判断这次推送算不算发布（判据是 `Cargo.toml` 版本对应的 tag 还不存在），「把版本分支合进 main」那一步随之删除。这样构建跑在默认分支上，缓存才有人读得到——GitHub 的缓存按 ref 隔离，tag 触发的 run 写出的缓存没有任何后续 run 能读到。
- `build.yml` 的版本标签改成显式入参 `inputs.tag`（原来读 `github.ref_name`），`release.yml` 与 `release-ci-test.yml` 各自传入。
- 三个 `Cache Rust` 加 `save-if: github.ref == 'refs/heads/main'`，只让默认分支写缓存。
- 删掉主仓的 `.husky/pre-push` 钩子与无人引用的 `scripts/git/ensure-tag.mjs`：tag 现在是发布流水线的产物，push 前抢先打 tag 会让 gate 判成「tag 已存在 = 不是发布」，永远发不出版。（它此前也并未真正生效：读主仓根 `package.json` 的 `version`，而那里没有这个字段，每次 push 只打一行非阻断警告。）插件子仓 `src-crawler-plugins` 自己的同名钩子是它自己的发版流程，不受影响。

### Fixed

- 发布流水线最后一步合并 `main` 被仓库 ruleset 拒掉（`GH013: Cannot update this protected ref`）：push 的身份是 `GITHUB_TOKEN`，不在 `main-protect` 的 bypass 名单里。publish job 改用专用 GitHub App `kabegame-release-bot` 的安装 token（已加进 bypass 名单），建 Release 与两次 `git push` 同一个身份。
