import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { compileScene } from "./bundle";
import { checkScriptFeatures } from "./features";
import { SceneFs, type SceneReader } from "./fs";
import { parseProject, parseScene } from "./model";
import {
  MISSING_SCRIPT_API,
  memberAccesses,
  usesEffectAccess,
  scanScriptApi,
  exportsMediaCallback,
  scanScriptCallbacks,
  scriptExports,
  type ScriptApiContext,
} from "./scriptApi";
import { collectScripts, type SceneScript } from "./scripts";
import { Wpesl2wgsl } from "../wpesl2wgsl";

vi.mock("../fileUrl", () => ({ fileToUrl: (path: string) => path }));

/** 挂在 objects/0 上的脚本；`owner` 默认是图层本身。 */
function scan(source: string, owner: ScriptApiContext["owner"] = { kind: "layer" }, layer: number | null = 0) {
  return scanScriptApi({ source, owner, layer });
}

describe("未实现脚本 API 的扫描", () => {
  it('根对象成员：thisScene / engine / input，含可选链与 ["成员"]', () => {
    expect(scan("export function init() { let bar = engine.requestFeatures(['models/bar.json']); }")).toEqual([
      "engine.requestFeatures",
    ]);
    // createModelData / destroyModelData（P14）已实现，不再报（Karin 3834692798 一类的脚本扫描结果为空）
    expect(
      scan(
        "export function init() { const d = thisScene.createModelData({ shapes: [] }); thisScene.destroyModelData(d); }",
      ),
    ).toEqual([]);
    // destroyLayer / sortLayer / getInitialLayerConfig / registerAsset（P6d3a）与 createLayer（P6d3b）已实现，不再报
    expect(scan("export function init() { thisScene?.sortLayer(x, 1); thisScene['destroyLayer'](x); }")).toEqual([]);
    expect(scan("export function init() { thisScene.createLayer('a'); }")).toEqual([]);
    expect(scan("const asset = engine.registerAsset('materials/x.json', true);")).toEqual([]);
    expect(scan("thisScene?.createModelData(x); engine.requestFeatures([]);")).toEqual(["engine.requestFeatures"]);
    // `input` 的三个成员 P6c 已实现，不再报
    expect(scan("export function update() { return input.cursorWorldPosition.x + input?.cursorLeftDown; }")).toEqual(
      [],
    );
    // 场景字段（L1）只认 thisScene
    expect(scan("export function update() { thisScene.windstrength = 2; }")).toEqual(["thisScene.windstrength"]);
    // 雾的 14 个字段 P13f 起在 `GENERAL_FIELDS` 里
    expect(scan("export function update() { thisScene.fogdistance = false; }")).toEqual([]);
  });

  it("根对象的成员只认裸全局名：属性链上的同名对象不算", () => {
    expect(
      scan("shared.thisScene.windstrength = 1; foo.engine.requestFeatures('a'); my.input.cursorLeftDown;"),
    ).toEqual([]);
  });

  it("图层的独特方法名：任意接收者都算", () => {
    const source = [
      "export function init() {",
      "  let bar = thisScene.getLayer('bar');",
      "  let parent = bar.setParent(null);",
      "  layers[0].getAttachmentIndex().play();",
      "  thisScene.getLayer(1)?.getEffect('tint').visible = false;",
      "  shared.target.getAnimation('a').play();",
      "}",
    ].join("\n");
    // `getAnimation`（IObject、thisScene 上的）已在 P10b 实现，不再报；`getEffect` 在 P6d1a 实现
    // setParent 在 P6d3a 实现；getTextureAnimation 在 P6e 点 3 实现，这里改用仍缺失的 getAttachmentIndex
    expect(scan(source)).toEqual(["layer.getAttachmentIndex"]);
    expect(scan("thisScene.getAnimation('x');")).toEqual([]);
  });

  it("通用名不按名字收：stop / copy / text / lookAt 只认 thisLayer / thisObject（play 已在声音层上实现，P6a 步骤 2）", () => {
    const source = [
      "export function update() {",
      "  sound.play(); anim.stop(); song.isPlaying(); v.copy();",
      "  label.text = 'x'; label.font = 'a'; bar.alignment = 'center';",
      "  let m = Mat4.lookAt(eye, center, up);",
      "  return value;",
      "}",
    ].join("\n");
    expect(scan(source)).toEqual([]);
    // `lookAt` 已在 P6d1a 实现，不再报
    expect(scan("export function init() { thisLayer.play(); thisObject.text = 'a'; thisLayer.lookAt(p); }")).toEqual(
      [],
    );
  });

  it("文本层字段（P6b 步骤 2）：13 个字段（含 font / opaquebackground / backgroundcolor / anchor）都不再报", () => {
    const done = [
      "text",
      "pointsize",
      "padding",
      "horizontalalign",
      "verticalalign",
      "limitrows",
      "maxrows",
      "limitwidth",
      "maxwidth",
      "font",
      "opaquebackground",
      "backgroundcolor",
      "anchor",
    ];
    expect(scan(`export function init() { ${done.map((name) => `thisLayer.${name} = 1;`).join(" ")} }`)).toEqual([]);
  });

  it("注释、字符串、模板文字与正则里的不算；模板插值照常扫", () => {
    const source = [
      "// thisScene.createModelData('a');",
      "/* bar.getAttachmentIndex(); engine.requestFeatures('x'); */",
      "const a = 'thisScene.createModelData()';",
      'const b = "layer.getAttachmentIndex()";',
      "const c = `input.cursorWorldPosition ${'}'} and ${`thisScene.sortLayer`}`;",
      "const d = /x.setParent\\/()/g.test(s) ? 1 : 2;",
      "const e = n / 2 / thisLayer.origin.x;",
      "export function update() { return value; }",
    ].join("\n");
    expect(scan(source)).toEqual([]);
    expect(scan("const s = `${bar.getAttachmentIndex(null).name} / ${`${engine.requestFeatures('a')}`}`;")).toEqual([
      "engine.requestFeatures",
      "layer.getAttachmentIndex",
    ]);
    // 除号之后不是正则：后面的调用照常扫到
    expect(
      scan("const k = width / 2; const p = bar.getAttachmentIndex(); const q = (a) / b.getAttachmentIndex();"),
    ).toEqual(["layer.getAttachmentIndex"]);
  });

  it("已实现的不报", () => {
    const source = [
      "'use strict';",
      "import * as WEMath from 'WEMath';",
      "let audio = engine.registerAudioBuffers(engine.AUDIO_RESOLUTION_64);",
      "export function init() {",
      "  let layer = thisScene.getLayer('a');",
      "  let n = thisScene.getLayerCount() + thisScene.enumerateLayers().length + thisScene.getLayerIndex(layer);",
      "  engine.setTimeout(() => {}, 100); engine.setInterval(() => {}, 100);",
      "  localStorage.set('k', 1); localStorage.get('k'); localStorage.delete('k'); localStorage.clear();",
      "  console.log(engine.frametime, engine.runtime, engine.timeOfDay, engine.canvasSize, engine.screenResolution);",
      "  console.error(engine.userProperties, engine.isPortrait(), engine.isObjectValid(layer));",
      "  thisScene.bloom = true; thisScene.bloomstrength = 2; thisScene.clearcolor = new Vec3(1);",
      // P5a 步骤 4：zoom 进了 general 字段表
      "  thisScene.zoom = thisScene.zoom * 1.5;",
      "  thisLayer.origin = layer.origin; thisLayer.alpha = thisObject.visible ? 1 : 0;",
      "  return thisLayer.size.x + thisLayer.name.length;",
      "}",
    ].join("\n");
    expect(scan(source)).toEqual([]);
  });

  it("usesEffectAccess：任意接收者上的 getEffect 成员访问（P6d1a）", () => {
    expect(usesEffectAccess("thisLayer.getEffect(0).visible = true;")).toBe(true);
    expect(usesEffectAccess("let l = thisScene.getLayer('a'); l?.getEffect('x');")).toBe(true);
    expect(usesEffectAccess("l['getEffect'](1);")).toBe(true);
    // 注释、字符串、没有成员访问的同名标识符不算；getEffectCount 是另一个名字
    expect(usesEffectAccess("// thisLayer.getEffect(0)\nconst s = 'x.getEffect(0)'; getEffect(1);")).toBe(false);
    expect(usesEffectAccess("thisLayer.getEffectCount();")).toBe(false);
  });

  it("thisObject 按脚本挂在哪里解析", () => {
    // effect：IEffect 的方法
    // `getMaterial` / `getMaterialCount` / `setMaterialProperty` / `name` 在 P6d1a 实现，`executeMaterialFunction` 照报
    expect(
      scan("thisObject.getMaterial(0); thisObject.name; thisObject.setMaterialProperty('a', 1);", { kind: "effect" }),
    ).toEqual([]);
    expect(scan("thisObject.executeMaterialFunction('f');", { kind: "effect" })).toEqual([
      "effect.executeMaterialFunction",
    ]);
    // 材质常量：成员是 pass 的材质常量，同名的图层字段不报；IObject 的 getAnimation 已实现（P10b），不报
    expect(scan("thisObject.text = 1; thisObject.speed = 2; thisObject.getAnimation();", { kind: "material" })).toEqual(
      [],
    );
    // general：thisObject / thisLayer 都是场景字段对象，只有字段没有方法（L14）
    expect(
      scan(
        "thisObject.gravitystrength = 1; thisLayer.windstrength; thisObject.createModelData('a');",
        { kind: "general" },
        null,
      ),
    ).toEqual(["thisScene.gravitystrength", "thisScene.windstrength"]);
    // 材质 / effect 上的脚本，thisLayer 是所在图层
    expect(scan("thisLayer.rootmotion = 1;", { kind: "material" }, 2)).toEqual(["layer.rootmotion"]);
    // P5h：perspective 已实现，不再报
    expect(scan("thisLayer.perspective = true;", { kind: "material" }, 2)).toEqual([]);
  });

  it('成员访问的词法：可选链、["成员"]、数组字面量与条件运算', () => {
    expect(memberAccesses("a?.b; c['d']; e?.['f']; [\"g\"]; x = ['h']; t ? .5 : 1; return ['i'];")).toEqual([
      { root: "a", name: "b" },
      { root: "c", name: "d" },
      { root: "e", name: "f" },
    ]);
    // 非 ASCII 标识符、不换行空格与 BOM 照常切词
    const nbsp = String.fromCharCode(0xa0);
    const bom = String.fromCharCode(0xfeff);
    expect(memberAccesses(`${bom}let 条 = thisScene.getLayer(1);${nbsp}条.getParent();`)).toEqual([
      { root: "thisScene", name: "getLayer" },
      { root: "条", name: "getParent" },
    ]);
    expect(memberAccesses("a.b.c; f().g; x[0].h")).toEqual([
      { root: "a", name: "b" },
      { root: null, name: "c" },
      { root: null, name: "g" },
      { root: null, name: "h" },
    ]);
  });

  it("每个按名字匹配的表项都写了理由", () => {
    for (const entries of Object.values(MISSING_SCRIPT_API))
      for (const entry of entries) if (entry.match === "any") expect(entry.why, entry.name).toBeTruthy();
  });
});

describe("导出回调的扫描", () => {
  it("函数与类声明：async、生成器", () => {
    const source = [
      "export function init() {}",
      "export async function cursorClick(event) {}",
      "export function* cursorMove() {}",
      "export function *cursorUp() {}",
      "export async function* mediaStatusChanged() {}",
      "export class animationEvent {}",
    ].join("\n");
    expect(scriptExports(source)).toEqual([
      "animationEvent",
      "cursorClick",
      "cursorMove",
      "cursorUp",
      "init",
      "mediaStatusChanged",
    ]);
  });

  it("Unicode 空白（U+00A0 等）是分隔符，不进标识符：导出与成员访问都认得出", () => {
    // 语料 3409595232 等写成 `export function update`；TypeScript 解析器认它，扫描器以前把整串切成一个词
    expect(scriptExports("export function cursorDown(e) {}\nexport　var﻿update = 1;")).toEqual([
      "cursorDown",
      "update",
    ]);
    expect(scan("export function init() { engine.requestFeatures ('a'); }")).toEqual(["engine.requestFeatures"]);
    // 中文标识符照旧是一个词
    expect(memberAccesses("脚本对象.名字").map((access) => access.name)).toEqual(["名字"]);
  });

  it("const / let / var：多个声明只认顶层逗号后的名字，解构收绑定名", () => {
    expect(scriptExports("export const a = f(1, 2), b = { x: 1, y: [3, 4] }, c = (p, q) => p")).toEqual([
      "a",
      "b",
      "c",
    ]);
    expect(scriptExports("export let cursorDown = function (e, f) {}; export var cursorUp;")).toEqual([
      "cursorDown",
      "cursorUp",
    ]);
    expect(scriptExports("export const { a, b: c, d = g(1, 2), ...e } = obj, [f, , h = 1, ...i] = arr;")).toEqual([
      "a",
      "c",
      "d",
      "e",
      "f",
      "h",
      "i",
    ]);
    // 计算属性键只认冒号后的绑定；嵌套解构照收
    expect(scriptExports("export const { [k(1, 2)]: m, n: { o, p: [q] } } = obj;")).toEqual(["m", "o", "q"]);
    // 没有分号：下一条导出语句不被吞掉
    expect(scriptExports("export const a = 1\nexport function cursorEnter() {}")).toEqual(["a", "cursorEnter"]);
  });

  it("export { … } 与 export … from：取 as 后的名字，default 不算", () => {
    expect(
      scriptExports("function a() {} function b() {} function d() {} export { a, b as cursorLeave, d as default };"),
    ).toEqual(["a", "cursorLeave"]);
    expect(
      scriptExports("export { cursorHitTest } from './hit.js'; export { x as mediaTimelineChanged } from 'm';"),
    ).toEqual(["cursorHitTest", "mediaTimelineChanged"]);
    // `export * from` 转出的名字编译期不知道，不产出；`export * as ns` 的导出名是 ns
    expect(scriptExports("export * as ns from 'm'; export * from 'n';")).toEqual(["ns"]);
    expect(scriptExports("export default function cursorClick() {} export default class cursorUp {}")).toEqual([]);
  });

  it("注释、字符串、模板字面量与属性名里的 export 不算", () => {
    const source = [
      "// export function cursorClick() {}",
      "/* export function cursorDown() {} */",
      "const a = 'export function cursorMove() {}';",
      'const b = "export const cursorUp = 1";',
      "const c = `export function cursorEnter() {} ${'x'}`;",
      "obj.export = 1; obj?.export; const o = { export: 2 };",
      "export function update() {}",
    ].join("\n");
    expect(scriptExports(source)).toEqual(["update"]);
  });

  it("只报没实现的回调", () => {
    const source = [
      "export function init() {}",
      "export function update() {}",
      "export function applyUserProperties() {}",
      "export function destroy() {}",
      // 光标回调 P6c 已实现（`cursorHitTest` 也算：导出它只打开拾取）
      "export function cursorClick() {}",
      "export function cursorHitTest() {}",
      // resizeScreen 已实现，不在缺失表里
      "export const resizeScreen = () => {}, helper = 1;",
      "export { applyGeneralSettings } from './m.js';",
      // 五个媒体回调 P11c 已实现，不在缺失表里
      "export function mediaPlaybackChanged() {}",
    ].join("\n");
    expect(scanScriptCallbacks(source)).toEqual(["applyGeneralSettings"]);
    // `const` 的多个声明里的回调名也认得出
    expect(scanScriptCallbacks("export const helper = 1, applyGeneralSettings = () => {};")).toEqual([
      "applyGeneralSettings",
    ]);
    expect(scanScriptCallbacks("export function update() { return value; }")).toEqual([]);
  });
});

describe("能力表：script:api:*", () => {
  const script = (source: string, errors: string[] = []): SceneScript => ({
    id: "objects/0/visible",
    source,
    target: { kind: "layer", object: 0, field: "visible" },
    valueType: "bool",
    initial: true,
    owner: { kind: "layer", object: 0 },
    layer: 0,
    scriptProperties: null,
    imports: [],
    errors,
  });

  it("报 script:api:<分组>.<成员>；导入说明符无效、不会执行的脚本不扫", () => {
    const unsupported = new Set<string>();
    checkScriptFeatures(
      [
        script("export function init() { engine.requestFeatures('a'); }"),
        script("export function init() { engine.registerAsset('b'); }", ["不支持的模块说明符：./x.js"]),
      ],
      unsupported,
    );
    expect([...unsupported]).toEqual(["script:api:engine.requestFeatures"]);
  });

  it("报 script:callback:<名>；不会执行的脚本不扫", () => {
    const unsupported = new Set<string>();
    checkScriptFeatures(
      [
        script("export function init() {} export function applyGeneralSettings(event) {}"),
        // 媒体回调（P11c）、resizeScreen 已实现，不报
        script("export function mediaStatusChanged(event) {} export function mediaTimelineChanged(event) {}"),
        script("export function resizeScreen(size) {}"),
      ],
      unsupported,
    );
    expect([...unsupported]).toEqual(["script:callback:applyGeneralSettings"]);
    // 导入说明符无效、不会执行的脚本不扫
    const skipped = new Set<string>();
    checkScriptFeatures(
      [script("export function applyGeneralSettings(event) {}", ["不支持的模块说明符：./x.js"])],
      skipped,
    );
    expect([...skipped]).toEqual([]);
  });

  it("exportsMediaCallback：导出了五个媒体回调之一（含 export { … as … }）", () => {
    expect(exportsMediaCallback("export function init() {}")).toBe(false);
    expect(exportsMediaCallback("export async function mediaThumbnailChanged(event) {}")).toBe(true);
    expect(exportsMediaCallback("function f() {} export { f as mediaPropertiesChanged };")).toBe(true);
  });

  it("编译：用到未实现 API 的场景整张退回，只用已实现 API 的照常", async () => {
    const files = (source: string): Record<string, string> => ({
      "P:/p/project.json": JSON.stringify({ file: "scene.json" }),
      "P:/p/scene.json": JSON.stringify({
        general: { orthogonalprojection: { width: 64, height: 32 } },
        objects: [{ id: 1, name: "group", visible: { script: source, value: true } }],
      }),
    });
    const reader = (map: Record<string, string>): SceneReader => {
      const bytes = (path: string) => {
        const text = map[path.replace(/\\/g, "/")];
        if (text === undefined) throw new TypeError("Failed to fetch");
        return new TextEncoder().encode(text);
      };
      return {
        readWhole: async (path) => bytes(path),
        readRange: async (path, start, end) => bytes(path).slice(start, end),
      };
    };
    const compile = (source: string) =>
      compileScene({
        projectDir: "P:/p",
        sceneAssets: ["A:/assets"],
        reader: reader(files(source)),
        translator: null,
        postprocess: "disabled",
        exhaustive: true,
      });
    const blocked = await compile("export function init() { let bar = engine.requestFeatures(['models/bar.json']); }");
    expect(blocked.unsupported).toEqual(["script:api:engine.requestFeatures"]);
    expect(blocked.scripts.list).toHaveLength(1);
    const fine = await compile("export function update() { return thisScene.getLayer(0).visible; }");
    expect(fine.unsupported).toEqual([]);
  });
});

const root = process.env.KABEGAME_WPE_ROOT;
const wasm = join(__dirname, "..", "wpesl2wgsl", "wpesl2wgsl.wasm");
const nodeReader: SceneReader = {
  async readWhole(path) {
    try {
      return new Uint8Array(readFileSync(path));
    } catch {
      throw new TypeError("Failed to fetch");
    }
  },
  async readRange(path, start, end) {
    try {
      return new Uint8Array(readFileSync(path).subarray(start, end));
    } catch {
      throw new TypeError("Failed to fetch");
    }
  },
};

describe.skipIf(!root)("本机：未实现脚本 API", () => {
  const sample = root ? join(root, "..", "..", "workshop", "content", "431960", "3304642534") : "";

  // 3304642534（2026-11-07 加的样本）的音频条脚本用到 createModelData 与 sortLayer：P6d3a（sortLayer）、P14（createModelData）实现之后
  // 不再报，整张能渲染（2026-11-28 dev 里核对过画面：脚本 init 无报错，运行中建出 63 个层）。以前这两项断言「报这两个键」，
  // 只在设了 KABEGAME_WPE_ROOT 且有这个工坊条目时才跑，所以一直没人发现过时了
  it.skipIf(!root || !existsSync(sample))("3304642534 的音频条脚本用到的 API 都已实现，不再报", async () => {
    const fs = new SceneFs(sample, [join(root!, "assets")], nodeReader);
    const project = parseProject((await fs.text("project.json"))!);
    const scene = parseScene((await fs.text(project.file))!);
    const { list } = await collectScripts(scene, {}, []);
    expect(list.map((item) => item.id)).toEqual(["objects/1/visible"]);
    const unsupported = new Set<string>();
    checkScriptFeatures(list, unsupported);
    expect([...unsupported]).toEqual([]);
  });

  it.skipIf(!root || !existsSync(sample) || !existsSync(wasm))(
    "3304642534 整场没有不支持项",
    async () => {
      const bundle = await compileScene({
        projectDir: sample,
        sceneAssets: [join(root!, "assets")],
        reader: nodeReader,
        translator: await Wpesl2wgsl.fromBytes(readFileSync(wasm)),
        postprocess: "ultra",
        exhaustive: true,
      });
      expect(bundle.unsupported).toEqual([]);
    },
    120000,
  );

  it("表里的名字都出自 WPE 的补全声明，或逆向报告（requestFeatures、L1 的场景字段）", () => {
    const declarations = join(root!, "ui", "dist", "monaco", "autocomplete", "lib.sceneScript.d.ts");
    if (!existsSync(declarations)) return;
    const text = readFileSync(declarations, "utf8");
    const reportOnly = new Set([
      "requestFeatures",
      ...MISSING_SCRIPT_API.thisScene.filter((entry) => entry.kind === "field").map((entry) => entry.name),
    ]);
    for (const entries of Object.values(MISSING_SCRIPT_API))
      for (const { name } of entries)
        if (!reportOnly.has(name)) expect(new RegExp(`^\\s+${name}\\??\\s*[:(]`, "m").test(text), name).toBe(true);
  });
});
