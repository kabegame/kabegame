# 命令行并入主程序（去掉 kabegame-cli）

> 目标版本 4.7.2。状态：P1 已完成（2026-12-12），P2 已完成（2026-12-12，未提交），下一步 P3。

| 文件 | 内容 |
|---|---|
| [README.md](README.md) | 总体设计、分期、命令行约定、已定的事 |
| [p1-packer.md](p1-packer.md) | 插件仓库的打包脚本不再调用 CLI |
| [p2-merge.md](p2-merge.md) | 命令行代码并入主程序，删掉 `kabegame-cli` |
| [p3-windows.md](p3-windows.md) | Windows 终端 |
| [p4-release.md](p4-release.md) | 流水线、发布页、npm 包 |
| [p5-docs.md](p5-docs.md) | 文档、技能、插件仓库 |

## 总体设计思路

去掉 `kabegame-cli` 这个单独的程序，命令行由主程序自己提供：**第一个参数是 `--cli` 时，`kabegame` 只当命令行用**，后面的子命令和参数与现在相同，例如 `kabegame --cli plugin run x.kgpg`。发布页不再有 `kabegame-cli-*` 文件，没有人会再把它当成主程序下载；装了 Kabegame 就有命令行，也不用再单独下载一个同版本的。

判断放在 `main()` 的最前面，早于单实例转发、CEF 初始化和建窗口。所以命令行模式不弹窗，不会唤起正在运行的主窗口，也不起 CEF 子进程。进去之后的做法不变：优先经 IPC 把事情交给正在运行的主程序，主程序没开才在自己的进程里做。`--via`、输出和退出码都不动，IPC 协议版本也不升。代码从 `src-tauri/kabegame-cli/` 搬进 `src-tauri/kabegame/src/cli/`，由新的 cargo feature `cli` 控制，只有桌面的 `standard` 打开；Web 版和 Android 没有命令行，和现在一样。

搬代码本身不难，难的是下面两处。

**一、打包插件。** 主程序的 `deno task dev` 和 `deno task b` 都在编译之前先把爬虫插件打成 `.kgpg`，打包用的正是 `kabegame-cli`。并进主程序后就成了「编主程序之前得先有主程序」。所以插件仓库的打包脚本 `package-plugin.ts` 改成自己校验清单、写出 `.kgpg`，由 Deno 直接跑，「先手动编一个 release 版 cli」这一步也跟着消失。插件作者仍用 Kabegame 自带的 `kabegame --cli plugin pack`。打包规则因此有 Rust、TypeScript 两份，改一边要跟着改另一边。

**二、Windows 的终端。** 主程序在 Windows 上是图形程序（否则每次双击都会闪出黑窗口）。终端启动图形程序时不等它结束：提示符马上回来，日志和进度条混在提示符里，退出码也拿不到。所以在安装目录的 `bin\` 下放一个很小的控制台程序 `bin\kabegame.exe`，把参数原样交给主程序并等它结束，和 VS Code 的 `bin\code` 是同一个思路。脚本用管道调用时没有这个问题，直接调主程序也可以。

**代价**：以前可以只下一个 93 MB 的命令行文件，以后要装完整的 Kabegame（deb 263 MB），机器上也要有 GTK 等图形库（deb / rpm 会自动装）。启动时多加载一个 `libcef.so`，本机测得约 20 ms，感觉不到。

## 分期

| 期 | 做什么 | 做完的标志 | 依赖 |
|---|---|---|---|
| P1 ✅ | 插件仓库的打包脚本不再调用 CLI | 没有 `kabegame-cli` 也能 `dev` 和 `b`；全部插件打出的包与旧 CLI 内容相同 | 无 |
| P2 ✅ | 并入主程序 | `kabegame --cli` 的子命令全部可用；`src-tauri/kabegame-cli/` 删除 | P1 |
| P3 | Windows 终端 | cmd 与 PowerShell 里会等命令结束，Ctrl+C 能取消任务，退出码正确 | P2 |
| P4 | 流水线与发布 | 测试标签四个平台都通过，产物里没有 `kabegame-cli-*`；npm 包发好 | P1–P3 |
| P5 | 文档、技能、插件仓库 | 仓库里除历史记录外搜不到 `kabegame-cli` | P2–P4 |

P1 可以单独合入。P2 起流水线要跟着改，所以 P2–P4 在同一个分支里做完再合。

## 命令行约定

- 只认**第一个**参数是 `--cli`。`kabegame plugin run …`、`kabegame --minimized --cli …` 照旧启动界面。
- `kabegame --cli` 不带子命令时打印帮助，退出码 2；`kabegame --cli --version` 打印版本。
- Web 版带 `--cli` 启动时报「此构建不包含命令行」，退出码 2，不会把服务器拉起来。

| 平台 | 怎么调用 |
|---|---|
| Linux | `kabegame --cli …` |
| macOS | `/Applications/Kabegame.app/Contents/MacOS/kabegame --cli …`，文档建议设一个 alias |
| Windows | `<安装目录>\bin\kabegame --cli …`，文档教用户把 `bin` 加进 `PATH`；安装器不自动改 `PATH` |
| 仓库内开发 | `deno task cli …`（P2 新增，不用写 `--cli`） |

不做过渡用的空壳 `kabegame-cli`：它从来不随主程序安装，用户手里已经下载的旧文件在 IPC 协议不变期间照样能用。

## 已定（2026-12-11）

- 仓库里打包插件的代码直接写在 `src-crawler-plugins/package-plugin.ts` 里，不单独成包、不发 npm；`plugin pack` 保留，并入主程序后是 `kabegame --cli plugin pack`（2026-12-12 改定）。
- npm 上的 `@kabegame/plugin-sdk` 和 `@kabegame/types` 只到 4.6.0，而 `plugin new` 生成的模板要求和应用同版本（4.7.1 写的是 `^4.7.1`），现在新建的插件 `npm install` 应该是装不上的。发 4.7.2 时这两个包一起发。
- 做 Windows 启动器 `bin\kabegame.exe`。

## 动手前

- 同一个工作区里可能有别的会话在改东西，切分支前先确认，免得把对方的提交带到这边来。P1 就在 `v4.7.2/main` 上做的，没有切分支。
- P1 改了插件仓库的 `package-plugin.ts`。Android 流水线按子模块记录的提交去取插件仓库的 Release，所以更新子模块指针之后，要**先在插件仓库发版**，再推主仓库的测试标签，否则 Android 那一项会报错停下。
