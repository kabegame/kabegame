# P4 — 流水线、发布页与 npm 包

> 已完成（2026-12-12）：`v4.7.2-ci-test.2`（Linux、Android）、`v4.7.2-ci-test-windows.1`、`v4.7.2-ci-test-macos.1` 都通过。剩下点 5 的 npm 发布，以及要等正式发版才看得到的 Release 页与 AUR。结果见 `versions/latest/regression.md`「流水线检查命令行」。

### 总体设计思路

三个桌面平台的流水线去掉「Build kabegame-cli」这一步：`kabegame-cli` 现在是主程序旁边的一层薄封装，`tauri build` 按 `tauri.conf.json` 的 `bins` 一起编、一起装进安装包。以前 CLI 是单独的产物，坏了会在构建时暴露；现在它藏在安装包里，所以每个平台的「Verify packages」都加一项检查：包里有 `kabegame-cli`，而且跑得起来。

Windows 多做一步。开发机上没有 Windows，P3 的 Windows 部分（图形程序接终端、封装等主程序、退出码、重定向）只做过类型检查和 wine 里的测试，所以在 Windows runner 上把安装包静默装上，用装好的 `kabegame-cli.exe` 在 cmd、Windows PowerShell 5、PowerShell 7 里各跑一遍不用人看的几项，最后静默卸载、看有没有残留。这些检查只读不写：只用 `--version`、参数写错、一个不存在的 `.kgpg` 路径，都在碰数据目录之前就结束。

发布页的下载表格去掉命令行那一行；AUR 包照 deb 的内容装，也要认得新多出的 `/usr/bin/kabegame-cli`。

### 点 1 — 桌面流水线

- **删除**
  - `build-linux.yml`、`build-macos.yml`、`build-windows.yml` 的「Build kabegame-cli」步骤，以及文件头「出 … 与 kabegame-cli」的说法。
- **修改**
  - `build-linux.yml` 的「Verify packages」：
    - glibc 检查的文件列表加上 `usr/bin/kabegame-cli`；
    - 解开的 deb 里跑 `env -u DISPLAY -u WAYLAND_DISPLAY "$root/usr/bin/kabegame-cli" --version`，输出要是 `kabegame-cli <版本>`，版本取根 `Cargo.toml` 的 `[workspace.package] version`（主程序的 rpath 是 `$ORIGIN/../lib/kabegame`，解开后的相对位置不变，不用装）；
    - rpm 里也要有 `/usr/bin/kabegame-cli`。列 rpm 内容用 runner 上现成的工具，没有就在「Install build tools」里补装，二选一写在注释里。
  - `build-macos.yml`：「List release files」之前加一步，跑 `target/release/bundle/macos/Kabegame.app/Contents/MacOS/kabegame-cli --version`（路径以实际产物为准，产物目录取 `CARGO_TARGET_DIR` 的规则同构建脚本），检查同上。
  - `build-windows.yml`：
    - 「Verify packages」不再找 `kabegame-cli-standard_*.exe`，改成查安装包清单里有 `kabegame-cli.exe`；
    - 之后加「Verify the command line」：静默安装 → 三种终端各跑一遍 → 静默卸载，细节见下。

#### Windows 的命令行检查

脚本放进仓库（例如 `.github/scripts/` 下一个 `.ps1` 与一个 `.cmd`），workflow 里只调用：同一个 `.ps1` 分别用 `shell: pwsh` 与 `shell: powershell` 跑，`.cmd` 用 `shell: cmd` 跑。安装、卸载各一步。

| 项 | 怎么做 | 预期 |
|---|---|---|
| 安装 | `<安装包> /S /D=<临时目录>`，等它结束 | 安装目录里有 `kabegame.exe` 与 `kabegame-cli.exe`，没有 `bin\` |
| 子系统 | 读两个 exe 的 PE 头 | `kabegame.exe` 是图形程序（2），`kabegame-cli.exe` 是控制台程序（3）；不对说明 P3 的前提不成立 |
| 等命令结束 | `kabegame-cli --version > out.txt` 之后立刻读文件 | 文件里就是 `kabegame-cli <版本>`，退出码 0。封装要是不等主程序，这时文件还是空的 |
| 直接跑主程序（只在 cmd 里） | `kabegame.exe --cli --version > out.txt`（不经封装） | 同上，说明主程序接终端时没把重定向盖掉。PowerShell 对图形程序拿不到输出（`v4.7.2-ci-test.2` 实测），那正是要用 `kabegame-cli` 的场合，不查 |
| 管道 | `kabegame-cli --version \| findstr` / `Select-String` | 拿得到输出 |
| 退出码 | 不带子命令；`plugin run <不存在的路径>.kgpg` | 分别是 2、1 |
| 特殊字符 | `plugin run "<临时目录>\a b&c%d.kgpg"` | 报错信息里的路径与传进去的一字不差（cmd 里 `%` 在批处理文件中要写成 `%%`）；Windows PowerShell 5 自己会改掉参数里的双引号，不要在它里面带双引号 |
| 卸载 | `uninstall.exe /S`，轮询到安装目录里的文件消失为止（卸载程序会先把自己复制到临时目录再跑，直接等它不准） | `kabegame.exe`、`kabegame-cli.exe` 都没了 |

> - 中文报错信息在三种终端里的编码不同，比较时只比路径那一段或用退出码，不要整句比中文。
> - Ctrl+C、进度条、双击有没有黑窗口这几项要人看，不放进流水线。

### 点 2 — 发布页

- **修改**
  - `release.yml`「Build the release notes」的注释去掉 cli。
- **删除**
  - 同一步里 `kabegame-cli-*` 那一行表格的代码。

> 应用内更新按 `-standard_` 加平台结尾（如 `x64-setup.exe`）认安装包，不受影响。

### 点 3 — AUR

- **修改**
  - `src-tauri/kabegame/packaging/linux/aur/kabegame-bin/PKGBUILD` 的 `package()`：`chmod 755` 的列表加 `usr/bin/kabegame-cli`。
  - `aur-publish.yml` 检查 deb 内容的那一段，同样要求有 `usr/bin/kabegame-cli`。

### 点 4 — 变更记录

- **修改**
  - `versions/latest/changelog.md` 开发侧：流水线不再单独编 `kabegame-cli`，三个桌面平台的「Verify packages」检查封装，Windows 装上安装包跑命令行。
  - `versions/latest/regression.md`：新加一节「流水线检查命令行」，本地能做的勾上；要推标签才能验的写「未测」。

### 点 5 — 你来做的

按顺序：

1. **插件仓库先发版**：提交 `src-crawler-plugins` 里 P1 的改动（打包脚本），在插件仓库发版（打 tag、建 Release）。主仓库现在记的插件仓库提交还是旧的打包脚本，它会去调已经不存在的 `kabegame-cli`，桌面三个平台都会在打插件包时失败；Android 则按记录的提交去取插件仓库的 Release，没发版就报错停下。
2. **更新子模块指针**并提交主仓库（P2–P4 的改动一起）。
3. **推测试标签**：`v<Cargo.toml 的版本>-ci-test.<序号>`，现在是 `v4.7.1-ci-test.<n>`。
4. **npm**：正式发版前把 `@kabegame/plugin-sdk`、`@kabegame/types` 以 4.7.2 发到 npm。`plugin new` 生成的模板依赖这两个包的同版本，漏发一个，新建的插件就装不上依赖。

### 验收

本地（代理做）：

- 四个 workflow 与改过的脚本语法检查通过（YAML 能解析；`run:` 里的 bash 过 `bash -n` / shellcheck；`.ps1` 过 PowerShell 的解析器；有条件的话跑 actionlint）。
- Linux 那段检查在本机用 `target-dev/debug/kabegame-cli` 模拟一遍（版本解析、`env -u` 的写法）。
- `git grep kabegame-cli-standard` 在流水线与脚本里没有结果。

推标签之后（你来推，结果写回回归）：

- `v4.7.1-ci-test.<n>` 四个平台都通过，Windows 的命令行检查在三种终端里都通过。
- artifact 里没有单独的 `kabegame-cli-*` 文件；deb、rpm、dmg 里的 `.app`、Windows 安装包里都有 `kabegame-cli`。
- 发完 npm 后，在仓库外的空目录走一遍 `kabegame-cli plugin new demo`、`npm install`、`npm run build`、`kabegame-cli plugin pack --plugin-dir . --output demo.kgpg`，得到 `demo.kgpg`。
- 下次正式发版时，Release 页的下载表格没有命令行那一行；AUR 包里有 `/usr/bin/kabegame-cli`。
