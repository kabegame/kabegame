# P5 — 文档、技能与插件仓库

### 总体设计思路

`kabegame-cli` 这个命令名保留，所以示例大多不用改。要改的是「单独下载命令行」的说明：整段删掉，改成「装了 Kabegame 就有」，写清各平台装在哪、怎么放进 `PATH`，另外提一句 `kabegame --cli` 也行。历史记录不动：`versions/v*/`、文档站更新日志的旧条目、以前的 `.claude/plans/`。

插件源码里提到 `kabegame-cli` 的注释也不动，改了会让插件包内容变化、要跟着升插件版本，不值得。

### 动手前核对到的事实（2026-12-13）

- **各平台装在哪**：Linux（deb、rpm、AUR）是 `/usr/bin/kabegame-cli`；macOS 是 `/Applications/Kabegame.app/Contents/MacOS/kabegame-cli`，可以软链到 `/usr/local/bin/kabegame-cli`（Unix 上薄封装先 `canonicalize` 自己再找主程序，软链能用，P3 实测过）；Windows 装在 `kabegame.exe` 旁边，NSIS 默认是当前用户安装，目录 `%LOCALAPPDATA%\Kabegame`（安装时可以改）。安装器不改 `PATH`，文档给 PowerShell 写法：先读用户级 `Path` 再追加，不要拿 `$env:Path`（里面混着系统级的）。
- **数据目录**：装好的 `kabegame-cli` 用的是装好的应用的数据目录（release 构建即 prod）；`deno task cli` 编的是 dev 数据（`.kabegame/debug/data`），和 `deno task dev` 同一份库。
- **仓库内的 dev 命令行**：`deno task cli` 编出 `target-dev/debug/kabegame` 与 `target-dev/debug/kabegame-cli` 再运行后者，命令在调用者所在的目录里跑（`INIT_CWD`）。插件仓库 `src-crawler-plugins/` 有自己的 `package.json` 任务，在它里面 `deno task cli` 找不到，要写 `deno task --cwd <主仓库根> cli …`（实测 `--cwd` 下 `INIT_CWD` 仍是调用目录，`plugin new` 照样生成在当前目录）。脚本要发 SIGINT 的（`run-cli.sh`、`run-crawler-plugin`）先 `deno task cli --version` 编好，再直接运行 `target-dev/debug/kabegame-cli`。
- **帮助页文案**：`packages/kabegame-i18n/src/locales/*/help.json` 整个 `help` 命名空间在应用里没有一处引用（`help.` 键全仓库搜不到），命令行相关的 `tips.category.command-line`、`tips.item.command-line-*`、`tipsContent.command-line-*` 直接删掉，界面不受影响。
- **插件仓库**：`CHANGELOG.md` 打包脚本那一条 P1 已经写了（在【4.7.0.1】节，而 `package.json` 已是发布过的 4.7.1.1）；`repack-crawler-plugins` 技能与中文 `README.md` P1 已改，剩英日韩三份 README 的「打包全部插件要在主项目里跑（因为 CLI）」一句。
- **已经过时的旁支说法**：`AGENTS.md` 与 `cocs/README.md` 里「`wpe` feature 桌面主程序与 `kabegame-cli` 开启」「CLI 排除 deno/rusty_v8」等，命令行现在就是主程序，按现状改。
- **不能动的**：`versions/latest/changelog.md`、`versions/latest/regression.md`、`cocs/README.md` 里另有别的会话没提交的改动，只改命令行相关的行；`kabegame-cli plugin new` 等示例命令名照旧。

### 点 1 — 用户文档

| 文件 | 改动 |
|---|---|
| 四份 `README*.md` | 下载表格去掉命令行一行；「独立的可选工具，不随主程序安装」改成随主程序提供 |
| `apps/docs/…/reference/cli.md` | 「启动与定位」按 README 的「命令行约定」重写；数据目录一段改成「与装的这一版应用相同」，仓库内用 `deno task cli` |
| `apps/docs/…/dev/packaging.md`、`dev/overview.mdx` | 删掉下载 CLI、加执行权限、去隔离标记的步骤，改成用随应用装的 `kabegame-cli` |
| `apps/docs/…/dev/plugin-sdk.mdx`、`guide/installation.md`、`guide/android.md` | 去掉单独下载的说明。`installation.md` 里「双击 `.kgpg` 通过 `kabegame-cli` 导入」本来就不对，改成由应用导入 |
| `apps/docs/…/dev/changelog.mdx` | 加一条：`kabegame-cli` 改成随应用安装，不用再单独下载 |
| `packages/kabegame-i18n/…/help.json` 五种语言 | 命令行那一段没有代码引用，删掉（2026-12-15 用户要求：帮助页已下架，整个 `help` 命名空间删掉） |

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

### 实施偏差

- **没改的**：`BUILD.md` 里已经没有「先打包 release 版 cli」那一步（P1 删过）；`dev/plugin-sdk.mdx` 只有一句 `kabegame-cli plugin new` 的命令名，没有下载说明；`deploy.sh` 本来就不依赖 CLI，只改了一句过时的注释；`repack-crawler-plugins` 技能 P1 已改；插件仓库 `test/harness.ts` 调 driver 时不带数据目录参数，不用改。
- **`run-crawler-plugin` 的 `--release`**：安装版的库在系统目录，看不到 repack 投放到 dev 目录的包，所以 `--release` 时按路径运行刚打的 `.kgpg`（`--release --no-repack` 才跑安装版应用里已安装的那份）。旧的数据目录参数不单独拦截，落到「未知选项」并在提示里说明没有这个参数（源码里不留这个参数名，验收的 `git grep` 才干净）。超时顺带从直接 SIGKILL 改成先 SIGINT 取消任务、15 秒后再 SIGKILL，和 `run-cli.sh` 一致，库里不再留下 `running` 的任务。
- **`check-kabegame` / `test-kabegame` 的 driver**：除了从文档里去掉 `kabegame-cli`，driver 收到它时在跑 deno 之前就退出码 2 并给出替代写法（test 那边原来会把它当成过滤词、静默去测 `kabegame-core`）。
- **插件仓库 `CHANGELOG.md`**：打包脚本那条没重复；另起【4.7.1.2】一节记 `run-crawler-plugin` driver 的改动（`package.json` 版本没动）。P1 那条写在【4.7.0.1】、却随 4.7.1.1 发出去，节名对不上，没改。
- **顺带改的过时说法**：`guide/installation.md` 写的 Windows 默认安装目录 `C:\Program Files\Kabegame\` 不对（NSIS 默认当前用户安装，`%LOCALAPPDATA%\Kabegame`），一并改了；`cocs/crawler/V8_RUNTIME.md` 的「自包含 CLI 关闭 core default features」；`LINUX_BUILD_WORKFLOW.md` 的 host 开发落点（`target-dev/debug`）与守卫范围（`mode-plugin.ts` 对 Linux 上所有 `deno task b` 生效，不只 `--release`）；`reference/cli.md` 末尾指向 `/guide/command-line/` 的链接（它重定向回本页）删掉。
- **回归**：P2–P4 的条目都在，只补了 P5 一节（CD1–CD13）；安装版相关的四条（CD10–CD13）本机装的是 4.7.1、没有 `kabegame-cli`，留着未测。

