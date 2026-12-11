import path from "path";
import fs from "fs";
import { fileURLToPath } from "url";
import { glob } from "glob";
import { BasePlugin } from "./base-plugin.ts";
import { BuildSystem } from "../build-system.ts";
import { Component } from "./component-plugin.ts";
import { OSPlugin } from "./os-plugin.ts";
import { ensureDir, readCargoTomlVersion, run } from "../utils.ts";
import { ANDROID_PROJECT_DIR, ARTIFACT_DIR, RELEASE_DIR, ROOT } from "../utils.ts";
import { signApkWithRotatedKey } from "../android-signing.ts";

function walkFiles(dir: string): string[] {
  return glob.sync("**/*", {
    cwd: dir,
    absolute: true,
    nodir: true,
  });
}

function archForWindows(): string {
  if (process.arch === "x64") return "x64";
  if (process.arch === "arm64") return "arm64";
  return process.arch;
}

function archForDeb(): string {
  if (process.arch === "x64") return "amd64";
  if (process.arch === "arm64") return "arm64";
  return process.arch;
}

// rpm 的架构记法（与打包器给文件名用的一致）。
function archForRpm(): string {
  if (process.arch === "x64") return "x86_64";
  if (process.arch === "arm64") return "aarch64";
  return process.arch;
}

function archForMacOS(): string {
  if (process.arch === "x64") return "x64";
  if (process.arch === "arm64") return "aarch64";
  return process.arch;
}

// GUI 安装包名与 GitHub Release 上的资产名一致，桌面三平台带系统前缀：
//   Windows-Kabegame-standard_1.2.3_x64-setup.exe
//   MacOS-Kabegame-standard_1.2.3_aarch64.dmg
//   Linux-Kabegame-standard_1.2.3_amd64.deb
//   Linux-Kabegame-standard_1.2.3_x86_64.rpm
// AUR 的 src-tauri/kabegame/packaging/linux/aur/kabegame-bin/PKGBUILD 与 .github/workflows/aur-publish.yml 按 Linux 这个名字取 deb；
// 应用内更新（src-tauri/kabegame/src/updater/asset.rs）只认 `-<mode>_` 与结尾，不看前缀。
function releaseAssetFileName(params: {
  mode: string;
  version: string;
  srcPath: string;
}): string {
  const { mode, version, srcPath } = params;
  const ext = path.extname(srcPath);
  if (OSPlugin.isWindows) {
    return `Windows-Kabegame-${mode}_${version}_${archForWindows()}-setup${ext}`;
  }
  if (OSPlugin.isLinux) {
    const arch = ext === ".rpm" ? archForRpm() : archForDeb();
    return `Linux-Kabegame-${mode}_${version}_${arch}${ext}`;
  }
  if (OSPlugin.isMacOS) {
    return `MacOS-Kabegame-${mode}_${version}_${archForMacOS()}${ext}`;
  } else {
    return `Kabegame_${version}_android-preview${ext}`;
  }
}

// 安装包所在的目录。Linux 一次构建出 deb 与 rpm 两种，各在自己的目录里；只返回存在的。
function findBundleDirs(root: string): string[] {
  const bundle = path.join(ARTIFACT_DIR, "release", "bundle");
  const candidates = OSPlugin.isAndroid ? [path.join(ANDROID_PROJECT_DIR, "app", "build", "outputs", "apk", "universal", "release")]
    : OSPlugin.isMacOS ? [path.join(bundle, "dmg")]
    : OSPlugin.isWindows ? [path.join(bundle, "nsis")]
    : OSPlugin.isLinux ? [path.join(bundle, "deb"), path.join(bundle, "rpm")]
    : [bundle];
  return candidates.filter((p) => {
    try {
      return fs.existsSync(p) && fs.statSync(p).isDirectory();
    } catch {
      return false;
    }
  });
}

function pickBundleAssets(bundleDir: string, version: string): string[] {
  const files = walkFiles(bundleDir);
  if (OSPlugin.isWindows) {
    const arch = archForWindows().toLowerCase();
    const preferred = files.filter(
      (p) =>
        p.endsWith("-setup.exe") &&
        p.includes(`_${version}_`) &&
        p.includes(`_${arch}-setup.exe`),
    );
    if (preferred.length) return preferred;
    return files.filter((p) => p.endsWith("-setup.exe"));
  }
  if (OSPlugin.isLinux) {
    // deb：Kabegame_<版本>_amd64.deb；rpm：Kabegame-<版本>-<release>.x86_64.rpm。目录里可能留着旧版本的包，
    // 每种只取当前版本的；一个都对不上时退回该后缀的全部
    const pick = (ext: string, marker: string) => {
      const all = files.filter((p) => p.endsWith(ext));
      const preferred = all.filter((p) => path.basename(p).includes(marker));
      return preferred.length ? preferred : all;
    };
    return [...pick(".deb", `_${version}_`), ...pick(".rpm", `-${version}-`)];
  }
  if (OSPlugin.isMacOS) {
    return files.filter((p) => p.endsWith(".dmg"));
  }
  if (OSPlugin.isAndroid) {
    return files.filter((p) => p.endsWith(".apk"));
  }
  return [];
}

function isReleaseBuild(bs: BuildSystem): boolean {
  return Boolean(bs.context.cmd?.isBuild && bs.options.release);
}

export class ReleasePlugin extends BasePlugin {
  static readonly NAME = "ReleasePlugin";

  constructor() {
    super(ReleasePlugin.NAME);
  }

  apply(bs: BuildSystem): void {
    if (!isReleaseBuild(bs)) return;
    bs.hooks.prepareEnv.tap(this.name, () => {
      // 只有发版才付链接时间的代价。用 CARGO_PROFILE_RELEASE_* 覆盖 profile 而不是 RUSTFLAGS：
      // cargo 在非 LTO 构建里给依赖传 `-C embed-bitcode=no`，与 RUSTFLAGS 里的 `-C lto` 互斥
      // （直接编译失败），走 profile 才能让 cargo 把 bitcode 选项配对好。其余 release 配置
      // （opt-level / strip 等）在根 Cargo.toml 的 [profile.release]。
      this.setEnv("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1");
      this.setEnv("CARGO_PROFILE_RELEASE_LTO", "thin");
    });

    // web 模式的主组件走裸 cargo build,默认 debug,只有传了 --release 时才在这里
    // 补上 cargo 的 --release 标志。桌面/android 走 `tauri build`,本身即恒定 release,
    // 不需要(也不认识)这个 cargo 标志。
    bs.hooks.prepareCompileArgs.tap(
      this.name,
      // @ts-ignore:waterfall 入参在这里已被前面的 tap(OSPlugin 等)归一化为对象
      (result: { comp: Component; features: string[]; args?: string[] }) => {
        const viaTauri = result.comp.isMain && !bs.context.mode?.isWeb;
        if (viaTauri) return result;
        return {
          ...result,
          args: [...(result.args || []), "--release"],
        };
      },
    );

    bs.hooks.afterBuild.tapPromise(this.name, async (comp: string) => {
      if (bs.context.skip?.isCargo) return;

      const mode = bs.context.mode!.mode;
      const version = readCargoTomlVersion();
      const releaseDir = RELEASE_DIR;

      if (comp !== Component.MAIN) return;

      // web 模式的主组件是裸 cargo 产物(单个 headless 二进制,无 tauri bundle),
      // --release 只用于给 cargo 补 --release 标志;产物由 docker compose 的
      // /dist 挂载直接落到 RELEASE_DIR,无需本 hook 再搬运。
      if (bs.context.mode?.isWeb) return;

      const bundleDirs = findBundleDirs(ROOT);
      if (!bundleDirs.length) {
        throw new Error(
          `找不到构建产物目录：${path.relative(ROOT, path.join(ARTIFACT_DIR, "release", "bundle"))}`,
        );
      }
      const assets = bundleDirs.flatMap((dir) => pickBundleAssets(dir, version));
      if (!assets.length) {
        throw new Error(
          `未找到可复制的构建产物（bundleDirs=${bundleDirs.map((dir) => path.relative(ROOT, dir)).join(", ")}）`,
        );
      }

      ensureDir(releaseDir);
      for (const srcPath of assets) {
        const dstName = releaseAssetFileName({
          mode,
          version,
          srcPath,
        });
        const dstPath = path.join(releaseDir, dstName);
        if (OSPlugin.isAndroid && signApkWithRotatedKey(srcPath, dstPath)) {
          this.log(
            `signed ${path.relative(ROOT, srcPath)} -> ${path.relative(ROOT, dstPath)}（新旧两把 key）`,
          );
          continue;
        }
        if (OSPlugin.isAndroid) {
          this.log("keystore.properties 没有配新 key（newPassword），这个 APK 只有旧签名，不能拿去发版");
        }
        fs.copyFileSync(srcPath, dstPath);
        this.log(
          `copied ${path.relative(ROOT, srcPath)} -> ${path.relative(
            ROOT,
            dstPath,
          )}`,
        );
      }
    });
  }
}
