/**
 * 安卓发版包的密钥轮换签名。
 *
 * 4.7.1 及以前的 APK 用的是一把调试证书（app/kabegame.jks），之后换成正式的 app/kabegame-release.jks。Android 只让
 * 同一把 key 签的包覆盖升级，所以不能直接换：用 APK Signature Scheme v3.1 的密钥轮换，同一个 APK 里两把都签——
 * Android 13 起认新 key，并凭「轮换凭证」（旧 key 签名担保的新证书）允许覆盖旧包；Android 12 及以下只认旧 key。
 * 因此旧 key 要一直留着，凭证也要一直带着。
 *
 * AGP 的 signingConfig 不支持轮换：Gradle 照旧只用旧 key 签，release-plugin 把 APK 复制到 .kabegame/release/ 时由
 * 这里用 apksigner 重签一遍。dev 包不走这里，仍是旧 key。
 *
 * 轮换凭证 signing-lineage.bin 只有证书与签名、没有私钥（每个 APK 里都带着一份），入库。它只生成过一次：
 *   apksigner rotate --out signing-lineage.bin --old-signer --ks app/kabegame.jks … --new-signer --ks app/kabegame-release.jks …
 */

import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { ANDROID_PROJECT_DIR } from "./paths.ts";

const KEYSTORE_PROPERTIES = path.join(ANDROID_PROJECT_DIR, "keystore.properties");
const SIGNING_LINEAGE = path.join(ANDROID_PROJECT_DIR, "signing-lineage.bin");

/** 读 Java 的 .properties（只支持我们用到的：`键=值`、`#` 注释、值里反斜杠转义）。 */
function readProperties(file: string): Map<string, string> {
  const properties = new Map<string, string>();
  for (const raw of fs.readFileSync(file, "utf8").split(/\r?\n/)) {
    const line = raw.trimStart();
    const eq = line.indexOf("=");
    if (!line || line.startsWith("#") || eq < 0) continue;
    properties.set(
      line.slice(0, eq).trim(),
      line.slice(eq + 1).trimStart().replace(/\\(.)/g, "$1"),
    );
  }
  return properties;
}

/** 最新一版 build-tools 里的 apksigner。 */
function findApksigner(): string {
  const root = path.join(process.env.ANDROID_HOME ?? "", "build-tools");
  const versions = fs.existsSync(root)
    ? fs.readdirSync(root).sort((a, b) => b.localeCompare(a, undefined, { numeric: true }))
    : [];
  for (const version of versions) {
    const apksigner = path.join(root, version, "apksigner");
    if (fs.existsSync(apksigner)) return apksigner;
  }
  throw new Error(`找不到 apksigner（${root}）：设好 ANDROID_HOME 并装上 Android SDK 的 build-tools。`);
}

/**
 * 用新旧两把 key 把 src 重签成 dst。没有配新 key（keystore.properties 里没有 newPassword）时返回 false、什么都不做：
 * 没有发版密钥的人照样能本机出包。发版时漏配由 CI 的 Verify package 拦下。
 */
export function signApkWithRotatedKey(src: string, dst: string): boolean {
  if (!fs.existsSync(KEYSTORE_PROPERTIES)) return false;
  const properties = readProperties(KEYSTORE_PROPERTIES);
  if (!properties.get("newPassword")) return false;

  const required = (key: string): string => {
    const value = properties.get(key);
    if (!value) throw new Error(`keystore.properties 缺少 ${key}`);
    return value;
  };
  if (!fs.existsSync(SIGNING_LINEAGE)) {
    throw new Error(`找不到密钥轮换凭证 ${SIGNING_LINEAGE}：没有它，签出来的 APK 覆盖不了旧版本。`);
  }
  // storeFile 与 build.gradle.kts 同一规则：相对 app/
  const store = (key: string) => path.resolve(ANDROID_PROJECT_DIR, "app", required(key));

  // 密码走环境变量，不进命令行
  const result = spawnSync(
    findApksigner(),
    [
      "sign",
      // 不要旁边多出来的 .idsig（v4 签名，只给 adb 增量安装用）
      "--v4-signing-enabled",
      "false",
      "--in",
      src,
      "--out",
      dst,
      "--ks",
      store("storeFile"),
      "--ks-key-alias",
      required("keyAlias"),
      "--ks-pass",
      "env:KABEGAME_OLD_KEY_PASSWORD",
      "--next-signer",
      "--ks",
      store("newStoreFile"),
      "--ks-key-alias",
      required("newKeyAlias"),
      "--ks-pass",
      "env:KABEGAME_NEW_KEY_PASSWORD",
      "--lineage",
      SIGNING_LINEAGE,
    ],
    {
      stdio: "inherit",
      env: {
        ...process.env,
        KABEGAME_OLD_KEY_PASSWORD: required("password"),
        KABEGAME_NEW_KEY_PASSWORD: required("newPassword"),
      },
    },
  );
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`apksigner 签名失败（退出码 ${result.status}）`);
  return true;
}
