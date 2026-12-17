import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const env = vi.hoisted(() => ({ IS_DEV: true }));
vi.mock("../env", () => env);

async function load(isDev: boolean) {
  env.IS_DEV = isDev;
  vi.resetModules();
  return import("./devCmd");
}

describe("listenDevCmd", () => {
  beforeEach(() => {
    vi.stubGlobal("window", {});
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("不是 dev 构建时什么都不挂", async () => {
    const { listenDevCmd } = await load(false);
    listenDevCmd("preview.close", () => {})();
    expect(window.__kabegameDevCmd).toBeUndefined();
  });

  it("按名字分发，参数与结果（含 Promise、抛错）原样；没登记的报错带专门的 name 并列出挂着的", async () => {
    const { listenDevCmd, DEV_CMD_MISSING } = await load(true);
    listenDevCmd("app.invoke", async ({ command, args }) => [command, args]);
    listenDevCmd("preview.close", () => {
      throw new Error("坏了");
    });
    const run = window.__kabegameDevCmd!;
    await expect(run("app.invoke", { command: "x", args: { a: 1 } })).resolves.toEqual(["x", { a: 1 }]);
    await expect(run("preview.close")).rejects.toThrow("坏了");
    await expect(run("nope")).rejects.toMatchObject({
      name: DEV_CMD_MISSING,
      message: expect.stringContaining("app.invoke、preview.close"),
    });
  });

  it("同名的后登记的生效；先登记的后注销时不误摘", async () => {
    const { listenDevCmd } = await load(true);
    const stopOld = listenDevCmd("app.invoke", () => "旧");
    const stopNew = listenDevCmd("app.invoke", () => "新");
    stopOld();
    await expect(window.__kabegameDevCmd!("app.invoke")).resolves.toBe("新");
    stopNew();
    await expect(window.__kabegameDevCmd!("app.invoke")).rejects.toThrow("没有挂");
  });
});
