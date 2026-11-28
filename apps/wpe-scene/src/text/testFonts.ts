/**
 * 文本单测的系统字体目录（只给 src 下的单测用，产品代码不引用）。
 *
 * 不和 WPE 抓帧逐位比的用例（两条代码路径读同一组字体、重排器与回退链的逻辑、抓帧对照里不参与比较的对象）只要求 `system:arial.ttf`
 * 读得到：Windows 上有 `%WINDIR%\Fonts\arial.ttf` 就用 `%WINDIR%\Fonts`（回退链照本机的系统字体走）；别的平台（或没有 Arial 的 Windows）
 * 用一个只有 `arial.ttf` 的目录，内容是 WPE `assets/fonts/NotoSans-Regular.ttf`，相当于一台只装了 Arial 的 Windows：回退链里别的系统字体
 * 读不到、照产品逻辑跳过，回退链里的 `fonts/TwemojiMozilla.ttf` 照常从 WPE `assets` 读。以前这些用例写死 `C:\Windows\Fonts`，
 * 在 Linux / macOS 上设了 `KABEGAME_WPE_ROOT` 就失败。
 */
import { copyFileSync, existsSync, mkdirSync, renameSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** Windows 的系统字体目录（`%WINDIR%\Fonts`）。 */
export const WINDOWS_FONTS_DIR = join(process.env.WINDIR ?? "C:\\Windows", "Fonts");

/** 见文件头。`assets` 是 WPE 安装目录下的 `assets`。 */
export function testFontsDir(assets: string): string {
  if (existsSync(join(WINDOWS_FONTS_DIR, "arial.ttf"))) return WINDOWS_FONTS_DIR;
  const dir = join(tmpdir(), "kabegame-wpe-scene-test-fonts");
  const source = join(assets, "fonts", "NotoSans-Regular.ttf");
  const arial = join(dir, "arial.ttf");
  mkdirSync(dir, { recursive: true });
  if (!existsSync(arial) || statSync(arial).size !== statSync(source).size) {
    // vitest 的 worker 并行跑：先写到自己的临时名再改名（同一文件系统里改名是原子的），别的 worker 读到的总是整份
    const partial = `${arial}.${process.pid}-${Math.random().toString(36).slice(2)}.tmp`;
    copyFileSync(source, partial);
    renameSync(partial, arial);
  }
  return dir;
}
