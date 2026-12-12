# 命令行并入主程序（`kabegame-cli` 改成薄封装）

> 目标版本 4.7.2。状态：P1 已完成（2026-12-12），P2、P3 已完成（2026-12-12）；P4 的文件已改完，等推测试标签验证（P3 的 Windows 真机部分也在那里验），之后是 P5。

| 文件 | 内容 |
|---|---|
| [README.md](README.md) | 总体设计、分期、命令行约定、已定的事 |
| [p1-packer.md](p1-packer.md) | 插件仓库的打包脚本不再调用 CLI |
| [p2-merge.md](p2-merge.md) | 命令行代码并入主程序，删掉 `kabegame-cli` crate |
| [p3-windows.md](p3-windows.md) | `kabegame-cli` 薄封装与 Windows 终端 |
| [p4-release.md](p4-release.md) | 流水线、发布页、npm 包 |
| [p5-docs.md](p5-docs.md) | 文档、技能、插件仓库 |

## 总体设计思路

命令行由主程序自己提供：**第一个参数是 `--cli` 时，`kabegame` 只当命令行用**，后面的子命令和参数与现在相同，例如 `kabegame --cli plugin run x.kgpg`。`kabegame-cli` 这个名字保留，但不再是一个单独的程序：它是装在主程序旁边的一个很小的程序，只在参数前面补上 `--cli` 交给主程序，`kabegame-cli plugin run x.kgpg` 与上面那条完全相同，用户的用法和脚本都不用改。发布页不再有 `kabegame-cli-*` 文件，没有人会再把它当成主程序下载；装了 Kabegame 就有命令行，也不用再单独下载一个同版本的。

判断放在 `main()` 的最前面，早于单实例转发、CEF 初始化和建窗口。所以命令行模式不弹窗，不会唤起正在运行的主窗口，也不起 CEF 子进程。进去之后的做法不变：优先经 IPC 把事情交给正在运行的主程序，主程序没开才在自己的进程里做。`--via`、输出和退出码都不动，IPC 协议版本也不升。代码从 `src-tauri/kabegame-cli/` 搬进 `src-tauri/kabegame/src/cli/`，由新的 cargo feature `cli` 控制，只有桌面的 `standard` 打开；Web 版和 Android 没有命令行，和现在一样。

搬代码本身不难，难的是下面两处。

**一、打包插件。** 主程序的 `deno task dev` 和 `deno task b` 都在编译之前先把爬虫插件打成 `.kgpg`，打包用的正是 `kabegame-cli`。并进主程序后就成了「编主程序之前得先有主程序」。所以插件仓库的打包脚本 `package-plugin.ts` 改成自己校验清单、写出 `.kgpg`，由 Deno 直接跑，「先手动编一个 release 版 cli」这一步也跟着消失。插件作者仍用 Kabegame 自带的 `kabegame --cli plugin pack`。打包规则因此有 Rust、TypeScript 两份，改一边要跟着改另一边。

**二、Windows 的终端。** 主程序在 Windows 上是图形程序（否则每次双击都会闪出黑窗口）。终端启动图形程序时不等它结束：提示符马上回来，日志和进度条混在提示符里，退出码也拿不到。Windows 上的 `kabegame-cli.exe` 正好是控制台程序：终端会等它，它再等主程序，提示符、Ctrl+C 和退出码就都正常了；主程序这边只要在命令行模式里接上启动它的终端。Linux 和 macOS 上没有这个问题，`kabegame-cli` 直接把自己替换成主程序（`exec`）。

**代价**：以前可以只下一个 93 MB 的命令行文件，以后要装完整的 Kabegame（deb 263 MB），机器上也要有 GTK 等图形库（deb / rpm 会自动装）。启动时多加载一个 `libcef.so`，本机测得约 20 ms，感觉不到。

## 分期

| 期 | 做什么 | 做完的标志 | 依赖 |
|---|---|---|---|
| P1 ✅ | 插件仓库的打包脚本不再调用 CLI | 没有 `kabegame-cli` 也能 `dev` 和 `b`；全部插件打出的包与旧 CLI 内容相同 | 无 |
| P2 ✅ | 并入主程序 | `kabegame --cli` 的子命令全部可用；`src-tauri/kabegame-cli/` 删除 | P1 |
| P3 ✅ | `kabegame-cli` 薄封装与 Windows 终端 | 三个桌面平台的安装包里都有 `kabegame-cli`；Windows 的 cmd 与 PowerShell 里会等命令结束，Ctrl+C 能取消任务，退出码正确 | P2 |
| P4 | 流水线与发布 | 测试标签四个平台都通过，产物里没有 `kabegame-cli-*`；npm 包发好 | P1–P3 |
| P5 | 文档、技能、插件仓库 | 文档里不再有单独下载命令行的说明，写清各平台装在哪 | P2–P4 |

P1 可以单独合入。P2 起流水线要跟着改，所以 P2–P4 在同一个分支里做完再合。

## 命令行约定

- 只认**第一个**参数是 `--cli`。`kabegame plugin run …`、`kabegame --minimized --cli …` 照旧启动界面。
- `kabegame --cli` 不带子命令时打印帮助，退出码 2；`kabegame --cli --version` 打印版本。
- Web 版带 `--cli` 启动时报「此构建不包含命令行」，退出码 2，不会把服务器拉起来。

| 平台 | 怎么调用 |
|---|---|
| Linux | `kabegame-cli …`，装在 `/usr/bin`，已经在 `PATH` 里 |
| macOS | `/Applications/Kabegame.app/Contents/MacOS/kabegame-cli …`，文档建议软链到 `/usr/local/bin` |
| Windows | `<安装目录>\kabegame-cli …`，和 `kabegame.exe` 在同一个目录；文档教用户把安装目录加进 `PATH`，安装器不自动改 |
| 任何平台 | `kabegame --cli …` 也行；只是 Windows 上从终端直接跑主程序时，提示符不等它、拿不到退出码 |
| 仓库内开发 | `deno task cli …`（P2 新增，不用写 `--cli`） |

用户手里以前单独下载的 `kabegame-cli` 在 IPC 协议不变期间照样能用，建议换成随应用装的这一个。

## 已定（2026-12-11）

- 仓库里打包插件的代码直接写在 `src-crawler-plugins/package-plugin.ts` 里，不单独成包、不发 npm；`plugin pack` 保留，并入主程序后是 `kabegame --cli plugin pack`（2026-12-12 改定）。
- npm 上的 `@kabegame/plugin-sdk` 和 `@kabegame/types` 只到 4.6.0，而 `plugin new` 生成的模板要求和应用同版本（4.7.1 写的是 `^4.7.1`），现在新建的插件 `npm install` 应该是装不上的。发 4.7.2 时这两个包一起发。
- 命令行入口保留 `kabegame-cli` 这个名字（2026-12-12 改定）：三个桌面平台都在主程序旁边装一个 `kabegame-cli`，等同于 `kabegame --cli`；Windows 上它就是 `kabegame.exe` 同目录的 `kabegame-cli.exe`，替代原定的 `bin\kabegame.exe`。

## 动手前

- 同一个工作区里可能有别的会话在改东西，切分支前先确认，免得把对方的提交带到这边来。P1 就在 `v4.7.2/main` 上做的，没有切分支。
- P1 改了插件仓库的 `package-plugin.ts`。Android 流水线按子模块记录的提交去取插件仓库的 Release，所以更新子模块指针之后，要**先在插件仓库发版**，再推主仓库的测试标签，否则 Android 那一项会报错停下。
