/**
 * 交叉编译 aarch64-linux-android 的 librusty_v8.a，产出 Android V8 后端所需的自建产物：
 *   bin/android/arm64/rusty_v8-build/librusty_v8_simdutf_release_aarch64-linux-android.a
 *   bin/android/arm64/rusty_v8-build/src_binding_simdutf_release_aarch64-linux-android.rs
 * 二者经 mode-plugin 的 RUSTY_V8_ARCHIVE / RUSTY_V8_SRC_BINDING_PATH 注入 android 构建。
 * 产物 gitignore、不入库，由本命令复现（对标 build-ffmpeg.ts 的 --target android）。
 *
 * 构建树 = `third/rusty_v8` 子模块本身（denoland/rusty_v8，pin v149.4.0 = Cargo.lock 的 v8）。它是
 * 一棵「就地复用」的完整树：nested submodules（v8 / build / third_party/*）与已编译的 target/ 都在其中，
 * 所以复用构建（增量、不重新拉取、不从零重编）。补丁全部是 third-patches/rusty_v8/ 顶层 *.patch，均由
 * `git -C third/rusty_v8 apply` 应用（02 路径带 `build/` 前缀，git apply 会跨进嵌套 build 子模块）：
 *   third-patches/rusty_v8/01-ninja-jobserver-fd.patch    → build.rs（ninja jobserver 修复）
 *   third-patches/rusty_v8/02-android-ndk-build-gn.patch  → build/config/android/BUILD.gn（NDK 字面量）
 * 本脚本幂等应用它们。`deno task patch rusty_v8` 因胖树常驻脏态会被 patch-manager 跳过。
 * 另有 3 处非 diff 的 fixup（simdutf checkout / host sysroot / android_toolchain ndk symlink）只在「首次
 * 拉取 nested submodules」时做；复用树里已就绪。见 third-patches/rusty_v8/README.md 与
 * cocs/crawler/V8_RUNTIME.md。
 *
 * 仅 Linux 宿主（NDK 工具链按 linux-x86_64）。首次拉取 nested submodules + NDK 需 ≥15 GB 磁盘、可联网。
 * 另需 clang 19+ 的 libclang（build.rs 在 V8_FROM_SOURCE 下总跑 bindgen）——脚本自动探测 llvm-19。
 *
 * 用法：
 *   deno task build:v8              从源码编（上面说的胖树，增量）
 *   deno task build:v8 --prebuilt   不编，下载与当前源码对应的预编译包，解成上面两个产物（替换已有的）
 *   deno task build:v8 --pack       把编好的产物打成预编译包，放到 .kabegame/release/，交给人工上传
 *
 * 预编译包挂在 kabegame/kabegame-cef-builds 的 Releases 上（与 CEF 的同一个仓库，见 prebuilt-releases.ts），
 * 包名 `kabegame-<版本>-aarch64-linux-android-rusty_v8@<指纹>.tar.zst`，包里只有一个顶层 `rusty_v8-build/`。
 * 指纹（prebuiltId）只取决于决定产物内容的三样：Cargo.lock 里 v8 的版本、仓库记录的 third/rusty_v8 提交、
 * third-patches/rusty_v8 各补丁的内容（不看文件名），所以不用检出那棵胖树就能算——CI 与只做 App 的开发者
 * 用 `--prebuilt`，宿主不限 Linux（产物只看目标三元组）。三样里任何一样变了都找不到包，只能在 x86_64 Linux 上
 * 真编一次、`--pack`、上传。`--pack` 核对胖树的检出与补丁就是当前源码、导出的 `.a` 与胖树刚编出来的逐字节
 * 相同；补丁改了却没重编时胖树产物仍是旧的，这一点核对不到（同 CEF 的打包）。
 *
 * 环境变量：
 *   GN / NINJA   指向「真 chromium 树」的 gn / ninja（非 depot_tools 包装脚本）。默认复用
 *                CHROMIUM_DIR 下 chromium 自带的 gn/ninja；按需覆盖。
 *   LIBCLANG_PATH   clang 19+ 的 libclang 目录（bindgen 用）。未设则自动探测 llvm-19
 *                （llvm-config-19 --libdir 或 /usr/lib/llvm-19/lib）。
 *   BINDGEN_EXTRA_CLANG_ARGS   透传给 bindgen 的 clang 参数。脚本自动前置 NDK Bionic aarch64
 *                `--sysroot=...`（与 bindgen 的 --target=aarch64-linux-android 相符），已设则保留并前置。
 *   RUSTY_V8_BINDING_SRC   显式指定 src_binding 源文件；默认用 build.rs 刚生成的 gn_out/src_binding.rs，
 *                缺失才回退 cargo registry 里 v8 包预置的 aarch64 binding（64 位目标逐字节一致）。
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  CHROMIUM_DIR,
  repoBuildDir,
  ROOT,
  THIRD_DIR,
} from "./paths.ts";
import { readCargoTomlVersion, RELEASE_DIR } from "./utils.ts";
import {
  downloadPrebuiltAsset,
  listPrebuiltReleases,
  PREBUILT_REPO,
  type ReleaseAsset,
  sha256File,
} from "./prebuilt-releases.ts";

const TARGET = "aarch64-linux-android";
const SUB = path.join(THIRD_DIR, "rusty_v8");
const PATCH_DIR = path.join(ROOT, "third-patches", "rusty_v8");
const OUT_DIR = repoBuildDir("rusty_v8", {
  platform: "android",
  arch: "arm64",
});
const ARCHIVE_OUT = path.join(
  OUT_DIR,
  `librusty_v8_simdutf_release_${TARGET}.a`,
);
const BINDING_OUT = path.join(
  OUT_DIR,
  `src_binding_simdutf_release_${TARGET}.rs`,
);
/** 胖树里 cargo 编出来的静态库（build 拷走它，`--pack` 拿它核对导出的那份）。 */
const FAT_TREE_ARCHIVE = path.join(
  SUB,
  "target",
  TARGET,
  "release",
  "gn_out",
  "obj",
  "librusty_v8.a",
);

function log(message: string): void {
  console.log(`\x1b[1;36m[build-v8]\x1b[0m ${message}`);
}

function warn(message: string): void {
  console.warn(`\x1b[1;33m[build-v8] 警告:\x1b[0m ${message}`);
}

function die(message: string): never {
  console.error(`\x1b[1;31m[build-v8] 错误:\x1b[0m ${message}`);
  process.exit(1);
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

function captureOptional(
  command: string,
  args: string[],
  options: { cwd?: string; env?: NodeJS.ProcessEnv } = {},
): string | undefined {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? ROOT,
    env: options.env ?? process.env,
    shell: false,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  });
  if (result.error || result.status !== 0) return undefined;
  return result.stdout.trim() || undefined;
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

function isExecutable(filename: string): boolean {
  try {
    fs.accessSync(filename, fs.constants.X_OK);
    return fs.statSync(filename).isFile();
  } catch {
    return false;
  }
}

function requireCommand(command: string, hint?: string): void {
  const pathEntries = (process.env.PATH ?? "").split(path.delimiter);
  const found = pathEntries.some((entry) =>
    entry ? isExecutable(path.join(entry, command)) : false
  );
  if (!found) {
    die(`required command not found: ${command}${hint ? ` — ${hint}` : ""}`);
  }
}

function displayPath(filename: string): string {
  const relative = path.relative(ROOT, filename);
  return relative && !relative.startsWith(`..${path.sep}`) &&
      !path.isAbsolute(relative)
    ? relative
    : filename;
}

function applyPatch(repo: string, patchFile: string): void {
  const name = path.basename(patchFile);
  if (
    commandSucceeds("git", [
      "-C",
      repo,
      "apply",
      "--reverse",
      "--check",
      patchFile,
    ])
  ) {
    log(`  already applied: ${name} → ${displayPath(repo)}`);
    return;
  }
  if (
    commandSucceeds("git", ["-C", repo, "apply", "--check", patchFile])
  ) {
    run("git", ["-C", repo, "apply", patchFile]);
    log(`  applied:         ${name} → ${displayPath(repo)}`);
    return;
  }
  die(
    `patch 既不能应用也未应用：${patchFile}（→ ${repo}）。` +
      "上游漂移？请核对并重生成。",
  );
}

function ensureAndroidNdkSymlink(): void {
  const link = path.join(
    SUB,
    "third_party",
    "android_toolchain",
    "ndk",
  );
  fs.mkdirSync(path.dirname(link), { recursive: true });
  try {
    const stat = fs.lstatSync(link);
    if (!stat.isSymbolicLink()) {
      die(`无法创建 NDK symlink，目标已存在且不是符号链接: ${link}`);
    }
    if (fs.readlinkSync(link) === "../android_ndk") return;
    fs.unlinkSync(link);
  } catch (error) {
    if (!(error instanceof Error) || !("code" in error) || error.code !== "ENOENT") {
      throw error;
    }
  }
  fs.symlinkSync("../android_ndk", link, "dir");
}

function ensureNestedBuildTree(): void {
  const androidBuild = path.join(SUB, "build", "config", "android", "BUILD.gn");
  const v8Build = path.join(SUB, "v8", "BUILD.gn");
  if (fs.existsSync(androidBuild) && fs.existsSync(v8Build)) {
    log("nested build tree present — reusing (skip fetch + one-time fixups)");
    return;
  }

  log("fetching nested submodules (v8 / build / third_party — heavy, needs network) …");
  run("git", ["-C", SUB, "submodule", "update", "--init", "--recursive"]);
  // simdutf 子模块工作区可能只剩 gitlink，恢复文件。
  run("git", [
    "-C",
    path.join(SUB, "third_party", "simdutf"),
    "checkout",
    "-f",
    "HEAD",
  ]);
  // host sysroot（gn 生成时需要 amd64 sysroot；install-sysroot 已装则跳过）。
  run("python3", [
    path.join(SUB, "build", "linux", "sysroot_scripts", "install-sysroot.py"),
    "--arch=amd64",
  ]);
  // gn 期望 third_party/android_toolchain/ndk，build.rs 却把 NDK 下到 third_party/android_ndk。
  ensureAndroidNdkSymlink();
}

function findLibclangDir(): string | undefined {
  const candidates: string[] = [];
  const llvmDir = captureOptional("llvm-config-19", ["--libdir"]);
  if (llvmDir) candidates.push(llvmDir);
  candidates.push("/usr/lib/llvm-19/lib");

  for (const candidate of candidates) {
    try {
      if (
        fs.readdirSync(candidate).some((name) => /^libclang.*\.so.*$/.test(name))
      ) {
        return candidate;
      }
    } catch {
      // 继续探测下一个候选目录。
    }
  }
  return undefined;
}

function findNdkSysroot(): string | undefined {
  const prebuilt = path.join(
    SUB,
    "third_party",
    "android_ndk",
    "toolchains",
    "llvm",
    "prebuilt",
  );
  try {
    for (const name of fs.readdirSync(prebuilt).sort()) {
      const candidate = path.join(prebuilt, name, "sysroot");
      if (fs.existsSync(candidate) && fs.statSync(candidate).isDirectory()) {
        return candidate;
      }
    }
  } catch {
    // 全新 re-vendor 时，NDK 可能要等 build.rs 首跑后才出现。
  }
  return undefined;
}

function findRegistryBinding(version: string): string | undefined {
  const registry = path.join(os.homedir(), ".cargo", "registry", "src");
  try {
    for (const source of fs.readdirSync(registry).sort()) {
      const candidate = path.join(
        registry,
        source,
        `v8-${version}`,
        "gen",
        "src_binding_simdutf_release_aarch64-unknown-linux-gnu.rs",
      );
      if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
        return candidate;
      }
    }
  } catch {
    // 没有 cargo registry 时，由调用方给出统一的 binding 缺失错误。
  }
  return undefined;
}

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

/** third-patches/rusty_v8 顶层的补丁，按文件名排序（即应用顺序）。 */
function listPatchFiles(): string[] {
  if (!fs.existsSync(PATCH_DIR) || !fs.statSync(PATCH_DIR).isDirectory()) {
    die(`缺少补丁目录: ${PATCH_DIR}`);
  }
  return fs.readdirSync(PATCH_DIR)
    .filter((name) => name.endsWith(".patch"))
    .map((name) => {
      if (!/^\d{2}-.+\.patch$/.test(name)) {
        die(`补丁文件名须为两位编号加名称: ${name}`);
      }
      return name;
    })
    .sort()
    .map((name) => path.join(PATCH_DIR, name));
}

/** Cargo.lock 里 v8 crate 的版本，即 App 实际链接的那个。 */
function lockedV8Version(): string {
  const lock = fs.readFileSync(path.join(ROOT, "Cargo.lock"), "utf8");
  const match = /\[\[package\]\]\nname = "v8"\nversion = "([^"]+)"/.exec(lock);
  if (!match) die("Cargo.lock 里没有 v8 包");
  return match[1];
}

/** 仓库 HEAD 记录的 third/rusty_v8 提交（gitlink），不要求子模块已检出。 */
function pinnedRustyV8Commit(): string {
  const commit = captureOptional("git", ["rev-parse", "HEAD:third/rusty_v8"]);
  if (!commit || !/^[0-9a-f]{40}$/.test(commit)) {
    die("读不出仓库记录的 third/rusty_v8 提交（git rev-parse HEAD:third/rusty_v8）");
  }
  return commit;
}

/**
 * 预编译包的指纹：v8 版本、third/rusty_v8 提交、各补丁内容的 sha256，取前 9 位。
 * 补丁只认内容不认文件名，重编号不换包；补丁之间的顺序由文件名决定，算在内容序列里。
 */
function prebuiltId(): string {
  const hash = createHash("sha256");
  hash.update(`v8 ${lockedV8Version()}\n`);
  hash.update(`rusty_v8 ${pinnedRustyV8Commit()}\n`);
  for (const patchFile of listPatchFiles()) {
    hash.update(`${createHash("sha256").update(fs.readFileSync(patchFile)).digest("hex")}\n`);
  }
  return hash.digest("hex").slice(0, 9);
}

/** 包名的结尾（不含 Kabegame 版本）：找包只认它，同 CEF 只认 `-<三元组>-cef@<提交>`。 */
function prebuiltStem(id: string): string {
  return `-${TARGET}-rusty_v8@${id}.tar.zst`;
}

/** 包里唯一的顶层目录，解到 bin/android/arm64/ 下即 OUT_DIR。 */
const PACKAGE_DIR_NAME = path.basename(OUT_DIR);

/**
 * `--prebuilt`：下载与当前源码对应的预编译包，解压成 OUT_DIR（替换已有的）。
 * 下载、解压都落在 OUT_DIR 旁边，校验通过才换进去，失败不动已有的产物。
 */
async function installPrebuilt(): Promise<void> {
  requireCommand("git");
  requireCommand("zstd", "装 zstd（apt install zstd / brew install zstd）");
  requireCommand("tar");

  const id = prebuiltId();
  const stem = prebuiltStem(id);
  log(`v8 ${lockedV8Version()}，rusty_v8@${id}`);

  const releases = await listPrebuiltReleases().catch((e: Error) => die(e.message));
  let found: { tag: string; asset: ReleaseAsset } | undefined;
  for (const release of releases) {
    const asset = release.assets.find((a) => a.name.endsWith(stem));
    if (asset) {
      found = { tag: release.tag_name, asset };
      break;
    }
  }
  if (!found) {
    const published = releases
      .flatMap((r) => r.assets.map((a) => a.name))
      .filter((name) => name.includes(`-${TARGET}-rusty_v8@`));
    die(
      [
        `${PREBUILT_REPO} 没有 rusty_v8@${id} 的预编译包（找的是 *${stem}）。`,
        published.length
          ? `已发的包：\n${published.map((name) => `  ${name}`).join("\n")}`
          : "还没发过 rusty_v8 的包。",
        "升级了 v8、改过 third-patches/rusty_v8 或 third/rusty_v8 的提交时，在 x86_64 Linux 上",
        "deno task build:v8 && deno task build:v8 --pack，再把包传到那个仓库的 Release。",
      ].join("\n"),
    );
  }
  const { tag, asset } = found;
  log(`使用 ${tag} 的 ${asset.name}（${formatSize(asset.size)}）`);

  const workDir = `${OUT_DIR}.prebuilt`;
  const archive = path.join(workDir, `${PACKAGE_DIR_NAME}.tar.zst`);
  const tarFile = archive.slice(0, -".zst".length);
  const unpackDir = path.join(workDir, "unpack");
  fs.rmSync(workDir, { recursive: true, force: true });
  fs.mkdirSync(unpackDir, { recursive: true });
  try {
    const verified = await downloadPrebuiltAsset(asset, archive)
      .catch((e: Error) => die(e.message));
    log(verified ? "sha256 校验通过" : "这个附件没有摘要，跳过校验");

    run("zstd", ["-d", "-q", "-f", archive, "-o", tarFile], {
      failureMessage: `zstd 解压 ${asset.name} 失败`,
    });
    run("tar", ["-xf", tarFile, "-C", unpackDir], {
      failureMessage: `tar 解包 ${asset.name} 失败`,
    });
    const unpacked = path.join(unpackDir, PACKAGE_DIR_NAME);
    for (const file of [ARCHIVE_OUT, BINDING_OUT]) {
      if (!fs.existsSync(path.join(unpacked, path.basename(file)))) {
        die(`${asset.name} 里没有 ${PACKAGE_DIR_NAME}/${path.basename(file)}`);
      }
    }
    fs.rmSync(OUT_DIR, { recursive: true, force: true });
    fs.mkdirSync(path.dirname(OUT_DIR), { recursive: true });
    fs.renameSync(unpacked, OUT_DIR);
  } finally {
    fs.rmSync(workDir, { recursive: true, force: true });
  }
  log(`预编译 rusty_v8 已解压到 ${displayPath(OUT_DIR)} ✓`);
}

/**
 * `--pack`：把 OUT_DIR 打成预编译包放到 .kabegame/release/。先核对它确实是当前源码编出来的：
 * 胖树检出的是仓库记录的提交、v8 版本与 Cargo.lock 一致、补丁全部打着、导出的 `.a` 与胖树产物相同。
 */
async function pack(): Promise<void> {
  if (process.platform !== "linux") {
    die(`--pack 只在编过 V8 的 Linux 宿主上跑（host: ${process.platform}）。`);
  }
  requireCommand("git");
  requireCommand("zstd", "apt install zstd");
  requireCommand("tar");
  if (!fs.existsSync(path.join(SUB, "Cargo.toml"))) {
    die("third/rusty_v8 没有检出：--pack 要在编过 V8 的那棵胖树旁边跑。");
  }

  const pinned = pinnedRustyV8Commit();
  const checkedOut = captureOptional("git", ["-C", SUB, "rev-parse", "HEAD"]);
  if (checkedOut !== pinned) {
    die(
      `third/rusty_v8 检出的是 ${checkedOut ?? "?"}，仓库记录的是 ${pinned}。` +
        "先提交子模块的改动（或 git submodule update）再编、再打包。",
    );
  }
  const subVersion = /^version\s*=\s*"([^"]+)"/m.exec(
    fs.readFileSync(path.join(SUB, "Cargo.toml"), "utf8"),
  )?.[1];
  const locked = lockedV8Version();
  if (subVersion !== locked) {
    die(`third/rusty_v8 是 v8 ${subVersion ?? "?"}，Cargo.lock 锁的是 ${locked}，两者必须相同。`);
  }
  for (const patchFile of listPatchFiles()) {
    if (
      !commandSucceeds("git", ["-C", SUB, "apply", "--reverse", "--check", patchFile])
    ) {
      die(`${path.basename(patchFile)} 没有打在 third/rusty_v8 上：先 deno task build:v8。`);
    }
  }
  for (const file of [ARCHIVE_OUT, BINDING_OUT, FAT_TREE_ARCHIVE]) {
    if (!fs.existsSync(file)) die(`缺少 ${displayPath(file)}：先 deno task build:v8。`);
  }
  if (await sha256File(ARCHIVE_OUT) !== await sha256File(FAT_TREE_ARCHIVE)) {
    die(
      `${displayPath(ARCHIVE_OUT)} 与胖树产物 ${displayPath(FAT_TREE_ARCHIVE)} 不同：` +
        "先 deno task build:v8 把最新产物导出来。",
    );
  }

  const id = prebuiltId();
  const name = `kabegame-${readCargoTomlVersion()}${prebuiltStem(id)}`;
  const output = path.join(RELEASE_DIR, name);
  const staging = path.join(RELEASE_DIR, `.rusty_v8-pack`);
  const tarFile = path.join(staging, `${PACKAGE_DIR_NAME}.tar`);
  fs.rmSync(staging, { recursive: true, force: true });
  fs.mkdirSync(path.join(staging, PACKAGE_DIR_NAME), { recursive: true });
  try {
    for (const file of [ARCHIVE_OUT, BINDING_OUT]) {
      fs.copyFileSync(file, path.join(staging, PACKAGE_DIR_NAME, path.basename(file)));
    }
    // 排序、属主、时间都钉死：同一份产物打两次得到同样的字节
    run("tar", [
      "--sort=name",
      "--owner=0",
      "--group=0",
      "--numeric-owner",
      "--mtime=@0",
      "-cf",
      tarFile,
      "-C",
      staging,
      PACKAGE_DIR_NAME,
    ]);
    run("zstd", ["-19", "-T0", "-q", "-f", tarFile, "-o", output]);
  } finally {
    fs.rmSync(staging, { recursive: true, force: true });
  }
  log(`wrote ${formatSize(fs.statSync(output).size)}  ${displayPath(output)}`);
  log(`sha256 ${await sha256File(output)}`);
  log(`上传到 ${PREBUILT_REPO} 的 Release（tag 用 Kabegame 版本，如 v${readCargoTomlVersion()}）。`);
}

function buildFromSource(cargoArgs: string[]): void {
  if (process.platform !== "linux") {
    die(`build-v8.ts only runs on Linux (host: ${process.platform}).`);
  }
  requireCommand("git");
  requireCommand("cargo", "rustup");
  requireCommand("python3");

  if (!fs.existsSync(SUB) || !fs.statSync(SUB).isDirectory()) {
    die("缺少子模块 third/rusty_v8：先 git submodule update --init third/rusty_v8");
  }

  const gn = process.env.GN || path.join(
    CHROMIUM_DIR,
    "chromium_git",
    "chromium",
    "src",
    "buildtools",
    "linux64",
    "gn",
  );
  const ninja = process.env.NINJA || path.join(
    CHROMIUM_DIR,
    "chromium_git",
    "chromium",
    "src",
    "third_party",
    "ninja",
    "ninja",
  );
  if (!isExecutable(gn)) {
    die(`gn 不可执行：${gn} — 设 GN=/path/to/gn（chromium 树的真 gn，非 depot_tools 包装脚本）`);
  }
  if (!isExecutable(ninja)) {
    die(`ninja 不可执行：${ninja} — 设 NINJA=/path/to/ninja`);
  }

  const cargoToml = fs.readFileSync(path.join(SUB, "Cargo.toml"), "utf8");
  const versionMatch = /^version\s*=\s*"([^"]+)"/m.exec(cargoToml);
  if (!versionMatch) die(`无法从 ${path.join(SUB, "Cargo.toml")} 读取 v8 版本`);
  const version = versionMatch[1];
  const tag = captureOptional("git", ["-C", SUB, "describe", "--tags"]) ??
    "detached";
  log(`rusty_v8 (v8 crate) ${version} @ ${tag}`);

  ensureNestedBuildTree();

  // 全部顶层 *.patch 都打到 third/rusty_v8；02 的路径带 build/ 前缀，
  // git apply 会跨进嵌套 build 子模块。
  log("ensuring kabegame patches …");
  for (const patchFile of listPatchFiles()) applyPatch(SUB, patchFile);

  const env: NodeJS.ProcessEnv = { ...process.env };
  // bindgen 需要 clang 19+ 的 libclang——build.rs 在 V8_FROM_SOURCE 下总会跑 bindgen
  // 生成 binding（无法跳过）。未显式设 LIBCLANG_PATH 则自动探测 llvm-19。
  if (!env.LIBCLANG_PATH) env.LIBCLANG_PATH = findLibclangDir();
  if (env.LIBCLANG_PATH) {
    log(`LIBCLANG_PATH=${env.LIBCLANG_PATH}`);
  } else {
    warn("未探测到 clang 19+ libclang(设 LIBCLANG_PATH 或 apt install llvm-19)；bindgen 会失败。");
  }

  // bindgen 继承 cargo TARGET，以 --target=aarch64-linux-android 解析头文件；但 build.rs
  // 的 android 分支不补 sysroot。必须给它 NDK 的 Bionic aarch64 sysroot，避免误用宿主
  // glibc/x86_64 头；binding 对 64 位目标架构无关。
  const ndkSysroot = findNdkSysroot();
  if (ndkSysroot) {
    env.BINDGEN_EXTRA_CLANG_ARGS = `--sysroot=${ndkSysroot}${
      env.BINDGEN_EXTRA_CLANG_ARGS ? ` ${env.BINDGEN_EXTRA_CLANG_ARGS}` : ""
    }`;
    log(`BINDGEN_EXTRA_CLANG_ARGS += --sysroot=${ndkSysroot}`);
  } else {
    warn(
      "未找到 NDK Bionic sysroot(third_party/android_ndk/.../sysroot)；" +
        "若 bindgen 因宿主头错位失败，待 NDK 下载后再跑一次 build:v8。",
    );
  }

  // 构建复用 third/rusty_v8/target，--features simdutf 必须与 deno_core 0.405 一致；
  // jobserver fd 修复由 crate 补丁提供。
  log(`building librusty_v8.a for ${TARGET} (incremental; from-source first run ~15GB) …`);
  env.GN = gn;
  env.NINJA = ninja;
  env.V8_FROM_SOURCE = "1";
  run(
    "cargo",
    [
      "build",
      "--release",
      "--manifest-path",
      path.join(SUB, "Cargo.toml"),
      "--target",
      TARGET,
      "--features",
      "simdutf",
      ...cargoArgs,
    ],
    { env },
  );

  const archiveIn = FAT_TREE_ARCHIVE;
  if (!fs.existsSync(archiveIn) || !fs.statSync(archiveIn).isFile()) {
    die(`构建未产出 ${archiveIn}`);
  }
  fs.mkdirSync(OUT_DIR, { recursive: true });
  fs.copyFileSync(archiveIn, ARCHIVE_OUT);
  log(`wrote ${formatSize(fs.statSync(ARCHIVE_OUT).size)}  ${displayPath(ARCHIVE_OUT)}`);

  // V8_FROM_SOURCE 下 build.rs 优先用 clang19 生成的 binding；缺失则回退 v8 crate
  // registry 预置版或 RUSTY_V8_BINDING_SRC。
  let bindingSource = process.env.RUSTY_V8_BINDING_SRC
    ? path.resolve(process.cwd(), process.env.RUSTY_V8_BINDING_SRC)
    : undefined;
  if (!bindingSource) {
    const generated = path.join(
      SUB,
      "target",
      TARGET,
      "release",
      "gn_out",
      "src_binding.rs",
    );
    bindingSource = fs.existsSync(generated) && fs.statSync(generated).isFile()
      ? generated
      : findRegistryBinding(version);
  }
  if (
    !bindingSource || !fs.existsSync(bindingSource) ||
    !fs.statSync(bindingSource).isFile()
  ) {
    die(
      "找不到 src_binding 源。设 RUSTY_V8_BINDING_SRC=<file>，或确认 bindgen 已生成 " +
        "gn_out/src_binding.rs（需 LIBCLANG_PATH 指向 clang19）。",
    );
  }
  fs.copyFileSync(bindingSource, BINDING_OUT);
  log(`wrote ${displayPath(BINDING_OUT)}  (from ${displayPath(bindingSource)})`);

  log(
    "done. Android build picks these up via mode-plugin " +
      "(RUSTY_V8_ARCHIVE / RUSTY_V8_SRC_BINDING_PATH).",
  );
  log("要给 CI 用的话：deno task build:v8 --pack，再把包传到预编译仓库。");
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const prebuilt = args.includes("--prebuilt");
  const packing = args.includes("--pack");
  if (prebuilt && packing) die("--prebuilt 与 --pack 不能同时使用");
  if (prebuilt || packing) {
    const extra = args.filter((a) => a !== "--prebuilt" && a !== "--pack");
    if (extra.length) die(`--prebuilt / --pack 不接受其它参数：${extra.join(" ")}`);
    await (prebuilt ? installPrebuilt() : pack());
    return;
  }
  // 其余参数原样交给 cargo build
  buildFromSource(args);
}

await main();
