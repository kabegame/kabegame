---
title: kabegame-cli 命令行参考
description: kabegame-cli 子命令、参数、数据目录与退出码的完整参考。
---

`kabegame-cli` 是 Kabegame 的命令行，用于脚手架、打包、导入并运行爬虫插件，导入本地媒体，以及生成或查询 PathQL。碰数据库或主程序运行时状态的命令会优先经 IPC 交给正在运行的同数据目录主程序；连不上时才在命令行进程内初始化必要运行时。`pathql query` 是例外：它总在命令行进程内只读打开数据库并直接查询。

命令行就是主程序本身：`kabegame-cli` 装在主程序旁边，只把参数原样交给主程序，`kabegame-cli plugin run x.kgpg` 等同于 `kabegame --cli plugin run x.kgpg`。以命令行模式运行时主程序不建窗口、不启动浏览器内核，也不会唤起正在运行的主窗口。装了 Kabegame 就有命令行，不用另外下载。

## 启动与定位

三个桌面平台的安装包都带有 `kabegame-cli`（Windows 上是 `kabegame-cli.exe`），和主程序装在同一个目录：

| 平台 | 位置 | 放进 `PATH` |
| --- | --- | --- |
| Linux（deb、rpm、AUR） | `/usr/bin/kabegame-cli` | 已经在 `PATH` 里，直接用 |
| macOS | `/Applications/Kabegame.app/Contents/MacOS/kabegame-cli` | 建议软链到 `/usr/local/bin`，见下 |
| Windows | `<安装目录>\kabegame-cli.exe`，安装目录默认是 `%LOCALAPPDATA%\Kabegame`（安装时可以改） | 安装器不改 `PATH`，需要时自己加，见下 |
| Android、Web 版 | 没有命令行 | — |

macOS 上软链到 `/usr/local/bin`（经软链调用也能找到主程序）：

```bash
sudo mkdir -p /usr/local/bin
sudo ln -sf /Applications/Kabegame.app/Contents/MacOS/kabegame-cli /usr/local/bin/kabegame-cli
```

Windows 上把安装目录加进用户级 `PATH`。在 PowerShell 里执行下面几行，然后重开终端。这里先读出用户级的 `Path` 再追加；不要用 `$env:Path`，它是系统级与用户级拼在一起的结果，写回去会把系统级的条目复制进用户级：

```powershell
$dir = "$env:LOCALAPPDATA\Kabegame"   # 安装时改过目录的，换成实际的安装目录
$path = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $path) { $path = $dir } elseif (($path -split ";") -notcontains $dir) { $path = "$path;$dir" }
[Environment]::SetEnvironmentVariable("Path", $path, "User")
```

也可以直接用主程序：任何平台上 `kabegame --cli <子命令…>` 与 `kabegame-cli <子命令…>` 相同（`--cli` 必须是第一个参数，`kabegame --cli` 不带子命令时打印帮助、退出码 `2`）。但 Windows 的主程序是图形程序，从终端直接运行时提示符不等它结束、日志会混在提示符里、也拿不到退出码，所以 Windows 上请用 `kabegame-cli.exe`：它是控制台程序，会等主程序结束、返回它的退出码，`Ctrl-C` 也照常取消任务。

以前从发布页单独下载的 `kabegame-cli` 在 IPC 协议不变期间仍然能用，但建议删掉，改用随应用安装的这一个：它和应用的版本始终一致，升级应用时一起升级。

除 clap 自带的 `--help` / `-h` 与 `--version` / `-V` 外，还有全局参数 `--via`：

| 值 | 语义 |
| --- | --- |
| `auto` | 默认。主程序连得上、`ipcProtocol` 兼容且两端 `dataDir` 相同时用 app；否则回退 local。单纯“未运行”静默回退，协议或目录不匹配会在 stderr 提示。 |
| `app` | 强制经主程序执行；连接、协议或数据目录校验失败立即报错。 |
| `local` | 强制在命令行进程内初始化 Storage / Provider / 任务运行时。 |

`plugin new`、`plugin pack`、`pathql generate` 和 `pathql query` 不经 `Backend`；其中 `pathql query` 忽略 `--via`。`.kgpg` 的包解析也始终在命令行进程本地完成。

**数据目录**没有运行时参数：命令行用的就是装好的这一版应用的数据目录（见[安装与首次启动 · 数据目录](/guide/installation/#首次启动后的数据目录)），和图形界面共用一份图库。
在仓库里开发时用 `deno task cli <子命令…>`（不用写 `--cli`），它编出与 `deno task dev` 同一份 debug 主程序再运行，使用仓库内的 `.kabegame/debug/`，和 `deno task dev` 起的应用共用；命令在你所在的目录里执行。

```bash
kabegame-cli --help
kabegame-cli plugin run --help
```

## plugin 子命令组

### plugin new

在当前目录脚手架一个新的插件目录。此命令离线可用。

```bash
kabegame-cli plugin new <name> [--backend v8|webview]
```

| 参数        | 必填 | 说明                                                                                                                 |
| ----------- | ---- | -------------------------------------------------------------------------------------------------------------------- |
| `name`      | 是   | 插件 ID，必须是 kebab-case（正则 `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`）。`MyPlugin`、`my_plugin`、`1stplugin` 都会被拒绝。目录名与 `package.json.name` 自动加 `kabegame-plugin-` 前缀；已带前缀时不重复添加。 |
| `--backend` | 否   | `v8`（默认）或 `webview`，决定生成的脚本文件与 `package.json.kbBackend`。（Rhai 后端已移除，不可选。）                |

目标目录若已存在则直接报错退出。`kabegame-cli plugin new my-site` 的生成结果：

```text
kabegame-plugin-my-site/
├─ package.json       # v3 清单，name = kabegame-plugin-my-site（插件 ID my-site），engines.kabegame = >=4.5.2
├─ icon.png
├─ docs/doc.md
├─ tsconfig.json
├─ .gitignore
├─ src/index.ts       # 仅 v8：ES module 入口，产物 dist/main.js
├─ rspack.config.mjs  # 仅 v8
└─ crawl.js           # 仅 webview
```

v8 模板要先 `npm i && npm run build` 产出 `dist/main.js`，否则 `plugin pack` 会报 `main 脚本不存在`。模板的 `devDependencies` 从 npm 安装与 CLI 同版本的 `@kabegame/plugin-sdk` / `@kabegame/types`，见 [打包与发布 · 准备插件目录](/dev/packaging/#准备插件目录)。

```bash
kabegame-cli plugin new my-site
kabegame-cli plugin new my-site --backend webview
```

### plugin run

运行一个插件并实时渲染日志与进度。目标既可以是已安装插件的 id，也可以直接给一个 `.kgpg` 文件路径。app 模式由主程序调度，任务抽屉与画廊会同步刷新；local 模式保持无 GUI 的自包含执行。

主要用途是插件开发期的快速验证：改完插件源码 → 打包 → 直接 `plugin run`，不用启动 GUI。给路径时插件**不会**被装进 `plugins-directory`，只是这一次任务临时加载它。

```bash
kabegame-cli plugin run <plugin> [选项]
```

| 参数             | 必填 | 说明                                                                                             |
| ---------------- | ---- | ------------------------------------------------------------------------------------------------ |
| `<plugin>`       | 是   | 两种形态：**已安装**插件的 id，未安装会列出当前可用的 id；或一个 **`.kgpg` 文件路径**（按扩展名识别），临时运行、不安装。若路径里的包 id 恰好也已安装，**以路径里的包为准**。 |
| `--id PLUGIN_ID` | 否   | 仅路径模式：指定本次运行用的插件 id（见下方「插件 id 怎么定」）。配已安装 id 使用会直接报错。 |
| `--var KEY=VALUE`| 否   | 覆盖单个 `kbConfig` 项，可重复。值按该 key 在 `kbConfig` 里声明的类型自动转换，所以 `--var page=3` 会变成数字 `3`；各类型的写法见下方「[按类型传 `--var`](#按类型传---var)」。未知 key 会直接报错并列出可用项。 |
| `--output-dir`   | 否   | 图片输出目录。优先级高于插件默认配置里保存的 `outputDir`。                                          |
| `--album-id`     | 否   | 目标画册 id。                                                                                     |
| `--max-downloads N` | 否 | 本任务最大并发下载数，必须为正整数；超过全局上限时仍按全局值生效。不传则跟随全局设置。              |
| `--print-config` | 否   | 只解析并打印最终配置，不真正建任务。                                                              |
| `--dry-run`      | 否   | 空跑：创建任务并完整执行插件逻辑，但不下载、不入库。                                              |
| `--freeze-template` | 否 | 把本次运行插件的 `description.ejs` 冻结进每张图片的 metadata，应用详情面板优先用它渲染。用 `--id` 测试 id 跑出的图片也能直接看模板效果；只影响本次任务，插件升级后冻结的模板也不更新。 |
| `--plain`        | 否   | 不渲染进度条，日志逐行直出。非 TTY（管道、CI）会自动进入此模式。                                    |

**配置解析**与主应用一致，三层叠加后打印成 JSON：

1. `kbConfig` 各项的 `default`
2. 用户在应用里保存的插件默认配置（`plugins-directory/default-configs/<id>.json` 的 `userConfig`；同一文件里的 `httpHeaders` / `outputDir` 也会被采用）
3. 本次命令行的 `--var`

隐藏字段不会出现在最终 JSON 中。可见的 `required: true` 字段若为 `null`，`--print-config` 与正式运行都会在创建任务前报错。

#### 按类型传 `--var`

`--var` 的值就是变量的[文本形式](/reference/plugin-schema/#文本形式)：一个 `--var` 传一个变量，`=` 左边是 `kbConfig` 的 `key`，第一个 `=` 之后的全部内容是值（值里可以再有 `=`）。

| type | 命令行写法 | 最终配置里的值 |
|---|---|---|
| `int` | `--var page=3` | `3` |
| `float` | `--var min_score=0.5` | `0.5` |
| `string` | `--var tag=miku`<br/>`--var 'tag=hatsune miku'` | `"miku"`<br/>`"hatsune miku"` |
| `boolean` | `--var include_hidden=true` | `true` |
| `date` | `--var ranking_date=2026-12-06` | `"2026-12-06"` |
| `options` | `--var quality=high`<br/>`--var quality=高清` | `"high"` |
| `list` | `--var tags=miku,rin,len` | `["miku", "rin", "len"]` |
| `checkbox` | `--var wallpaper_type=desktop` | `{ "desktop": true, "mobile": false }` |
| 路径类 | `--var path=/home/me/图片`<br/>`--var 'path=C:\Users\me\Pictures'` | 路径字符串（脚本收到的是只读虚拟路径） |
| 任意类型 | `--var tag=` | `null`（清空） |

- **清空**：`--var key=` 显式清空字段并提交 `null`，不会回落到用户默认或插件 `default`。`boolean` 不能清空，要写 `true` 或 `false`。`options` 只有在清单里声明了 `variable: ""` 时，空值才是那个选项。
- **`boolean`**：真写 `true` / `1` / `yes` / `y` / `on`，假写 `false` / `0` / `no` / `n` / `off`，不分大小写。只写 `--var include_hidden` 不算「打开」，见下面最后一条。
- **`options`**：写声明的 `variable`，也认任一语言的显示名；不是声明过的选项、或该选项当前被 `when` 隐藏时报错。
- **`list` / `checkbox`**：用英文逗号分隔，项的首尾空白会被去掉，项里不能含逗号。`checkbox` 只写要勾选的 `variable`（不认显示名），CLI 补齐成包含全部 `variable` 的 boolean 对象。
- **路径类**：必须是已存在的绝对路径，相对路径会被拒绝（app 模式下读这个路径的是主程序，不是你敲命令的那个目录）。
- **引号是给 shell 看的**：值里有空格、`&`、`*`、`?`、`#`、`!`、`$`、反斜杠这类字符时，把整个 `key=value` 用单引号包起来（PowerShell 同样用单引号，`cmd.exe` 用双引号）。引号由 shell 去掉，值本身不要再加引号：`--var 'tag="miku"'` 会把两个双引号也当成内容。
- **顺序与重复**：同一个 key 传多次时取最后一次。不带 `=` 的值按 `kbConfig` 的声明顺序依次赋给各变量；写脚本或文档时请始终带上 `key=`。

```bash
# 一次传多种类型，先用 --print-config 看转换结果
kabegame-cli plugin run my-plugin --print-config \
  --var page=3 \
  --var 'tag=hatsune miku' \
  --var include_hidden=false \
  --var tags=miku,rin \
  --var wallpaper_type=desktop,mobile
```

**插件 id 怎么定**：`--id` → 包内 `package.json` 的 `name` → `.kgpg` 文件名 stem，取第一个非空的。三者都要过 id 合法性校验（ASCII 字母/数字/`_`/`-`，≤ 64 字节），且不能撞内建插件 id；报错里会写明这个 id 是从哪儿来的。

- 包自己声明的 `name` 比文件名权威，所以把 `konachan.kgpg` 改名成 `konachan-mytest.kgpg` 照样按 `konachan` 跑（provider 的 namespace 是 `plugins.<id>`，以前这种改名会报 `provider namespace ... 不能逃逸`）。
- `--id` 用来让**同一个包跑成另一份互不干扰的数据**：插件数据目录、`default-configs/<id>.json` 的取用、入库的 `plugin_id`、provider namespace 全部跟着换（包内写死的 `plugins.<原 id>` 会自动改写到新 id 下）。
- 这条回落链对安装也生效：`plugin import` 落盘时文件名统一归一成 `<id>.kgpg`。

**后端能力**：app 模式支持 V8 与 WebView 插件；local 模式没有真实浏览器宿主，只支持 `kbBackend: "v8"`。路径模式只认打好的 `.kgpg` 包，不支持直接指向插件源码目录或裸 `.js`——先 `plugin pack`。

```bash
# 不安装，直接跑一个打好的包（配置仍按已存的 default-configs/<id>.json 叠加）
kabegame-cli plugin pack --plugin-dir ./plugins/kabegame-plugin-kemono --output /tmp/kemono.kgpg
kabegame-cli plugin run /tmp/kemono.kgpg --var page=1

# 换个 id 跑同一个包：数据目录 / 默认配置 / 入库 plugin_id 都隔离开，方便对照测试
# 加 --freeze-template 后，测试 id 的图片在应用详情里也能渲染描述模板
kabegame-cli plugin run /tmp/kemono.kgpg --id kemono-test --freeze-template

# 先安装，再按 id 运行
kabegame-cli plugin import ./packed/kemono.kgpg
kabegame-cli plugin run kemono \
  --var source=creator --var service=patreon --var creator_id=44096704 \
  --var creator_page_start=1 --var creator_page_end=1 \
  --max-downloads 2

# 只看最终配置，不跑
kabegame-cli plugin run kemono --print-config --var source=tag --var tag=nsfw
```

输出形态：进度条常驻最后一行，日志从它上方滚出（同 cargo / apt）。

```text
   LOG  [kemono]   ┌ 第 1 页开始：50 个帖子，178 张图
   LOG  [kemono]   → 帖子开始 「Pudgy Paige Deadlock Mod」(patreon:44096704:151426947)：3 张图
  WARN  附件下载失败：https://…（HTTP 404）
⠐ [00:00:06] [==========================> ]  95% kemono · ↓12 · ⊘11
```

进度条尾部计数：`↓` 已下载、`✗` 失败、`⊘` 去重跳过。`Ctrl-C` 会取消任务而不是硬退出，避免数据库里留下永远 `running` 的任务。

### plugin pack

把一个插件目录打包为 KGPG v3 格式的 `.kgpg`。此命令离线可用。

```bash
kabegame-cli plugin pack --plugin-dir <目录> --output <输出.kgpg>
```

| 参数           | 必填 | 说明                                                              |
| -------------- | ---- | ----------------------------------------------------------------- |
| `--plugin-dir` | 是   | 包含 v3 `package.json` 与 `main` 指向脚本的插件目录；目录名必须等于 `package.json.name`。 |
| `--output`     | 是   | 输出的 `.kgpg` 文件路径；文件名（去掉 `.kgpg`）必须等于插件 ID，即去掉 `kabegame-plugin-` 前缀后的 `name`。 |

打包时读取 `package.json.main` 与 `package.json.kbBackend`；缺少 v3 清单或必需脚本会直接报错。

:::caution
`plugin pack` 只打包已经构建好的目录，不执行 `scripts.build`；打包前请先自行构建（如 `npm run build`）。
:::

内部 ZIP 会收集 `package.json` 明确引用的脚本、文档、推荐配置、providers、metadata 迁移脚本与模板。`icon.png` 被单独编码进 KGPG 头部字段，失败时仅日志警告，不中断打包。

**输出可复现**：同一份源码目录打多少次，`.kgpg` 都是同一串字节。两个前提由 pack 自己保证——条目按 ZIP 内路径**字母序**写入（不随 `package.json` 字段 / `kbDoc` 语言键的书写顺序漂移），每个条目的 mtime 显式钉成 1980-01-01（不取磁盘 mtime，也不取当前时间）。所以 `.kgpg` 的 sha256 只由内容决定，可以直接拿来做缓存键或校验。

:::note
跨 CLI 版本不保证字节一致：换了 zip / deflate 实现的版本，压缩结果就可能变。另外 v8 插件的 `dist/main.js` 本身是否可复现取决于打包器（rspack），不在 `plugin pack` 的职责内。
:::

### plugin import

把本地 `.kgpg` 安装到 `plugins_directory`。CLI 先在本地解析包；校验通过后再由选中的 app/local 后端安装，因此 app 模式下插件列表会立即收到更新。

```bash
kabegame-cli plugin import <path.kgpg>
```

| 参数     | 必填 | 说明                                                        |
| -------- | ---- | ----------------------------------------------------------- |
| 位置参数 | 是   | `.kgpg` 文件路径。文件不存在或扩展名非 `.kgpg` 会立即报错。 |

安装前会验证：v3 `package.json` 可解析、`main` 指向的脚本非空、`kbConfig` 若存在则可解析。落盘文件名统一归一成 `<插件 id>.kgpg`（id 见 [plugin run 的「插件 id 怎么定」](#plugin-run)），所以源文件叫什么名字都不影响安装结果。成功时输出：

```text
导入成功：id=…; name=…; version=…; 目标目录=…
```

:::note
CLI 层没有版本 / 冲突检查，重复导入同一 ID 可能覆盖已有插件。

CLI 本地加载或安装插件时不调度 metadata 迁移；被跳过的迁移会在 Kabegame 应用下次启动刷新插件时按版本门控补跑。若 `plugin import` 经 app 后端执行，迁移仍由主程序正常调度。
:::

## data 子命令组

### data import-image

将单个本地图片或视频交给内建 `local-import` 任务，可选加入指定画册。命令会渲染任务进度和日志，完成后打印成功、去重、失败计数。

```bash
kabegame-cli data import-image <path> [--album /父画册/子画册]
```

| 参数      | 必填 | 说明                                      |
| --------- | ---- | ----------------------------------------- |
| `<path>`  | 是   | 本地图片或视频文件；不接受 URL 或文件夹。 |
| `--album` | 否   | 现有画册的树路径，开头的 `/` 可省略。    |

目标画册通过 `albums://by_sub_tree` 逐层解析；任一层不存在或同级重名时命令会报错，不会自动创建画册。

## task 子命令组

### task concurrency

实时修改主程序中运行中任务的最大下载并发。该命令必须通过 app IPC 执行，不支持
`--via local`，主程序未运行、协议不兼容或任务已结束时会直接报错。

```bash
kabegame-cli task concurrency <task-id> <正整数|global>
```

正整数设置显式任务上限；`global` 清除显式值并恢复跟随全局。调大后等待中的下载立即继续入队；
调小不会中断已在途下载，只会阻止新下载，直到在途数降到新上限以下。

## pathql 子命令组

`pathql query` 总在 CLI 进程内只读查询；`pathql generate` 仍在 CLI 进程内初始化 provider runtime。两者都不经 app/local `Backend`。

### pathql generate

生成 TypeScript PathQL 客户端。输出目录不存在时会自动创建；传 `--out -` 可将生成物写到标准输出。

```bash
kabegame-cli pathql generate --target typescript --out pathql-client.ts
```

| 参数       | 必填 | 说明                                      |
| ---------- | ---- | ----------------------------------------- |
| `--target` | 否   | 生成目标，当前仅支持 `typescript`（默认）。 |
| `--out`    | 是   | 输出文件路径；`-` 表示标准输出。          |

provider DSL 在编译期内嵌进 CLI，生成物只反映这个 CLI 自带的 DSL，升级 CLI 后需重新生成。

### pathql query

直接查询 PathQL。默认拉取数据行，也可切换为列举子项或查询节点自身 entry。该命令忽略全局 `--via`，不会连接主程序；它以 `PRAGMA query_only = ON` 打开现有数据库，不建表、不迁移、不写库，并加载已安装插件以注册 extend provider。数据库不存在或 schema 版本低于当前 CLI 所需版本时会报错退出；数据库版本高于 CLI 时允许查询。

```bash
kabegame-cli pathql query <path> [--list [--with-count] | --entry | --fetch]
```

| 参数           | 必填 | 说明                               |
| ---------------- | ---- | ---------------------------------- |
| `<path>`         | 是   | PathQL 查询路径。                  |
| `--list`         | 否   | 列举子项。                         |
| `--with-count`   | 否   | 为子项附带 total，仅与 `--list` 同用。 |
| `--entry`        | 否   | 查询节点自身 entry。              |
| `--fetch`        | 否   | 拉取数据行；未指定模式时也是此行为。 |

## SQL 调试

设置 `KABEGAME_SQL_DEBUG=1` 后，应用和 CLI 会把每条实际执行的 SQLite 语句及耗时写到 stderr。语句开始行包含 SQLite 已代入绑定参数的完整 SQL，可直接复制到 `sqlite3`；结束行包含毫秒耗时和单行 SQL 前缀。CLI 的 JSON 结果仍只写 stdout，因此可以分别重定向：

```bash
KABEGAME_SQL_DEBUG=1 kabegame-cli pathql query \
  'images://gallery/plugin/konachan/extend/rating/Safe/_kb_x100x/1' \
  >result.json 2>sql.log
```

变量未设置，或值为 `""`、`0`、`false`（不区分大小写）时不注册 trace 回调，没有逐条 SQL 调试开销。

## 退出码

CLI 使用三种退出码：

| 码  | 含义                                                                                                                                |
| --- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0` | 成功。子命令完成并输出结果或成功信息。                                                                                  |
| `1` | 子命令执行失败。包括 IPC 校验失败、插件名非法、文件缺失、画册路径无法解析、插件配置错误或 local 模式运行 WebView 插件等。 |
| `2` | 参数错误，例如缺少必填参数、未知子命令或没有给子命令。命令行模式一开始就解析参数，出错时在 stderr 打印用法后退出，不连接主程序，也不执行子命令。`--help` / `--version` 正常输出，退出码为 `0`。 |

## 平台差异

| 能力                             | Windows     | macOS | Linux    | Android |
| -------------------------------- | ----------- | ----- | -------- | ------- |
| 随应用安装 `kabegame-cli`        | 是          | 是    | 是       | 不适用  |
| `plugin new` / `pack` / `import` | 是          | 是    | 是       | 不适用  |
| `plugin run`                     | 是          | 是    | 是       | 不适用  |
| `task concurrency`               | 是          | 是    | 是       | 不适用  |
| `data import-image`              | 是          | 是    | 是       | 不适用  |
| `pathql generate`                  | 是          | 是    | 是       | 不适用  |
| `pathql query`（本进程只读）       | 是          | 是    | 是       | 不适用  |

## 常见问题

- **`--album` 无法解析画册** → 某层名称不存在或同级存在重名 → 在 GUI 中确认完整画册路径后重试。
- **`plugin new` 拒绝名称** → 名称非 kebab-case → 使用 `my-plugin` 这类全小写、短横线分隔、首字符为字母的名称。
- **`pathql query` 提示 schema 版本过旧** → CLI 不会代替应用迁移数据库 → 先用同版本或更新版本的 Kabegame 启动一次，再重试查询。

## 延伸阅读

- [插件管理](/guide/plugins-usage/)
