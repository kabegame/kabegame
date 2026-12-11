/**
 * 调主窗口前端挂的 dev 命令（名字、参数与返回值见 `@kabegame/dev-mcp-bridge`）：往页面里发的永远是同一句
 * `window.__kabegameDevCmd(名字, 参数)`，等它返回。页面能办的事都走这里；没有命令可用的（任意页面的 DOM、场景宿主的探针、
 * 用户自己的 `eval`）才直接求值。
 */
import type { DevCmdArgs, DevCmdName, DevCmdResult } from "@kabegame/dev-mcp-bridge";
import { DevError } from "./errors.ts";
import { evalValue } from "./page.ts";
import type { DevSession } from "./session.ts";

/** 命令没挂上，或处理时抛了错。 */
export class DevCmdError extends DevError {
  constructor(
    readonly cmd: string,
    /** 处理函数抛出的原值（应用命令的错误可能是对象）。 */
    readonly detail: unknown,
    /** 没挂：页面没加载完、出错没起来、不在对应的页面，或前端比工具旧。 */
    readonly missing: boolean,
  ) {
    const text = typeof detail === "string" ? detail : JSON.stringify(detail);
    super(422, missing ? "page" : "app", text, { cmd });
  }
}

/** 发进页面的那一句。结果总是 `{ ok, … }`，不让命令的错混进页面自己的异常里。 */
export function devCmdExpression(name: string, args: unknown): string {
  return `typeof window.__kabegameDevCmd !== "function"
    ? { ok: false, missing: true, error: "主窗口没有挂 dev 命令（还在启动、前端出错没起来，或不是 dev 构建）" }
    : window.__kabegameDevCmd(${JSON.stringify(name)}, ${JSON.stringify(args)}).then(
        (value) => ({ ok: true, value: value === undefined ? null : value }),
        (error) => ({
          ok: false,
          missing: error?.name === "DevCmdMissing",
          error: error instanceof Error ? error.message : error,
        }),
      )`;
}

export async function devCmd<N extends DevCmdName>(
  s: DevSession,
  name: N,
  args: DevCmdArgs<N>,
  timeoutMs = 30_000,
): Promise<DevCmdResult<N>> {
  const { targetId } = await s.resolveTarget("main");
  const outcome = await evalValue<{ ok: boolean; value?: unknown; error?: unknown; missing?: boolean }>(
    s,
    targetId,
    devCmdExpression(name, args),
    timeoutMs,
  );
  if (!outcome?.ok) throw new DevCmdError(name, outcome?.error ?? "未知错误", !!outcome?.missing);
  return outcome.value as DevCmdResult<N>;
}
