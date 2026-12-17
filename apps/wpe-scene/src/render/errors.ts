/**
 * 渲染器退回预览图的原因。`reasons` 是可读的原因键，形如 `类别:细节`：
 * - `webgpu:unavailable` / `webgpu:no-adapter` / `webgpu:no-bc` / `webgpu:device-failed:…` / `webgpu:device-lost:…`
 * - `webgpu:shader:<程序号>:<阶段>:<首条错误>`（Tint 校验）、`webgpu:pipeline:<程序号>:…`、`webgpu:validation:…`
 * - `webgpu:texture-*:<路径>…`、`render:*`（bundle 里出现渲染器还不会画的结构）
 */
export class SceneRenderError extends Error {
  constructor(readonly reasons: string[]) {
    super(reasons.join("; "));
    this.name = "SceneRenderError";
  }
}

/** 把任意错误整理成原因键；`SceneRenderError` 原样展开，其它错误归到 `fallback` 类别下。 */
export function reasonsOf(error: unknown, fallback: string): string[] {
  if (error instanceof SceneRenderError) return error.reasons;
  const message = error instanceof Error ? error.message : String(error);
  return [`${fallback}:${oneLine(message)}`];
}

export function oneLine(message: string, limit = 160): string {
  return message.replace(/\s+/g, " ").trim().slice(0, limit);
}

/** 取适配器 / 建设备阶段的失败（`acquireGpu` 抛出的原因）。 */
const ACQUIRE_FAILURE = /^webgpu:(unavailable|no-adapter|device-failed)(:|$)/;

/**
 * 设备丢失之后重建渲染器、在取适配器 / 建设备这一步就失败时，失败多半是丢失的后果（例如 Linux 上 Vulkan 与 GL 不在同一块卡，
 * 共享图像跨卡导入失败后整个适配器不可用）：把丢失的原因放在前面，不让它被 `webgpu:no-adapter` 盖掉。
 * 没有丢失原因、或重建是在别处失败的（编译、着色器等），原样返回。
 */
export function mergeLostReasons(lost: readonly string[] | null, reasons: string[]): string[] {
  if (!lost?.length || !reasons.length || !reasons.every((reason) => ACQUIRE_FAILURE.test(reason))) return reasons;
  return [...lost, ...reasons];
}
