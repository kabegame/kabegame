#!/usr/bin/env -S deno run -A
/**
 * scripts/set-version.ts
 *
 * 用于统一管理项目版本号。
 *
 * 用法:
 *   1. 设置新版本并同步: deno task set-version 3.0.1（也可以写 v3.0.1，开头的 v 会去掉）
 *   2. 从 Cargo.toml 同步: deno task set-version sync（不带参数也一样）
 *
 * 会同步 README.md / README.en-US.md / README.ja.md / README.ko.md 中 GitHub Release 直链里的版本号，
 * 以及 AUR 包（src-tauri/kabegame/packaging/linux/aur/kabegame-bin 的 PKGBUILD 与 .SRCINFO）的版本号。
 *
 * 跑完打印接下来的发版步骤（printNextSteps）：两个 npm 包子仓库推到 main 时由各自的流水线发布并打 tag，
 * 主仓库 release.yml 的 gate 查三个子仓库的 tag。
 */

import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";
import { Command } from "commander";
import { readCargoTomlVersion } from "./utils.ts";
import { ROOT } from "./utils.ts";

interface PackageJson {
  version: string;
  [key: string]: any;
}

interface TauriConf {
  version: string;
  [key: string]: any;
}

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function updateCargoTomlVersion(newVersion: string): void {
  const cargoTomlPath = path.join(ROOT, "Cargo.toml");
  const cargoToml = fs.readFileSync(cargoTomlPath, "utf8");
  const workspacePackageRegex =
    /(\[workspace\.package\][^\[]*?version\s*=\s*")([^"]+)(")/s;

  if (!workspacePackageRegex.test(cargoToml)) {
    throw new Error("Could not find [workspace.package] version in Cargo.toml");
  }

  const updatedCargoToml = cargoToml.replace(
    workspacePackageRegex,
    `$1${newVersion}$3`,
  );
  fs.writeFileSync(cargoTomlPath, updatedCargoToml);
  console.log(`✓ Updated Cargo.toml to ${newVersion}`);
}

// 只改 version。plugin-sdk 的 devDependencies 里 `@kabegame/types` 的范围不跟着改：两个包是主仓库的
// workspace 成员，deno.lock 记着这个范围，改了就要把 deno.lock 与 plugin-sdk 的子模块指针放进同一个提交，
// 否则 CI 的 `deno install --frozen` 失败。「plugin-sdk 对着同版本的 types 编」由 plugin-sdk 的发布流水线
// 保证：它从 npm 装 `@kabegame/types@<版本>`，types 没发就在那一步失败。
const VERSIONED_PACKAGE_JSON_PATHS = [
  "packages/kabegame-plugin-sdk/package.json",
  "packages/kabegame-types/package.json",
] as const;

// 更新需要与应用保持相同版本的 package.json
function updatePackageJsonVersions(newVersion: string): void {
  for (const relPath of VERSIONED_PACKAGE_JSON_PATHS) {
    const packageJsonPath = path.join(ROOT, relPath);
    if (!fs.existsSync(packageJsonPath)) {
      continue;
    }

    try {
      const pkg: PackageJson = JSON.parse(
        fs.readFileSync(packageJsonPath, "utf8"),
      );
      pkg.version = newVersion;
      fs.writeFileSync(packageJsonPath, JSON.stringify(pkg, null, 2) + "\n");
      console.log(`✓ Updated ${relPath} to ${newVersion}`);
    } catch (e: any) {
      console.error(`✗ Error updating ${packageJsonPath}:`, e.message);
    }
  }
}

// 更新 Tauri 配置文件
function updateTauriConf(relPath: string, newVersion: string): void {
  const fullPath = path.join(ROOT, relPath);
  if (!fs.existsSync(fullPath)) {
    return;
  }

  try {
    const content = fs.readFileSync(fullPath, "utf8");
    const newContent = content.replace(content.match(/"version": ".*?"/)![0], `"version": "${newVersion}"`);
    fs.writeFileSync(fullPath, newContent);
    console.log(`✓ Updated ${relPath} to ${newVersion}`);
  } catch (e: any) {
    console.error(`✗ Error updating ${relPath}:`, e.message);
  }
}

// 更新所有 Tauri 配置文件
function updateAllTauriConfs(newVersion: string): void {
  const tauriConfPaths = [
    "src-tauri/kabegame/tauri.conf.json.handlebars",
  ];

  tauriConfPaths.forEach((relPath) => {
    updateTauriConf(relPath, newVersion);
  });
}

// 更新 apps/kabegame/.env 中的 VITE_APP_VERSION（Vite 编译期注入前端版本号）
function updateMainEnvVersion(newVersion: string): void {
  const envPath = path.join(ROOT, "apps", "kabegame", ".env");
  const line = `VITE_APP_VERSION=${newVersion}`;
  let content = fs.existsSync(envPath) ? fs.readFileSync(envPath, "utf8") : "";
  if (/^VITE_APP_VERSION=.*$/m.test(content)) {
    content = content.replace(/^VITE_APP_VERSION=.*$/m, line);
  } else {
    content = (content && !content.endsWith("\n") ? content + "\n" : content) + line + "\n";
  }
  fs.writeFileSync(envPath, content);
  console.log(`✓ Updated apps/kabegame/.env to ${newVersion}`);
}

const AUR_PACKAGE_DIR = "src-tauri/kabegame/packaging/linux/aur/kabegame-bin";

/**
 * 同步 AUR 包的版本号：PKGBUILD 的 `pkgver` 与 .SRCINFO 里对应的几行（.SRCINFO 是 `makepkg --printsrcinfo`
 * 的产物，这里只做同样的文本替换，免得两个文件对不上）。
 *
 * 版本变了的时候另外做两件事：
 * - `pkgrel` 归 1（它是「同一个版本的第几次打包」）；
 * - 校验和换成 `SKIP`：它是上一个版本那个 deb 的，新版本的 deb 要发版后才有。发布到 AUR 时
 *   `.github/workflows/aur-publish.yml` 会按 Release 上的 deb 填真实的版本号、`pkgrel` 与校验和，
 *   仓库里这份只是模板；留着旧校验和只会让人以为它对得上。
 * 版本没变时什么都不动（手改过的 `pkgrel`、校验和保留）。
 */
function updateAurPackageVersion(newVersion: string): void {
  const pkgbuildPath = path.join(ROOT, AUR_PACKAGE_DIR, "PKGBUILD");
  if (!fs.existsSync(pkgbuildPath)) {
    return;
  }
  const pkgbuild = fs.readFileSync(pkgbuildPath, "utf8");
  const oldVersion = pkgbuild.match(/^pkgver=(.*)$/m)?.[1]?.trim();
  if (!oldVersion) {
    throw new Error(`Could not find pkgver in ${AUR_PACKAGE_DIR}/PKGBUILD`);
  }
  if (oldVersion === newVersion) {
    return;
  }
  fs.writeFileSync(
    pkgbuildPath,
    pkgbuild
      .replace(/^pkgver=.*$/m, `pkgver=${newVersion}`)
      .replace(/^pkgrel=.*$/m, "pkgrel=1")
      .replace(/^sha256sums_x86_64=.*$/m, "sha256sums_x86_64=('SKIP')"),
  );
  console.log(`✓ Updated ${AUR_PACKAGE_DIR}/PKGBUILD to ${newVersion}`);

  const srcinfoPath = path.join(ROOT, AUR_PACKAGE_DIR, ".SRCINFO");
  if (!fs.existsSync(srcinfoPath)) {
    return;
  }
  const srcinfo = fs.readFileSync(srcinfoPath, "utf8");
  fs.writeFileSync(
    srcinfoPath,
    srcinfo
      .replace(/^(\tpkgver = ).*$/m, (_line, prefix) => `${prefix}${newVersion}`)
      .replace(/^(\tpkgrel = ).*$/m, (_line, prefix) => `${prefix}1`)
      // source 行里版本出现三次：本地文件名、tag、资产名
      .replace(/^(\tsource_x86_64 = ).*$/m, (line) => line.split(oldVersion).join(newVersion))
      .replace(/^(\tsha256sums_x86_64 = ).*$/m, "$1SKIP"),
  );
  console.log(`✓ Updated ${AUR_PACKAGE_DIR}/.SRCINFO to ${newVersion}`);
}

const README_RELEASE_FILES = [
  "README.md",
  "README.en-US.md",
  "README.ja.md",
  "README.ko.md",
] as const;

/** 仅处理含 kabegame 主仓库 release 下载 URL 的行，避免误改其它 semver */
function patchKabegameReleaseDownloadLine(
  line: string,
  oldVersion: string,
  newVersion: string,
): string {
  if (!line.includes("github.com/kabegame/kabegame/releases/download")) {
    return line;
  }
  // 用 split/join 做全量替换：项目的 TS lib 版本里还没有 String.replaceAll
  const replaceAll = (input: string, from: string, to: string) =>
    input.split(from).join(to);

  let s = replaceAll(line, `v${oldVersion}/`, `v${newVersion}/`);
  s = replaceAll(s, `_${oldVersion}_`, `_${newVersion}_`);
  s = replaceAll(
    s,
    `Kabegame_${oldVersion}_android`,
    `Kabegame_${newVersion}_android`,
  );
  return s;
}

function updateReadmeKabegameReleaseLinks(
  oldVersion: string,
  newVersion: string,
): void {
  if (oldVersion === newVersion) {
    return;
  }
  for (const rel of README_RELEASE_FILES) {
    const fullPath = path.join(ROOT, rel);
    if (!fs.existsSync(fullPath)) {
      continue;
    }
    const content = fs.readFileSync(fullPath, "utf8");
    const next = content
      .split("\n")
      .map((line) =>
        patchKabegameReleaseDownloadLine(line, oldVersion, newVersion),
      )
      .join("\n");
    if (next !== content) {
      fs.writeFileSync(fullPath, next);
      console.log(`✓ Updated ${rel} release download links to v${newVersion}`);
    }
  }
}

/** 从 README.md 解析当前发布链接中的版本（与 Cargo 比对用于 sync） */
function readReadmeKabegameReleaseVersion(): string | null {
  const readmePath = path.join(ROOT, "README.md");
  if (!fs.existsSync(readmePath)) {
    return null;
  }
  const content = fs.readFileSync(readmePath, "utf8");
  const m = content.match(
    /github\.com\/kabegame\/kabegame\/releases\/download\/v(\d+\.\d+\.\d+)\//,
  );
  return m?.[1] ?? null;
}

// 验证版本号格式
function validateVersion(version: string): boolean {
  return /^\d+\.\d+\.\d+/.test(version);
}

/**
 * 打印版本号改完之后的发版步骤。顺序有讲究：
 * - npm 包由子仓库自己发：推到 main 时它的 `.github/workflows/publish.yml` 发 npm，发成功才打 `v<版本>` tag；
 * - plugin-sdk 构建时从 npm 装同版本的 `@kabegame/types`，所以 types 必须先发完；
 * - 主仓库 release.yml 的 gate 要求三个子模块记录的提交上都有 tag（两个 npm 包正好是 `v<版本>`），
 *   所以主仓库最后才更新指针。
 */
function printNextSteps(version: string): void {
  const tag = `v${version}`;
  console.log(`
接下来（发 ${tag}）：
  1. packages/kabegame-types：提交版本改动并推到它的 main。它的 Publish 流水线把 @kabegame/types@${version}
     发到 npm，成功后打 ${tag} tag。
  2. 等第 1 步发完（npm view @kabegame/types@${version} version 有输出），再提交并推送 packages/kabegame-plugin-sdk，
     同样发布并打 tag。顺序反了，plugin-sdk 的流水线会在装依赖那一步失败，修好顺序后重跑即可。
  3. src-crawler-plugins：照插件仓库自己的流程发版（推送时按它的 package.json 版本打 tag，流水线据此建 Release）。
  4. 主仓库：把三个子模块指针更新到打了 tag 的那几个提交并提交（git add packages/kabegame-types
     packages/kabegame-plugin-sdk src-crawler-plugins）。合进 main 时 release.yml 的 gate 会查这三个 tag。`);
}

// 主函数：设置版本
function setVersion(newVersion: string): void {
  // 文档与流水线的报错里写的是 `deno task set-version v<版本>`
  newVersion = newVersion.replace(/^v/, "");
  console.log(`Setting version to ${newVersion}...`);

  if (!validateVersion(newVersion)) {
    console.error("✗ Error: Version must be in format x.y.z");
    process.exit(1);
  }

  try {
    const previousVersion = readCargoTomlVersion();
    updateCargoTomlVersion(newVersion);
    updatePackageJsonVersions(newVersion);
    updateAllTauriConfs(newVersion);
    updateMainEnvVersion(newVersion);
    updateAurPackageVersion(newVersion);
    updateReadmeKabegameReleaseLinks(previousVersion, newVersion);
    console.log(`\n🎉 Version successfully set to ${newVersion}!`);
    printNextSteps(newVersion);
  } catch (error) {
    console.error("✗ Error:", (error as Error).message);
    process.exit(1);
  }
}

// 主函数：从 Cargo.toml 同步版本
function syncVersion(): void {
  console.log("Syncing version from Cargo.toml...");

  try {
    const version = readCargoTomlVersion();
    console.log(`Found version ${version} in Cargo.toml`);

    updatePackageJsonVersions(version);
    updateAllTauriConfs(version);
    updateMainEnvVersion(version);
    updateAurPackageVersion(version);
    const readmeReleaseVer = readReadmeKabegameReleaseVersion();
    if (readmeReleaseVer) {
      updateReadmeKabegameReleaseLinks(readmeReleaseVer, version);
    }
    console.log(`\n🎉 Version successfully synced to ${version}!`);
    printNextSteps(version);
  } catch (error) {
    console.error("✗ Error:", (error as Error).message);
    process.exit(1);
  }
}

// 创建 Commander 程序
const program = new Command();

program.name("set-version").description("统一管理项目版本号").version("1.0.0");

program
  .command("set <version>")
  .description("设置新版本并同步到所有配置文件")
  .action((version: string) => {
    setVersion(version);
  });

program
  .command("sync")
  .description("从 Cargo.toml 同步版本到其他配置文件")
  .action(() => {
    syncVersion();
  });

// 如果没有提供子命令，则默认为 set 命令（向后兼容）
program
  .argument("[version]", "要设置的版本号（格式：x.y.z）")
  .action((version: string) => {
    if (version) {
      setVersion(version);
    } else {
      syncVersion();
    }
  });

// 解析命令行参数
program.parse();
