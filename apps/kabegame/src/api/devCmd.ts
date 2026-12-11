import type { DevCmdArgs, DevCmdName, DevCmdResult } from "@kabegame/dev-mcp-bridge";
import { IS_DEV } from "../env";

/**
 * dev 命令：开发工具（kabegame-dev MCP 与 vite 上的 `/__kabegame_dev/*`）经 CDP 在主窗口里调
 * `window.__kabegameDevCmd(名字, 参数)`，由这里交给登记的处理函数，等它返回。
 *
 * 用法和 `listen` 一样，登记也写在各功能监听事件的地方；页面能办的事都挂成命令，工具不再往页面里塞临时的 JS。
 * 命令的名字、参数与返回值的类型在 `@kabegame/dev-mcp-bridge`，与工具一侧共用，加命令先在那里写一条。
 * 只有 dev 构建才挂：别的构建里 `listenDevCmd` 什么都不做，`window` 上也没有这个入口。
 */

type DevCmdHandler = (args: any) => unknown;

declare global {
  interface Window {
    __kabegameDevCmd?: (name: string, args?: unknown) => Promise<unknown>;
  }
}

/** 没有登记的命令。工具靠这个 `name` 区分「没挂」与「处理时出错」。 */
export const DEV_CMD_MISSING = "DevCmdMissing";

const handlers = new Map<string, DevCmdHandler>();

async function runDevCmd(name: string, args: unknown = {}): Promise<unknown> {
  const handler = handlers.get(name);
  if (!handler) {
    const error = new Error(
      `前端没有挂 dev 命令 ${name}；挂着的：${[...handlers.keys()].sort().join("、") || "（无）"}`,
    );
    error.name = DEV_CMD_MISSING;
    throw error;
  }
  return handler(args);
}

/**
 * 登记一个 dev 命令，返回注销函数。同名的后登记的生效；注销只摘自己那一个，所以换页时新页面先挂、旧页面后摘也不会误摘。
 *
 * @param handler - 返回值（或 Promise 的值）要能转成 JSON，抛的错原样交给工具。
 */
export function listenDevCmd<N extends DevCmdName>(
  name: N,
  handler: (args: DevCmdArgs<N>) => DevCmdResult<N> | Promise<DevCmdResult<N>>,
): () => void {
  if (!IS_DEV) return () => {};
  handlers.set(name, handler);
  window.__kabegameDevCmd = runDevCmd;
  return () => {
    if (handlers.get(name) === handler) handlers.delete(name);
  };
}
