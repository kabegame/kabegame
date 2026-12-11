# AGENTS.md

本文件适用于 `packages/**`。

## 目录类型与维护边界

- `kabegame-i18n/` 是主仓库直接维护的共享前端包。
- `kabegame-dev-mcp-bridge/`（`@kabegame/dev-mcp-bridge`）是 dev 命令的类型：应用前端的 `listenDevCmd` 与 kabegame-dev MCP、vite 上的
  kabegame-dev 插件共用命令名、参数与返回值，改了一边没改另一边就编译不过。只放类型，一律 `import type`。
- `kabegame-plugin-sdk/`、`kabegame-types/`、`photoswipe-vue/` 是独立 git submodule。修改应在各自
  子仓库中完成并提交，主仓库只更新对应 gitlink；不要用主仓库的批量格式化改写这些目录。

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
