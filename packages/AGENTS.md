# AGENTS.md

本文件适用于 `packages/**`。

## 目录类型与维护边界

- `kabegame-i18n/` 是主仓库直接维护的共享前端包。
- `kabegame-dev-mcp-bridge/`（`@kabegame/dev-mcp-bridge`）是 dev 命令的类型：应用前端的 `listenDevCmd` 与 kabegame-dev MCP、vite 上的
  kabegame-dev 插件共用命令名、参数与返回值，改了一边没改另一边就编译不过。只放类型，一律 `import type`。
- `kabegame-plugin-sdk/`、`kabegame-types/`、`photoswipe-vue/` 是独立 git submodule。修改应在各自
  子仓库中完成并提交，主仓库只更新对应 gitlink；不要用主仓库的批量格式化改写这些目录。

## 两个 npm 包的发布

`kabegame-types/`（`@kabegame/types`）与 `kabegame-plugin-sdk/`（`@kabegame/plugin-sdk`）发到 npm，版本与应用相同，
由 `deno task set-version` 一起改（它跑完会打印发版步骤）。`kabegame-cli plugin new` 生成的模板依赖这两个包的 `^<应用版本>`。

- **不手动 `npm publish`**：各自仓库推到 `main` 时，`.github/workflows/publish.yml` 判断 npm 上有没有这个版本，没有就预检
  （构建 / 类型检查、`npm pack` 出的包里文件齐不齐）、用 npm trusted publishing（OIDC，仓库里没有 npm token）发布，
  npm 上看得到之后才打 `v<版本>` tag；已经有了就什么都不做。失败了推修复提交或重跑即可，发出去的版本只能升版本改。
- **先 types 后 plugin-sdk**：plugin-sdk 的流水线从 npm 装同版本的 `@kabegame/types`，types 没发完它会在装依赖那一步失败。
  plugin-sdk 的 `devDependencies` 里 types 的范围不跟着版本改：两个包是主仓库的 workspace 成员，`deno.lock` 记着这个范围。
- **主仓库查 tag**：`.github/workflows/release.yml` 的 gate 要求这两个子模块记录的提交正好带 `v<应用版本>` tag，
  插件仓库 `src-crawler-plugins` 记录的提交带任意 tag；不满足就不构建。所以发版时主仓库最后才更新子模块指针。
- `package.json` 的 `repository.url` 必须与 GitHub 仓库完全一致（区分大小写），npm 的 trusted publishing 按它核对。

## 组件库不在 packages 里

前端组件库是 app 内的 `apps/kabegame/src/components/ui/`（reka-ui + UnoCSS），不是 workspace 包。原来的 vendored
`kabegame-element-plus/`、`kabegame-element-plus-icons/` 已在界面重构 P9 删除，不要再建组件库包；见
[`cocs/ui/COMPONENT_LIBRARY.md`](../cocs/ui/COMPONENT_LIBRARY.md)。

## 格式化边界

根命令 `deno task format` / `deno task format:check` 会把 `packages/` 交给 Prettier，但以下内容由
`.prettierignore` 排除：

- 三个 git submodule：`kabegame-plugin-sdk/`、`kabegame-types/`、`photoswipe-vue/`。Prettier 只认
  目录树、不认 submodule，批量格式化会直接写进独立仓库并留下无法随主仓提交的脏改动。

其余格式约束以 [`.cursor/rules/code-formatting.mdc`](../.cursor/rules/code-formatting.mdc) 为准。
