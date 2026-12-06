import { shallowRef, type ShallowRef } from "vue";
import { IS_LINUX } from "@/env";
import { WINDOW_KIND } from "@/windowKind";

/** 主窗口自绘标题栏的高度（px）。与 Rust `startup.rs` 的 `MAIN_TITLEBAR_HEIGHT` 一致。 */
export const TITLEBAR_HEIGHT = 36;

/**
 * 主窗口在这些平台上是无边框的、标题栏由应用页自己画（Rust 侧 `startup.rs` 是同一组 `cfg`）。
 * 其余平台与窗口仍是系统标题栏。
 */
export const HAS_CUSTOM_TITLEBAR = WINDOW_KIND === "main" && IS_LINUX;

const currentHeight = shallowRef(0);

/** 当前标题栏占掉的高度（px）：没有标题栏或全屏时为 0。脚本里按视口定位的东西（弹层的碰撞边距等）读它。 */
export const titlebarHeight: Readonly<ShallowRef<number>> = currentHeight;

/**
 * 样式读 `<html>` 上的 `--kb-titlebar-h`（UnoCSS 的 `top-app` / `inset-app`），没有标题栏时不写（取默认 0）。
 * 挂载启动页前调一次；主界面跟着全屏状态重设（全屏不画标题栏）。
 */
export function applyTitlebarVars(fullscreen = false): void {
  if (!HAS_CUSTOM_TITLEBAR) return;
  const height = fullscreen ? 0 : TITLEBAR_HEIGHT;
  currentHeight.value = height;
  document.documentElement.style.setProperty("--kb-titlebar-h", `${height}px`);
}
