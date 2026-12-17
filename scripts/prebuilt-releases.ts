/**
 * 预编译依赖包所在的仓库 kabegame/kabegame-cef-builds 的 Releases：挂着 CI 编不动的两类产物——
 * 各桌面平台的 CEF（build-chromium.ts `--prebuilt`）与 Android 的 rusty_v8 静态库（build-v8.ts
 * `--prebuilt`）。这里只放两者共用的部分：列举 Release、下载附件并按 GitHub 给的摘要校验。
 * 包名怎么定、包里装什么、解到哪里，各自的脚本说了算。
 *
 * 函数出错一律抛 Error（不退出进程），由调用方换成自己的报错格式。
 */

import fs from "node:fs";
import { createHash } from "node:crypto";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

/** 预编译包所在的仓库（打包流程见那个仓库的 README）。 */
export const PREBUILT_REPO = "kabegame/kabegame-cef-builds";

export interface ReleaseAsset {
  name: string;
  size: number;
  browser_download_url: string;
  /** GitHub 给附件算的摘要，形如 `sha256:<hex>`；老附件可能没有。 */
  digest?: string | null;
}

export interface Release {
  tag_name: string;
  assets: ReleaseAsset[];
}

/** 列出全部 Release（含预发布），新的在前。有 token 就带上，免得匿名 60 次 / 小时的限流。 */
export async function listPrebuiltReleases(): Promise<Release[]> {
  const token = process.env.GH_TOKEN || process.env.GITHUB_TOKEN;
  const headers: Record<string, string> = {
    Accept: "application/vnd.github+json",
    "X-GitHub-Api-Version": "2022-11-28",
    ...(token ? { Authorization: `Bearer ${token}` } : {}),
  };
  const releases: Release[] = [];
  for (let page = 1;; page++) {
    const url =
      `https://api.github.com/repos/${PREBUILT_REPO}/releases?per_page=100&page=${page}`;
    const res = await fetch(url, { headers });
    if (!res.ok) {
      throw new Error(
        `读取 ${PREBUILT_REPO} 的 Releases 失败：HTTP ${res.status} ${await res.text()}`,
      );
    }
    const batch = (await res.json()) as Release[];
    releases.push(...batch);
    if (batch.length < 100) return releases;
  }
}

export async function sha256File(filePath: string): Promise<string> {
  const hash = createHash("sha256");
  for await (const chunk of fs.createReadStream(filePath)) hash.update(chunk as Buffer);
  return hash.digest("hex");
}

/**
 * 下载附件到 dest，附件带 sha256 摘要时校验。返回是否校验过（老附件没有摘要，调用方自己决定怎么提示）。
 */
export async function downloadPrebuiltAsset(
  asset: ReleaseAsset,
  dest: string,
): Promise<boolean> {
  const res = await fetch(asset.browser_download_url);
  if (!res.ok || !res.body) {
    throw new Error(`下载失败：HTTP ${res.status} ${asset.browser_download_url}`);
  }
  await pipeline(
    Readable.fromWeb(res.body as Parameters<typeof Readable.fromWeb>[0]),
    fs.createWriteStream(dest),
  );

  if (!asset.digest?.startsWith("sha256:")) return false;
  const actual = `sha256:${await sha256File(dest)}`;
  if (actual !== asset.digest) {
    throw new Error(`${asset.name} 的摘要不符：期望 ${asset.digest}，实际 ${actual}`);
  }
  return true;
}
