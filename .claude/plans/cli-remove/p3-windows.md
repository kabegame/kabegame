# P3 — Windows 终端

### 总体设计思路

分两层。第一层在主程序里：进入命令行模式时接上启动它的终端，这样直接运行 `kabegame.exe --cli …` 至少看得到输出。第二层是启动器 `bin\kabegame.exe`：它是控制台程序，终端会等它，它再等主程序，于是提示符、Ctrl+C、退出码都正常。启动器只负责转交参数，没有自己的功能。

启动器放进 `bin\` 并与主程序同名，用户在哪个平台都敲 `kabegame --cli …`，安装目录里也不会多出一个看着像主程序的文件。没有用 `.cmd` 脚本：从 PowerShell 传 `--var keyword=a&b` 这样的参数时，`&` 会被 cmd 当成命令分隔符。

debug 构建本来就是控制台程序，这一期只影响 release。

### 点 1 — 主程序接上终端

- **新增**
  - `src-tauri/kabegame/src/cli/console.rs`，在 `cli::main()` 的第一行调用。
- **修改**
  - `Cargo.toml` 的 `windows-sys` 加 `Win32_System_Console`。

```rust
/// release 主程序是 GUI 子系统，启动时没有控制台，接上启动它的那个终端。
/// 管道与重定向启动时标准句柄已经有了，不改它们；接上后句柄仍为空的，打开 CONOUT$ / CONIN$ 补上。
#[cfg(all(windows, not(debug_assertions)))]
pub fn attach_parent()
```

### 点 2 — 启动器

- **新增**
  - `src-tauri/kabegame/src/bin/kabegame-launcher.rs`，非 Windows 上是空的 `main`。
  - 第一个参数是 `--cli`：启动 `..\kabegame.exe`、等它结束、返回它的退出码。
  - 不是 `--cli`：启动主程序后马上退出，等同于打开应用。
- **修改**
  - `Cargo.toml` 登记 `[[bin]]`。
  - `tauri.conf.json.handlebars`：Windows 的 `bins` 加 `kabegame-launcher`。
  - `packaging/windows/nsis/installer-hooks.nsh`：安装后移到 `bin\kabegame.exe`，卸载前删掉。

```nsis
; NSIS_HOOK_POSTINSTALL
CreateDirectory "$INSTDIR\bin"
!insertmacro KABEGAME_MOVE_FILE "$INSTDIR\kabegame-launcher.exe" "$INSTDIR\bin\kabegame.exe"

; NSIS_HOOK_PREUNINSTALL
Delete "$INSTDIR\bin\kabegame.exe"
RMDir "$INSTDIR\bin"
```

> Ctrl+C 要由主程序处理（取消任务、等库写完），启动器不能先退。用一个返回 TRUE 的处理函数拦住，不要用 `SetConsoleCtrlHandler(NULL, TRUE)`：那个「忽略」状态会被子进程继承，主程序也会收不到 Ctrl+C。

### 验收（Windows 真机或 win11 虚拟机）

cmd、Windows PowerShell 5、PowerShell 7 各跑一遍：

- `kabegame --cli --version`：输出完才回到提示符。
- `plugin run`：进度条正常刷新、中文不乱码；Ctrl+C 后任务是 `canceled`，提示符正常回来。
- 失败的命令 `%ERRORLEVEL%` / `$LASTEXITCODE` 是 1，参数写错是 2。
- `> out.txt` 和管道拿得到完整输出。
- 参数里带空格、引号、`&`、`%` 时原样传到。
- 双击主程序没有黑窗口闪过；覆盖安装后启动器可用；卸载后没有残留的 `bin` 目录。
