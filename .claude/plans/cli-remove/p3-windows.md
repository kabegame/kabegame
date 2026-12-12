# P3 — `kabegame-cli` 薄封装与 Windows 终端

> 已完成（2026-12-12）。结果见 `versions/latest/regression.md`「`kabegame-cli` 薄封装」。原先做的 `bin\kabegame.exe` 启动器改成与主程序同目录的 `kabegame-cli`。开发机上没有 Windows（`win11` 虚拟机的磁盘已经不在），Windows 只做类型检查与 wine 里的测试，真机放在 P4 的流水线里。

### 总体设计思路

`kabegame-cli` 保留，但只是一层薄封装：装在主程序旁边，在参数前面补上 `--cli` 交给主程序。三个桌面平台都有它，用户原来怎么敲现在还怎么敲。

封装在各平台的做法不同。Linux 和 macOS 上直接把自己替换成主程序（`exec`），之后的信号、输出、退出码都是主程序自己的，封装不再存在。Windows 上替换不了进程，封装是一个控制台程序：启动主程序、等它结束、返回它的退出码。终端会等控制台程序，所以提示符不会提前回来。

Windows 上还有一半在主程序里。主程序的发布版是图形程序（否则每次双击都会闪出黑窗口），启动时没有终端，不接上就没有输出，也收不到 Ctrl+C。所以主程序进入命令行模式时，先接上启动它的那个终端。Ctrl+C 会同时发给终端里的每一个进程，该处理它的是主程序（取消任务、等库写完），封装要忽略它、继续等。

安装位置：Windows 是安装目录（与 `kabegame.exe` 同级，NSIS 按附带程序直接装进去、卸载时删掉，不用安装钩子），Linux 是 `/usr/bin/kabegame-cli`，macOS 是 `Kabegame.app/Contents/MacOS/kabegame-cli`。

### 点 1 — 主程序接上终端（已做，不变）

- `src-tauri/kabegame/src/cli/console.rs` 的 `attach_parent()`，`cli::main()` 第一行调用，只在 Windows 的 release 编译。
- 做法：先记下 stdout、stderr 原来的句柄，`AttachConsole(ATTACH_PARENT_PROCESS)`，再把原来有效的句柄放回去（重定向到文件、管道的不能被终端盖掉），无效的换成 `CONOUT$`。

### 点 2 — 薄封装 `kabegame-cli`

- **新增**
  - `src-tauri/kabegame/src/bin/kabegame-cli.rs`（取代 `kabegame-launcher.rs`）。
- **修改**
  - `src-tauri/kabegame/Cargo.toml` 的 `[[bin]]` 改名，仍是 `required-features = ["standard"]`。
- **删除**
  - `src-tauri/kabegame/src/bin/kabegame-launcher.rs`；它「不带 `--cli` 就打开应用」的那一支不要了，`kabegame-cli` 只当命令行用。

```rust
//! `kabegame-cli`：等同于 `kabegame --cli`，装在主程序旁边。

fn main() {
    // 主程序就在自己旁边。Unix 上先解开符号链接：经 /usr/local/bin 里的软链调用时，要找的是链接指向的目录。
    let app = /* current_exe（Unix 上 canonicalize）的同目录 + kabegame{EXE_SUFFIX} */;
    let args = std::iter::once(OsString::from("--cli")).chain(std::env::args_os().skip(1));

    #[cfg(unix)]   // 替换成主程序，只有失败才返回：报错、退出码 1
    #[cfg(windows)] // 忽略 Ctrl+C（只对 CTRL_C_EVENT / CTRL_BREAK_EVENT 返回 TRUE），启动、等待、返回主程序的退出码
}
```

> - Windows 上**不要**用 `SetConsoleCtrlHandler(NULL, TRUE)`：那个「忽略」状态会被子进程继承，主程序也会收不到 Ctrl+C。
> - Windows 上不对 `current_exe` 做 `canonicalize`：结果带 `\\?\` 前缀，主程序拿到的自身路径也会跟着变。

### 点 3 — 安装包与构建脚本

- **修改**
  - `src-tauri/kabegame/tauri.conf.json.handlebars`：
    - `bins` 三个桌面平台都加 `kabegame-cli`；
    - macOS 的 `files` 加 `"MacOS/kabegame-cli"`，deb 与 rpm 的 `files` 加 `"/usr/bin/kabegame-cli"`，源都是 `{{targetDir}}/release/kabegame-cli`（同 `kabegame-cef-helper` 的写法）。
  - `scripts/build-system.ts` 的 `cli()`：编 `--bin kabegame --bin kabegame-cli`，运行 `kabegame-cli`。仓库内开发也走一遍封装，坏了马上知道。
- **删除**
  - `packaging/windows/nsis/installer-hooks.nsh` 里挪 `bin\` 的改动，恢复原样：附带程序由 NSIS 直接装到安装根、卸载时删掉。

### 点 4 — 变更记录

- **修改**
  - `versions/latest/changelog.md`：用户侧「命令行并入主程序」那一条改写，`kabegame-cli` 随应用安装、用法不变；开发侧那一条补上 `deno task cli` 经封装运行。
  - `versions/latest/regression.md`：「Windows 终端里用命令行」一节改写成「`kabegame-cli` 薄封装」。

### 验收

本机（Linux）：

- `.claude/skills/check-kabegame/driver.sh --skip vue`：0 错误。
- `deno task cli` 的帮助、退出码（不带子命令 2、命令失败 1）、Ctrl+C 与 P2 相同；经 `/usr/local/bin` 那样的软链调用 `target-dev/debug/kabegame-cli` 也找得到主程序；主程序不在旁边时报出完整路径、退出码 1。
- Windows 的类型检查：临时 crate 引入 `console.rs` 与 `kabegame-cli.rs`，`cargo check --release --target x86_64-pc-windows-msvc`。
- 渲染 `tauri.conf.json.handlebars`：三个桌面平台的 `bins` 都有 `kabegame-cli`，macOS、deb、rpm 的 `files` 有它，Android 没有 `bins`。

Windows（等 P4 的流水线，cmd、Windows PowerShell 5、PowerShell 7 各跑一遍）：

- `kabegame-cli --version`：输出完才回到提示符。
- `plugin run`：进度条正常刷新、中文不乱码；Ctrl+C 后任务是 `canceled`，提示符正常回来。
- 失败的命令 `%ERRORLEVEL%` / `$LASTEXITCODE` 是 1，参数写错是 2。
- `> out.txt` 和管道拿得到完整输出，经 `kabegame-cli` 和直接跑 `kabegame --cli` 都一样。
- 参数里带空格、引号、`&`、`%` 时原样传到。
- 双击主程序没有黑窗口闪过；覆盖安装、卸载后安装目录里没有残留的 `kabegame-cli.exe`。

Linux / macOS（P4 的流水线）：装好的包里有 `kabegame-cli`，去掉显示环境跑 `kabegame-cli --version` 打印版本。
