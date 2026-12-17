# 本机 Linux 构建工作流（Ubuntu 22.04 guest）

> **guest 是一台路径完全相同的开发机。** host 只做 debug 迭代，一切**产物构建**
> （release 二进制、FFmpeg/x264）都在 guest 里跑，由构建系统的守卫强制。

## 模型：profile 隔离 + 构建属地

**最终二进制的 glibc 版本地板 = 执行"最终链接"那台机器的 glibc。**

本机 host 是 bleeding-edge 发行版（glibc **2.43**）。直接在 host 出的 `.deb`，其
`usr/bin/kabegame` 会要求 `GLIBC_2.43`（如 `atan2f@GLIBC_2.43`、`pidfd_*@2.39`、
`__isoc23_*@2.38`），在**当前所有主流稳定发行版上都无法启动**（Ubuntu 24.04=2.39、
Debian 13=2.41、Fedora 41…），报 `version 'GLIBC_2.43' not found`。

过去靠"独立目录"隔离（`target-22`、`node_modules-22`、`.vm/cef-prod` 侧拷贝）。现在改成
**两条更简单的规则**：

| 谁 | 在哪跑 | 落点 |
|---|---|---|
| 开发迭代（`dev` / `check` / `test` / `cli`，一律 debug） | host | `target-dev/debug/` |
| release 构建（`deno task b`，桌面主程序总是 release；出货加 `--release`） | **只在 guest** | `target/release/` |
| FFmpeg/x264 产物构建（`deno task build:ffmpeg`） | **只在 guest** | `bin/linux/x86_64/{FFmpeg,x264}-build/` |
| chromium/CEF（`deno task build:chromium`） | host 或 guest 均可 | `$CEFBUILD`（须在仓库外） → `bin/linux/x86_64/cef-build/` |
| rusty_v8 android（`deno task build:v8`） | host 或 guest 均可 | `bin/android/arm64/rusty_v8-build/` |

- **host 与 guest 共用同一棵 target**：debug 与 release 是 cargo 的两个 profile 子目录，`.o` 与 build-script
  产物天然不共享，不需要为 guest 另设 `CARGO_TARGET_DIR`，`target-22` 已退役。（dev 系命令落在 `target-dev/`、
  `deno task b` 落在 `target/`，这是按命令分的，与 host / guest 无关，见 `scripts/AGENTS.md`「产物目录隔离」。）
- **同一份 FFmpeg 产物**：只保留 guest 产的那份（glibc 2.35 地板）。host 上 debug 开发直接
  链接它——低地板向上兼容，链接无碍；host 因此不再产生任何 glibc 2.43 的污染源。
- **chromium/v8 豁免**：chromium 自带 Debian sysroot 控制 glibc 地板；v8 产物是
  android/Bionic 目标，与宿主 glibc 无关。两者都可以在 host 上跑（更快），产物经挂载共享。

### 守卫（强制，不是约定）

`scripts/paths.ts` 的 `requireUbuntu2204(what)` 读 `/etc/os-release`，非 Ubuntu 22.04 直接报错：

- `deno task b`（Linux、非 android/web；`mode-plugin.ts` 对所有 build 生效，桌面主程序的 `tauri build` 本来就是 release）→ 守卫
- `deno task build:ffmpeg`（Linux native 目标）→ 守卫

逃生阀：`KB_ALLOW_HOST_BUILD=1`（明知在做什么时才用，例如临时验证一个不发布的构建）。

> 首次切到本模型时，如果 host 上留有旧的 `target/release/`（glibc 2.43 的存量产物），
> 在 guest 首次 release 构建前清掉：`rm -rf target/release`。**本机已于 2026-08-06 执行**
> （连同退役的 `target-22`、`node_modules-22`、`third/*-build-22` 一并清理，释放 63G）。

## 环境总览（一次性搭好，长期复用）

- **VM**：libvirt system session，域名 `ubuntu22.04`，用户 `ubuntu-test`，固定 IP
  `192.168.122.74`（按 MAC 的静态 DHCP 绑定），host 侧 `~/.ssh/config` 别名 `ubuntu22`
  免密登录。规格 8G/6core；`<memoryBacking>` 用 `memfd`+`shared`（virtiofs 前提）。
- **源码共享**：virtiofs（host 装 `virtiofsd`），filesystem 设备 tag `kbg` → source
  `/home/cm/code/kabegame`。**guest 必须挂到与 host 完全相同的路径 `/home/cm/code/kabegame`**
  （见踩坑 3）。**整棵树完整挂载**——CEF distrib、FFmpeg 产物、node_modules 全在树内，
  guest 不需要任何侧拷贝。
- **guest 自备构建环境，仓库不再下发任何 env 脚本。** 曾经的 `.vm/env.sh` 已删除——它当年
  存在是为了下发 `CARGO_TARGET_DIR`/`CEF_PATH`/`KB_BUILD_SUFFIX`/`DENO_NODE_MODULES_SUFFIX`
  这些隔离变量，而它们**全部退役**了：共用 `target/`（profile 隔离）、CEF 与 FFmpeg 由构建
  系统按树内路径自动解析、node_modules 共用主树。guest 里现在只需要装好通用工具链：
  - **Rust**：rustup stable，装在 guest 本地盘 `~/.cargo` + `~/.rustup`（比共享挂载快）。
  - **Deno**：官方二进制即可（`curl -fsSL https://deno.land/install.sh | sh`）。
    不要自编——官方二进制的 glibc 地板是 **2.27**，比 22.04 的 2.35 还低；曾经"官方 deno
    在 22.04 段错误、必须自编"的说法经实测证伪，自编 CLI 已整个停用。
  - **`cargo-tauri`**：fork 的版本必须自建，但这由 `TauriCliPlugin` 在构建流程里自动完成，
    产物落 `target/release/`，无需手工准备。
- **guest 依赖**（apt）：`build-essential pkg-config cmake git curl file zlib1g-dev
  libssl-dev libgtk-3-dev libglib2.0-dev clang libclang-dev libayatana-appindicator3-dev
  nasm libpipewire-0.3-dev libspa-0.2-dev`；`ubuntu-test` 开了免密 sudo；加了 6G swapfile 防链接期 OOM。
  - PipeWire：插件模式推流与音频频谱直接链接 `libpipewire-0.3`（deb 的 `depends` 里有 `libpipewire-0.3-0`）。
    22.04 的开发包是 0.3.48，pipewire-rs（`libspa` 0.10.1）有几处不分档地用了 0.3.65 起才有的头文件内容，由
    `third-patches/pipewire-rs` 补上（仓库与 host 共享，在哪一侧 `deno task patch pipewire-rs` / `--all` 一次即可）。
    就是要对着最老的头文件编：用了 0.3.48 没有的接口，在构建机上就编译失败，不会等到 22.04 的用户那里才缺符号。
  - **不需要** `libwebkit2gtk-4.1-dev` / `libsoup-3.0-dev`：tauri 补丁 21 起桌面构建不带 wry，`soup3-sys` 等不再编译
    （之前它们只在构建时要、从没被链接）。
- **Plasma 壁纸插件的 Qt 6.6**（只给出货的插件用）：apt 的 Qt 是 6.2，插件要对着 Plasma 6 的 Qt 下限 6.6 构建，用 Qt
  官方二进制装在 guest 本地：`sudo apt install python3-pip && python3 -m pip install --user aqtinstall && python3 -m aqt install-qt linux desktop 6.6.3 gcc_64 -O ~/Qt`（`-m` 的写法不依赖 `~/.local/bin` 在 PATH 里）（6.6 的 arch
  名是 `gcc_64`，6.7 起改叫 `linux_gcc_64`）。Qt 官方二进制的 glibc 要求比 2.35 低。CMake 若报找不到 OpenGL / XKB，补装
  `libgl-dev libegl-dev libxkbcommon-dev`。原因与兼容关系见 `src-tauri/kabegame/packages/kabegame-plasma-wallpaper-plugin/README.md`「构建与分发」。

## virtiofs 挂载配置

**host 侧**（一次性）：装 `virtiofsd`（本机路径 `/usr/libexec/virtiofsd`），然后
`virsh -c qemu:///system edit ubuntu22.04` 加两段：

```xml
<!-- virtiofs 前提:共享内存后端,否则 filesystem 设备无法启动 -->
<memoryBacking>
  <source type='memfd'/>
  <access mode='shared'/>
</memoryBacking>

<!-- devices 内:把 host 源码目录透传给 guest,tag=kbg -->
<filesystem type='mount' accessmode='passthrough'>
  <driver type='virtiofs'/>
  <binary path='/usr/libexec/virtiofsd'/>
  <source dir='/home/cm/code/kabegame'/>
  <target dir='kbg'/>
</filesystem>
```

改完需 VM 完整关机再启动（`shutdown` + `start`，reboot 不重读 XML）。

**guest 侧**：挂载点必须与 host 路径完全一致（踩坑 3）：

```bash
sudo mkdir -p /home/cm/code/kabegame
# /etc/fstab 追加(nofail:host 侧设备缺席时不阻塞开机)
kbg /home/cm/code/kabegame virtiofs defaults,nofail 0 0
sudo mount -a
```

passthrough 模式按**数字 uid** 映射：host `cm`=1000 = guest `ubuntu-test`=1000，
guest 内读写即以属主身份进行，无需额外权限配置（踩坑 7）。

## 构建步骤

在 guest 里、仓库根目录下依次执行（`ssh ubuntu22` 后 `cd /home/cm/code/kabegame`）。构建耗时长，ssh 断开会中断前台进程，
可以放进 `tmux`，或用 `setsid <命令> > <日志> 2>&1 < /dev/null &` 放到后台：

1. **重编 x264+FFmpeg**：`deno task build:ffmpeg`（踩坑 1），校验 `libx264.a` 无 `__isoc23`。
   产物落 `bin/linux/x86_64/{FFmpeg,x264}-build/`，host 的 debug 开发也用这一份。产物已经是 guest 编的就不用每次重跑；
   在宿主上跑过 web 构建后必须重跑（踩坑 8）。
2. **构建 Plasma 壁纸插件**：`deno task build:plasma-plugin --qt ~/Qt/6.6.3/gcc_64`，日志最后一行应是「用的 Qt
   6.6.3」。产物在树内 `bin/linux/x86_64/plasma-wallpaper-plugin-build/package/`，下一步打包时拷进 resources；没有产物
   时 deb 照常出、只是不带插件（插件模式只在已经装过插件的 Plasma 6 上可选）。CMake 构建目录按系统与 Qt 分开
   （`cmake-r<修订>-ubuntu-22.04-6.6.3-gcc_64`），不会和 host 开发用的那份互相污染。
3. **构建主程序 + deb + rpm**：`deno task b --release`（只有 `kabegame` 一个组件，同 `-c kabegame`）→
   `target/release/bundle/deb/*.deb` 与 `target/release/bundle/rpm/*.rpm`（Linux 打包目标是 `deb` 与 `rpm`，无 appimage；
   rpm 见下「rpm 包」）。命令行不用单独构建：`tauri.conf.json` 顶层 `bins` 让 `tauri build` 一并编出薄封装 `kabegame-cli`，
   deb / rpm 的 `files` 把它装到 `/usr/bin/kabegame-cli`；打包 `.kgpg` 由 `src-crawler-plugins/package-plugin.ts` 自己完成，
   也不需要命令行。`--release` 触发 **ReleasePlugin**：`-C codegen-units=1`、构建后自动把两个包以规范名
   `Linux-Kabegame-<mode>_<ver>_amd64.deb`（即 GitHub Release 与 AUR 用的资产名）、
   `Linux-Kabegame-<mode>_<ver>_x86_64.rpm` 复制到共享盘的 `release/`（host 直接可见），无需手拷。

## 验证（务必做）

```bash
dpkg-deb -x <deb> root
# 地板：最高不得 > 2.35
objdump -T root/usr/bin/kabegame | grep -oE 'GLIBC_[0-9.]+' | sort -V | tail
# 新名符号：必须为 0
objdump -T root/usr/bin/kabegame | grep -c __isoc23
# 命令行薄封装在包里、能在 guest 上运行（打印 kabegame-cli <版本>）
root/usr/bin/kabegame-cli --version
```

## GitHub Actions（`build-linux.yml`）

CI 照着上面的虚拟机流程做，只是 runner 本身就是 Ubuntu 22.04（`ubuntu-22.04`），守卫直接放行，不用挂载：

- **依赖**：apt 装「guest 依赖」那一串，另加 `ninja-build`（cef-dll-sys 编 libcef_dll wrapper）、`zstd`（解预编译 CEF）、
  `libdbus-1-dev`（tao 的 dbus；虚拟机里是别的包带进来的）与 Plasma 插件要的 `libgl-dev libegl-dev libxkbcommon-dev`。
- **LLVM 21**：`build:wpefont` 用了 LLVM 20 起才认的 `-wasm-use-legacy-eh=false`，22.04 自带的 clang 14 编不了；从 apt.llvm.org 装
  `clang-21 lld-21`，经 `WPEFONT_CLANG=/usr/lib/llvm-21/bin/clang` 只给 wpefont 用（同目录有 `wasm-ld`），系统的 `clang` 不动。
  虚拟机里平时碰不到这个问题：wpefont 的产物在共享的树里，`--if-stale` 见指纹没变就跳过。
- **CEF**：`build:chromium --prebuilt`，不在 CI 里编；改了 `third-patches/cef` 要先在本机编好、发到 `kabegame-cef-builds`。
- **缓存**：FFmpeg / x264 的 `install/` 按两个子模块的提交与构建脚本缓存（`.pc` 里的绝对路径在 runner 上固定）；Qt 6.6.3 按版本缓存。
  只有 main 存，测试标签只读（原因见 `build.yml` 的文件头）。
- **Plasma 插件**：对着 aqtinstall 装的 Qt 6.6.3 编，产物不在就让这一步失败（打包时没有产物只告警）。
- **检查**：打包后解开 deb，主程序、`kabegame-cli`、helper 与 `libcef.so` 的 `GLIBC_` 上限不得超过 2.35、不得引用 `__isoc23_*`（同「验证」），
  解出来的 `usr/bin/kabegame-cli --version` 要打印 `kabegame-cli <版本>`，rpm 里要有 `/usr/bin/kabegame-cli`，插件的 `metadata.json` 要在包里。
- **单独跑**：四个平台各一个 `build-<平台>.yml`，推 `v<版本>-ci-test-linux.<序号>` 标签只跑 Linux（见 `release-ci-test.yml` 的文件头）。
  `build-android.yml` 也跑在 `ubuntu-22.04` 上，但不编宿主的 FFmpeg（Android 也没有命令行）：内置插件包（`.kgpg`）从插件仓库
  `kabegame/crawler-plugins` 的 Release 下载，取 `src-crawler-plugins` 记录的提交对应的 tag，那个提交没发版就报错停下。
- 不用腾磁盘：runner 的系统盘 146 GB、开始时可用 87 GB（2026-12-08），删预装工具链那一步只会白白多花几分钟。

## rpm 包

给 Fedora、openSUSE 等用 rpm 的发行版。和 deb 是同一次构建、同一份二进制，只是换一种包装，所以也在 22.04 guest 里出：
tauri-bundler 的 rpm 打包是纯 Rust 实现（`rpm` crate），不需要 `rpmbuild`，也不需要 Fedora 构建机。glibc 地板同 deb（2.35）。

配置在 `tauri.conf.json.handlebars` 的 `bundle.linux.rpm`：

- **依赖写库名，不写包名**：`libgtk-3.so.0()(64bit)` 这种形式（rpm 的 soname 能力），各发行版包名不同、库名相同。打包器
  不扫描二进制，写什么就是什么：列的是主程序与 `libcef.so` 的 `NEEDED`（`objdump -p <文件> | grep NEEDED`）去掉
  glibc / libgcc 与随包带的 `libcef.so`。托盘用的 `libayatana-appindicator3.so.1` 与 `libgtk-3.so.0` 由 fork 的
  tauri-cli 自动加（并去重）。**程序多链接了一个系统库时，deb 的 `depends` 与这里要一起加。**
  写库名还有一个好处：发行版换了大版本的库时由它自己的兼容包接住。例：程序在 22.04 上链接的是 `libssl.so.3`，
  Fedora 45 默认的 OpenSSL 已经是 4（`libssl.so.4`），但稳定仓库里有兼容包 `openssl3-libs` 提供
  `libssl.so.3()(64bit)`，`dnf install` 会自动带上（2026-12-07 查的 Fedora 包元数据，未实装）。要是写成包名
  `openssl-libs`，包装得上、程序却起不来。兼容包迟早会被发行版撤掉，到时要改成静态链接 OpenSSL 或换 rustls。
- **文件布局同 deb**：`files` 与 deb 的那份逐项相同。随包的库在 `/usr/lib/kabegame/`，不能照 Fedora 的习惯换成
  `lib64`：主程序的 RUNPATH 是 `$ORIGIN/../lib/kabegame`。
- **脚本**：没有安装后脚本，MIME / desktop / 图标缓存由发行版的文件触发器刷新。卸载后脚本与 deb 共用
  `packaging/linux/common/postrm.sh`：deb 传 `remove` / `purge`，rpm 传还装着的份数（0 是卸载，升级是 1、不动），脚本两种都认；rpm 卸载时
  另外删掉 `/usr/lib/kabegame`、`/usr/lib/Kabegame` 下剩的空目录（rpm 只删登记过的文件，放文件的子目录没登记成目录项）。
- **包名**是 `kabegame`（产品名转小写），文件名 `Kabegame-<ver>-1.x86_64.rpm`。不要照 deb 写 `provides` / `conflicts`
  `kabegame`：会和自己冲突。
- `License` 标签取 `bundle.license`（`GPL-3.0`）。没有签名（要签设 `TAURI_SIGNING_RPM_KEY`），本地文件 `dnf install ./x.rpm`
  默认不查签名。

在 Fedora 上验证：

```bash
rpm -qp --requires <rpm>            # 依赖：都是 lib*.so*()(64bit)，没有 webkit
rpm -qp --scripts <rpm>             # 只有 postuninstall
sudo dnf install ./<rpm>            # 依赖都解析得到才装得上
ldd /usr/bin/kabegame | grep "not found"   # 应当没有输出
```

2026-12-06 加的配置，**还没有出过包**：模板渲染结果过了 tauri 的配置 schema，卸载脚本用 `KABEGAME_POSTRM_DRY_RUN=1`
分别以 `0` / `1` / `remove` / `upgrade` 跑过；真机项见 `versions/latest/regression.md`「rpm 安装包」。

## 踩坑清单（核心价值）

**1. `__isoc23_*` 陷阱 —— 预编译 `.a` 复用的隐形杀手。**
host 上 glibc 2.38+ 的头文件会把 `sscanf`/`strtol` 重定向为 C23 版
`__isoc23_sscanf`/`__isoc23_strtol` 并**烧进 .o**。这是**新符号名**、**不带 `@GLIBC_2.xx`
版本标签**，所以"只扫 `@GLIBC_2.36+` 版本化符号"会漏判！历史上
`x264-build/libx264.a` 就带 6 处（`base.c`/`ratecontrol.c` 的 `x264_param_parse` 等），
guest（2.35 无此符号名）链接直接 `undefined symbol: __isoc23_sscanf`。
→ **判断预编译 `.a` 能否复用，必须同时扫两类**：版本化 `@GLIBC_2.36+` **和** 新名
`__isoc23_*`（`nm libxxx.a | grep -E '__isoc23|GLIBC_2\.(3[6-9]|4)'`）。
→ FFmpeg 的 `libav*.a` 是干净的（0 处），只有 **x264** 中招。**这正是现在
`deno task build:ffmpeg` 在 Linux 上被守卫钉死在 guest 的原因**——产物只有一份，
必须是 2.35 地板那份。`atan2f` 反而是**无版本**的 `*UND*`（最终链接期绑定），
本身不阻塞复用。

**2. debug/release 共用 `target/` 是安全的，但别跨 profile 复用。** cargo 不会因 glibc
变化而失效，会重用已编的 rlib / build-script / `-sys` crate `.o`（其中 C 代码带
`__isoc23_*@2.38`）。debug 与 release 是**不同的 profile 子目录**，`.o` 不共享，所以
host 的 debug 迭代不会污染 guest 的 release 产物。真正要防的是「在 host 上跑 release」——
由守卫拦下。切换到本模型时清一次存量 `target/release/`。

**3. 预编译产物里烧死的 host 绝对路径。** FFmpeg/x264 的 `.pc` 里
`prefix=/home/cm/code/kabegame/...` 是绝对路径。若 guest 把源码挂在别的路径（如
`/mnt/kbg`），`.pc` 在 guest 解析不到 → 链接找不到 `.a`。**对策：guest 把 virtiofs 挂到
与 host 完全相同的路径**，一次性消除所有此类问题（不止 `.pc`）。这也是"guest = 等同开发机"
这条设计的硬性前提。

**4. 构建脚本里写死的 `target/release`。** 多处曾用绝对 `ROOT/target` 而非
`CARGO_TARGET_DIR`，导致隔离 target 构建时误用旧产物。已改为统一从 `TARGET_DIR` 取
（见"涉及文件"）。其中 `src-crawler-plugins/package-plugin.ts` 最隐蔽：它曾 `spawn`
`target/release/kabegame-cli` 来打包 `.kgpg`——在 guest 上会去跑 **host 那份 cli**。
4.7.2 起由这个脚本自己打包、不再 `spawn` cli，这一例不存在了。
同类第二例：`tauri.conf.json.handlebars` 的 bundle files 源路径曾写死
`../../target/release/kabegame-cef-helper`——修复 = component-plugin 往模板注入
`targetDir`（= `TARGET_DIR`），模板改用 `{{targetDir}}/release/kabegame-cef-helper`。
这份 files-map copy 是 Linux release 唯一被使用的 helper（`helper_path()` 硬编码
`/usr/lib/kabegame/`）；tauri 自动塞进 `/usr/bin` 的辅助 bin 已由 fork patch 08
收敛为只打包 default-run（见 `third-patches/tauri/README.md`）。
> 注：本条在共用 `target/` 之后仍然成立且更重要——路径必须来自 `TARGET_DIR` 而不是硬编码。

**5. tauri-cli 的 target 归一。** fork 的 `cargo-tauri` 从 `third/tauri` 工作区构建，
其默认 target 是 `third/tauri/target`；但一旦设了全局 `CARGO_TARGET_DIR` 又会被重定向。
统一做法：`TauriCliPlugin` 显式 `--target-dir TARGET_DIR`（优先级高于 env），`BIN_DIR`
随 `TARGET_DIR`，默认 `ROOT/target`。

**6. 无需重编的部分。** CEF `libcef.so`（glibc 2.25）与 `rusty_v8` 预编译静态库都不带
`__isoc23_*`/高版本符号，**不用在 guest 重编**——这正是 chromium/v8 构建能豁免守卫、
留在 host 跑的原因。它们的产物在树内（`bin/linux/x86_64/cef-build/`、
`bin/android/arm64/rusty_v8-build/`），guest 挂载即得。

**7. guest 资源。** 系统盘仅 12G：把 `CARGO_HOME`/`RUSTUP_HOME` 放共享区（sdb4）；
`target/` 与 CEF distrib 本来就在共享的仓库树内。8G 内存 + 并行 codegen 易 OOM，加 swap 兜底。
virtiofs passthrough 按数字 uid 映射（host `cm`=1000=guest `ubuntu-test`=1000），
读写以属主身份无缝。

**8. web 发布构建会覆盖 Linux FFmpeg 产物。** `deno task build:web` 的 docker 容器
（almalinux8，glibc 2.28）会把自己那份 FFmpeg/x264 种进 `bin/linux/x86_64/`，覆盖 guest 产的
那份，且容器里 `.pc` 烧的是 `/src` 前缀（宿主无效）。在 Linux 开发机上跑过 web 构建后，
需要回 guest 重跑 `deno task build:ffmpeg`。macOS 宿主无此问题（树内本无 linux 产物）。
只把 `.pc` 的 `/src` 改成本机路径**不够**：容器在 glibc 2.28 上用 `-ffast-math` 编的 `libx264.a`
经 `<bits/math-finite.h>` 引用了 9 个 `__exp2_finite` / `__log2f_finite` / `__pow_finite` 之类的符号，
glibc 2.31 起它们只剩非默认版本的兼容符号（`objdump -T libm.so.6` 显示为 `(GLIBC_2.15)`），新链接绑不上，
22.04 guest 与宿主都会在链接 `kabegame` 时报 `undefined symbol: __exp2_finite`（引用方
`set.c` 的 `x264_8_cqm_init`）。FFmpeg 的六个库不受影响，但照样整套重编。
另外容器种进来的 `install/` 归 root 所有，guest 重编前先在宿主 `sudo chown -R cm:cm bin/linux/x86_64/{FFmpeg,x264}-build/install`。

## 路径与 target 的单一来源

`scripts/paths.ts` 是唯一来源：

- `TARGET_DIR` —— 读 `CARGO_TARGET_DIR`（相对值按 `ROOT` 归一化成绝对路径）并**回写
  `process.env.CARGO_TARGET_DIR`**，保证不同 cwd（主构建 cwd=src-tauri、tauri-cli cwd=ROOT）
  派生的 cargo/tauri 落点一致；缺省 `ROOT/target`。构建系统一切"找/搬产物"的路径都从这里取。
- `repoBuildDir(repo, { platform?, arch? })` —— 第三方编译产物目录
  `bin/{platform}/{arch}/{repo}-build`；CEF distrib 即 `repoBuildDir("cef")`。
- `CHROMIUM_DIR` —— chromium checkout 工作区的默认值 `third/chromium`。实际构建须用 `CEFBUILD`
  覆盖到仓库外（任何 `node_modules` 之外），否则 `checkNoNodeModulesAncestor()` 护栏拦下；
  成因见 [../../src-tauri/tauri-runtime-kbcef/README.md](../../src-tauri/tauri-runtime-kbcef/README.md)。
- `requireUbuntu2204(what)` —— 构建属地守卫。

## 涉及文件

- `scripts/paths.ts` —— 路径命名公式、宿主架构解析、`TARGET_DIR`、构建属地守卫（零 npm 依赖）。
- `scripts/utils.ts` —— re-export paths.ts + `FFMPEG_INSTALL_DIR` 等派生常量、`stageResourceBinary`。
- `scripts/build-system.ts` —— macOS run 的 exe 路径。
- `scripts/plugins/mode-plugin.ts` —— `CEF_PATH`/`FFMPEG_PKG_CONFIG_PATH` 注入、release 守卫调用。
- `scripts/plugins/os-plugin.ts` —— CEF helper、`bin/{platform}/` 暂存清理
  （跳过 `{arch}/` 子目录）。
- `scripts/plugins/release-plugin.ts` —— bundle（deb/dmg/nsis）目录。
- `scripts/plugins/tauri-cli-plugin.ts` —— fork cargo-tauri 显式 `--target-dir`、`BIN_DIR`。
- `scripts/plugins/component-plugin.ts` —— 模板变量 `targetDir`（helper 等 bundle files 源路径）。
- `src-tauri/kabegame/tauri.conf.json.handlebars` —— helper 源路径 `{{targetDir}}/release/...`。
- `src-crawler-plugins/package-plugin.ts` —— 自己校验清单、写出 `.kgpg`，不调用命令行（4.7.2 起，见踩坑 4）。
- `scripts/build-ffmpeg.ts` —— x264+FFmpeg 源码构建（Linux 目标带属地守卫）。
- `src-tauri/tauri-runtime-kbcef/README.md`、`../../third-patches/cef/README.md` —— CEF 构建/直链。
