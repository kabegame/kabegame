import { describe, test } from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { invoke, mainState, openPreview } from "./app.ts";
import { DevCmdError, devCmd } from "./devCmd.ts";
import { DevError } from "./errors.ts";
import type { DevSession } from "./session.ts";

/** 主窗口是一个真的执行表达式的 vm 上下文；`handlers` 为 null 时页面没挂入口。 */
function sessionWith(handlers: Record<string, (args: never) => unknown> | null): DevSession {
  const context = vm.createContext({});
  vm.runInContext("globalThis.window = globalThis", context);
  if (handlers) {
    context.__kabegameDevCmd = async (name: string, args: never) => {
      if (handlers[name]) return handlers[name](args);
      throw Object.assign(new Error(`前端没有挂 dev 命令 ${name}`), { name: "DevCmdMissing" });
    };
    // 真页面里错误与入口同在一个 realm，`instanceof Error` 才成立
    context.Error = Error;
  }
  return {
    resolveTarget: async () => ({ targetId: "M" }),
    evaluateIn: async (_id: string, expression: string) => ({ value: await vm.runInContext(expression, context) }),
  } as unknown as DevSession;
}

describe("调前端挂的 dev 命令", () => {
  test("名字与参数原样送到，取回返回值；没有返回值时为 null", async () => {
    const seen: unknown[] = [];
    const s = sessionWith({
      "settings.get": (args) => (seen.push(args), { wpeFps: 30 }),
      "preview.close": () => undefined,
    });
    assert.deepEqual(await devCmd(s, "settings.get", { keys: ['a"b'] }), { wpeFps: 30 });
    assert.deepEqual(JSON.parse(JSON.stringify(seen)), [{ keys: ['a"b'] }]);
    assert.equal(await devCmd(s, "preview.close", {}), null);
  });

  test("没挂入口、没挂这个命令是 missing（page 层）；处理时出错是 app 层", async () => {
    const isCmdError = (missing: boolean, layer: string, message: RegExp) => (error: unknown) =>
      error instanceof DevCmdError && error.missing === missing && error.layer === layer && message.test(error.message);
    await assert.rejects(devCmd(sessionWith(null), "app.state", {}), isCmdError(true, "page", /主窗口没有挂 dev 命令/));
    const s = sessionWith({
      "settings.set": () => {
        throw new Error("wpeFps 没写成");
      },
    });
    await assert.rejects(devCmd(s, "nope" as never, {} as never), isCmdError(true, "page", /没有挂 dev 命令 nope/));
    await assert.rejects(devCmd(s, "settings.set", { values: {} }), isCmdError(false, "app", /^wpeFps 没写成$/));
  });

  test("invoke：应用命令的拒绝带命令名与原样的错误；命令名不合法时不发", async () => {
    const s = sessionWith({ "app.invoke": () => Promise.reject({ code: 7 }) });
    await assert.rejects(
      invoke(s, "set_x"),
      (error: unknown) =>
        error instanceof DevError && error.layer === "app" && error.message === 'set_x 失败：{"code":7}',
    );
    await assert.rejects(invoke(s, "a b"), /command 不合法/);
  });

  test("页面上没有图片网格：主窗口状态按没有预览算，开预览给原因", async () => {
    const s = sessionWith({ "app.state": () => ({ visibilityState: "visible", route: "/plugins" }) });
    assert.deepEqual(await mainState(s), {
      vis: "visible",
      route: "/plugins",
      preview: false,
      previewImageId: null,
      grid: "0:..",
    });
    assert.match(await openPreview(s, "7"), /没有图片网格/);
  });
});
