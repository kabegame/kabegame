# P4 — 流水线、发布页与 npm 包

### 总体设计思路

三个桌面平台的流水线去掉「Build kabegame-cli」这一步，各加一个检查：打好的包里命令行能跑起来。以前 CLI 是单独的产物，坏了会在构建时暴露；现在它藏在主程序里，不专门检查就没人发现。

### 点 1 — 桌面流水线

- **修改**
  - `build-linux.yml`：「Verify packages」里解开 deb 之后，去掉 `DISPLAY` 跑 `usr/bin/kabegame --cli --version`，版本要与 `Cargo.toml` 一致。
  - `build-macos.yml`：跑 `.app` 里的 `Contents/MacOS/kabegame --cli --version`。
  - `build-windows.yml`：「Verify packages」不再找 `kabegame-cli-standard_*.exe`，改成查安装包里有 `kabegame-launcher.exe`；再经管道跑一次 `kabegame.exe --cli --version`（`PATH` 带上 FFmpeg 的 DLL 目录）。
- **删除**
  - 三个文件里的「Build kabegame-cli」步骤，以及文件头「出 … 与 kabegame-cli」的说法。

### 点 2 — 发布页

- **修改**
  - `release.yml`：生成下载说明的注释去掉 cli。
- **删除**
  - `release.yml` 里 `kabegame-cli-standard_*` 那一行表格的代码。

> 应用内更新按 `-standard_` 加平台结尾（如 `x64-setup.exe`）认安装包，不受影响。AUR 只取 deb，也不受影响。

### 点 3 — 虚拟机里的构建脚本

- **修改**
  - `.vm/run-build.sh` 第 2 步「构建 kabegame-cli」删掉。这个脚本不入库，**要你在虚拟机里改**。

### 点 4 — npm 包

- **新增**
  - 正式发版前把 `@kabegame/plugin-sdk`、`@kabegame/types` 以 4.7.2 发到 npm（**由你发**）。`plugin new` 生成的模板依赖这两个包的同版本，漏发一个，新建的插件就装不上依赖。

### 验收

- 发完 npm 后，在仓库外的空目录走一遍 `kabegame --cli plugin new demo`、`npm install`、`npm run build`、`kabegame --cli plugin pack --plugin-dir . --output demo.kgpg`，得到 `demo.kgpg`。
- 插件仓库先发版，然后推 `v4.7.2-ci-test.<序号>`，四个平台都通过。
- artifact 里没有 `kabegame-cli-*`。
- 下次正式发版时，Release 页的下载表格没有命令行那一行。
