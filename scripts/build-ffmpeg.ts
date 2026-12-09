/**
 * 从源码编译 x264 + FFmpeg，生成“视频缩放 + 兼容视频压缩 + 维度/兼容性探测”所需的
 * libav* 库。它读取 mov/mp4/mkv/webm/wmv 等视频，桌面输出 libx264/AAC MP4；图片推断、
 * 图片维度与缩略图仍由 infer/image crate 处理。kabegame-core 通过
 * rsmpeg/rusty_ffmpeg 进程内链接这些库，不再调用 ffmpeg sidecar。
 *
 * 构建顺序与落点（路径公式全部来自 scripts/paths.ts）：
 *   1. third/x264 → bin/{platform}/{arch}/x264-build/install/
 *   2. 以前者为 PKG_CONFIG_PATH 前缀编译 third/FFmpeg
 *      → bin/{platform}/{arch}/FFmpeg-build/install/
 *   3. Android 固定用 platform=android、arch=arm64；桌面端按宿主平台与架构隔离。
 * Unix 安装静态库；Windows 在 MSYS2 的 UCRT64 环境中安装 libav* DLL，再用 gendef + MSVC
 * lib.exe 生成导入库。x264 静态嵌入 libavcodec，不依赖系统 libx264 —— 三平台都由校验
 * 把守：Linux 是 validateLinuxStaticLink（查 .pc 的静态链接信息），Windows 是
 * validateWindowsX264PkgConfig（configure 之前查 pkg-config 解析到谁）
 * 加 validateWindowsNoX264Dll（构建之后查产物 PE 导入表）。
 *
 * 调用：
 *   deno task build:ffmpeg
 *   deno task build:ffmpeg --target android
 *   deno task build:ffmpeg --skip-x264 [...透传给两个 configure 的参数]
 *
 * 参数：
 *   --skip-x264  复用对应落点已有的 x264.pc，只重编 FFmpeg。
 *   --target      native | android。
 *   其余裸参数   同时追加给 x264 与 FFmpeg configure。
 *
 * 依赖：两个源码 submodule；Windows 需要 MSYS2 的 UCRT64 工具链
 * （`pacman -S mingw-w64-ucrt-x86_64-{gcc,tools,nasm,pkgconf} make diffutils`；gendef 来自 tools，
 * nasm 不是可选的 —— 没有它 x264 的 configure 直接报 `Found no assembler`），以及 x64 Native
 * Tools 环境里的 lib.exe。为什么是 UCRT64 而不是 MINGW64：MSYS2 已弃用 MINGW64，提供 gendef 的
 * mingw-w64-tools 只为 ucrt64 / clang64 / clangarm64 构建，MINGW64 下仓库里根本拿不到；产物因此
 * 链 UCRT 而非 msvcrt，与 MSVC 编的主程序本来就一致。本脚本不写死环境名，一律问 MSYS2 要
 * $MSYSTEM_PREFIX / $MINGW_PACKAGE_PREFIX（见 MsysBridge），但 MSYS 环境会被拒绝。
 * Windows 可在 MSYS2 的 UCRT64 shell 中直接执行 `deno task build:ffmpeg`，TS 入口会再次桥接到
 * bash -lc；从别处跑则要给 MSYS2_ROOT 与 MSYSTEM=UCRT64，两个都不能省：PATH 上的 `bash` 未必是
 * MSYS2 的（开发机上常是 WSL 的 C:\Windows\system32\bash.exe），而 Git Bash 会把自己的
 * MSYSTEM=MINGW64 传给子进程，于是从它那里跑会落到 MINGW64 并在找 gendef 时失败。
 * Android 需要 host pkg-config 和 NDK；定位顺序为 NDK_HOME → ANDROID_NDK_HOME →
 * ANDROID_NDK_ROOT → ANDROID_HOME/ndk 下最新版本，ANDROID_API 默认 24。
 *
 * 关键坑：Linux native 发布产物只允许在 Ubuntu 22.04 构建，以守住 glibc 2.35 地板；
 * 同时关闭 asm，将 NATIVE_ALIGN 限为 16，并把生成的 HAVE_THP 从 1 改为 0，避免 CEF
 * PartitionAlloc 无法满足大对齐请求。macOS 必须使用 Xcode 的 `cc` shim，避免 PATH 中
 * Android NDK 的 clang/ld 劫持后报 `ld: library 'System' not found`。Windows autotools
 * 必须留在 MSYS2 bash 内运行，原生 lib.exe 则只接收 Windows 路径。
 *
 * Windows 还有一个两层叠加的坑（4.7.0 的 libx264-165.dll 事故）：PKG_CONFIG_PATH 既会被
 * MSYS2 的 /etc/profile 无条件重写（所有 bash 调用都用 `-lc`，要靠 login shell 拿到
 * 本 MSYSTEM 环境的工具链），经 env 传入的值活不到 pkg-config；就算活下来，MSYS 风格路径
 * （`/d/…`）对原生 pkgconf 也无效，会被静默忽略并回落到它的内置默认搜索路径。两者任一
 * 成立，configure 就会选中系统的 $MINGW_PACKAGE_PREFIX-x264 而非本仓自编的静态版。所以
 * PKG_CONFIG_PATH 走 pkgConfigPath()（Windows 风格正斜杠、`;` 分隔）并由
 * MsysBridge.exportPrelude 在 script 内 profile 之后重新 export。
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import {
  BUILD_PLATFORM,
  repoBuildDir,
  requireUbuntu2204,
  ROOT,
  THIRD_DIR,
} from "./paths.ts";

type BuildTarget =
  | { kind: "native" }
  | { kind: "android" };

interface ParsedArgs {
  skipX264: boolean;
  target: BuildTarget;
  configureArgs: string[];
}

interface BuildContext {
  target: BuildTarget;
  skipX264: boolean;
  configureArgs: string[];
  ffmpegSrc: string;
  x264Src: string;
  buildDir: string;
  installDir: string;
  x264BuildDir: string;
  x264InstallDir: string;
  tmpDir: string;
  env: NodeJS.ProcessEnv;
  jobs: number;
  makeCommand: string;
  android?: AndroidToolchain;
  msys?: MsysBridge;
}

interface AndroidToolchain {
  api: string;
  abi: "arm64-v8a";
  arch: "aarch64";
  triple: "aarch64-linux-android";
  ndkDir: string;
  toolchainDir: string;
}

function die(message: string): never {
  console.error(`错误: ${message}`);
  process.exit(1);
}

function parseArgs(argv: string[]): ParsedArgs {
  let skipX264 = false;
  let rawTarget = "native";
  const configureArgs: string[] = [];

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--skip-x264") {
      skipX264 = true;
    } else if (arg === "--target") {
      const value = argv[++i];
      if (!value) die("--target 缺少参数");
      rawTarget = value;
    } else if (arg.startsWith("--target=")) {
      rawTarget = arg.slice("--target=".length);
      if (!rawTarget) die("--target 缺少参数");
    } else {
      configureArgs.push(arg);
    }
  }

  if (rawTarget === "native") {
    return { skipX264, target: { kind: "native" }, configureArgs };
  }
  if (rawTarget === "android") {
    return { skipX264, target: { kind: "android" }, configureArgs };
  }

  die(`未知的 --target: '${rawTarget}'（允许 native | android）`);
}

function run(
  command: string,
  args: string[],
  options: { cwd?: string; env?: NodeJS.ProcessEnv; quiet?: boolean } = {},
): void {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    stdio: options.quiet ? "ignore" : "inherit",
  });
  if (result.error) {
    die(`无法执行 ${command}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    die(`${command} 执行失败（退出码 ${result.status ?? "unknown"}）`);
  }
}

function capture(
  command: string,
  args: string[],
  options: { cwd?: string; env?: NodeJS.ProcessEnv } = {},
): string {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (result.error || result.status !== 0) {
    const detail = result.error?.message ?? result.stderr.trim();
    die(`执行 ${command} 失败${detail ? `: ${detail}` : ""}`);
  }
  return result.stdout.trim();
}

function shellQuote(value: string): string {
  return `'${value.replace(/'/g, `'"'"'`)}'`;
}

class MsysBridge {
  readonly bash: string;
  readonly cygpath: string;
  /** 当前 MSYSTEM 环境在 MSYS2 里的前缀，如 UCRT64 的 `/ucrt64`（由 profile 按 MSYSTEM 设）。 */
  readonly msystemPrefix: string;
  /** 当前 MSYSTEM 环境的 pacman 包名前缀，如 UCRT64 的 `mingw-w64-ucrt-x86_64`。 */
  readonly packagePrefix: string;

  constructor() {
    const candidates: string[] = [];
    if (process.env.MSYS2_ROOT) {
      candidates.push(
        path.join(process.env.MSYS2_ROOT, "usr", "bin", "bash.exe"),
      );
    }
    candidates.push("C:\\msys64\\usr\\bin\\bash.exe");

    const fromKnownRoot = candidates.find((candidate) => fs.existsSync(candidate));
    this.bash = fromKnownRoot ?? "bash.exe";
    this.cygpath = fromKnownRoot
      ? path.join(path.dirname(fromKnownRoot), "cygpath.exe")
      : "cygpath.exe";

    // 一次 login shell 里把三件事一起问清楚：
    //   1. 这到底是不是 MSYS2 的 bash —— 只跑 `exit 0` 拦不住别的 bash，开发机 PATH 上那个
    //      常常是 WSL 的 `C:\Windows\system32\bash.exe`，它照样返回 0，然后在后面莫名其妙地失败；
    //   2. 本环境的路径前缀，用来拼 pkgconfig 目录（见 configurePkgConfig）；
    //   3. 本环境的包名前缀，用来在缺工具时给出能照抄的 pacman 命令。
    // 后两个由 /etc/msystem 按 MSYSTEM 定，所以必须在 profile 跑完之后读，不能在 Node 里推。
    const probe = spawnSync(
      this.bash,
      ["-lc", 'uname -o && printf "%s\\n%s\\n" "$MSYSTEM_PREFIX" "$MINGW_PACKAGE_PREFIX"'],
      { shell: false, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
    );
    if (probe.error || probe.status !== 0) {
      die(
        "未找到 MSYS2 bash。请设置 MSYS2_ROOT，或安装到 C:\\msys64；" +
          "在 MSYS2 shell 中运行时也需确保 bash.exe 在 PATH。",
      );
    }
    const [kernel, msystemPrefix, packagePrefix] = (probe.stdout ?? "")
      .split("\n")
      .map((line) => line.trim());
    if (kernel !== "Msys") {
      die(
        `${this.bash} 不是 MSYS2 的 bash（uname -o 为 ${kernel || "空"}，MSYS2 应为 Msys）。` +
          "请设置 MSYS2_ROOT 指向 MSYS2 安装目录。",
      );
    }
    if (!packagePrefix) {
      die(
        `当前是 MSYS 环境（MSYSTEM_PREFIX=${msystemPrefix || "空"}），编出来的东西会依赖 ` +
          "msys-2.0.dll，不能用。请在 MSYS2 的 UCRT64 shell 里运行，或设 MSYSTEM=UCRT64。",
      );
    }
    this.msystemPrefix = msystemPrefix;
    this.packagePrefix = packagePrefix;
  }

  toMsys(windowsPath: string): string {
    return capture(this.cygpath, ["-u", windowsPath]);
  }

  toWindows(msysPath: string): string {
    return capture(this.cygpath, ["-w", msysPath]);
  }

  /**
   * MSYS2 的 `/etc/profile` 会无条件重写这几个变量，而本脚本所有 bash 调用都用 `-lc`
   * （login shell —— 要靠它拿到本 MSYSTEM 环境的 PATH 与工具链），于是经 env 传进来的值
   * 会被 profile 覆盖：PKG_CONFIG_PATH 会变成 `$MSYSTEM_PREFIX/lib/pkgconfig`，而原生
   * pkgconf 不认这种 MSYS 路径，只能回落到自己的内置默认搜索路径，于是命中系统的
   * `$MINGW_PACKAGE_PREFIX-x264` 而不是本仓自编的静态 x264。
   * 所以必须在 profile 跑完之后、目标命令之前，于 script 内重新 export 一遍。
   */
  private static readonly PROFILE_OVERRIDDEN = ["PKG_CONFIG_PATH"];

  private exportPrelude(env: NodeJS.ProcessEnv): string[] {
    return MsysBridge.PROFILE_OVERRIDDEN
      .filter((name) => env[name])
      .map((name) => `export ${name}=${shellQuote(env[name]!)}`);
  }

  commandExists(command: string, env: NodeJS.ProcessEnv): boolean {
    const result = spawnSync(
      this.bash,
      ["-lc", `command -v ${shellQuote(command)} >/dev/null 2>&1`],
      { env, shell: false, stdio: "ignore" },
    );
    return !result.error && result.status === 0;
  }

  findCommand(command: string, env: NodeJS.ProcessEnv): string | undefined {
    const result = spawnSync(
      this.bash,
      ["-lc", `command -v ${shellQuote(command)}`],
      {
        env,
        shell: false,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      },
    );
    return !result.error && result.status === 0
      ? result.stdout.trim() || undefined
      : undefined;
  }

  /**
   * 在 MSYS2 bash 里跑一条命令并捕获 stdout。失败返回 undefined（交给调用方决定是
   * die 还是降级），因此不复用会直接 die 的顶层 `capture`。
   */
  captureRun(
    command: string,
    args: string[],
    env: NodeJS.ProcessEnv,
  ): string | undefined {
    const script = [
      ...this.exportPrelude(env),
      `exec ${[command, ...args].map(shellQuote).join(" ")}`,
    ].join(" && ");
    const result = spawnSync(this.bash, ["-lc", script], {
      env,
      shell: false,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
    return !result.error && result.status === 0
      ? result.stdout.trim()
      : undefined;
  }

  run(
    command: string,
    args: string[],
    options: { cwd: string; env: NodeJS.ProcessEnv },
  ): void {
    const cwd = this.toMsys(options.cwd);
    const executable = path.isAbsolute(command) ? this.toMsys(command) : command;
    const script = [
      ...this.exportPrelude(options.env),
      `cd ${shellQuote(cwd)}`,
      `exec ${[executable, ...args].map(shellQuote).join(" ")}`,
    ].join(" && ");
    run(this.bash, ["-lc", script], { env: options.env });
  }
}

function ensureSource(pathname: string, submodule: string): void {
  if (!fs.existsSync(pathname)) {
    die(`源码未找到: ${pathname}\n请执行: git submodule update --init ${submodule}`);
  }
}

function findAndroidNdk(): string {
  const explicit = [
    process.env.NDK_HOME,
    process.env.ANDROID_NDK_HOME,
    process.env.ANDROID_NDK_ROOT,
  ].find((candidate) => candidate !== undefined && candidate !== "");
  if (explicit) {
    if (fs.existsSync(explicit) && fs.statSync(explicit).isDirectory()) {
      return path.resolve(explicit);
    }
    die(`Android NDK 目录不存在: ${explicit}`);
  }

  const ndkRoot = process.env.ANDROID_HOME
    ? path.join(process.env.ANDROID_HOME, "ndk")
    : undefined;
  if (ndkRoot && fs.existsSync(ndkRoot)) {
    const versions = fs.readdirSync(ndkRoot, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
    if (versions[0]) return path.join(ndkRoot, versions[0]);
  }

  die("未找到 Android NDK。请设置 NDK_HOME（或 ANDROID_NDK_HOME/ANDROID_NDK_ROOT）。");
}

function configureAndroid(env: NodeJS.ProcessEnv): AndroidToolchain {
  if (BUILD_PLATFORM !== "linux" && BUILD_PLATFORM !== "macos") {
    die("Android 交叉编译仅支持 Linux/macOS 宿主。");
  }

  const ndkDir = findAndroidNdk();
  const api = process.env.ANDROID_API ?? "24";
  const hostTag = BUILD_PLATFORM === "linux" ? "linux-x86_64" : "darwin-x86_64";
  const toolchainDir = path.join(
    ndkDir,
    "toolchains",
    "llvm",
    "prebuilt",
    hostTag,
  );
  const triple = "aarch64-linux-android" as const;
  const cc = path.join(toolchainDir, "bin", `${triple}${api}-clang`);
  try {
    fs.accessSync(cc, fs.constants.X_OK);
  } catch {
    die(
      `NDK clang 不存在: ${cc}\n` +
        `确认 NDK（${ndkDir}）含 API ${api} 的 aarch64 工具链，或用 ANDROID_API 指定其它 level。`,
    );
  }

  env.CC = cc;
  env.CXX = `${cc}++`;
  env.AS = cc;
  env.LD = path.join(toolchainDir, "bin", "ld");
  env.AR = path.join(toolchainDir, "bin", "llvm-ar");
  env.NM = path.join(toolchainDir, "bin", "llvm-nm");
  env.RANLIB = path.join(toolchainDir, "bin", "llvm-ranlib");
  env.STRIP = path.join(toolchainDir, "bin", "llvm-strip");

  console.log(
    `=== Android 交叉编译: NDK=${ndkDir}  API=${api}  ABI=arm64-v8a ===`,
  );
  return {
    api,
    abi: "arm64-v8a",
    arch: "aarch64",
    triple,
    ndkDir,
    toolchainDir,
  };
}

function replaceThp(
  configPath: string,
  label: string,
  requireDefinition = false,
): void {
  if (!fs.existsSync(configPath)) return;
  const original = fs.readFileSync(configPath, "utf8");
  const updated = original.replace(
    /^#define HAVE_THP 1$/m,
    "#define HAVE_THP 0",
  );
  if (updated !== original) fs.writeFileSync(configPath, updated);
  if (/^#define HAVE_THP 1$/m.test(updated)) {
    die(`未能在 ${label} config.h 中关闭 HAVE_THP`);
  }
  if (requireDefinition && !/^#define HAVE_THP 0$/m.test(updated)) {
    die(`未能在 ${label} config.h 中确认 HAVE_THP 已关闭`);
  }
}

function createContext(parsed: ParsedArgs): BuildContext {
  if (parsed.target.kind === "native" && BUILD_PLATFORM === "linux") {
    requireUbuntu2204("FFmpeg/x264 构建");
  }

  const ffmpegSrc = path.join(THIRD_DIR, "FFmpeg");
  const x264Src = path.join(THIRD_DIR, "x264");
  const tmpDir = path.join(THIRD_DIR, ".tmp");
  let buildDir: string;
  let x264BuildDir: string;

  if (parsed.target.kind === "android") {
    buildDir = repoBuildDir("FFmpeg", { platform: "android", arch: "arm64" });
    x264BuildDir = repoBuildDir("x264", { platform: "android", arch: "arm64" });
  } else {
    buildDir = repoBuildDir("FFmpeg");
    x264BuildDir = repoBuildDir("x264");
  }

  const env: NodeJS.ProcessEnv = { ...process.env };
  const msys = BUILD_PLATFORM === "windows" ? new MsysBridge() : undefined;
  const android = parsed.target.kind === "android"
    ? configureAndroid(env)
    : undefined;
  if (BUILD_PLATFORM === "macos" && parsed.target.kind !== "android") {
    // 必须使用 Xcode 的 cc shim；裸 clang 可能被 PATH 中的 Android NDK 劫持。
    env.CC = "cc";
    console.log(`=== macOS 原生构建: ${process.arch} ===`);
  }

  fs.mkdirSync(tmpDir, { recursive: true });
  env.TMPDIR = msys ? msys.toMsys(tmpDir) : tmpDir;
  if (msys) {
    env.TMP = tmpDir;
    env.TEMP = tmpDir;
  }

  let makeCommand = "make";
  let jobs = Math.max(1, os.cpus().length);
  if (msys) {
    makeCommand = msys.commandExists("make", env) ? "make" : "mingw32-make";
    jobs = 1;
  }

  return {
    target: parsed.target,
    skipX264: parsed.skipX264,
    configureArgs: parsed.configureArgs,
    ffmpegSrc,
    x264Src,
    buildDir,
    installDir: path.join(buildDir, "install"),
    x264BuildDir,
    x264InstallDir: path.join(x264BuildDir, "install"),
    tmpDir,
    env,
    jobs,
    makeCommand,
    android,
    msys,
  };
}

function configurePath(ctx: BuildContext, pathname: string): string {
  return ctx.msys ? ctx.msys.toMsys(pathname) : pathname;
}

function runAutotools(
  ctx: BuildContext,
  command: string,
  args: string[],
  cwd: string,
): void {
  if (ctx.msys) {
    ctx.msys.run(command, args, { cwd, env: ctx.env });
  } else {
    run(command, args, { cwd, env: ctx.env });
  }
}

function buildX264(ctx: BuildContext): void {
  const pcFile = path.join(ctx.x264InstallDir, "lib", "pkgconfig", "x264.pc");
  if (ctx.skipX264) {
    if (!fs.existsSync(pcFile)) {
      die(
        `--skip-x264 但未找到已安装的 x264: ${pcFile}\n` +
          "请先不带 --skip-x264 完整运行一次本脚本。",
      );
    }
    console.log(`=== 跳过构建 x264（--skip-x264），复用 ${ctx.x264InstallDir} ===`);
    return;
  }

  console.log("=== 构建 x264 ===");
  fs.mkdirSync(ctx.x264BuildDir, { recursive: true });
  const flags = [
    `--prefix=${configurePath(ctx, ctx.x264InstallDir)}`,
    "--enable-static",
    "--disable-cli",
  ];

  if (ctx.target.kind === "android") {
    flags.push(
      "--enable-pic",
      `--host=${ctx.android!.triple}`,
      `--sysroot=${ctx.android!.toolchainDir}/sysroot`,
    );
  } else if (BUILD_PLATFORM === "linux") {
    flags.push(
      "--enable-pic",
      "--disable-asm",
      "--extra-cflags=-DNATIVE_ALIGN=16",
    );
  } else if (BUILD_PLATFORM === "macos") {
    flags.push("--enable-pic");
  }

  runAutotools(
    ctx,
    configurePath(ctx, path.join(ctx.x264Src, "configure")),
    [...flags, ...ctx.configureArgs],
    ctx.x264BuildDir,
  );

  if (ctx.target.kind === "native" && BUILD_PLATFORM === "linux") {
    replaceThp(path.join(ctx.x264BuildDir, "config.h"), "x264", true);
  }
  runAutotools(ctx, ctx.makeCommand, [`-j${ctx.jobs}`], ctx.x264BuildDir);
  runAutotools(ctx, ctx.makeCommand, ["install"], ctx.x264BuildDir);
  console.log(`x264 已安装到: ${ctx.x264InstallDir}`);
}

/**
 * PKG_CONFIG_PATH 的条目在 Windows 上必须是 Windows 风格的正斜杠路径。
 *
 * MSYS2 的 `$MSYSTEM_PREFIX/bin/pkg-config`（configure 实际调用的那个）是原生 Win32
 * 程序，不认 MSYS 虚拟路径：`/d/Codes/...` 这样的条目会被静默忽略，pkgconf 随后回落到
 * 自己内置的默认搜索路径 `$MSYSTEM_PREFIX/lib/pkgconfig`，于是命中系统包
 * `$MINGW_PACKAGE_PREFIX-x264`。那份 `.pc` 带 `-DX264_API_IMPORTS`（把 x264 API 声明成
 * `__declspec(dllimport)`），`-L$MSYSTEM_PREFIX/lib` 里 `libx264.dll.a` 又排在 `libx264.a`
 * 之前，结果 x264 被动态链接进 avcodec DLL，产物多出一条 `libx264-165.dll` 的 load-time
 * 依赖 —— 它不随安装包分发，最终用户启动即失败。
 *
 * 分隔符同理必须用 `;`：盘符自带冒号，用 `:` 会把 `D:/...` 切成 `D` 和 `/...`。
 *
 * 环境变量不像命令行参数那样受 MSYS2 的 POSIX→Win32 自动转换照顾（所以 gendef /
 * objdump 传 `toMsys()` 路径照样能用，PKG_CONFIG_PATH 却不行）。
 */
function pkgConfigPath(windowsPath: string): string {
  return windowsPath.split(path.sep).join("/");
}

function configurePkgConfig(ctx: BuildContext): string[] {
  const paths: string[] = [];
  if (ctx.msys) {
    // 自编 x264 排在最前，压过任何系统版本。
    paths.push(pkgConfigPath(path.join(ctx.x264InstallDir, "lib", "pkgconfig")));
    // 系统那份只能是**当前 MSYSTEM 环境**的：机器上常同时装着 MINGW64 与 UCRT64，写死
    // 其中一个就会把另一套 CRT 的 .pc 混进来。
    const systemPkgConfig = ctx.msys.toWindows(`${ctx.msys.msystemPrefix}/lib/pkgconfig`);
    if (fs.existsSync(systemPkgConfig)) {
      paths.push(pkgConfigPath(systemPkgConfig));
    }
  } else {
    paths.push(path.join(ctx.x264InstallDir, "lib", "pkgconfig"));
  }
  if (ctx.env.PKG_CONFIG_PATH) paths.push(ctx.env.PKG_CONFIG_PATH);
  ctx.env.PKG_CONFIG_PATH = paths.join(ctx.msys ? ";" : path.delimiter);

  if (!ctx.msys) return [];
  const executable = ctx.msys.findCommand("pkg-config", ctx.env);
  return executable ? [`--pkg-config=${executable}`] : [];
}

/**
 * Windows 前置校验：确认 configure 将要用的那个 pkg-config 解析到的是本仓自编的静态
 * x264，而不是 MSYS2 的系统包。两个指纹：
 *   - `-L` 指向 `x264-build/install/lib`（那里只有 `libx264.a`，ld 只能静态链接）；
 *   - 不出现 `-DX264_API_IMPORTS`。
 * 放在 configure 之前，是为了把失败挡在十几分钟的编译之外。
 */
function validateWindowsX264PkgConfig(ctx: BuildContext): void {
  if (!ctx.msys) return;
  // 必须和 configure 用同一个 pkg-config：configurePkgConfig() 传给 configure 的是
  // findCommand 解析出的绝对路径（即 $MSYSTEM_PREFIX/bin/pkg-config），这里照取，
  // 免得出现「校验了一个、configure 用了另一个」。
  const pkgConfig = ctx.msys.findCommand("pkg-config", ctx.env) ?? "pkg-config";
  const flags = ctx.msys.captureRun(
    pkgConfig,
    ["--cflags", "--libs", "x264"],
    ctx.env,
  );
  if (flags === undefined) {
    die(
      "pkg-config 解析 x264 失败。请先不带 --skip-x264 完整运行一次 deno task build:ffmpeg，" +
        `并确认 ${path.join(ctx.x264InstallDir, "lib", "pkgconfig", "x264.pc")} 存在。`,
    );
  }
  const expected = pkgConfigPath(path.join(ctx.x264InstallDir, "lib"));
  const resolvedOurs = flags.toLowerCase().includes(expected.toLowerCase());
  if (!resolvedOurs || flags.includes("X264_API_IMPORTS")) {
    die(
      [
        "pkg-config 解析到的不是本仓自编的静态 x264：",
        `  实际输出: ${flags}`,
        `  期望 -L 指向: ${expected}`,
        "继续构建会把 x264 动态链接进 avcodec DLL，产物依赖 MSYS2 的 libx264-*.dll；",
        "该 DLL 不随安装包分发，最终用户启动即失败。",
        `  当前 PKG_CONFIG_PATH=${ctx.env.PKG_CONFIG_PATH}`,
      ].join("\n"),
    );
  }
  console.log(`x264 pkg-config 校验通过: 静态，来自 ${expected}（${pkgConfig}）`);
}

const FFMPEG_FLAGS = [
  "--disable-everything",
  "--disable-programs",
  "--disable-hwaccels",
  "--disable-libdrm",
  "--disable-vaapi",
  "--disable-vdpau",
  "--disable-opencl",
  "--disable-vulkan",
  "--disable-libxcb",
  "--disable-xlib",
  "--enable-gpl",
  "--enable-protocol=file",
  "--enable-protocol=fd",
  "--enable-demuxer=mov",
  "--enable-demuxer=matroska",
  "--enable-demuxer=asf",
  "--enable-decoder=h264",
  "--enable-decoder=hevc",
  "--enable-decoder=mpeg4",
  "--enable-decoder=vp8",
  "--enable-decoder=vp9",
  "--enable-decoder=av1",
  "--enable-decoder=wmv1",
  "--enable-decoder=wmv2",
  "--enable-decoder=wmv3",
  "--enable-decoder=vc1",
  "--enable-decoder=msmpeg4v1",
  "--enable-decoder=msmpeg4v2",
  "--enable-decoder=msmpeg4v3",
  "--enable-parser=h264",
  "--enable-parser=hevc",
  "--enable-parser=mpeg4video",
  "--enable-parser=vp8",
  "--enable-parser=vp9",
  "--enable-parser=av1",
  "--enable-parser=vc1",
  "--enable-muxer=mov",
  "--enable-muxer=mp4",
  "--enable-muxer=webm",
  "--enable-encoder=gif",
  "--enable-muxer=gif",
  "--enable-decoder=aac",
  "--enable-decoder=mp3float",
  "--enable-decoder=ac3",
  "--enable-decoder=vorbis",
  "--enable-decoder=opus",
  "--enable-decoder=flac",
  "--enable-decoder=wmav1",
  "--enable-decoder=wmav2",
  "--enable-decoder=wmapro",
  "--enable-encoder=aac",
  "--enable-parser=aac",
  "--enable-muxer=ipod",
  "--enable-swresample",
  "--enable-filter=scale",
  "--enable-filter=buffer",
  "--enable-filter=buffersink",
  "--enable-filter=format",
  "--enable-filter=fps",
  "--enable-filter=split",
  "--enable-filter=palettegen",
  "--enable-filter=paletteuse",
  "--enable-filter=aresample",
  "--enable-filter=aformat",
  "--enable-filter=anull",
  "--enable-filter=abuffer",
  "--enable-filter=abuffersink",
  "--enable-filter=asetnsamples",
  "--enable-swscale",
  "--disable-avdevice",
  "--disable-doc",
  "--disable-iconv",
  "--disable-zlib",
  "--disable-bzlib",
  "--disable-lzma",
  "--enable-small",
  "--disable-runtime-cpudetect",
  "--enable-libx264",
  "--enable-encoder=libx264",
];

function patchWindowsMakefiles(ctx: BuildContext): void {
  const relativeSource = path
    .relative(ctx.buildDir, ctx.ffmpegSrc)
    .replace(/\\/g, "/");
  const makefile = path.join(ctx.buildDir, "Makefile");
  if (fs.existsSync(makefile)) {
    const original = fs.readFileSync(makefile, "utf8");
    fs.writeFileSync(
      makefile,
      original.replace(/^include .*Makefile/, `include ${relativeSource}/Makefile`),
    );
  }
  const configMak = path.join(ctx.buildDir, "ffbuild", "config.mak");
  if (fs.existsSync(configMak)) {
    const original = fs.readFileSync(configMak, "utf8");
    fs.writeFileSync(
      configMak,
      original.replace(/^SRC_PATH=.*$/m, `SRC_PATH=${relativeSource}`),
    );
  }
}

function buildFfmpeg(ctx: BuildContext): void {
  console.log("=== 构建 FFmpeg ===");
  fs.mkdirSync(ctx.buildDir, { recursive: true });
  const configureExtra = configurePkgConfig(ctx);
  validateWindowsX264PkgConfig(ctx);
  const linkFlags = ctx.msys
    ? ["--enable-shared", "--disable-static"]
    : ["--enable-static", "--disable-shared", "--enable-pic"];
  const extraLibs = ctx.msys
    ? ["--extra-libs=-Wl,-Bstatic -lwinpthread -Wl,-Bdynamic"]
    : [];
  const crossFlags: string[] = [];

  if (ctx.target.kind === "android") {
    crossFlags.push(
      "--enable-cross-compile",
      "--target-os=android",
      `--arch=${ctx.android!.arch}`,
      "--cpu=armv8-a",
      `--sysroot=${ctx.android!.toolchainDir}/sysroot`,
      `--cc=${ctx.env.CC}`,
      `--cxx=${ctx.env.CXX}`,
      `--ar=${ctx.env.AR}`,
      `--nm=${ctx.env.NM}`,
      `--ranlib=${ctx.env.RANLIB}`,
      `--strip=${ctx.env.STRIP}`,
      "--pkg-config=pkg-config",
      "--pkg-config-flags=--static",
    );
  }

  const linuxNative = ctx.target.kind === "native" && BUILD_PLATFORM === "linux";
  const configFlags = linuxNative
    ? [...FFMPEG_FLAGS, "--disable-asm"]
    : FFMPEG_FLAGS;
  const extraCflags = linuxNative ? "-O2 -DNATIVE_ALIGN=16" : "-O2";
  runAutotools(
    ctx,
    configurePath(ctx, path.join(ctx.ffmpegSrc, "configure")),
    [
      `--prefix=${configurePath(ctx, ctx.installDir)}`,
      ...configFlags,
      `--extra-cflags=${extraCflags}`,
      ...linkFlags,
      ...extraLibs,
      ...crossFlags,
      ...configureExtra,
      ...ctx.configureArgs,
    ],
    ctx.buildDir,
  );

  if (linuxNative) {
    replaceThp(path.join(ctx.buildDir, "config.h"), "FFmpeg");
  }
  if (ctx.msys) patchWindowsMakefiles(ctx);
  runAutotools(ctx, ctx.makeCommand, [`-j${ctx.jobs}`], ctx.buildDir);
  runAutotools(ctx, ctx.makeCommand, ["install"], ctx.buildDir);
}

function validateLinuxStaticLink(ctx: BuildContext): void {
  if (BUILD_PLATFORM !== "linux") return;
  const pkgConfigPath = [
    path.join(ctx.installDir, "lib", "pkgconfig"),
    path.join(ctx.x264InstallDir, "lib", "pkgconfig"),
  ].join(path.delimiter);
  const result = spawnSync("pkg-config", ["--libs", "--static", "libavcodec"], {
    env: { ...ctx.env, PKG_CONFIG_PATH: pkgConfigPath },
    shell: false,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (result.error || result.status !== 0) {
    die(`pkg-config --libs --static libavcodec 执行失败: ${result.error?.message ?? ""}`);
  }
  if (!result.stdout.split(/\s+/).includes("-lx264")) {
    die("FFmpeg 静态链接信息缺少 -lx264。请确认 configure 已启用 libx264，然后重新运行 deno task build:ffmpeg");
  }
}

function removeAvdeviceStaticFiles(ctx: BuildContext): void {
  const libDir = path.join(ctx.installDir, "lib");
  if (fs.existsSync(libDir)) {
    for (const entry of fs.readdirSync(libDir)) {
      if (/^libavdevice.*\.a$/.test(entry)) {
        fs.unlinkSync(path.join(libDir, entry));
      }
    }
  }
  const pc = path.join(libDir, "pkgconfig", "libavdevice.pc");
  if (fs.existsSync(pc)) fs.unlinkSync(pc);
}

function findWindowsProgram(names: string[]): string | undefined {
  const directories = (process.env.PATH ?? "").split(path.delimiter);
  for (const name of names) {
    for (const directory of directories) {
      const candidate = path.join(directory, name);
      if (fs.existsSync(candidate)) return candidate;
    }
  }
  return undefined;
}

function generateWindowsImportLibraries(ctx: BuildContext): void {
  const binDir = path.join(ctx.installDir, "bin");
  const dlls = fs.existsSync(binDir)
    ? fs.readdirSync(binDir)
      .filter((name) =>
        (/^av.*\.dll$/i.test(name) || /^sw(?:scale|resample)-.*\.dll$/i.test(name)) &&
        !/^avdevice-/i.test(name)
      )
      .sort()
      .map((name) => path.join(binDir, name))
    : [];
  if (dlls.length === 0) die(`未找到 libav* DLL: ${binDir}/*.dll`);
  if (!ctx.msys!.commandExists("gendef", ctx.env)) {
    die(
      "未找到 gendef。请在 MSYS2 执行: pacman -S " +
        `${ctx.msys!.packagePrefix}-tools`,
    );
  }
  const libExe = findWindowsProgram(["lib.exe", "lib"]);
  if (!libExe) {
    die("未找到 lib.exe。请在 'x64 Native Tools / VS Developer' 环境运行本脚本。");
  }

  const defDir = path.join(ctx.buildDir, "msvc-implib");
  fs.mkdirSync(defDir, { recursive: true });
  for (const dll of dlls) {
    ctx.msys!.run("gendef", [ctx.msys!.toMsys(dll)], {
      cwd: defDir,
      env: ctx.env,
    });
    const base = path.basename(dll, ".dll");
    const def = path.join(defDir, `${base}.def`);
    if (!fs.existsSync(def)) die(`未能为 ${path.basename(dll)} 生成 .def`);
    const libName = base.split("-", 1)[0];
    const output = path.join(ctx.installDir, "lib", `${libName}.lib`);
    run(libExe, [`-def:${def}`, "-machine:x64", `-out:${output}`], {
      env: ctx.env,
    });
    console.log(`已生成 MSVC 导入库: ${libName}.lib`);
  }
  console.log(
    `Windows libav* DLL 留在 ${binDir}（由 os-plugin 在 build 期复制到 bin/windows）；` +
      `MSVC 导入库已生成到 ${path.join(ctx.installDir, "lib")}。`,
  );
}

/**
 * Windows 后置校验：直接读产物的 PE 导入表，确认 x264 真的静态嵌进去了。
 * 前置的 pkg-config 校验管「输入对不对」，这里管「产物到底成了什么」——这个回归
 * 曾经一路漏到发版，就是因为 Windows 分支缺少任何等价于 validateLinuxStaticLink 的检查。
 * objdump 随 MinGW binutils 一起装（gcc 的依赖），缺失时只告警、不阻断构建。
 */
function validateWindowsNoX264Dll(ctx: BuildContext): void {
  const binDir = path.join(ctx.installDir, "bin");
  const dlls = fs.existsSync(binDir)
    ? fs.readdirSync(binDir).filter((name) => /\.dll$/i.test(name))
    : [];
  if (dlls.length === 0) die(`未找到 libav* DLL: ${binDir}/*.dll`);
  if (!ctx.msys!.commandExists("objdump", ctx.env)) {
    console.warn(
      "警告: 未找到 objdump，跳过产物导入表校验（无法确认 x264 已静态嵌入）。" +
        `可在 MSYS2 执行: pacman -S ${ctx.msys!.packagePrefix}-binutils`,
    );
    return;
  }
  const offenders: string[] = [];
  for (const name of dlls) {
    const dump = ctx.msys!.captureRun(
      "objdump",
      ["-p", ctx.msys!.toMsys(path.join(binDir, name))],
      ctx.env,
    );
    if (dump === undefined) continue;
    const imports = [...dump.matchAll(/DLL Name:\s*(\S+)/g)].map((m) => m[1]);
    const bad = imports.filter((dep) => /^libx264/i.test(dep));
    if (bad.length > 0) offenders.push(`${name} -> ${bad.join(", ")}`);
  }
  if (offenders.length > 0) {
    die(
      [
        "产物把 x264 链成了动态依赖（应当静态嵌入）：",
        ...offenders.map((line) => `  ${line}`),
        "该 DLL 不随安装包分发，最终用户启动即失败。",
        `请删掉 ${ctx.buildDir} 后重新完整构建。`,
      ].join("\n"),
    );
  }
  console.log("产物导入表校验通过: 未依赖 libx264-*.dll");
}

function validateAndFinish(ctx: BuildContext): void {
  const codecPc = path.join(ctx.installDir, "lib", "pkgconfig", "libavcodec.pc");
  if (!fs.existsSync(codecPc)) die(`未找到 libav* 安装产物: ${codecPc}`);
  validateLinuxStaticLink(ctx);
  removeAvdeviceStaticFiles(ctx);

  if (ctx.msys) {
    validateWindowsNoX264Dll(ctx);
    generateWindowsImportLibraries(ctx);
    return;
  }
  console.log(`已输出静态库: ${path.join(ctx.installDir, "lib")}/*.a  头文件: ${path.join(ctx.installDir, "include")}`);
  console.log(
    `rust build.rs 将经 FFMPEG_PKG_CONFIG_PATH=${path.join(ctx.installDir, "lib", "pkgconfig")} 静态链接。`,
  );
}

function main(): void {
  const parsed = parseArgs(process.argv.slice(2));
  const ctx = createContext(parsed);
  ensureSource(path.join(ctx.ffmpegSrc, "configure"), "third/FFmpeg");
  if (!ctx.skipX264) {
    ensureSource(path.join(ctx.x264Src, "configure"), "third/x264");
  }
  buildX264(ctx);
  buildFfmpeg(ctx);
  validateAndFinish(ctx);
}

main();
