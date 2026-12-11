# P5 — 文档、技能与插件仓库

### 总体设计思路

所有面向读者的地方把 `kabegame-cli …` 换成 `kabegame --cli …`，「单独下载命令行」的说明整段删掉，改成「装了 Kabegame 就有」。历史记录不动：`versions/v*/`、文档站更新日志的旧条目、以前的 `.claude/plans/`。

插件源码里提到 `kabegame-cli` 的注释也不动，改了会让插件包内容变化、要跟着升插件版本，不值得。

### 点 1 — 用户文档

| 文件 | 改动 |
|---|---|
| 四份 `README*.md` | 下载表格去掉命令行一行；「独立的可选工具，不随主程序安装」改成随主程序提供 |
| `apps/docs/…/reference/cli.md` | 标题改「命令行」；「启动与定位」按 README 的「命令行约定」重写；全部示例换写法 |
| `apps/docs/…/dev/packaging.md`、`dev/overview.mdx` | 删掉下载 CLI、加执行权限、去隔离标记的步骤；示例换写法 |
| `apps/docs/…/dev/plugin-sdk.mdx`、`guide/installation.md`、`guide/android.md` | 去掉单独下载的说明。`installation.md` 里「双击 `.kgpg` 通过 `kabegame-cli` 导入」本来就不对，改成由应用导入 |
| `apps/docs/…/dev/changelog.mdx` | 加一条：命令行并入主程序，插件作者把 `kabegame-cli` 换成 `kabegame --cli` |
| `packages/kabegame-i18n/…/help.json` 五种语言 | 命令行那一段没有代码引用，删掉 |

### 点 2 — 开发文档

- **修改**
  - `AGENTS.md`：目录布局去掉 `kabegame-cli`；进程表改成 `kabegame --cli`；命令清单加 `deno task cli`。
  - `scripts/AGENTS.md`：构建、测试、产物目录隔离几节。
  - `BUILD.md`：「开发之前先打包 release 版的 cli」删掉。
  - `cocs/cli/CLI_IPC.md`：开头的进程模型与「涉及文件」。
  - `cocs/README.md` 与 `cocs/` 下其余提到 `kabegame-cli` 的文档（`LINUX_BUILD_WORKFLOW.md`、`PLATFORM_SHARED_LIBS.md`、`PLUGIN_ASSETS.md`、`APP_LOGGING.md`、`ALBUM_SUB_TREE.md`、`VIDEO_INGEST.md`、`GALLERY_PAGINATION_AND_IMAGE_LOAD.md`、`WPE_IMPORT.md`）。
  - `apps/docs/…/dev-contrib/architecture.md`、`building.md`。

### 点 3 — 技能与插件仓库

- **修改**
  - `kabegame-plugin` 技能：`run-cli.sh` 默认直接运行 `target-dev/debug/kabegame --cli`（Ctrl+C 信号要直达它，不能隔着 `deno task`），`--release` 改用 `PATH` 里已安装的 `kabegame`；`deploy.sh` 去掉 CLI 检查。
  - `check-kabegame`、`test-kabegame` 技能：可选 crate 去掉 `kabegame-cli`。
  - 插件仓库：`run-crawler-plugin`、`repack-crawler-plugins` 两个技能，`README.md`。`run-crawler-plugin` 里还在用早已删除的 `plugin run --data` 参数，一并修掉。
  - 插件仓库 `CHANGELOG.md` 加一条打包脚本的改动，**不改 `package.json` 的版本号**。

### 点 4 — 变更与回归

- **新增**
  - `versions/latest/changelog.md`，用户侧 Changed：命令行并入主程序，发布页不再单独提供 `kabegame-cli`，原来的 `kabegame-cli …` 换成 `kabegame --cli …`。开发侧：构建主程序前不用再编 cli、`deno task cli`。
  - `versions/latest/regression.md`：把 P1–P4 的验收项抄成 case，能在当前机器验的直接勾上。

### 验收

- `git grep kabegame-cli` 的结果只剩历史记录和插件源码注释。
- 照着改完的 `dev/overview.mdx`，用安装版 Kabegame 从 `plugin new` 走到 `plugin import`，除了 npm 依赖不用下载别的东西。
