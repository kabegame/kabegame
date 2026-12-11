#!/usr/bin/env -S deno run -A
/**
 * Unified entry for Kabegame workspace:
 * - 1 个前端应用（kabegame）跑在 1420
 * - Rust 主程序 kabegame（命令行是它的 `--cli` 模式），共用 kabegame-core
 *
 * 用法：
 * - deno task dev -c kabegame
 * - deno task b
 * - deno task cli <子命令…>            （编出 debug 主程序，以命令行模式运行）
 *
 * 说明：
 * - deno task dev -c kabegame 时由构建链打包爬虫插件到 .kabegame/debug/data/plugins-directory，不写入 app resources
 * - kabegame 的前端由各自 tauri.conf.json 的 beforeDev/BuildCommand 触发
 */

// 必须排在其它 import 之前：它按命令选定 CARGO_TARGET_DIR，而 paths.ts 在模块加载时
// 就把 TARGET_DIR 冻结下来了（ESM 按 import 出现的顺序求值）。
import "./target-dir.ts";
import { Command } from "commander";
import { BuildSystem } from "./build-system.ts";
import { Component } from "./plugins/component-plugin.ts";
import { Mode } from "./plugins/mode-plugin.ts";

const buildSystem = new BuildSystem();

interface BuildOptions {
  component?: string;
  mode?: string;
  data?: string;
  verbose?: boolean;
  trace?: boolean;
  skip?: string;
  args?: string[];
  release?: boolean;
}

/**
 * 构建命令的固定执行流程
 */
async function build(options: BuildOptions): Promise<void> {
  await buildSystem.build(options);
}

/**
 * dev 命令的固定执行流程
 */
async function dev(options: BuildOptions): Promise<void> {
  await buildSystem.dev(options);
}

/**
 * start 命令的固定执行流程
 */
async function start(options: BuildOptions): Promise<void> {
  await buildSystem.start(options);
}

async function check(options: BuildOptions): Promise<void> {
  await buildSystem.check(options);
}

async function test(options: BuildOptions): Promise<void> {
  await buildSystem.test(options);
}

// 创建 Commander 程序
const program = new Command();

program.name("run.js").description("统一开发/构建入口").version("1.0.0");

// dev 命令
program
  .command("dev")
  .description("启动开发模式")
  .requiredOption(
    "-c, --component <component>",
    "要启动的组件：kabegame",
    Component.MAIN,
  )
  .option(
    "--mode <mode>",
    "构建模式：standard | android",
    Mode.STANDARD,
  )
  .option("--data <data>", "数据目录模式：dev | prod（默认 dev）")
  .option("--trace", "启用 Rust backtrace（设置 RUST_BACKTRACE=full）", true)
  .argument("[args...]", "剩余参数（放在 -- 之后）")
  .action(async (args: string[], options: BuildOptions) => {
    options.args = args || [];
    await dev(options);
  });

// start 命令
program
  .command("start")
  .description("启动")
  .option(
    "-c, --component <component>",
    "要启动的组件：kabegame",
    Component.MAIN,
  )
  .option(
    "--mode <mode>",
    "构建模式：standard | android",
    Mode.STANDARD,
  )
  .option("--data <data>", "数据目录模式：dev | prod（默认：带 --release 为 prod，否则 dev）")
  .option("--trace", "启用 Rust backtrace（设置 RUST_BACKTRACE=full）", false)
  .argument("[args...]", "剩余参数（放在 -- 之后）")
  .action(async (args: string[], options: BuildOptions) => {
    options.args = args || [];
    await start(options);
  });

// build 命令
program
  .command("build")
  .description("构建生产版本")
  .option(
    "-c, --component <component>",
    "要构建的组件：kabegame",
    Component.MAIN,
  )
  .option(
    "--skip <skip>",
    "跳过流程：vue | cargo（只能一个值）。kabegame：--skip vue 不跑前端构建；--skip cargo 不跑 tauri/cargo（流水线可只验前端）",
    "",
  )
  .option(
    "--mode <mode>",
    "构建模式：standard | android",
    Mode.STANDARD,
  )
  .option("--data <data>", "数据目录模式：dev | prod（默认：带 --release 为 prod，否则 dev）")
  .option(
    "--release",
    "构建完成后复制安装包到 release/ 目录，只有构建 kabegame 获取全量的情况下才可用",
    false,
  )
  .argument("[args...]", "剩余参数（放在 -- 之后）")
  .action(async (args: string[], options: BuildOptions) => {
    options.args = args || [];
    await build(options);
  });

program
  .command("check")
  .description("检查类型与 Rust Cargo")
  .requiredOption(
    "-c, --component <component>",
    "要检查的组件：kabegame",
    Component.MAIN,
  )
  .option("--skip <skip>", "跳过检查项：vue/cargo（只能一个值）", "")
  .option(
    "--mode <mode>",
    "构建模式：standard | android",
    Mode.STANDARD,
  )
  .option("--data <data>", "数据目录模式：dev | prod（默认：带 --release 为 prod，否则 dev）")
  .action(async (options: BuildOptions) => {
    await check(options);
  });

// test 命令：跑后端 cargo test 与前端 vitest，不触发 build 生命周期
program
  .command("test")
  .description(
    "运行测试：后端 cargo test（自动准备 Kabegame/FFmpeg 环境变量）与前端 vitest",
  )
  .requiredOption(
    "-c, --component <component>",
    "要测试的组件：kabegame | kabegame-core" +
      "（kabegame 同时覆盖 Rust crate 与前端 vitest；kabegame-core 为纯 Rust crate）",
    Component.CORE,
  )
  .option(
    "--skip <skip>",
    "跳过某一侧：vue | cargo（只能一个值）。--skip vue 只跑 cargo test；" +
      "--skip cargo 只跑前端 vitest",
    "",
  )
  .option(
    "--mode <mode>",
    "构建模式：standard",
    Mode.STANDARD,
  )
  .option("--data <data>", "数据目录模式：dev | prod（默认：带 --release 为 prod，否则 dev）")
  .argument(
    "[args...]",
    "剩余参数（放在 -- 之后），原样追加给 cargo test：可以是测试名过滤、" +
      "--test <target>，或再带一个 -- 透传给测试二进制（如 -- --nocapture）",
  )
  .action(async (args: string[], options: BuildOptions) => {
    options.args = args || [];
    await test(options);
  });

// cli 命令：只为了在 --help 里列出来，实际在下面分流，不经 commander
program
  .command("cli")
  .description("编出 debug 主程序并以命令行模式运行，参数原样交给它")
  .argument("[args...]", "命令行的子命令与参数，如 plugin run x.kgpg");

if (process.argv[2] === "cli") {
  // 在 commander 解析之前分流：经过它的话 `--help`、`--via`、`--` 都会被截走。
  await buildSystem.cli(process.argv.slice(3));
} else {
  // 解析命令行参数
  program.parse();
}
