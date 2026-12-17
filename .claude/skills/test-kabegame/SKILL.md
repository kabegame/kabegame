---
name: test-kabegame
description: 跑 Kabegame 后端 Rust 测试（cargo test，经 deno task test 自动注入 FFmpeg/CEF 环境）并汇总结果。想 test / 跑测试 / 验证某个 crate 的单测或集成测试（kabegame | kabegame-core；命令行的测试在 kabegame 里）时使用。前端没有测试；不要手敲裸 cargo test。
---

# test-kabegame

Kabegame 后端测试的统一入口。`deno task test` 会先注入 `FFMPEG_PKG_CONFIG_PATH`、
`BINDGEN_EXTRA_CLANG_ARGS`、`CEF_PATH`（仅 `-c kabegame`）等环境变量再跑
`cargo test -p <crate>`。**直接手敲 `cargo test` 会因缺这些环境变量而编译失败**
（rsmpeg/bindgen 找不到 FFmpeg 头文件）。前端没有测试，本 skill 只管 Rust。

驱动是 `.claude/skills/test-kabegame/driver.sh`：选 crate、把剩余参数
**自动加上 `--`** 传给 cargo test（不用自己写 `--`）、日志落盘、
从几百行 warning 里摘出 passed/failed 汇总。

下面所有路径都相对仓库根 `/Volumes/KIOXIA/kabegame`（脚本自己会 cd 过去，从任意
子目录调用都行）。

## 前置

`deno`（2.9.x）在 PATH 里即可；其余由 `deno task test` 自行准备。
新 checkout 首次需要 `deno install && deno task prepare`。

## 用法（agent 路径）

```bash
# kabegame-core 的 lib 单测，按名过滤（最常用；第一参数是 crate，可省略默认 kabegame-core）
.claude/skills/test-kabegame/driver.sh kabegame-core --lib kgpg

# kabegame-core 的集成测试 target（tests/ 下有 dsl_e2e、run_config_commands 与默认忽略的手动探针 zz_scratch_albums）
.claude/skills/test-kabegame/driver.sh kabegame-core --test dsl_e2e

# 命令行的测试（命令行并入了主程序，测试在主 crate 的 cli:: 模块下，共 27 个）
.claude/skills/test-kabegame/driver.sh kabegame --lib cli::

# 主 app crate（链 CEF，编译最重）：按名过滤
.claude/skills/test-kabegame/driver.sh kabegame rotator

# 需要看 println 输出时，再带一个 -- 透传给测试二进制
.claude/skills/test-kabegame/driver.sh kabegame-core --lib kgpg -- --nocapture
```

第一个参数若是 `kabegame | kabegame-core` 则选中该 crate，否则默认
`kabegame-core`（`kabegame-cli` crate 已删除，传它会报错并提示改用 `kabegame --lib cli::`）；其余参数原样交给 cargo test（测试名过滤、`--lib`、`--test <target>`
都行），driver 负责补 `--`。

**输出**：末尾固定一段汇总，只需要看它——

```
======== test 汇总 ========
crate     : kabegame-core
耗时      : 198s
退出码    : 0
编译 error: 0 个
测试      : 2 passed / 0 failed / 0 ignored
结果      : 通过 ✅
===========================
```

失败时汇总下面附失败测试名/编译错误行（带日志行号），完整上下文在
`.kabegame/debug/test/test-<时间戳>.log`（该目录已 gitignore）。实测失败长这样：

```
退出码    : 101
编译 error: 1 个

-------- 失败摘要 --------
17:error: no test target named `nonexistent` in `kabegame-core` package
```

## 用法（人工路径）

等价的裸命令，没有汇总、没有日志（注意这里要自己写 `--`）：

```bash
deno task test -c kabegame-core -- --lib kgpg
deno task test -c kabegame --skip vue -- --lib cli::
```

## Gotchas

- **全量套件没有既有失败**：2026-11-28 在 Linux 上当时的三个 crate 加 `--no-fail-fast`
  都是 0 失败（core 760、cli 27、app 307；cli 的 27 个现在在 app 的 `cli::` 下），看到失败就是真问题，别当既有失败放过。
  验证自己的改动按名过滤更快；改到进程级单例的初始化（`Storage`、`Settings`、
  `AppPaths` 等，同一个测试进程里多个模块会并发初始化）时跑一遍全量。
  全量要带 `--no-fail-fast`，否则 lib 失败后不跑集成测试与 doc-test。
  core 的 lib 约 80 s，大头是 `local_folder` 用例在模块锁上串行（日志里的
  「运行超过 60 秒」是在排队，不是卡死）。macOS / Windows 上未核对
  （10 月底 macOS 上记过 3 个 `wpe` 的 Windows 路径用例失败）。
- **首次编译很慢**：test profile 的产物和 dev 不完全共享，实测冷缓存下
  `kabegame-core --lib` 约 3 分钟；`kabegame` 要编 deno_core/V8 并链 CEF，更久。
  增量情况下秒级到几十秒。别当卡死。
- **同一时间只跑一个 driver**：两个 crate 共用 `target-dev/`（dev / check 也用它，
  见 `scripts/target-dir.ts`），并行的第二个 cargo 会
  `Blocking waiting for file lock on build directory` 干等（实测白等了 100s+ 才轮到）。
  串行跑。
- **`-c kabegame` 会做 CEF 检查**：注入 `CEF_PATH`（dev/check/test/build 共用 cef-build），
  机器上没有导出的 CEF runtime 会直接报 `CEF runtime not found`。core 不链
  CEF，无此要求；命令行的测试在 `kabegame` 里，同样要 CEF。
- **Windows 上 app 在跑的时候 `-c kabegame` 会炸**：cef-dll-sys build script 往
  `target-dev/` 复制 CEF 运行时，文件被占用（os error 32）。Linux 上它先删再拷，
  跑着的 dev 拿的是旧 inode，不受影响（2026-11-28 dev 在跑时全量通过），driver 的
  pgrep 告警可以忽略；macOS 未核对。driver 只告警、不杀进程。
- **退出码不是 1**：cargo 编译失败/测试失败都退 `101`。判断成败用 `!= 0`。
- 过滤名匹配不到任何测试**不算失败**（`0 passed / 0 failed`、退出码 0）——看到
  全 0 先怀疑过滤词拼错，再下结论"测试通过"。
- 旧的 `deno task test:media`（`--test probe_media`）已删除：该集成测试 target
  已不存在于 `kabegame-core/tests/`。

## Troubleshooting

| 症状 | 处理 |
|---|---|
| `error: no test target named ...` | `--test <name>` 的 target 不存在；`kabegame-core/tests/` 下现有 `dsl_e2e`、`run_config_commands`、`zz_scratch_albums` |
| bindgen/rsmpeg 报找不到 FFmpeg 头文件 | 手敲了裸 `cargo test`；走本 driver 或 `deno task test` |
| `CEF runtime not found in: .../cef-build` | `-c kabegame` 需要本机 CEF runtime（`deno task build:chromium`），或者改测 kabegame-core |
| `不存在的组件名称 ...` | crate 名拼错；只接受 kabegame / kabegame-core（`kabegame-cli` 已删除，driver 会先拦下并提示） |
| `failed to auto-clean cache data ... os error 13` | cargo 缓存权限噪音，忽略 |
