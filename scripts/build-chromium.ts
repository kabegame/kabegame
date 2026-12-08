/**
 * 编译带专利编码（H.264/AAC/MP4）的 CEF（Chromium Embedded Framework）。
 * 官方 Spotify 预编译版用 ffmpeg_branding=Chromium，不含 H.264/AAC；这里用
 * proprietary_codecs=true + ffmpeg_branding=Chrome 自己编一份，供 tauri-runtime-kbcef 使用。
 *
 * 用法：
 *   deno task build:chromium
 *   deno task build:chromium --clean
 *   deno task build:chromium --prebuilt
 *
 * `--prebuilt` 不编：按 third/cef 打好补丁的源码算出 `cef@<提交>`（与真编时固化的提交同一个值，
 * 见 cefBuildCommit），到 kabegame/kabegame-cef-builds 的 Releases 里找宿主三元组的同名包，
 * 校验摘要后解压成 bin/{platform}/{arch}/cef-build（替换已有的）。找不到就说明补丁改过或该平台还没发，
 * 只能真编。CI 与不改 CEF 补丁的开发者用它；包格式按本机有什么工具挑（见 PREBUILT_FORMATS：有 zstd 就取
 * 更小的 .tar.zst，否则取内容相同的 .zip），`GH_TOKEN` / `GITHUB_TOKEN` 有就带上（放宽 API 限流）。
 *
 * 只有一套构建档位（official build + PGO）。曾经的 dev/prod variant 已删除：
 * 两份产物意味着两份 GN 配置抢同一个 out/Release_GN_*，每次切换都退化成全量重编，
 * 而 dev 档位省下的编译时间抵不上这个代价——CEF 产物本就只需编一次。
 *
 * 默认路径（路径公式全部来自 scripts/paths.ts）：
 *   构建根：third/chromium（CHROMIUM_DIR，不带 platform/arch 维度）
 *   runtime：bin/{platform}/{arch}/cef-build（repoBuildDir("cef")）
 * CEFBUILD 可覆盖构建根；CEF_EXPORT_ROOT 可覆盖 runtime 的父目录，覆盖后导出到
 * <root>/cef-build。CEF_SOURCE 默认仍为 third/cef。
 *
 * 构建根必须待在任何 node_modules 之外，所以上面那个默认值实际不可用——须显式
 *   CEFBUILD=~/kabegame-cefbuild deno task build:chromium
 * 成因见 checkNoNodeModulesAncestor()（构建前会拦下不合规布局）。
 *
 * Linux 关键前提：Chromium/CEF 的源码树重度依赖符号链接、POSIX 权限和大小写敏感，
 * exFAT/NTFS 都不行，构建根必须位于 POSIX 文件系统。
 *
 * Windows 关键前提：在 MSYS2 环境中运行，建议从 VS x64 Native Tools 环境启动
 * msys2_shell.cmd -mingw64/-msys -use-full-path，并确保构建根位于 NTFS 盘。
 *
 * macOS 关键前提：完整 Xcode/macOS SDK；构建空间必须是 APFS/HFS+ 等支持符号链接的
 * 文件系统，不能是 exFAT。CEF 只按当前宿主架构构建。
 * Xcode 27+ 自带的 SDK 超出 Chromium 支持范围，会自动回退到机器上的 26.x SDK（见
 * resolveMacSdkPath），MAC_SDK_PATH 可显式指定用哪一份。
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { spawn, spawnSync } from "node:child_process";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import {
  BUILD_PLATFORM,
  CHROMIUM_DIR,
  HOST_ARCH,
  repoBuildDir,
  ROOT,
  THIRD_DIR,
  type BuildArch,
} from "./paths.ts";
import {
  CEF_FALLBACK_PAK,
  isDroppedLocalePak,
  isDroppedMacOSLproj,
  MACOS_CEF_FALLBACK_LPROJ,
} from "./cef-locales.ts";

interface ParsedArgs {
  clean: boolean;
  prebuilt: boolean;
}

interface WindowsPathBridge {
  cygpath: string;
  toMsys(pathname: string): string;
  toMixed(pathname: string): string;
  toWindows(pathname: string): string;
}

interface BuildContext {
  clean: boolean;
  macArch?: BuildArch;
  archivePlatform: string;
  archFlag: "--x64-build" | "--arm64-build";
  gnOut: string;
  runtimeLib: string;
  pythonBin: string;
  cefBuild: string;
  cefSource: string;
  exportDir: string;
  env: NodeJS.ProcessEnv;
  noHistory: string;
  gclientJobs: string;
  ninjaJobs: string;
  cefBranch: string;
  cefRsArchiveVersion: string;
  windows?: WindowsPathBridge;
  cefSourceCommit?: string;
  cefSourceUrl?: string;
  pgoFlags: string[];
  distribFlags: string[];
  updateFlags: string[];
  /** 增量构建(复用已有 checkout);runBuild 据此走「同步→mtime 恢复→编译」两阶段。 */
  incremental: boolean;
  /** 钉了回退 SDK 时，要在 gn gen 前建好的输出目录内符号链接（见 configureGnArgs）。 */
  macSdkLink?: { target: string; link: string };
}

// CEF_BRANCH 对应 CEF 156.0.x / Chromium 156.0.8078.x，与 cef-rs "156" 对齐；
// CEF_RS_ARCHIVE_VERSION 对应 Cargo.lock 中 cef-dll-sys 使用的 archive 版本。
//
// NO_HISTORY=1 只拉当前分支 tip。完整 chromium/src 历史体积巨大，代理下单次 fetch
// 容易中断且不可续传；已有全量残包切换为浅 checkout 时需带 --clean。
//
// GCLIENT_JOBS 限制 DEPS 同步并发。automate-git.py 不透传 --jobs，只能用 PATH shim
// 包住 gclient；NINJA_JOBS 则通过 autoninja 的 NINJA_CORE_LIMIT 限制编译并发，避免 OOM。

function log(message: string): void {
  console.log(`\x1b[1;36m[build-chromium]\x1b[0m ${message}`);
}

function die(message: string, code = 1): never {
  console.error(`\x1b[1;31m[build-chromium] 错误:\x1b[0m ${message}`);
  process.exit(code);
}

function usageError(message?: string): never {
  if (message) console.error(message);
  console.error("用法: deno task build:chromium [--clean | --prebuilt]");
  process.exit(2);
}

function parseArgs(argv: string[]): ParsedArgs {
  let clean = false;
  let prebuilt = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--clean") {
      clean = true;
    } else if (arg === "--prebuilt") {
      prebuilt = true;
    } else {
      usageError(`未知参数: ${arg}`);
    }
  }
  if (clean && prebuilt) usageError("--clean 与 --prebuilt 不能同时使用");

  return { clean, prebuilt };
}

function capture(
  command: string,
  args: string[],
  options: { cwd?: string; env?: NodeJS.ProcessEnv; quiet?: boolean } = {},
): string {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    encoding: "utf8",
    stdio: options.quiet
      ? ["ignore", "pipe", "ignore"]
      : ["ignore", "pipe", "pipe"],
  });
  if (result.error || result.status !== 0) {
    const detail = result.error?.message ?? result.stderr?.trim();
    die(`执行 ${command} 失败${detail ? `: ${detail}` : ""}`);
  }
  return result.stdout.trim();
}

function commandSucceeds(
  command: string,
  args: string[],
  options: { cwd?: string; env?: NodeJS.ProcessEnv } = {},
): boolean {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    stdio: "ignore",
  });
  return !result.error && result.status === 0;
}

function run(
  command: string,
  args: string[],
  options: {
    cwd?: string;
    env?: NodeJS.ProcessEnv;
    failureMessage?: string;
  } = {},
): void {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    stdio: "inherit",
  });
  if (result.error) die(`无法执行 ${command}: ${result.error.message}`);
  if (result.status !== 0) {
    die(
      options.failureMessage ??
        `${command} 执行失败（退出码 ${result.status ?? "unknown"}）`,
    );
  }
}

function envOr(name: string, fallback: string): string {
  return process.env[name] || fallback;
}

function createWindowsPathBridge(): WindowsPathBridge {
  const candidates: string[] = [];
  if (process.env.MSYS2_ROOT) {
    candidates.push(
      path.join(process.env.MSYS2_ROOT, "usr", "bin", "cygpath.exe"),
    );
  }
  candidates.push("C:\\msys64\\usr\\bin\\cygpath.exe", "cygpath.exe");
  const cygpath = candidates.find((candidate) =>
    commandSucceeds(candidate, ["-u", "."])
  );
  if (!cygpath) {
    die(
      "未找到 MSYS2 cygpath。请设置 MSYS2_ROOT，或安装到 C:\\msys64；" +
        "本脚本的 Windows 分支必须在 MSYS2 环境中运行。",
    );
  }
  return {
    cygpath,
    toMsys: (pathname) => capture(cygpath, ["-u", pathname]),
    toMixed: (pathname) => capture(cygpath, ["-m", pathname]),
    toWindows: (pathname) => capture(cygpath, ["-w", pathname]),
  };
}

function resolveConfiguredPath(
  pathname: string,
  windows?: WindowsPathBridge,
): string {
  const nativePath = windows ? windows.toWindows(pathname) : pathname;
  return path.resolve(nativePath);
}

function createContext(parsed: ParsedArgs): BuildContext {
  const windows = BUILD_PLATFORM === "windows"
    ? createWindowsPathBridge()
    : undefined;
  const macArch = BUILD_PLATFORM === "macos"
    ? HOST_ARCH
    : undefined;

  let archivePlatform: string;
  let archFlag: "--x64-build" | "--arm64-build";
  let gnOut: string;
  let runtimeLib: string;
  let pythonBin: string;
  if (BUILD_PLATFORM === "linux") {
    archivePlatform = "linux64";
    archFlag = "--x64-build";
    gnOut = "Release_GN_x64";
    runtimeLib = "libcef.so";
    pythonBin = envOr("PYTHON_BIN", "python3");
  } else if (BUILD_PLATFORM === "windows") {
    archivePlatform = "windows64";
    archFlag = "--x64-build";
    gnOut = "Release_GN_x64";
    runtimeLib = "libcef.dll";
    pythonBin = envOr("PYTHON_BIN", "python");
  } else {
    archivePlatform = macArch === "arm64" ? "macosarm64" : "macosx64";
    archFlag = macArch === "arm64" ? "--arm64-build" : "--x64-build";
    gnOut = macArch === "arm64"
      ? "Release_GN_arm64"
      : "Release_GN_x64";
    runtimeLib = "Chromium Embedded Framework.framework";
    pythonBin = envOr("PYTHON_BIN", "python3");
  }

  const cefBuild = resolveConfiguredPath(
    envOr("CEFBUILD", CHROMIUM_DIR),
    windows,
  );
  const cefSource = resolveConfiguredPath(
    envOr("CEF_SOURCE", path.join(THIRD_DIR, "cef")),
    windows,
  );
  const exportDir = process.env.CEF_EXPORT_ROOT
    ? path.join(
      resolveConfiguredPath(process.env.CEF_EXPORT_ROOT, windows),
      "cef-build",
    )
    : repoBuildDir("cef", { arch: macArch });
  const env: NodeJS.ProcessEnv = { ...process.env };

  if (BUILD_PLATFORM === "macos") {
    // 显式收敛到宿主架构的 Release 配置，避免复用 checkout 时
    // CEF_ENABLE_* / GN_OUT_CONFIGS 遗留值让 automate 选错 out 目录。
    const enableName = macArch === "x86_64" ? "AMD64" : "ARM64";
    const disableName = macArch === "x86_64" ? "ARM64" : "AMD64";
    delete env[`CEF_ENABLE_${disableName}`];
    env[`CEF_ENABLE_${enableName}`] = "1";
    env.GN_OUT_CONFIGS = gnOut;
    log(`宿主架构: ${macArch}`);
    log(`GN 输出目录: out/${gnOut}   distrib 平台名: ${archivePlatform}`);
    log(
      `gn_args 放行: CEF_ENABLE_${enableName}=1   GN_OUT_CONFIGS=${gnOut}`,
    );
  }

  return {
    clean: parsed.clean,
    macArch,
    archivePlatform,
    archFlag,
    gnOut,
    runtimeLib,
    pythonBin,
    cefBuild,
    cefSource,
    exportDir,
    env,
    noHistory: envOr("NO_HISTORY", "1"),
    gclientJobs: envOr("GCLIENT_JOBS", "4"),
    ninjaJobs: envOr("NINJA_JOBS", "16"),
    cefBranch: envOr("CEF_BRANCH", "8078"),
    cefRsArchiveVersion: envOr("CEF_RS_ARCHIVE_VERSION", "156.0.30"),
    windows,
    pgoFlags: [],
    distribFlags: [],
    updateFlags: [],
    incremental: false,
  };
}

function hostPath(ctx: BuildContext, pathname: string): string {
  return ctx.windows ? ctx.windows.toWindows(pathname) : pathname;
}

function ensureBuildDir(ctx: BuildContext): void {
  fs.mkdirSync(ctx.cefBuild, { recursive: true });
  log(`构建空间: ${ctx.cefBuild}`);
  log(`runtime 导出目录: ${ctx.exportDir}`);
}

/**
 * 构建空间的任何祖先目录都不得含 `node_modules`。
 *
 * chromium 树内的 TS 编译（`tools/typescript/ts_library.py`）用的是 node 模块解析：
 * 逐级向上遍历 `node_modules`，没有「仓库边界」概念。只要 checkout 落在一个 JS 仓库
 * 里，树内解析不到的裸 import 就会一路向上命中外部依赖，而官方独立 checkout 下它们
 * 本该解析失败。两种后果都会中断构建：
 *
 *   - 解析到不兼容的类型 → tsc 报错。如 `@types/esquery` 的
 *     `import { Node } from "estree"`（树内未 vendor `@types/estree`）命中仓库根后，
 *     `Node` 变成 estree 联合类型，与 `@typescript-eslint` 的 TSESTree 互不兼容。
 *   - 解析成功但文件在树外 → `ts_library.py` 的 `validateDefinitionDeps` 断言
 *     「Undeclared dependencies to definition files」。如 `@types/node` 依赖的
 *     `undici-types`：chromium 把树内那份裁剪成只剩 package.json（`types` 指向不存在的
 *     `index.d.ts`），解析在该层失败后继续向上，命中 `<repo>/node_modules/undici-types`。
 *
 * 注意这里没有「打存根挡住」的解法：树内被裁剪的 undici-types 本身就是一个解析失败的
 * 存根，TS 照样越过它继续向上；而能真正命中的存根又会变成未声明的 `.d.ts` 触发断言。
 * `preserveSymlinks: true` 也让「软链到仓外」无效——TS 按书写路径算祖先。唯一可靠的
 * 办法就是让构建空间物理上待在任何 `node_modules` 之外。
 */
function checkNoNodeModulesAncestor(ctx: BuildContext): void {
  const offenders: string[] = [];
  let dir = ctx.cefBuild;
  for (;;) {
    // 只有真装了包的 node_modules 才构成解析危险。空目录、或只剩 `.yarn-integrity`
    // /`.package-lock.json`/`.bin` 这类元数据的残留（常见于误在某层跑包管理器）无害：
    // 包名不可能以 `.` 开头（scoped 包以 `@` 开头），所以点条目一律不算。
    const candidate = path.join(dir, "node_modules");
    let populated = false;
    try {
      populated = fs.readdirSync(candidate)
        .some((entry) => !entry.startsWith("."));
    } catch {
      populated = false;
    }
    if (populated) offenders.push(candidate);
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  if (offenders.length === 0) return;
  die(
    `构建空间的祖先目录中存在 node_modules，chromium 树内 TS 编译会向上解析到它们：\n` +
      offenders.map((p) => `  ${p}`).join("\n") +
      `\n构建空间：${ctx.cefBuild}\n` +
      "请用 CEFBUILD 指向仓库外的目录（同卷 mv 可秒级迁移已有 checkout），例如：\n" +
      "  CEFBUILD=~/kabegame-cefbuild deno task build:chromium",
  );
}

function checkBuildDir(ctx: BuildContext): void {
  if (BUILD_PLATFORM === "windows") {
    log(
      "Windows/MSYS 分支：跳过 POSIX 符号链接检查，请确认构建根（默认 third\\chromium；" +
        "可由 CEFBUILD 覆盖）位于 NTFS 盘。",
    );
    return;
  }

  const testFile = path.join(ctx.cefBuild, ".symlink_test");
  const testLink = `${testFile}.lnk`;
  fs.rmSync(testFile, { force: true });
  fs.rmSync(testLink, { force: true });
  fs.writeFileSync(testFile, "");
  try {
    fs.symlinkSync(testFile, testLink);
    fs.rmSync(testFile, { force: true });
    fs.rmSync(testLink, { force: true });
    log("符号链接可用 ✓");
  } catch {
    fs.rmSync(testFile, { force: true });
    fs.rmSync(testLink, { force: true });
    die(
      `构建空间不支持符号链接（${ctx.cefBuild}）。` +
        "它必须是 ext4/APFS/HFS+ 等 POSIX 文件系统，不能是 exFAT/NTFS。",
    );
  }
}

/** automate-git 只 fetch `refs/heads/*`，所以固化点必须是分支，不能是游离提交。 */
const CEF_BUILD_BRANCH = "kabegame-build";

interface CefBuildCommit {
  /** 上游 pin（third/cef 的 HEAD）。 */
  head: string;
  /** 打着补丁的源码对应的 tree。 */
  tree: string;
  /** 构建提交：(head, tree) 的纯函数。 */
  commit: string;
}

/**
 * 算出 `third/cef` 当前打着补丁的源码对应的构建提交。
 *
 * 提交 = tree（临时 index 上 `read-tree HEAD` + `add -A`）+ 父提交（上游 pin）+ 固定的作者、
 * 日期（钉在上游 pin 的 committer date）与说明，所以 hash 只取决于 (上游 pin, 打补丁后的源码)：
 * 换机器、分支丢失后重算都得到同一个值。真编时它被固化成 {@link CEF_BUILD_BRANCH}，预编译包的
 * 名字 `cef@<前 9 位>` 也是它（kabegame-cef-builds 的 pack.ts 取那个分支），`--prebuilt` 据此找包。
 *
 * 走临时 index（`GIT_INDEX_FILE`）+ `commit-tree`：**不触碰工作区，也不动仓库真实的 index**，
 * 只往对象库里写对象、不建引用。
 */
function cefBuildCommit(ctx: BuildContext): CefBuildCommit {
  const head = capture("git", ["-C", ctx.cefSource, "rev-parse", "HEAD"], {
    env: ctx.env,
  });

  const dirty = capture("git", ["-C", ctx.cefSource, "status", "--porcelain"], {
    env: ctx.env,
  }).trim();
  if (!dirty) {
    die(
      [
        `third/cef 工作区没有任何 kabegame patch（当前就是上游 ${head.slice(0, 9)}）。`,
        "构建出来的 CEF 会缺少拖出、file: 访问等改动且不会报错，故在此拦下。",
        "请先套用 patch 系列：deno task patch cef",
      ].join("\n"),
    );
  }

  const indexFile = path.join(
    fs.mkdtempSync(path.join(os.tmpdir(), "kabegame-cef-index-")),
    "index",
  );
  const env = { ...ctx.env, GIT_INDEX_FILE: indexFile };

  try {
    run("git", ["-C", ctx.cefSource, "read-tree", head], { env });
    run("git", ["-C", ctx.cefSource, "add", "-A"], { env });
    const tree = capture("git", ["-C", ctx.cefSource, "write-tree"], { env });

    const pinDate = capture(
      "git",
      ["-C", ctx.cefSource, "show", "-s", "--format=%cI", head],
      { env: ctx.env },
    );
    const commitEnv = {
      ...env,
      GIT_AUTHOR_NAME: "kabegame-build",
      GIT_AUTHOR_EMAIL: "build@kabegame.invalid",
      GIT_AUTHOR_DATE: pinDate,
      GIT_COMMITTER_NAME: "kabegame-build",
      GIT_COMMITTER_EMAIL: "build@kabegame.invalid",
      GIT_COMMITTER_DATE: pinDate,
    };
    const commit = capture(
      "git",
      [
        "-C",
        ctx.cefSource,
        "commit-tree",
        tree,
        "-p",
        head,
        "-m",
        "kabegame: third-patches/cef series (auto-staged for automate-git)",
      ],
      { env: commitEnv },
    );
    return { head, tree, commit };
  } finally {
    fs.rmSync(path.dirname(indexFile), { recursive: true, force: true });
  }
}

/**
 * 把 `third/cef` 工作区里的 patch 固化成 {@link CEF_BUILD_BRANCH} 上的一个提交，返回其 hash。
 *
 * 为什么必须这么做:`automate-git.py` 对 chromium 树里的 cef 做的是 `git fetch` +
 * `git checkout <hash>`——**只认提交，不看工作区**。直接把 `rev-parse HEAD`（= 上游 pin）
 * 交给它，产出的 CEF 里一个 kabegame patch 都不会有，且全程零报错，极易误判。
 *
 * 历史上这靠人工维护一个 `kabegame-7827` fork 分支来满足，代价是 gitlink 指向只存在于
 * 本地的提交（别人 clone 后 `submodule update` 必然失败）。现在 `third/cef` pin 回官方
 * 上游，patch 走标准的 `third-patches/cef/` 系列，固化这一步由本函数在构建前自动完成。
 *
 * 提交本身由 {@link cefBuildCommit} 算出；这里只多建一个分支引用，构建前后 `git status` 完全一致。
 */
function stageCefPatchesAsCommit(ctx: BuildContext): string {
  const { head, tree, commit } = cefBuildCommit(ctx);

  // memo:分支已指向同一 (parent, tree) 时沿用旧提交。现算的提交日期是钉死的,源码不变 hash 就不变;
  // 但钉日期之前建的分支带的是当时的时间戳,hash 与现算的不同。automate-git 全凭 hash 判断
  // 「cef 变没变」,换成新 hash 会触发 src/cef 整删重拷与 ninja 大范围重编,所以源码相同就沿用旧身份。
  if (
    commandSucceeds(
      "git",
      ["-C", ctx.cefSource, "rev-parse", "--verify", "--quiet", `${CEF_BUILD_BRANCH}^`],
      { env: ctx.env },
    )
  ) {
    const [prev, prevParent, prevTree] = capture(
      "git",
      [
        "-C",
        ctx.cefSource,
        "rev-parse",
        CEF_BUILD_BRANCH,
        `${CEF_BUILD_BRANCH}^`,
        `${CEF_BUILD_BRANCH}^{tree}`,
      ],
      { env: ctx.env },
    ).split("\n");
    if (prevParent === head && prevTree === tree) {
      log(
        `CEF patch 未变,复用已固化提交 ${prev.slice(0, 9)}(分支 ${CEF_BUILD_BRANCH})`,
      );
      return prev;
    }
  }

  run(
    "git",
    ["-C", ctx.cefSource, "branch", "-f", CEF_BUILD_BRANCH, commit],
    { env: ctx.env },
  );
  log(`CEF patch 已固化到分支 ${CEF_BUILD_BRANCH}: ${commit.slice(0, 9)}`);
  return commit;
}

function prepareCefReference(ctx: BuildContext): void {
  if (!fs.existsSync(ctx.cefSource) || !fs.statSync(ctx.cefSource).isDirectory()) {
    die(
      `CEF 源码不存在: ${ctx.cefSource}（请先 git submodule update --init third/cef）`,
    );
  }
  if (
    !commandSucceeds("git", [
      "-C",
      ctx.cefSource,
      "rev-parse",
      "--is-inside-work-tree",
    ], { env: ctx.env })
  ) {
    die(`third/cef 不是有效的 Git checkout: ${ctx.cefSource}`);
  }

  ctx.cefSourceCommit = stageCefPatchesAsCommit(ctx);
  ctx.cefSourceUrl = ctx.windows
    ? ctx.windows.toMixed(ctx.cefSource)
    : ctx.cefSource;

  // 增量构建可能已有官方 CEF checkout；把 origin 校正到仓库内 fork，automate 随后
  // 会 fetch 当前提交并在需要时重拷贝 chromium/src/cef，避免漏掉 Kabegame patch。
  const checkout = path.join(ctx.cefBuild, "chromium_git", "cef");
  if (
    commandSucceeds(
      "git",
      ["-C", checkout, "rev-parse", "--is-inside-work-tree"],
      { env: ctx.env },
    )
  ) {
    run(
      "git",
      ["-C", checkout, "remote", "set-url", "origin", ctx.cefSourceUrl],
      { env: ctx.env },
    );
  }

  log(`CEF 源码引用: ${ctx.cefSource}`);
  log(`CEF 源码提交: ${ctx.cefSourceCommit}`);
}

function writeGclientShims(ctx: BuildContext): void {
  const shimDir = path.join(ctx.cefBuild, "shim");
  const depotToolsDir = path.join(ctx.cefBuild, "depot_tools");
  const gclientForShell = ctx.windows
    ? ctx.windows.toMsys(path.join(depotToolsDir, "gclient"))
    : path.join(depotToolsDir, "gclient");
  const shellShim = `#!/usr/bin/env bash
args=("$@")
case "\${1:-}" in sync|revert) args+=(--jobs ${ctx.gclientJobs}) ;; esac
exec "${gclientForShell}" "\${args[@]}"
`;
  const shellShimPath = path.join(shimDir, "gclient");
  fs.writeFileSync(shellShimPath, shellShim);
  fs.chmodSync(shellShimPath, 0o755);

  if (ctx.windows) {
    const gclientBat = hostPath(
      ctx,
      path.join(depotToolsDir, "gclient.bat"),
    );
    fs.writeFileSync(
      path.join(shimDir, "gclient.bat"),
      `@echo off\r
setlocal\r
if /I "%~1"=="sync" goto with_jobs\r
if /I "%~1"=="revert" goto with_jobs\r
call "${gclientBat}" %*\r
exit /b %ERRORLEVEL%\r
:with_jobs\r
call "${gclientBat}" %* --jobs ${ctx.gclientJobs}\r
exit /b %ERRORLEVEL%\r
`,
    );
  }
}

function setupEnv(ctx: BuildContext): void {
  const tmpDir = path.join(ctx.cefBuild, "tmp");
  const cacheDir = path.join(ctx.cefBuild, "cache");
  const depotToolsDir = path.join(ctx.cefBuild, "depot_tools");
  const shimDir = path.join(ctx.cefBuild, "shim");
  for (const dirname of [
    tmpDir,
    cacheDir,
    depotToolsDir,
    path.join(ctx.cefBuild, "automate"),
    shimDir,
  ]) {
    fs.mkdirSync(dirname, { recursive: true });
  }

  // 避免 Chromium 临时文件和 vpython/gsutil 缓存写满系统 tmpfs 或用户缓存盘。
  ctx.env.TMPDIR = ctx.windows ? ctx.windows.toMsys(tmpDir) : tmpDir;
  ctx.env.XDG_CACHE_HOME = ctx.windows
    ? ctx.windows.toMsys(cacheDir)
    : cacheDir;
  if (ctx.windows) {
    const tmpWin = hostPath(ctx, tmpDir);
    ctx.env.TMP = tmpWin;
    ctx.env.TEMP = tmpWin;
    ctx.env.DEPOT_TOOLS_WIN_TOOLCHAIN ||= "0";
    ctx.env.GYP_MSVS_VERSION ||= "2026";
    if (ctx.env.GYP_MSVS_VERSION === "2026") {
      ctx.env.vs2026_install ||=
        "D:\\Applications\\Microsoft Visual Studio\\18\\Community";
    }
    delete ctx.env.GYP_MSVS_OVERRIDE_PATH;
    log(`VS toolchain: GYP_MSVS_VERSION=${ctx.env.GYP_MSVS_VERSION}`);
    if (ctx.env.vs2026_install) {
      log(`VS 2026 install: ${ctx.env.vs2026_install}`);
    }
  }

  writeGclientShims(ctx);
  ctx.env.PATH = [shimDir, depotToolsDir, ctx.env.PATH ?? ""]
    .filter(Boolean)
    .join(path.delimiter);
  ctx.env.CEF_USE_GN = "1";
  // DEPOT_TOOLS_UPDATE 的缺省值在 bootstrap 里定（要等 depot_tools 就位才能判断），见
  // configureDepotToolsUpdate。
  ctx.env.NINJA_CORE_LIMIT = ctx.ninjaJobs;
}

/** 当前 CEF 钉住的 depot_tools 提交（`CHROMIUM_BUILD_COMPATIBILITY.txt` 的 `depot_tools_checkout`）。 */
function pinnedDepotToolsCommit(ctx: BuildContext): string | null {
  try {
    const text = fs.readFileSync(
      path.join(ctx.cefSource, "CHROMIUM_BUILD_COMPATIBILITY.txt"),
      "utf8",
    );
    return /'depot_tools_checkout'\s*:\s*'([0-9a-f]{40})'/.exec(text)?.[1] ??
      null;
  } catch {
    return null;
  }
}

/**
 * 定 `DEPOT_TOOLS_UPDATE` 的缺省值（调用方显式设了就以调用方为准）。
 *
 * automate-git.py 每次运行先跑 `update_depot_tools`：把 depot_tools 切到 origin/main，再按
 * 最新的 cipd 清单联网下载一遍工具；随后又把它切回 CEF 钉住的 `depot_tools_checkout`，
 * 钉住的版本用到工具时再按自己的清单下载一遍。depot_tools 已经停在钉住的提交上时，这一来一回
 * 没有任何效果，只是每次构建都联网两趟，网络不好时卡在 `cipd ensure` 上不动。
 *
 * 所以：钉住的提交本地已经有、且 cipd 工具引导过（`.cipd_bin` 在）就缺省跳过；首次、
 * 升级 CEF 后钉住的提交本地还没有、或读不出钉住的提交时，才缺省更新。跳过时 automate-git 仍会
 * `git checkout <钉住的提交>`：已经在上面是空操作，不在上面（比如上一次构建卡在自更新时被中断，
 * depot_tools 留在了 origin/main）也只是一次本地切换。
 */
function configureDepotToolsUpdate(ctx: BuildContext): void {
  if (ctx.env.DEPOT_TOOLS_UPDATE) {
    log(`depot_tools 自更新: DEPOT_TOOLS_UPDATE=${ctx.env.DEPOT_TOOLS_UPDATE}（调用方指定）`);
    return;
  }
  const depotToolsDir = path.join(ctx.cefBuild, "depot_tools");
  const pinned = pinnedDepotToolsCommit(ctx);
  const hasPinned = pinned !== null && commandSucceeds(
    "git",
    ["-C", depotToolsDir, "cat-file", "-e", `${pinned}^{commit}`],
    { env: ctx.env },
  );
  const bootstrapped = fs.existsSync(path.join(depotToolsDir, ".cipd_bin"));
  if (hasPinned && bootstrapped) {
    ctx.env.DEPOT_TOOLS_UPDATE = "0";
    log(
      `depot_tools 本地已有钉住的提交 ${pinned.slice(0, 9)}，跳过自更新（要强制更新设 DEPOT_TOOLS_UPDATE=1）`,
    );
    return;
  }
  ctx.env.DEPOT_TOOLS_UPDATE = "1";
  log(
    `depot_tools 需要更新（钉住的提交 ${pinned?.slice(0, 9) ?? "读不出"}${
      pinned && !hasPinned ? " 本地没有" : ""
    }${bootstrapped ? "" : "，cipd 工具未引导"}）`,
  );
}

function isExecutable(pathname: string): boolean {
  try {
    fs.accessSync(pathname, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function bootstrap(ctx: BuildContext): void {
  const depotToolsDir = path.join(ctx.cefBuild, "depot_tools");
  const hasGclient = isExecutable(path.join(depotToolsDir, "gclient")) ||
    fs.existsSync(path.join(depotToolsDir, "gclient.bat"));
  if (!hasGclient) {
    log("拉取 depot_tools...");
    // 不能浅克隆：automate-git.py 会把 depot_tools 切到
    // CHROMIUM_BUILD_COMPATIBILITY.txt 里钉住的 depot_tools_checkout，那个提交很少正好是
    // 分支 tip。--depth 1 的克隆里它不存在，`git checkout --force <hash>` 直接 exit 128
    // （报 CalledProcessError，不说是对象缺失）。
    run(
      "git",
      [
        "clone",
        "https://chromium.googlesource.com/chromium/tools/depot_tools.git",
        depotToolsDir,
      ],
      { env: ctx.env },
    );
  } else if (fs.existsSync(path.join(depotToolsDir, ".git", "shallow"))) {
    // 已有的浅克隆（旧版本脚本留下的）补齐历史，同样是为了钉住的提交能 checkout。
    log("depot_tools 是浅克隆，补齐历史...");
    run("git", ["-C", depotToolsDir, "fetch", "--unshallow"], {
      env: ctx.env,
    });
  }
  configureDepotToolsUpdate(ctx);

  const automatePy = path.join(ctx.cefBuild, "automate", "automate-git.py");
  if (!fs.existsSync(automatePy)) {
    log("下载 automate-git.py...");
    run(
      "curl",
      [
        "-fSL",
        "https://raw.githubusercontent.com/chromiumembedded/cef/master/tools/automate/automate-git.py",
        "-o",
        automatePy,
      ],
      { env: ctx.env },
    );
  }
}

// ===== macOS SDK 档位 =====
//
// Chromium 的 macOS clang-module 依赖图按 Xcode 版本分档维护，而
// build/config/c++/modules.gni 的 xcode_version_buckets 至今只有 [2600]（主干亦然，
// build/modules/ 下只有 mac_xcode2600），mac_sdk.gni 的 mac_sdk_official_version 是 26.x。
// Xcode 27 的 SDK 把 math.h 改成经 clang 的 float.h 引 _Builtin_float，而手工维护的那张
// 图里 _DarwinFoundation1 缺这条边，叠加 -fno-implicit-modules ⇒ DarwinFoundation1.pcm
// 直接编不出来。升 CEF 分支绕不开：156 和主干这两处配置与 149 完全一致。
//
// find_sdk.py 只扫 $(xcode-select -p) 下的 SDK，Xcode 原地升级后旧 SDK 就没了。于是在
// 选中的 SDK 超纲时显式钉 mac_sdk_path 到机器上仍在范围内的那份（Command Line Tools 的
// SDKs 目录通常留着旧版）。mac_bin_path 仍取当前 Xcode 的，新 linker/libtool 配旧 SDK 没问题。
const MAC_SDK_MAX_MAJOR = 26;

interface MacSdk {
  path: string;
  version: [number, number];
}

/** 按 find_sdk.py 的口径列目录下带版本号的 SDK（忽略 MacOSX.sdk 这类符号链接），版本升序。 */
function listMacSdks(dir: string): MacSdk[] {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .flatMap((name) => {
      const matched = /^MacOSX(\d+)\.(\d+)\.sdk$/.exec(name);
      if (!matched) return [];
      const version: [number, number] = [
        Number(matched[1]),
        Number(matched[2]),
      ];
      return [{ path: path.join(dir, name), version }];
    })
    .sort((a, b) => a.version[0] - b.version[0] || a.version[1] - b.version[1]);
}

function macSdkLabel(sdk: MacSdk | undefined): string {
  return sdk ? `MacOSX${sdk.version[0]}.${sdk.version[1]}` : "未知";
}

/** 需要显式钉住的 SDK；Xcode 选中的那份已在支持范围内则返回 undefined（保持默认行为）。 */
function resolveMacSdkPath(): string | undefined {
  const override = process.env.MAC_SDK_PATH;
  if (override) {
    if (!fs.existsSync(override)) {
      die(`MAC_SDK_PATH 指向的 SDK 不存在: ${override}`);
    }
    return override;
  }

  const xcodeSdkDir = path.join(
    capture("xcode-select", ["-p"]),
    "Platforms/MacOSX.platform/Developer/SDKs",
  );
  const xcodeSdks = listMacSdks(xcodeSdkDir);
  // find_sdk.py 取的是 >= mac_sdk_min 里版本最低的一份
  const selected = xcodeSdks[0];
  if (selected && selected.version[0] <= MAC_SDK_MAX_MAJOR) return undefined;

  const usable = [
    ...xcodeSdks,
    ...listMacSdks("/Library/Developer/CommandLineTools/SDKs"),
  ].filter((sdk) => sdk.version[0] <= MAC_SDK_MAX_MAJOR);
  const fallback = usable.at(-1);
  if (!fallback) {
    die(
      `Xcode 选中的 SDK 是 ${macSdkLabel(selected)}，超出 Chromium 支持的 ` +
        `MacOSX${MAC_SDK_MAX_MAJOR}.x；机器上也找不到可用的旧 SDK。装一份带旧 SDK 的 ` +
        "Command Line Tools，或用 MAC_SDK_PATH=/path/to/MacOSX26.x.sdk 指定。",
    );
  }
  log(
    `Xcode 选中的 ${macSdkLabel(selected)} SDK 超出 Chromium 支持范围，改用 ` +
      fallback.path,
  );
  return fallback.path;
}

// Xcode 26 起 Metal 编译器不再随 Xcode 一起装，改成按需下载的组件，而且每升一次 Xcode 就要
// 重下一次；XcodeDefault.xctoolchain 里的 metal 只是个会报错的壳子。缺它要等到 ANGLE 编
// mtl_internal_shaders_autogen.metal 才炸，那时同步已经跑完、上千步也编完了，报错还埋在几千行
// ninja 日志中间，所以提前拦一道。
function checkMacMetalToolchain(): void {
  if (BUILD_PLATFORM !== "macos") return;
  const result = spawnSync("xcodebuild", ["-showComponent", "MetalToolchain"], {
    shell: false,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
  // 更早的 Xcode 没有 -showComponent，那些版本 metal 随工具链安装，跳过即可
  if (result.error || result.status !== 0) return;
  if (/Status:\s*installed/i.test(result.stdout)) return;
  die(
    "Metal Toolchain 未安装，ANGLE 的 .metal 着色器无法编译。先执行：\n" +
      "  xcodebuild -downloadComponent MetalToolchain\n" +
      "（几 GB，每次升级 Xcode 后都要重新下载）",
  );
}

function configureGnArgs(ctx: BuildContext): void {
  // CEF 8078 的 gn_args.py 硬性要求 optimize_webui=true、enable_widevine=true，
  // //cef/BUILD.gn 还有 assert 兜底，不能在这里覆盖。NaCl 已从 Chromium 149 移除，
  // 也不能再写 enable_nacl。official build 默认启用 PGO，全量 checkout 通过
  // --with-pgo-profiles 下载。
  let defines = "proprietary_codecs=true ffmpeg_branding=Chrome";
  if (BUILD_PLATFORM === "linux") defines += " use_sysroot=true";
  defines += " is_official_build=true optimize_for_size=true symbol_level=0";
  if (BUILD_PLATFORM === "linux") defines += " use_cups=false";
  if (BUILD_PLATFORM === "macos") {
    // 引号是给 gn_args.py 的 shlex.split 分词用的（路径含空格时必需），它随后会被
    // ParseValue 剥掉、由 FormatValue 在写 args.gn 时补回。
    //
    // 156 起 //build/config/mac:sdk_inputs 把 SDK 里的几个 .defs 声明成 action 的
    // outputs，GN 要求 outputs 落在 root_build_dir 之内，SDK 的绝对路径直接报
    // 「File is not inside output directory」。不钉 SDK 时 sdk_info.py 的做法是在
    // out/<配置>/sdk/xcode_links/ 下建符号链接、再用源码绝对路径引用，这里照做：
    // 链接放 sdk/kabegame_links/（不和它的 xcode_links 抢目录），由 ensureMacSdkLink
    // 在 gn gen 之前建好。
    const macSdkPath = resolveMacSdkPath();
    if (macSdkPath) {
      const rel = `out/${ctx.gnOut}/sdk/kabegame_links/${path.basename(macSdkPath)}`;
      ctx.macSdkLink = {
        target: macSdkPath,
        link: path.join(chromiumSourceDir(ctx), rel),
      };
      defines += ` mac_sdk_path="//${rel}"`;
    }
  }

  ctx.env.GN_DEFINES = defines;
  // 不传 --distrib-subdir-suffix:只有一套档位,distrib 目录名就是无后缀的
  // cef_binary_<ver>_<platform>_minimal(findDistrib 按同一公式匹配)。
  ctx.distribFlags = ["--minimal-distrib-only", "--no-distrib-docs"];
  ctx.pgoFlags = ["--with-pgo-profiles"];
  log(`GN_DEFINES=${ctx.env.GN_DEFINES}`);
}

/** 建（或改指）输出目录里指向回退 SDK 的符号链接；不钉 SDK 时什么都不做。 */
function ensureMacSdkLink(ctx: BuildContext): void {
  const pin = ctx.macSdkLink;
  if (!pin) return;
  fs.mkdirSync(path.dirname(pin.link), { recursive: true });
  let current: string | undefined;
  try {
    current = fs.readlinkSync(pin.link);
  } catch {
    current = undefined;
  }
  if (current === pin.target) return;
  if (current !== undefined) fs.unlinkSync(pin.link);
  fs.symlinkSync(pin.target, pin.link);
  log(`SDK 链接: ${pin.link} -> ${pin.target}`);
}

function chromiumSourceDir(ctx: BuildContext): string {
  return path.join(
    ctx.cefBuild,
    "chromium_git",
    "chromium",
    "src",
  );
}

/**
 * src 目录存在不等于 checkout 可用：automate-git 在 `gclient sync` 之前就 `git init` 出了
 * 空的 `chromium/src`，同步阶段中断（代理断流等）之后目录仍在。只看目录会让下一次运行走增量、
 * 传 `--no-chromium-update` 跳过同步，直接进编译并以莫名其妙的方式失败。以树根的 `BUILD.gn`
 * 为准：有它才说明 src 真的 checkout 出来了。
 */
function hasChromiumCheckout(ctx: BuildContext): boolean {
  return fs.existsSync(path.join(chromiumSourceDir(ctx), "BUILD.gn"));
}

function configureUpdate(ctx: BuildContext): void {
  if (ctx.clean || !hasChromiumCheckout(ctx)) {
    log(
      ctx.clean
        ? "强制全量 checkout (--clean)"
        : "首次：全量 checkout（会拉取数十 G，耗时较长）",
    );
    ctx.updateFlags = ["--force-clean"];
  } else {
    log("增量：复用 Chromium checkout;patch 未变时跳过重编,仅重打包 + 导出");
    // 不传 --force-cef-update:cef 变没变交给 automate-git 的 hash 比对判断
    // (staged commit 已由 memo 保证「内容相同 ⇒ hash 相同」,比对才有意义)。
    // 保留 --force-build:进 build 段会先跑 gclient_hook(gn gen,GN_DEFINES 改动
    // 因此仍然生效),ninja 无脏文件时是秒级 no-op,还兜底上次编译中断的残缺 out。
    // 保留 --force-distrib:make_distrib+导出只有分钟级,保证导出规则改动
    // (如 locale 白名单)不用重编也能生效。
    ctx.updateFlags = [
      "--no-chromium-update",
      "--force-build",
      "--force-distrib",
    ];
    ctx.incremental = true;
  }
}

function ensurePgoProfile(ctx: BuildContext): void {
  // 增量构建不会重跑负责 PGO profile 的 gclient hook，这里按
  // chrome/build/<target>.pgo.txt 幂等补齐；全量构建在源码尚未 checkout 出来时
  // 直接返回，仍交给 --with-pgo-profiles。
  const sourceDir = chromiumSourceDir(ctx);
  if (!hasChromiumCheckout(ctx)) return;

  let pgoTarget: string;
  if (BUILD_PLATFORM === "macos") {
    pgoTarget = ctx.macArch === "x86_64" ? "mac" : "mac-arm";
  } else if (BUILD_PLATFORM === "linux") {
    pgoTarget = "linux";
  } else {
    pgoTarget = "win64";
  }

  const stateFile = path.join(
    sourceDir,
    "chrome",
    "build",
    `${pgoTarget}.pgo.txt`,
  );
  if (!fs.existsSync(stateFile)) {
    log(
      `跳过 PGO 预取：未找到状态文件 ${stateFile}（profile 名未知，交给 automate 处理）`,
    );
    return;
  }
  const profileName = fs.readFileSync(stateFile, "utf8").replace(/\s/g, "");
  const profilePath = path.join(
    sourceDir,
    "chrome",
    "build",
    "pgo_profiles",
    profileName,
  );
  if (fs.existsSync(profilePath)) {
    log(`PGO profile 已就位（${pgoTarget}）: ${profileName}`);
    return;
  }

  log(`下载 PGO profile（${pgoTarget}）: ${profileName}`);
  run(
    ctx.pythonBin,
    [
      hostPath(ctx, path.join(sourceDir, "tools", "update_pgo_profiles.py")),
      `--target=${pgoTarget}`,
      "update",
      "--gs-url-base=chromium-optimization-profiles/pgo_profiles",
    ],
    {
      env: ctx.env,
      failureMessage:
        `PGO profile 下载失败（${pgoTarget}）。` +
        "profile 缺失会让 official build 直接失败,必须补齐。",
    },
  );
  if (!fs.existsSync(profilePath)) {
    die(
      `PGO profile 下载后仍缺失: ${profilePath}\n` +
        "profile 缺失会让 official build 直接失败,必须补齐。",
    );
  }
  log("PGO profile 下载完成 ✓");
}

function copyPath(source: string, destination: string): void {
  fs.cpSync(source, destination, {
    recursive: true,
    dereference: false,
    preserveTimestamps: true,
    verbatimSymlinks: true,
  });
}

function copyDirectoryContents(source: string, destination: string): void {
  for (const entry of fs.readdirSync(source)) {
    copyPath(path.join(source, entry), path.join(destination, entry));
  }
}

/** 导出期被 locale 白名单剔除的条目数,仅用于日志。 */
let droppedLocales = 0;

/**
 * 拷贝 CEF 运行时,途中按白名单剔除用不到的 locale(见 scripts/cef-locales.ts)。
 * 全量 228 个 locale 约 52MB,应用只可能显示其中 5 种;在导出期就不导出,
 * `cef-build` 本身与后续所有消费者(dev 直链、tauri 打包)就都是瘦的。
 *
 * 两种排布分别处理:
 * - macOS:framework 内 `Resources/<locale>.lproj/`
 * - Linux/Windows:扁平 `locales/<locale>.pak`
 *
 * 除 locale 外一律原样拷贝,符号链接保持 verbatim(framework 的 `Versions/Current → A`
 * 等内部链接不能被 deref,否则 200MB+ 的二进制会被复制成两份)。
 */
function copyRuntimeTree(source: string, destination: string): void {
  const stat = fs.lstatSync(source);
  if (stat.isSymbolicLink()) {
    fs.symlinkSync(fs.readlinkSync(source), destination);
    return;
  }
  if (!stat.isDirectory()) {
    copyPath(source, destination);
    return;
  }
  fs.mkdirSync(destination, { recursive: true });
  const inLocalesDir = path.basename(source) === "locales";
  for (const entry of fs.readdirSync(source)) {
    // .lproj 只出现在 framework 的 Resources/ 下,.pak 的判断则限定在 locales/ 内
    // ——否则会误伤同层的 resources.pak / chrome_100_percent.pak。
    if (
      isDroppedMacOSLproj(entry) || (inLocalesDir && isDroppedLocalePak(entry))
    ) {
      droppedLocales++;
      continue;
    }
    copyRuntimeTree(path.join(source, entry), path.join(destination, entry));
  }
  fs.utimesSync(destination, stat.atime, stat.mtime);
}

function copyRuntimeDirectoryContents(source: string, destination: string): void {
  for (const entry of fs.readdirSync(source)) {
    copyRuntimeTree(path.join(source, entry), path.join(destination, entry));
  }
}

/** 目录改名，撞上 Windows 的文件占用就退避重试（最后一次仍失败则照常抛出）。 */
function renameWithRetry(from: string, to: string): void {
  const delaysMs = [0, 1000, 3000, 5000, 10000, 20000];
  for (let i = 0; i < delaysMs.length; i++) {
    if (delaysMs[i] > 0) {
      log(`导出目录改名被占用，${delaysMs[i] / 1000}s 后重试(${i}/${
        delaysMs.length - 1
      })...`);
      Atomics.wait(
        new Int32Array(new SharedArrayBuffer(4)),
        0,
        0,
        delaysMs[i],
      );
    }
    try {
      fs.renameSync(from, to);
      return;
    } catch (err) {
      if (i === delaysMs.length - 1) throw err;
    }
  }
}

function exportCefRuntime(ctx: BuildContext, distrib: string): void {
  const tmpDir = `${ctx.exportDir}.tmp`;
  let frameworkDir: string | undefined;
  if (BUILD_PLATFORM === "macos") {
    frameworkDir = path.join(
      chromiumSourceDir(ctx),
      "out",
      ctx.gnOut,
      ctx.runtimeLib,
    );
    if (!fs.existsSync(frameworkDir) || !fs.statSync(frameworkDir).isDirectory()) {
      die(`CEF build 缺少 framework: ${frameworkDir}`);
    }
  } else {
    for (const dirname of ["Release", "Resources"]) {
      const required = path.join(distrib, dirname);
      if (!fs.existsSync(required) || !fs.statSync(required).isDirectory()) {
        die(`CEF distrib 缺少 ${dirname}/: ${distrib}`);
      }
    }
  }

  log(`导出 cef-rs runtime: ${ctx.exportDir}`);
  fs.rmSync(tmpDir, { recursive: true, force: true });
  fs.mkdirSync(tmpDir, { recursive: true });

  // cef-dll-sys 需要扁平 runtime：Linux/Windows 把 distrib 的 Release/Resources
  // 内容拷到根层；macOS framework 必须取 GN build output（不是 distrib），其余
  // headers/cmake/libcef_dll 仍取 distrib。framework 内的相对符号链接必须原样保留。
  // copyRuntimeTree 途中剔除非白名单 locale(见 scripts/cef-locales.ts);
  // headers/cmake/libcef_dll 那些不含 locale,继续走普通 copyPath。
  droppedLocales = 0;
  if (frameworkDir) {
    copyRuntimeTree(frameworkDir, path.join(tmpDir, ctx.runtimeLib));
  } else {
    copyRuntimeDirectoryContents(path.join(distrib, "Release"), tmpDir);
    copyRuntimeDirectoryContents(path.join(distrib, "Resources"), tmpDir);
  }

  for (
    const item of [
      "CMakeLists.txt",
      "cmake",
      "include",
      "libcef_dll",
      "CREDITS.html",
    ]
  ) {
    const source = path.join(distrib, item);
    if (!fs.existsSync(source)) die(`CEF distrib 缺少 ${item}: ${distrib}`);
    copyPath(source, path.join(tmpDir, item));
  }

  fs.writeFileSync(
    path.join(tmpDir, "archive.json"),
    `{
  "type": "minimal",
  "name": "cef_binary_${ctx.cefRsArchiveVersion}+${ctx.archivePlatform}_minimal",
  "sha1": "0000000000000000000000000000000000000000"
}
`,
  );

  const runtimePath = path.join(tmpDir, ctx.runtimeLib);
  // 回退 locale 必须活过白名单过滤:CEF 匹配不到系统语言时用它,缺失会启动报错。
  if (BUILD_PLATFORM === "macos") {
    if (!fs.existsSync(runtimePath) || !fs.statSync(runtimePath).isDirectory()) {
      die(`导出失败: ${runtimePath} 不存在`);
    }
    const fallback = path.join(
      runtimePath,
      "Versions",
      "A",
      "Resources",
      MACOS_CEF_FALLBACK_LPROJ,
      "locale.pak",
    );
    if (!fs.existsSync(fallback)) {
      die(`导出失败: 缺少回退 locale ${MACOS_CEF_FALLBACK_LPROJ}: ${fallback}`);
    }
  } else {
    if (!fs.existsSync(runtimePath) || !fs.statSync(runtimePath).isFile()) {
      die(`导出失败: ${runtimePath} 不存在`);
    }
    const localesDir = path.join(tmpDir, "locales");
    if (!fs.existsSync(localesDir) || !fs.statSync(localesDir).isDirectory()) {
      die(`导出失败: ${localesDir} 不存在`);
    }
    const fallback = path.join(localesDir, CEF_FALLBACK_PAK);
    if (!fs.existsSync(fallback)) {
      die(`导出失败: 缺少回退 locale ${CEF_FALLBACK_PAK}: ${fallback}`);
    }
  }
  log(`locale 白名单已生效(剔除 ${droppedLocales} 个,见 scripts/cef-locales.ts)`);

  fs.rmSync(ctx.exportDir, { recursive: true, force: true });
  // Windows 上目录改名会因为「里面任何一个文件还被开着句柄」整体 EPERM —— 刚写完的
  // libcef.dll 有 282 MB，杀毒软件扫它的那几秒正好撞上。重试几次即可，不该让一次
  // 数小时的构建死在最后这一下改名上。
  renameWithRetry(tmpDir, ctx.exportDir);

  log("runtime 导出完成 ✓");
  log(
    `接入: export CEF_PATH="${ctx.exportDir}"   然后正常 deno task dev -c kabegame`,
  );
  if (ctx.windows) {
    log(
      `Windows PowerShell 接入: $env:CEF_PATH="${hostPath(ctx, ctx.exportDir)}"`,
    );
  }
}

function findDistrib(ctx: BuildContext): string | undefined {
  const distribRoot = path.join(
    chromiumSourceDir(ctx),
    "cef",
    "binary_distrib",
  );
  if (!fs.existsSync(distribRoot)) return undefined;
  const suffix = `_${ctx.archivePlatform}_minimal`;
  const matches = fs.readdirSync(distribRoot, { withFileTypes: true })
    .filter((entry) =>
      entry.isDirectory() && entry.name.startsWith("cef_binary_") &&
      entry.name.endsWith(suffix)
    )
    .map((entry) => entry.name)
    .sort();
  const selected = matches[matches.length - 1];
  return selected ? path.join(distribRoot, selected) : undefined;
}

function runWithTee(
  command: string,
  args: string[],
  logfile: string,
  env: NodeJS.ProcessEnv,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const logStream = fs.createWriteStream(logfile);
    const child = spawn(command, args, {
      cwd: ROOT,
      env,
      shell: false,
      stdio: ["inherit", "pipe", "pipe"],
    });
    let settled = false;
    const fail = (error: Error): void => {
      if (settled) return;
      settled = true;
      logStream.end(() => reject(error));
    };
    const tee = (chunk: Uint8Array): void => {
      process.stdout.write(chunk);
      logStream.write(chunk);
    };
    child.stdout?.on("data", tee);
    child.stderr?.on("data", tee);
    child.on("error", (error) => fail(error));
    child.on("close", (code) => {
      if (settled) return;
      settled = true;
      logStream.end(() => {
        if (code === 0) resolve();
        else reject(new Error(`${command} 执行失败（退出码 ${code ?? "unknown"}）`));
      });
    });
  });
}

// ===== 同步阶段的 mtime 保全 =====
//
// automate-git 判定「cef 变了」后的同步动作是 delete_directory(src/cef) + 整树重拷:
// 几万个文件不管内容变没变,mtime 全部刷新。ninja 按 mtime 判脏,被拷的 gni/头文件
// 又被 chromium 侧广泛引用,结果是内容零变化也能点着数万 target 的重编。
// 对策:同步前对相关文件快照 (sha1, mtime),同步后凡内容未变的写回原 mtime——
// 不需要预知 churn 具体来自哪一步(整拷/版本头重写/未来 automate 的新行为),
// 内容不变就一律兜住;内容真变的保留新 mtime,ninja 只走真实依赖锥。

interface MtimeSnap {
  size: number;
  mtimeMs: number;
  atimeMs: number;
  sha1: string;
}

function fileSha1(filePath: string): string {
  return createHash("sha1").update(fs.readFileSync(filePath)).digest("hex");
}

/** 递归收集普通文件(跳过 .git——不参与编译,几万 git 对象白算)。 */
function listFilesRecursive(root: string): string[] {
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === ".git") continue;
      const p = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(p);
      else if (entry.isFile()) out.push(p);
    }
  };
  walk(root);
  return out;
}

/**
 * 从 src/cef/patch/patches/*.patch 的 diff 头解析被 CEF patch 的 chromium 文件。
 * 当前流程(--no-chromium-update)里这些文件在同步阶段不会被碰,纳入快照纯属兜底:
 * 万一 automate 的 patch_updater 在别的分支被触发,revert/reapply 的 churn 也能恢复。
 */
function listPatchedChromiumFiles(ctx: BuildContext): string[] {
  const patchesDir = path.join(
    chromiumSourceDir(ctx),
    "cef",
    "patch",
    "patches",
  );
  if (!fs.existsSync(patchesDir)) return [];
  const files = new Set<string>();
  for (const name of fs.readdirSync(patchesDir)) {
    if (!name.endsWith(".patch")) continue;
    const text = fs.readFileSync(path.join(patchesDir, name), "utf8");
    for (const m of text.matchAll(/^\+\+\+ b\/(.+)$/gm)) {
      files.add(path.join(chromiumSourceDir(ctx), m[1]));
    }
  }
  return [...files];
}

function takeCefMtimeSnapshot(ctx: BuildContext): Map<string, MtimeSnap> {
  const snapshot = new Map<string, MtimeSnap>();
  const cefSrcDir = path.join(chromiumSourceDir(ctx), "cef");
  const candidates = [
    ...(fs.existsSync(cefSrcDir) ? listFilesRecursive(cefSrcDir) : []),
    ...listPatchedChromiumFiles(ctx),
  ];
  for (const p of candidates) {
    let st: fs.Stats;
    try {
      st = fs.lstatSync(p);
    } catch {
      continue;
    }
    if (!st.isFile()) continue;
    snapshot.set(p, {
      size: st.size,
      mtimeMs: st.mtimeMs,
      atimeMs: st.atimeMs,
      sha1: fileSha1(p),
    });
  }
  return snapshot;
}

/** 同步后:内容未变的文件写回原 mtime;顺带把真实变更列出来(即将重编的依赖锥根)。 */
function restoreUnchangedMtimes(
  ctx: BuildContext,
  snapshot: Map<string, MtimeSnap>,
): void {
  let restored = 0;
  const changed: string[] = [];
  for (const [p, snap] of snapshot) {
    let st: fs.Stats;
    try {
      st = fs.lstatSync(p);
    } catch {
      changed.push(`${p} (已删除)`);
      continue;
    }
    if (!st.isFile()) continue;
    // mtime 与大小都没动 ⇒ 文件未被碰,跳过(免去重算 sha 的大头开销)
    if (st.mtimeMs === snap.mtimeMs && st.size === snap.size) continue;
    if (st.size === snap.size && fileSha1(p) === snap.sha1) {
      fs.utimesSync(p, new Date(snap.atimeMs), new Date(snap.mtimeMs));
      restored++;
    } else {
      changed.push(p);
    }
  }
  log(`mtime 保全: ${restored} 个文件同步后内容未变,已写回原 mtime`);
  if (changed.length > 0) {
    log(`真实变更 ${changed.length} 个(将按依赖锥重编):`);
    for (const p of changed.slice(0, 20)) {
      log(`  ${path.relative(chromiumSourceDir(ctx), p)}`);
    }
    if (changed.length > 20) log(`  ...等共 ${changed.length} 个`);
  }
}

/**
 * 同步阶段是否有事可做。memo 复用旧提交 + checkout 已停在该提交上时(纯 rerun 的
 * 常态),automate-git 的同步本来就是 no-op,阶段 A 与快照可以整个跳过。
 * src/cef 缺失时仍需同步(automate 会从 chromium_git/cef 重拷补齐)。
 */
function cefSyncNeeded(ctx: BuildContext): boolean {
  const cefCheckout = path.join(ctx.cefBuild, "chromium_git", "cef");
  const cefSrcDir = path.join(chromiumSourceDir(ctx), "cef");
  if (!fs.existsSync(cefSrcDir)) return true;
  if (
    !commandSucceeds(
      "git",
      ["-C", cefCheckout, "rev-parse", "--is-inside-work-tree"],
      { env: ctx.env },
    )
  ) {
    return true;
  }
  const current = capture(
    "git",
    ["-C", cefCheckout, "rev-parse", "HEAD"],
    { env: ctx.env },
  );
  if (current === ctx.cefSourceCommit) {
    log("cef checkout 已是目标提交,跳过同步阶段");
    return false;
  }
  return true;
}

async function runBuild(ctx: BuildContext): Promise<void> {
  const logfile = path.join(ctx.cefBuild, "build.log");
  log(`开始编译，日志: ${logfile}`);
  log("建议在 tmux/screen 里跑；official build 的 LTO 链接很吃内存，OOM 就在 ~/e 挂 swap。");

  const historyFlags: string[] = [];
  if (ctx.noHistory === "1") {
    historyFlags.push("--no-chromium-history");
    log("浅 checkout：仅拉当前分支 tip，不下完整 git 历史");
    if (!ctx.clean && fs.existsSync(chromiumSourceDir(ctx))) {
      log(
        "提示：若已有全量残包，切浅 checkout 可能报 'checkout is incorrect'，需带 --clean 重来",
      );
    }
  }

  const automatePy = path.join(ctx.cefBuild, "automate", "automate-git.py");
  const downloadDir = path.join(ctx.cefBuild, "chromium_git");
  const depotToolsDir = path.join(ctx.cefBuild, "depot_tools");
  if (!ctx.cefSourceUrl || !ctx.cefSourceCommit) {
    die("CEF 源码引用尚未准备完成");
  }
  // 默认 cefclient 在 Linux 会无条件包含 GTK 头，而 Chromium sysroot 没有 GTK；
  // cefsimple 没有该依赖，仍会把 libcef 全量拉着编，Windows 也能少构建额外 UI 目标。
  const args = [
    hostPath(ctx, automatePy),
    `--download-dir=${hostPath(ctx, downloadDir)}`,
    `--depot-tools-dir=${hostPath(ctx, depotToolsDir)}`,
    `--branch=${ctx.cefBranch}`,
    `--url=${ctx.cefSourceUrl}`,
    `--checkout=${ctx.cefSourceCommit}`,
    ctx.archFlag,
    "--no-debug-build",
    "--build-target=cefsimple",
    ...historyFlags,
    ...ctx.pgoFlags,
    ...ctx.distribFlags,
    ...ctx.updateFlags,
  ];

  try {
    // 增量且 cef checkout 与 staged commit 不一致时,拆两阶段跑:
    //   A. --no-build --no-distrib 只做同步(checkout、src/cef 整删重拷)
    //   B. 原参数再跑一次(此时 current==desired,同步全为 no-op,直接进编译+打包)
    // 两阶段之间做 mtime 保全,让 ninja 只看见真实变更。memo 命中且 checkout
    // 已就位时(最常见的纯 rerun)连阶段 A 都省掉——同步本来就无事可做。
    if (ctx.incremental && cefSyncNeeded(ctx)) {
      const syncLogfile = path.join(ctx.cefBuild, "sync.log");
      log(`同步阶段开始(日志: ${syncLogfile})`);
      const snapshot = takeCefMtimeSnapshot(ctx);
      log(`已快照 ${snapshot.size} 个文件的 (sha1, mtime)`);
      // automate-git.py 的 invalid_options_combination 把 --no-build/--force-build
      // 与 --no-distrib/--force-distrib 判为非法组合,而增量路径的 updateFlags 恒带
      // 这两个 --force-*(见 configureUpdate),所以阶段 A 必须先摘掉再加 --no-*。
      const syncArgs = args.filter(
        (a) => a !== "--force-build" && a !== "--force-distrib",
      );
      await runWithTee(
        ctx.pythonBin,
        [...syncArgs, "--no-build", "--no-distrib"],
        syncLogfile,
        ctx.env,
      );
      restoreUnchangedMtimes(ctx, snapshot);
    }
    if (ctx.macSdkLink && !ctx.incremental) {
      // 全量 checkout 会先整删 src，事先建的 SDK 链接留不住，而 gn gen 和 checkout 在
      // automate 的同一次运行里。拆开：先只同步，建好链接，再按增量参数编译。
      const syncLogfile = path.join(ctx.cefBuild, "sync.log");
      log(`同步阶段开始(日志: ${syncLogfile})`);
      await runWithTee(
        ctx.pythonBin,
        [...args, "--no-build", "--no-distrib"],
        syncLogfile,
        ctx.env,
      );
      ensureMacSdkLink(ctx);
      const buildArgs = args.filter((a) => a !== "--force-clean");
      buildArgs.push("--no-chromium-update", "--force-build", "--force-distrib");
      await runWithTee(ctx.pythonBin, buildArgs, logfile, ctx.env);
    } else {
      ensureMacSdkLink(ctx);
      await runWithTee(ctx.pythonBin, args, logfile, ctx.env);
    }
  } catch (error) {
    die(error instanceof Error ? error.message : String(error));
  }

  const output = findDistrib(ctx);
  if (!output) die(`未找到产物目录，检查日志: ${logfile}`);
  log("完成 ✓ 产物目录:");
  log(`  ${output}`);
  exportCefRuntime(ctx, output);
}

/** 预编译包所在的仓库：包挂在它的 Releases 上（打包见那个仓库的 pack.ts）。 */
const CEF_PREBUILT_REPO = "kabegame/kabegame-cef-builds";

interface ReleaseAsset {
  name: string;
  size: number;
  browser_download_url: string;
  /** GitHub 给附件算的摘要，形如 `sha256:<hex>`；老附件可能没有。 */
  digest?: string | null;
}

interface Release {
  tag_name: string;
  assets: ReleaseAsset[];
}

/** 宿主的 Rust 目标三元组，即预编译包名里的 `<target>`（pack.ts 取 `Deno.build.target`，值相同）。 */
function hostTargetTriple(): string {
  const arch = process.arch === "arm64"
    ? "aarch64"
    : process.arch === "x64"
    ? "x86_64"
    : die(`预编译 CEF 不支持这个架构：${process.arch}`);
  switch (process.platform) {
    case "darwin":
      return `${arch}-apple-darwin`;
    case "linux":
      return `${arch}-unknown-linux-gnu`;
    case "win32":
      return `${arch}-pc-windows-msvc`;
    default:
      return die(`预编译 CEF 不支持这个平台：${process.platform}`);
  }
}

/** 列出全部 Release（含预发布），新的在前。有 token 就带上，免得匿名 60 次 / 小时的限流。 */
async function listPrebuiltReleases(): Promise<Release[]> {
  const token = process.env.GH_TOKEN || process.env.GITHUB_TOKEN;
  const headers: Record<string, string> = {
    Accept: "application/vnd.github+json",
    "X-GitHub-Api-Version": "2022-11-28",
    ...(token ? { Authorization: `Bearer ${token}` } : {}),
  };
  const releases: Release[] = [];
  for (let page = 1;; page++) {
    const url =
      `https://api.github.com/repos/${CEF_PREBUILT_REPO}/releases?per_page=100&page=${page}`;
    const res = await fetch(url, { headers });
    if (!res.ok) {
      die(`读取 ${CEF_PREBUILT_REPO} 的 Releases 失败：HTTP ${res.status} ${await res.text()}`);
    }
    const batch = (await res.json()) as Release[];
    releases.push(...batch);
    if (batch.length < 100) return releases;
  }
}

async function sha256File(filePath: string): Promise<string> {
  const hash = createHash("sha256");
  for await (const chunk of fs.createReadStream(filePath)) hash.update(chunk as Buffer);
  return hash.digest("hex");
}

/**
 * PATH 上的 `tar` 是不是 libarchive 的 bsdtar（macOS 自带、Windows 的 System32 自带）。
 * 它能直接解 zip，GNU tar 不能——所以 zip 分支要据此分流。
 */
function tarIsBsd(): boolean {
  const result = spawnSync("tar", ["--version"], { encoding: "utf8" });
  if (result.error) return false;
  return /bsdtar|libarchive/i.test(`${result.stdout ?? ""}${result.stderr ?? ""}`);
}

/** PowerShell 的单引号字符串字面量（里面的单引号要翻倍）。 */
function quotePowerShell(value: string): string {
  return `'${value.replace(/'/g, "''")}'`;
}

interface PrebuiltFormat {
  /** 包名后缀。 */
  ext: string;
  /** 本机解得开这个格式吗。 */
  usable(): boolean;
  /** 把包解到 unpackDir（包里只有一个顶层 `cef-build/`）；archive 就在 unpackDir 的上一级。 */
  extract(archive: string, unpackDir: string, assetName: string): void;
}

/**
 * 预编译包的格式，按优先序。两种包内容相同：`.tar.zst` 小三成但要 zstd 命令，`.zip` 用各平台
 * 自带的工具就能解——CI 上因此不必为取 CEF 单独装 zstd。
 */
const PREBUILT_FORMATS: PrebuiltFormat[] = [
  {
    ext: ".tar.zst",
    usable: () =>
      commandSucceeds("zstd", ["--version"]) && commandSucceeds("tar", ["--version"]),
    extract(archive, unpackDir, assetName) {
      // 先用 zstd 解成 tar 再解包：bsdtar、GNU tar、Windows 自带 tar 直接读 zstd 的能力不一。
      const tarFile = archive.slice(0, -".zst".length);
      run("zstd", ["-d", "-q", "-f", archive, "-o", tarFile], {
        failureMessage: `zstd 解压 ${assetName} 失败`,
      });
      // tar 在 unpackDir 里用相对路径读，免得 MSYS 的 GNU tar 把 `C:\…` 的冒号当成远程主机。
      run("tar", ["-xf", `../${path.basename(tarFile)}`], {
        cwd: unpackDir,
        failureMessage: `tar 解包 ${assetName} 失败`,
      });
    },
  },
  {
    ext: ".zip",
    usable: () =>
      commandSucceeds("unzip", ["-v"]) || tarIsBsd() || process.platform === "win32",
    extract(archive, unpackDir, assetName) {
      if (commandSucceeds("unzip", ["-v"])) {
        run("unzip", ["-q", archive, "-d", unpackDir], {
          failureMessage: `unzip 解包 ${assetName} 失败`,
        });
        return;
      }
      if (tarIsBsd()) {
        run("tar", ["-xf", `../${path.basename(archive)}`], {
          cwd: unpackDir,
          failureMessage: `tar 解包 ${assetName} 失败`,
        });
        return;
      }
      // Windows 兜底：Git Bash 不带 unzip，PATH 上的 tar 又可能是不认 zip 的 GNU tar。
      run("powershell", [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        `Expand-Archive -LiteralPath ${quotePowerShell(archive)} ` +
        `-DestinationPath ${quotePowerShell(unpackDir)} -Force`,
      ], { failureMessage: `Expand-Archive 解包 ${assetName} 失败` });
    },
  },
];

/** 从新到旧找第一个能用的包：同一个 Release 内按格式优先序取。 */
function findPrebuiltAsset(
  releases: Release[],
  stem: string,
  formats: PrebuiltFormat[],
): { release: Release; asset: ReleaseAsset; format: PrebuiltFormat } | undefined {
  for (const release of releases) {
    for (const format of formats) {
      const asset = release.assets.find((a) => a.name.endsWith(`${stem}${format.ext}`));
      if (asset) return { release, asset, format };
    }
  }
  return undefined;
}

/**
 * `--prebuilt`：不编，下载与当前源码对应的预编译包，解压成 ctx.exportDir（替换已有的）。
 *
 * 对应关系只看 `cef@<构建提交前 9 位>` 与宿主三元组，不看包名里的 Kabegame 版本：CEF 补丁没变时，
 * 新版本 Kabegame 照样能用旧版本发的包。下载、解压都先落在 exportDir 旁边，校验通过才换进去，
 * 失败不动已有的 cef-build。
 */
async function installPrebuiltCef(ctx: BuildContext): Promise<void> {
  const { commit } = cefBuildCommit(ctx);
  const short = commit.slice(0, 9);
  const triple = hostTargetTriple();
  const stem = `-${triple}-cef@${short}`;
  log(`构建提交 cef@${short}，目标 ${triple}`);

  const formats = PREBUILT_FORMATS.filter((format) => format.usable());
  if (!formats.length) {
    die(
      "本机解不开任何一种预编译包：.tar.zst 要 zstd 与 tar，.zip 要 unzip 或 bsdtar。",
    );
  }
  log(`可用的包格式：${formats.map((format) => format.ext).join("、")}`);

  const releases = await listPrebuiltReleases();
  const found = findPrebuiltAsset(releases, stem, formats);
  if (!found) {
    const published = releases
      .flatMap((r) => r.assets.map((a) => a.name))
      .filter((name) => name.includes(`-${triple}-cef@`));
    die(
      [
        `${CEF_PREBUILT_REPO} 没有 cef@${short} 的 ${triple} 预编译包` +
        `（找的是 ${formats.map((format) => format.ext).join(" / ")}）。`,
        published.length
          ? `这个平台已发的包：\n${published.map((name) => `  ${name}`).join("\n")}`
          : "这个平台还没发过包。",
        "改过 third-patches/cef 或 CEF 版本的话只能自己编：CEFBUILD=~/kabegame-cefbuild deno task build:chromium",
      ].join("\n"),
    );
  }
  const { release, asset, format } = found;
  log(`使用 ${release.tag_name} 的 ${asset.name}（${(asset.size / 1024 / 1024).toFixed(1)} MiB）`);

  const workDir = `${ctx.exportDir}.prebuilt`;
  const archive = path.join(workDir, `cef-build${format.ext}`);
  const unpackDir = path.join(workDir, "unpack");
  fs.rmSync(workDir, { recursive: true, force: true });
  fs.mkdirSync(unpackDir, { recursive: true });
  try {
    const res = await fetch(asset.browser_download_url);
    if (!res.ok || !res.body) {
      die(`下载失败：HTTP ${res.status} ${asset.browser_download_url}`);
    }
    await pipeline(
      Readable.fromWeb(res.body as Parameters<typeof Readable.fromWeb>[0]),
      fs.createWriteStream(archive),
    );

    if (asset.digest?.startsWith("sha256:")) {
      const actual = `sha256:${await sha256File(archive)}`;
      if (actual !== asset.digest) {
        die(`${asset.name} 的摘要不符：期望 ${asset.digest}，实际 ${actual}`);
      }
      log("sha256 校验通过");
    } else {
      log("这个附件没有摘要，跳过校验");
    }

    format.extract(archive, unpackDir, asset.name);
    const unpacked = path.join(unpackDir, "cef-build");
    if (!fs.existsSync(path.join(unpacked, ctx.runtimeLib))) {
      die(`${asset.name} 里没有 cef-build/${ctx.runtimeLib}`);
    }

    fs.rmSync(ctx.exportDir, { recursive: true, force: true });
    renameWithRetry(unpacked, ctx.exportDir);
  } finally {
    fs.rmSync(workDir, { recursive: true, force: true });
  }
  log(`预编译 CEF 已解压到 ${ctx.exportDir} ✓`);
}

async function main(): Promise<void> {
  const parsed = parseArgs(process.argv.slice(2));
  const ctx = createContext(parsed);
  if (parsed.prebuilt) {
    await installPrebuiltCef(ctx);
    return;
  }
  ensureBuildDir(ctx);
  checkNoNodeModulesAncestor(ctx);
  checkBuildDir(ctx);
  checkMacMetalToolchain();
  prepareCefReference(ctx);
  setupEnv(ctx);
  bootstrap(ctx);
  configureGnArgs(ctx);
  configureUpdate(ctx);
  ensurePgoProfile(ctx);
  await runBuild(ctx);
}

await main();
