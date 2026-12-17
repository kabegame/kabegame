/**
 * 基于 Tapable 的构建系统
 *
 * 使用钩子系统组织构建流程，支持插件化扩展
 */

import { AsyncSeriesHook, SyncHook } from "tapable";
import { spawn, spawnSync } from "child_process";
import chalk from "chalk";
import os from "os";
import path from "path";
import { existsSync } from "fs";
import { fileURLToPath } from "url";
import { Component, ComponentPlugin } from "./plugins/component-plugin.ts";
import { Mode, ModePlugin } from "./plugins/mode-plugin.ts";
import { TracePlugin } from "./plugins/trace-plugin.ts";
import { Cmd, CmdPlugin } from "./plugins/cmd-plugin.ts";
import { OSPlugin } from "./plugins/os-plugin.ts";
import { SyncWaterfallHook } from "tapable";
import { run, ARTIFACT_DIR, platformExeExt } from "./utils.ts";
import { BasePlugin } from "./plugins/base-plugin.ts";
import { Skip, SkipPlugin } from "./plugins/skip-plugin.ts";
import { ReleasePlugin } from "./plugins/release-plugin.ts";
import { DataPlugin } from "./plugins/data-plugin.ts";
import { TauriCliPlugin } from "./plugins/tauri-cli-plugin.ts";
import { WpeSceneHostPlugin } from "./plugins/wpe-scene-host-plugin.ts";
import { PlasmaWallpaperPlugin } from "./plugins/plasma-wallpaper-plugin.ts";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const root = path.resolve(__dirname, "..");

// 路径常量
export const RESOURCES_PLUGINS_DIR = path.join(
  root,
  "src-tauri",
  "kabegame",
  "resources",
  "plugins",
);
export const RESOURCES_BIN_DIR = path.join(
  root,
  "src-tauri",
  "kabegame",
  "resources",
  "bin",
);
export const SRC_TAURI_DIR = path.join(root, "src-tauri");
export const SRC_FE_DIR = path.join(root, "apps");
export const SRC_PKG_DIR = path.join(root, "packages");
export const TAURI_KABEGAME_DIR = path.join(SRC_TAURI_DIR, "kabegame");

interface BuildOptions {
  component?: string;
  mode?: string;
  data?: string;
  verbose?: boolean;
  trace?: boolean;
  skip?: string;
  release?: boolean;
  args?: string[];
}

interface BuildContext {
  cmd: Cmd;
  component?: Component;
  mode?: Mode;
  data?: string;
  skip?: Skip;
}

interface BuildHooks {
  parseParams: SyncHook<[]>;
  prepareEnv: SyncHook<[]>;
  beforeBuild: SyncHook<[string?]>;
  prepareCompileArgs: SyncWaterfallHook<
    [string?],
    { comp: Component; features: string[]; args?: string[] }
  >;
  afterBuild: AsyncSeriesHook<[string]>;
  beforeRun: SyncHook<[string?]>;
  afterRun: SyncHook<[string?]>;
}

/**
 * 构建系统核心类
 */
export class BuildSystem {
  public readonly options: Readonly<BuildOptions>;
  public readonly hooks: BuildHooks;
  public readonly context: BuildContext;

  constructor() {
    this.options = Object.freeze({});
    // 生命周期钩子
    this.hooks = {
      // 解析参数阶段
      parseParams: new SyncHook(),

      // 准备环境变量阶段
      prepareEnv: new SyncHook(),

      // 预处理阶段（主要是打包rhai插件）
      beforeBuild: new SyncHook(["comp"]),

      // 准备编译参数阶段（features 和 cfg 参数）
      prepareCompileArgs: new SyncWaterfallHook(["comp"]),

      // 构建后阶段
      afterBuild: new AsyncSeriesHook(["comp"]),

      // 可执行文件已生成、运行进程启动前
      beforeRun: new SyncHook(["comp"]),

      // 运行进程退出后
      afterRun: new SyncHook(["comp"]),
    };

    this.context = {
      //@ts-ignore
      cmd: null, // "build" / "dev" / "start" / "check" / "test" / "cli"
    };
  }

  /**
   * 注册插件
   */
  use<T extends BasePlugin>(plugin: T): void {
    if (!plugin || typeof plugin.apply !== "function") {
      throw new Error(`插件必须实现 apply 方法`);
    }
    plugin.apply(this);
  }

  getFeatureList(obj: any): string[] {
    return obj.features.keys().filter((f: string) => obj.features.get(f));
  }

  private buildCargoArgs(
    baseArgs: string[],
    features: string[],
    additionalArgs?: string[],
  ): string[] {
    const args = [...baseArgs];
    if (features.length > 0) {
      args.push("--features", features.join(","));
    }
    if (additionalArgs && additionalArgs.length > 0) {
      args.push(...additionalArgs);
    }
    return args;
  }

  private buildTauriArgs(
    baseArgs: string[],
    features: string[],
    runnerArgs?: string[],
    additionalTauriArgs?: string[],
  ): string[] {
    const args = [...baseArgs];
    if (features.length > 0) {
      args.push("--features", features.join(","));
    }
    if (additionalTauriArgs && additionalTauriArgs.length > 0) {
      args.push(...additionalTauriArgs);
    }
    if (runnerArgs && runnerArgs.length > 0) {
      args.push("--", ...runnerArgs);
    }
    return args;
  }

  commonUse(cmd: string): void {
    this.use(new CmdPlugin(cmd));
    this.use(new OSPlugin());
    // --component
    this.use(new ComponentPlugin());

    // --mode (standard | android)
    this.use(new ModePlugin());

    // --release
    this.use(new ReleasePlugin());

    // --trace
    this.use(new TracePlugin());

    // --skip
    this.use(new SkipPlugin());

    // --data (dev | prod)
    this.use(new DataPlugin());

    // fork 的 cargo-tauri(third/tauri/crates/tauri-cli):PATH 前置 + dev/build 前确保构建
    this.use(new TauriCliPlugin());

    // 场景宿主 apps/wpe-scene：桌面 dev / build 不带 --skip vue 时构建进应用的 resources/wpe-scene
    // （宿主的 vite build 先确保 wpesl2wgsl / wpefont 两个 wasm 是最新的，见 apps/wpe-scene/wasmDeps.ts）
    this.use(new WpeSceneHostPlugin());

    // Linux 插件模式的 Plasma 壁纸插件：dev / build 把 build:plasma-plugin 的产物拷进 resources/plasma-wallpaper，缺了只告警
    this.use(new PlasmaWallpaperPlugin());
  }

  commonBefore(): void {
    this.hooks.parseParams.call();
    this.hooks.prepareEnv.call();
  }

  /**
   * dev 命令
   */
  async dev(options: BuildOptions): Promise<void> {
    //@ts-ignore
    this.options = Object.freeze(options);

    this.commonUse(Cmd.DEV);
    this.commonBefore();
    this.hooks.beforeBuild.call();
    const { features, args: compileArgs } = this.hooks.prepareCompileArgs.call();
    const cwd = this.context.component!.appDir;
    if (this.context.mode!.isAndroid) {
      const args = this.buildTauriArgs(
        ["android", "dev"],
        features,
        this.options.args,
        compileArgs,
      );
      run("tauri", args, { cwd, bin: "cargo" });
    } else if (this.context.mode!.isWeb) {
      // 同时启动 Vite dev server (1420) 和 web Rust 二进制 (7490)
      // Vite 后台运行，cargo 前台运行；cargo 退出时杀掉 Vite
      const feDir = this.context.component!.appFeDir;
      console.log(chalk.cyan("[web dev] Starting Vite dev server on 1420..."));
      const viteProc = spawn("deno", ["task", "dev"], {
        cwd: feDir,
        stdio: "inherit",
        env: process.env,
        shell: OSPlugin.isWindows,
      });
      const killVite = () => {
        if (!viteProc.killed) {
          try { viteProc.kill("SIGTERM"); } catch {}
        }
      };
      process.on("exit", killVite);
      process.on("SIGINT", killVite);
      process.on("SIGTERM", killVite);

      console.log(chalk.cyan("[web dev] Starting Rust web binary on 7490..."));
      const mergedArgs = [...(compileArgs || []), ...(this.options.args || [])];
      const args = this.buildCargoArgs(
        ["run", "-p", "kabegame"],
        features,
        mergedArgs.length > 0 ? mergedArgs : undefined,
      );
      run("cargo", args, { cwd: SRC_TAURI_DIR });
      killVite();
    } else {
      const args = this.buildTauriArgs(
        ["dev"],
        features,
        this.options.args,
        compileArgs,
      );
      run("tauri", args, { cwd, bin: "cargo" });
    }
  }

  async start(options: BuildOptions): Promise<void> {
    // @ts-ignore
    this.options = Object.freeze(options);

    this.commonUse(Cmd.START);
    this.commonBefore();

    const component = this.context.component!;
    const { features, args: compileArgs } = this.hooks.prepareCompileArgs.call();
    // 先构建前端资源
    if (this.context.component?.isMain) {
      run("build", [], {
        bin: "deno-task",
        cwd: this.context.component!.appFeDir,
      });
    }
    const buildArgs = this.buildCargoArgs(
      [
        "build",
        "-p",
        component.cargoComp,
        ...(component.isMain ? ["--bin", "kabegame"] : []),
      ],
      features,
      compileArgs,
    );
    run("cargo", buildArgs, { cwd: SRC_TAURI_DIR });
    this.hooks.beforeRun.call(component.comp);
    try {
      if (OSPlugin.isMacOS && component.isMain) {
        const exe = path.join(
          ARTIFACT_DIR,
          this.options.release ? "release" : "debug",
          "kabegame",
        );
        run(exe, this.options.args || [], { cwd: root });
      } else {
        const runArgs = this.buildCargoArgs(
          [
            "run",
            "-p",
            component.cargoComp,
            ...(component.isMain ? ["--bin", "kabegame"] : []),
          ],
          features,
          compileArgs,
        );
        if (this.options.args?.length) runArgs.push("--", ...this.options.args);
        run("cargo", runArgs, { cwd: SRC_TAURI_DIR });
      }
    } finally {
      this.hooks.afterRun.call(component.comp);
    }
  }

  async build(options: BuildOptions): Promise<void> {
    //@ts-ignore
    this.options = Object.freeze(options);

    this.commonUse(Cmd.BUILD);
    this.commonBefore();
    if (this.context.component!.isMain) {
      this.hooks.beforeBuild.call(Component.MAIN);
      const { features, args: compileArgs } = this.hooks.prepareCompileArgs.call(Component.MAIN);
      const cwd = Component.appDir(Component.MAIN);
      if (!this.context.skip?.isVue) {
        run("build", [], {
          bin: "deno-task",
          cwd: this.context.component!.appFeDir,
        });
      }
      if (!this.context.skip?.isCargo) {
        if (this.context.mode!.isAndroid) {
          const args = this.buildTauriArgs(
            ["android", "build"],
            features,
            compileArgs,
            this.options.args,
          );
          run("tauri", args, { cwd, bin: "cargo" });
        } else if (this.context.mode!.isWeb) {
          // web 前端产物是独立目录（dist-kabegame-web/），与桌面/Android 的
          // dist-kabegame/ 分开，两种构建可任意交错而不会互相覆盖。
          const distMain = path.join(root, "dist-kabegame-web");
          if (!existsSync(distMain)) {
            throw new Error(
              `[web build] dist-kabegame-web/ not found at ${distMain}.\n` +
              `Run Vue build first: deno task b -c kabegame --mode web --skip cargo`,
            );
          }
          const mergedArgs = [...(compileArgs || []), ...(this.options.args || [])];
          const args = this.buildCargoArgs(
            ["build", "-p", "kabegame"],
            features,
            mergedArgs.length > 0 ? mergedArgs : undefined,
          );
          run("cargo", args, { cwd: SRC_TAURI_DIR });
        } else {
          const args = this.buildTauriArgs(
            ["build"],
            features,
            compileArgs,
            this.options.args,
          );
          run("tauri", args, { cwd, bin: "cargo" });
        }
      }
      await this.hooks.afterBuild.promise(Component.MAIN);
    }
  }

  async check(options: BuildOptions): Promise<void> {
    //@ts-ignore
    this.options = Object.freeze(options);

    this.commonUse(Cmd.CHECK);
    this.commonBefore();

    if (!this.context.skip?.isVue) {
      run("vue-tsc", [], {
        bin: "deno-task",
        cwd: this.context.component!.appFeDir,
      });
    }

    if (!this.context.skip?.isCargo) {
      const { features, args: compileArgs } = this.hooks.prepareCompileArgs.call(
        this.context.component!.comp,
      );

      if (this.context.mode!.isAndroid) {
        // android check 走 fork 的 `cargo tauri android check`：复用 tauri/cargo-mobile2
        // 的 NDK 交叉工具链（linker + TARGET_CC/CXX/AR，与 `tauri android build` 完全一致，
        // 无需在 ModePlugin 手写 linker/CC）。FFMPEG / rusty_v8 / bindgen /
        // PKG_CONFIG_ALLOW_CROSS 等 kabegame 特有 env 仍由 ModePlugin.prepareEnv 注入并透传。
        // 见 cocs/tauri/TAURI_CLI_FORK.md。check.rs 不产 APK/AAB、不跑前端。
        // beforeBuild：渲染 tauri.conf.json（ComponentPlugin）+ 确保 fork 已构建（TauriCliPlugin）；
        // os-plugin/mode-plugin 的 beforeBuild 对 check 均为 no-op。
        this.hooks.beforeBuild.call();
        const cwd = this.context.component!.appDir;
        const runnerArgs = [...(compileArgs || []), ...(this.options.args || [])];
        const args = this.buildTauriArgs(
          ["android", "check"],
          features,
          runnerArgs.length > 0 ? runnerArgs : undefined,
        );
        run("tauri", args, { cwd, bin: "cargo" });
        return;
      }

      const mergedArgs = [...(compileArgs || []), ...(this.options.args || [])];
      const checkArgs = this.buildCargoArgs(
        ["check", "-p", this.context.component!.cargoComp],
        features,
        mergedArgs.length > 0 ? mergedArgs : undefined,
      );
      run("cargo", checkArgs);
    }
  }

  /**
   * test 命令：跑后端 cargo test 与前端 vitest。
   * 只经过 parseParams/prepareEnv（FFmpeg/CEF 等编译环境）+ prepareCompileArgs，
   * 不触发 beforeBuild/afterBuild 构建生命周期（插件打包、CEF helper 预构建等）。
   *
   * 与 check 命令一致，用 `--skip vue` / `--skip cargo` 各自关掉一侧。前端测试只对
   * 有前端包的组件存在（见 `Component.feTestDirs`，kabegame 依次跑应用与场景宿主两个目录，
   * 任一失败即中止），其余组件该步自动跳过。
   */
  async test(options: BuildOptions): Promise<void> {
    //@ts-ignore
    this.options = Object.freeze(options);

    this.commonUse(Cmd.TEST);
    this.commonBefore();

    const component = this.context.component!;
    // `--` 之后的剩余参数只给 cargo test：实际用法里它们是 cargo 专有的
    // （--lib / --test <target> / 再套一层 `--` 传给测试二进制），交给 vitest
    // 只会让它报未知选项。前端用例总共百来毫秒，不需要过滤；真要单挑某个文件，
    // 在 packages/<pkg> 下直接跑 `deno task test:watch`。
    const extraArgs = this.options.args || [];

    if (!this.context.skip?.isVue) {
      for (const feTestDir of component.feTestDirs) {
        // 场景宿主只属于桌面 standard 模式（它的 vitest 开跑前会同步两个 wasm，见 apps/wpe-scene/wasmDeps.ts）
        if (feTestDir === Component.WPE_SCENE_DIR && !this.context.mode?.isStandard) continue;
        run("test", [], { bin: "deno-task", cwd: feTestDir });
      }
    }

    if (!this.context.skip?.isCargo) {
      const { features, args: compileArgs } = this.hooks.prepareCompileArgs
        .call(component.comp);

      const mergedArgs = [...(compileArgs || []), ...extraArgs];
      const args = this.buildCargoArgs(
        ["test", "-p", component.cargoComp],
        features,
        mergedArgs.length > 0 ? mergedArgs : undefined,
      );
      run("cargo", args);
    }
  }

  /**
   * cli 命令：编出和 dev 同一份 debug 主程序与它旁边的 `kabegame-cli`，再运行 `kabegame-cli`，`args` 原样交给它。
   * 走一遍薄封装（等同于 `kabegame --cli`），封装坏了马上知道。
   * 只准备环境变量，不打包插件、不编 CEF helper、不构建前端。
   *
   * 编译与运行分两步而不用 `cargo run`：cargo 要在仓库里跑，命令要在用户所在的目录里跑；
   * Ctrl+C 与退出码也因此直达主程序。
   */
  async cli(args: string[]): Promise<void> {
    // 标准输出只留给命令本身（`deno task cli pathql query … | jq`），构建系统的日志都走标准错误。
    console.log = console.error;

    //@ts-ignore
    this.options = Object.freeze({ component: Component.MAIN });

    this.commonUse(Cmd.CLI);
    this.commonBefore();

    const { features, args: compileArgs } = this.hooks.prepareCompileArgs.call();
    const buildArgs = this.buildCargoArgs(
      ["build", "-p", Component.MAIN, "--bin", "kabegame", "--bin", "kabegame-cli", "--quiet"],
      features,
      compileArgs,
    );
    console.log(chalk.cyan(`[cli] cargo ${buildArgs.join(" ")}`));
    // 没有要重编的，cargo 也会把工作区里的编译警告全部重放一遍，所以先接住，编译失败才显示。
    const build = spawnSync("cargo", buildArgs, {
      cwd: SRC_TAURI_DIR,
      stdio: ["inherit", "inherit", "pipe"],
      maxBuffer: Infinity,
      env: process.env,
    });
    if (build.error) throw build.error;
    if (build.status !== 0) {
      process.stderr.write(build.stderr);
      process.exit(build.status ?? 1);
    }

    // Ctrl+C 由主程序处理（取消任务、等它收尾）：终端会把信号发给前台的每个进程，这里忽略掉，
    // 等主程序退出后再退，否则提示符会提前回来。
    process.on("SIGINT", () => {});
    const child = spawn(
      path.join(ARTIFACT_DIR, "debug", `kabegame-cli${platformExeExt()}`),
      args,
      {
        // `deno task` 把工作目录换成仓库根，用户所在的目录记在 INIT_CWD 里。
        cwd: process.env.INIT_CWD || process.cwd(),
        stdio: "inherit",
        env: process.env,
      },
    );
    const code = await new Promise<number>((resolve, reject) => {
      child.once("error", reject);
      child.once("exit", (code, signal) =>
        resolve(code ?? 128 + (signal ? os.constants.signals[signal] : 0)));
    });
    process.exit(code);
  }
}
