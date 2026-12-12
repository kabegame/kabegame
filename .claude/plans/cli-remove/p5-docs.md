# P5 — 文档、技能与插件仓库

### 总体设计思路

`kabegame-cli` 这个命令名保留，所以示例大多不用改。要改的是「单独下载命令行」的说明：整段删掉，改成「装了 Kabegame 就有」，写清各平台装在哪、怎么放进 `PATH`，另外提一句 `kabegame --cli` 也行。历史记录不动：`versions/v*/`、文档站更新日志的旧条目、以前的 `.claude/plans/`。

插件源码里提到 `kabegame-cli` 的注释也不动，改了会让插件包内容变化、要跟着升插件版本，不值得。

### 点 1 — 用户文档

| 文件 | 改动 |
|---|---|
| 四份 `README*.md` | 下载表格去掉命令行一行；「独立的可选工具，不随主程序安装」改成随主程序提供 |
| `apps/docs/…/reference/cli.md` | 「启动与定位」按 README 的「命令行约定」重写；数据目录一段改成「与装的这一版应用相同」，仓库内用 `deno task cli` |
| `apps/docs/…/dev/packaging.md`、`dev/overview.mdx` | 删掉下载 CLI、加执行权限、去隔离标记的步骤，改成用随应用装的 `kabegame-cli` |
| `apps/docs/…/dev/plugin-sdk.mdx`、`guide/installation.md`、`guide/android.md` | 去掉单独下载的说明。`installation.md` 里「双击 `.kgpg` 通过 `kabegame-cli` 导入」本来就不对，改成由应用导入 |
| `apps/docs/…/dev/changelog.mdx` | 加一条：`kabegame-cli` 改成随应用安装，不用再单独下载 |
| `packages/kabegame-i18n/…/help.json` 五种语言 | 命令行那一段没有代码引用，删掉 |

### 点 2 — 开发文档

- **修改**
  - `AGENTS.md`：目录布局去掉 `src-tauri/kabegame-cli/`；进程表写成「`kabegame-cli`（即 `kabegame --cli`）」；命令清单加 `deno task cli`。
  - `scripts/AGENTS.md`：构建、测试、产物目录隔离几节。
  - `BUILD.md`：「开发之前先打包 release 版的 cli」删掉。
  - `cocs/cli/CLI_IPC.md`：开头的进程模型与「涉及文件」。
  - `cocs/build/PLATFORM_SHARED_LIBS.md`：写上 `kabegame-cli` 在三个平台装在哪、怎么进的安装包。
  - `cocs/build/LINUX_BUILD_WORKFLOW.md` 的「构建步骤」：按现在的做法重写。它写的 `.vm/run-build.sh` 已经不存在，第 2 步「构建 kabegame-cli」也不需要了（`kabegame-cli` 随 `deno task b` 一起编进安装包）。
  - `cocs/README.md` 与 `cocs/` 下其余提到 `kabegame-cli` 的文档（`LINUX_BUILD_WORKFLOW.md` 的其余部分、`PLATFORM_SHARED_LIBS.md`、`PLUGIN_ASSETS.md`、`APP_LOGGING.md`（另有 `init_app_paths_for_web`，已改名 `init_headless_paths`）、`ALBUM_SUB_TREE.md`、`VIDEO_INGEST.md`、`GALLERY_PAGINATION_AND_IMAGE_LOAD.md`、`WPE_IMPORT.md`）。
  - `apps/docs/…/dev-contrib/architecture.md`、`building.md`。

### 点 3 — 技能与插件仓库

- **修改**
  - `kabegame-plugin` 技能：`run-cli.sh` 默认直接运行 `target-dev/debug/kabegame-cli`（由 `deno task cli` 编出；Ctrl+C 信号要直达它，不能隔着 `deno task`），`--release` 改用 `PATH` 里已安装的 `kabegame-cli`；`deploy.sh` 去掉 CLI 检查。
  - `check-kabegame`、`test-kabegame` 技能：可选 crate 去掉 `kabegame-cli`。
  - 插件仓库：`run-crawler-plugin`、`repack-crawler-plugins` 两个技能，`README.md`。`run-crawler-plugin` 里还在用早已删除的 `plugin run --data` 参数，一并修掉。
  - 插件仓库 `CHANGELOG.md` 加一条打包脚本的改动，**不改 `package.json` 的版本号**。

### 点 4 — 变更与回归

- **修改**
  - `versions/latest/changelog.md` 与 `versions/latest/regression.md`：P2 已经写了主要的条目，这里补 P3、P4 的，能在当前机器验的直接勾上。

### 验收

- `git grep` 搜不到单独下载 `kabegame-cli` 的说明、`kabegame-cli-standard_` 资产名与 `src-tauri/kabegame-cli` 路径（历史记录除外）。
- 照着改完的 `dev/overview.mdx`，用安装版 Kabegame 从 `plugin new` 走到 `plugin import`，除了 npm 依赖不用下载别的东西。
