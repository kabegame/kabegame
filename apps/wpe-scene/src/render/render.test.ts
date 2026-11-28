import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { compileScene, type SceneBundle, type SceneTexture } from "../compile/bundle";
import type { SceneReader } from "../compile/fs";
import { generalDefaults } from "../compile/bindings";
import { BLOOM_DEFAULTS } from "../compile/postprocess";
import { Wpesl2wgsl, type TranslateResult } from "../wpesl2wgsl";
import { SceneSpectrum } from "../audio/spectrum";
import { FrameThrottle, PausableClock } from "./clock";
import { reasonsOf, SceneRenderError } from "./errors";
import {
  canvasSize,
  fullscreenTriangle,
  layerLocalMatrix,
  layerQuad,
  scenePlacement,
  scenePointer,
  sceneTargetSize,
  sceneViewProjection,
  textureUvExtent,
} from "./layout";
import {
  identity,
  invert,
  multiply,
  normalMatrix,
  orthographic,
  rotationZ,
  scaling,
  transformPoint,
  translation,
} from "./math";
import { bindGroupLayoutEntries, blendState, vertexPacking } from "./programs";
import { planLayer } from "./graph";
import { checkRenderable } from "./scene";
import {
  mipCopyLayout,
  mipSize,
  planBitmapUpload,
  planTextureUpload,
  requiredFeatures,
  samplerDescriptor,
} from "./textures";
import {
  daytimeOf,
  declaredComponents,
  frameBuiltins,
  parseShape,
  staticBuiltins,
  UniformBlock,
  type UniformEntry,
} from "./uniforms";

vi.mock("../fileUrl", () => ({ fileToUrl: (path: string) => path }));

function close(actual: ArrayLike<number>, expected: number[], digits = 5) {
  expect(Array.from(actual).length).toBe(expected.length);
  expected.forEach((value, i) => expect(actual[i]).toBeCloseTo(value, digits));
}

/** 场景坐标 → NDC。 */
function ndc(m: Float32Array, x: number, y: number, z = 0): [number, number, number] {
  const [cx, cy, cz, w] = transformPoint(m, x, y, z);
  return [cx / w, cy / w, cz / w];
}

function texture(partial: Partial<SceneTexture>): SceneTexture {
  return {
    path: "materials/a.tex",
    source: "project",
    format: 0,
    width: 1,
    height: 1,
    textureWidth: 1,
    textureHeight: 1,
    flags: 0,
    clampUVs: false,
    noInterpolation: false,
    mips: [],
    ...partial,
  };
}

describe("矩阵", () => {
  it("乘法、求逆与列主序", () => {
    const m = multiply(translation(10, 20, 30), multiply(rotationZ(0.3), scaling(2, 3, 4)));
    // 列主序：平移在 12..14
    expect(Array.from(m.slice(12, 15))).toEqual([10, 20, 30]);
    close(multiply(m, invert(m)!), Array.from(identity()));
    expect(invert(scaling(0, 1, 1))).toBeNull();
  });
  it("绕 z 逆时针旋转（y 向上）", () => {
    close(transformPoint(rotationZ(Math.PI / 2), 1, 0, 0), [0, 1, 0, 1]);
  });
  it("正交投影：四角到 NDC、深度 0…1", () => {
    const p = orthographic(0, 1920, 0, 1080, -100, 100);
    close(ndc(p, 0, 0), [-1, -1, 0.5]);
    close(ndc(p, 1920, 1080), [1, 1, 0.5]);
    close(ndc(p, 0, 0, 100), [-1, -1, 0]);
    close(ndc(p, 0, 0, -100), [-1, -1, 1]);
  });
  it("法线矩阵是左上 3×3 的三个轴各自归一化（P5c 步骤 2，WPE 的快速倒数平方根，误差约 0.2%；逐位对照见 `p5c-mesh.test.ts`）", () => {
    // 不是逆转置：缩放 (2, 4, 1) 归一化后每个轴长度约 1
    close(normalMatrix(scaling(2, 4, 1)), [1, 0, 0, 0, 1, 0, 0, 0, 1], 2);
    const r = normalMatrix(rotationZ(0.7));
    close(
      r,
      Array.from(rotationZ(0.7)).filter((_, i) => i % 4 < 3 && i < 12),
      2,
    );
  });
});

describe("场景几何", () => {
  it("填充纹理的有效区域", () => {
    // 图像尺寸 / 纹理尺寸（FreeImage 形态的纹理尺寸已在编译期改成图像尺寸，UV 为 1）
    expect(textureUvExtent(texture({ width: 1920, height: 1080, textureWidth: 2048, textureHeight: 2048 }))).toEqual([
      1920 / 2048,
      1080 / 2048,
    ]);
    expect(textureUvExtent(texture({ width: 3840, height: 2160, textureWidth: 3840, textureHeight: 2160 }))).toEqual([
      1, 1,
    ]);
    expect(textureUvExtent(undefined)).toEqual([1, 1]);
  });
  it("四边形：三角形带顺序（左上、左下、右上、右下），顶边 v = 0", () => {
    expect(layerQuad([200, 100], [0.75, 0.5])).toEqual([
      { position: [-100, 50, 0], texCoord: [0, 0] },
      { position: [-100, -50, 0], texCoord: [0, 0.5] },
      { position: [100, 50, 0], texCoord: [0.75, 0] },
      { position: [100, -50, 0], texCoord: [0.75, 0.5] },
    ]);
  });
  it("fullscreenTriangle：泛光链的全屏三角形覆盖 NDC [−1, 1]²，UV 在角上是 (0, 0)、(1, 1)", () => {
    const triangle = fullscreenTriangle();
    expect(triangle.map((vertex) => vertex.position)).toEqual([
      [-1, 1, 0],
      [-1, -3, 0],
      [3, 1, 0],
    ]);
    expect(triangle.map((vertex) => vertex.texCoord)).toEqual([
      [0, 0],
      [0, 2],
      [2, 0],
    ]);
    // 三角形的边 (−1,−3)–(3,1) 是 x + (−y) = 2 的线，正方形右下角 (1, −1) 恰好在它上面，所以整个正方形都在三角形里
    const [a, b, c] = triangle.map((vertex) => vertex.position);
    const inside = (x: number, y: number): boolean => {
      const edge = (p: number[], q: number[]) => (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
      return edge(a, b) >= 0 && edge(b, c) >= 0 && edge(c, a) >= 0;
    };
    for (const [x, y] of [
      [-1, -1],
      [1, -1],
      [-1, 1],
      [1, 1],
    ])
      expect(inside(x, y)).toBe(true);
    // UV 是位置的线性函数：u = (x + 1) / 2，v = (1 − y) / 2，角上落在 (0, 0) 与 (1, 1)
    const uv = (x: number, y: number) => [(x + 1) / 2, (1 - y) / 2];
    expect(uv(-1, 1)).toEqual([0, 0]);
    expect(uv(1, -1)).toEqual([1, 1]);
    for (const vertex of triangle) expect(uv(vertex.position[0], vertex.position[1])).toEqual(vertex.texCoord);
  });
  it("eagleflag 的旗帜盖满 2200×1080 场景（相机 eye 不平移画面）", () => {
    const general = { width: 2200, height: 1080 };
    const layer = { origin: [1082, 550.906, 0], scale: [1.1, 1.1, 1], angles: [0, 0, 0] };
    const mvp = multiply(sceneViewProjection(general), layerLocalMatrix(layer));
    const e = Math.fround(0.15) / 128;
    const inset = layerQuad([200, 100], [0.75, 0.5], [e, e]).map((vertex) => vertex.texCoord);
    expect(inset).toEqual([
      [e, e],
      [e, Math.fround(0.5 - e)],
      [Math.fround(0.75 - e), e],
      [Math.fround(0.75 - e), Math.fround(0.5 - e)],
    ]);
    const [, bl, tr] = layerQuad([2048, 1024], [1, 1]).map((v) => ndc(mvp, ...v.position));
    expect(bl[0]).toBeLessThan(-1);
    expect(bl[1]).toBeLessThan(-1);
    expect(tr[0]).toBeGreaterThan(1);
    expect(tr[1]).toBeGreaterThan(1);
    // 中心在场景坐标 (1082, 550.906)
    close(ndc(mvp, 0, 0).slice(0, 2), [1082 / 1100 - 1, 550.906 / 540 - 1]);
  });
  it("旋转图层：角点绕图层中心转", () => {
    const m = layerLocalMatrix({ origin: [100, 50, 0], scale: [2, 2, 1], angles: [0, 0, Math.PI / 2] });
    close(transformPoint(m, 10, 0, 0), [100, 70, 0, 1]);
  });
  it("fill：宽场景裁左右、高场景裁上下，铺满画布", () => {
    const wide = scenePlacement("fill", 2200, 1080, 1920, 1080);
    expect(wide.rect).toEqual([0, 0, 1920, 1080]);
    close(wide.scale, [1920 / 2200, 1]);
    close(wide.offset, [(1 - 1920 / 2200) / 2, 0]);
    close(scenePlacement("fill", 1920, 1080, 1000, 1000).scale, [1080 / 1920, 1]);
    close(scenePlacement("fill", 1920, 1080, 1920, 1440).scale, [0.75, 1]);
    close(scenePlacement("fill", 1920, 1080, 3840, 2160).scale, [1, 1]);
  });
  it("fit：放进画布居中，矩形外留白，不裁", () => {
    const pillar = scenePlacement("fit", 1000, 1000, 1920, 1080);
    expect(pillar.rect).toEqual([420, 0, 1080, 1080]);
    close(pillar.scale, [1, 1]);
    close(pillar.offset, [0, 0]);
    expect(scenePlacement("fit", 1920, 800, 1920, 1080).rect).toEqual([0, 140, 1920, 800]);
  });
  it("stretch：拉满，不裁", () => {
    expect(scenePlacement("stretch", 1000, 1000, 1920, 1080)).toEqual({
      rect: [0, 0, 1920, 1080],
      offset: [0, 0],
      scale: [1, 1],
    });
  });
  it("center：一个场景像素对一个 CSS 像素，小了留白、大了居中裁", () => {
    expect(scenePlacement("center", 800, 600, 1920, 1080).rect).toEqual([560, 240, 800, 600]);
    expect(scenePlacement("center", 800, 600, 3840, 2160, 2).rect).toEqual([1120, 480, 1600, 1200]);
    const large = scenePlacement("center", 3840, 2160, 1920, 1080);
    expect(large.rect).toEqual([0, 0, 1920, 1080]);
    close(large.scale, [0.5, 0.5]);
    close(large.offset, [0.25, 0.25]);
  });
  it("tile：等比放进后居中重复，铺满画布", () => {
    const tile = scenePlacement("tile", 1000, 1000, 2000, 1000);
    expect(tile.rect).toEqual([0, 0, 2000, 1000]);
    close(tile.scale, [2, 1]);
    close(tile.offset, [-0.5, 0]);
  });
  it("铺放矩形总在画布内：setViewport 超界是校验错误", () => {
    for (const style of ["fill", "fit", "stretch", "center", "tile"] as const) {
      for (const [w, h] of [
        [1921, 1081],
        [1071, 603],
        [333, 777],
      ]) {
        const [left, top, width, height] = scenePlacement(style, 1920, 1080, w, h, 1.5).rect;
        expect(left + width).toBeLessThanOrEqual(w);
        expect(top + height).toBeLessThanOrEqual(h);
        expect([left, top, width, height].every(Number.isInteger)).toBe(true);
      }
    }
  });
  it("尺寸无效时铺满，不产生 NaN", () => {
    expect(scenePlacement("fit", 0, 0, 100, 100)).toEqual({ rect: [0, 0, 100, 100], offset: [0, 0], scale: [1, 1] });
  });
  it("指针：fill / stretch 取窗口坐标，其余换算到场景上", () => {
    const pillar = scenePlacement("fit", 1000, 1000, 2000, 1000);
    expect(scenePointer("fill", pillar, 2000, 1000, 0.25, 0.5)).toEqual([0.25, 0.5]);
    expect(scenePointer("stretch", pillar, 2000, 1000, 0.25, 0.5)).toEqual([0.25, 0.5]);
    close(scenePointer("fit", pillar, 2000, 1000, 0.5, 0.5), [0.5, 0.5]);
    close(scenePointer("fit", pillar, 2000, 1000, 0.25, 0), [0, 0]);
    close(scenePointer("fit", pillar, 2000, 1000, 0.75, 1), [1, 1]);
    // 留白处在 0…1 之外
    expect(scenePointer("fit", pillar, 2000, 1000, 0, 0.5)[0]).toBeLessThan(0);
    const large = scenePlacement("center", 4000, 2000, 2000, 1000);
    close(scenePointer("center", large, 2000, 1000, 0, 0), [0.25, 0.25]);
    const tile = scenePlacement("tile", 1000, 1000, 2000, 1000);
    close(scenePointer("tile", tile, 2000, 1000, 0, 0.5), [0.5, 0.5]);
    close(scenePointer("tile", tile, 2000, 1000, 0.5, 0.5), [0.5, 0.5]);
  });
  it("离屏目标不超过设备上限", () => {
    expect(sceneTargetSize(1920, 1080, 8192)).toEqual([1920, 1080]);
    expect(sceneTargetSize(16384, 4096, 8192)).toEqual([8192, 2048]);
  });
});

describe("画布尺寸（canvasSize）", () => {
  it("显示缩放为 1、没超上限：与只按 DPR 取整逐位相同", () => {
    for (const [w, h, dpr] of [
      [1920, 1080, 1],
      [1920, 1080, 1.5],
      [2560, 1440, 1.25],
      [1366.4, 767.6, 1.75],
      [5461.33, 1024, 1.5],
    ]) {
      const size = canvasSize(w, h, dpr, 1, 8192);
      expect([size.width, size.height]).toEqual([Math.round(w * dpr), Math.round(h * dpr)]);
      expect(size.pixelRatio).toBe(dpr);
    }
  });

  it("超上限时宽高按同一比例缩，宽高比不变", () => {
    // shimmering_particles：5760×1080、DPR 1.5 → 8640×1620；旧算法只钳宽得 8192×1620（宽高比 5.06）
    const wide = canvasSize(5760, 1080, 1.5, 1, 8192);
    expect([wide.width, wide.height]).toEqual([8192, 1536]);
    expect(wide.width / wide.height).toBeCloseTo(5760 / 1080, 3);
    close([wide.pixelRatio], [1.5 * (8192 / 8640)]);
    // 7860×4404、DPR 1.5：旧算法得 8192×6606（1.24），应保持 1.78
    const big = canvasSize(7860, 4404, 1.5, 1, 8192);
    expect(big.width).toBe(8192);
    expect(big.width / big.height).toBeCloseTo(7860 / 4404, 3);
    // 竖向超限：按高缩
    const tall = canvasSize(4000, 5700, 1.5, 1, 8192);
    expect(tall.height).toBe(8192);
    expect(tall.width).toBe(Math.round(4000 * 1.5 * (8192 / 8550)));
    for (const size of [wide, big, tall]) {
      expect(Math.max(size.width, size.height)).toBeLessThanOrEqual(8192);
      expect([size.width, size.height].every(Number.isInteger)).toBe(true);
    }
  });

  it("取整后正好等于上限的不缩；四舍五入超过上限的才缩", () => {
    expect(canvasSize(8192.3, 100, 1, 1, 8192)).toEqual({ width: 8192, height: 100, pixelRatio: 1 });
    const over = canvasSize(8192.6, 100, 1, 1, 8192);
    expect(over.width).toBe(8192);
    expect(over.pixelRatio).toBeLessThan(1);
  });

  it("显示缩放：按实际显示大小 × DPR 渲染", () => {
    // 预览把 5760×1080 的画布缩到约 1034 CSS 像素宽，DPR 1.5 下约 1551×291 个设备像素
    const scale = 1034 / 5760;
    const preview = canvasSize(5760, 1080, 1.5, scale, 8192);
    expect([preview.width, preview.height]).toEqual([1551, 291]);
    close([preview.pixelRatio], [1.5 * scale]);
    // 放大显示时画布也跟着大，但仍不超上限、宽高比不变
    const zoomed = canvasSize(1920, 1080, 2, 3, 8192);
    expect(zoomed.width).toBe(8192);
    expect(zoomed.width / zoomed.height).toBeCloseTo(1920 / 1080, 3);
  });

  it("每边至少 1 像素", () => {
    expect(canvasSize(0, 0, 1, 1, 8192)).toMatchObject({ width: 1, height: 1 });
    expect(canvasSize(1920, 1080, 1, 0.0001, 8192)).toMatchObject({ width: 1, height: 1 });
    expect(canvasSize(100000, 1, 1, 1, 8192)).toMatchObject({ width: 8192, height: 1 });
  });

  it("center：一个场景像素对一个布局 CSS 像素，缩小显示时构图与不缩放时相同", () => {
    // 1920×1080 的桌面画布、800×600 的场景、DPR 1.5
    const full = canvasSize(1920, 1080, 1.5, 1, 8192);
    const shown = scenePlacement("center", 800, 600, full.width, full.height, full.pixelRatio);
    expect(shown.rect).toEqual([840, 360, 1200, 900]);
    // 预览缩到 1/4 显示：画布 720×405，场景占画布的比例不变
    const small = canvasSize(1920, 1080, 1.5, 0.25, 8192);
    const preview = scenePlacement("center", 800, 600, small.width, small.height, small.pixelRatio);
    expect(preview.rect).toEqual([210, 90, 300, 225]);
    expect(preview.rect[2] / small.width).toBeCloseTo(shown.rect[2] / full.width, 6);
    expect(preview.rect[3] / small.height).toBeCloseTo(shown.rect[3] / full.height, 6);
    // 超上限缩小后同样：5760×1080 的画布、DPR 1.5 被缩到 8192 宽，场景仍占 1/3 宽
    const wide = canvasSize(5760, 1080, 1.5, 1, 8192);
    const third = scenePlacement("center", 1920, 1080, wide.width, wide.height, wide.pixelRatio);
    expect(third.rect[2] / wide.width).toBeCloseTo(1 / 3, 3);
    expect(third.rect[3]).toBe(wide.height);
  });
});

describe("纹理上传布局", () => {
  it("BC3 按 4×4 块计行跨度，小 mip 补满一块", () => {
    expect(mipCopyLayout(4, 2048, 1024)).toEqual({
      bytesPerRow: 8192,
      rowsPerImage: 256,
      width: 2048,
      height: 1024,
      byteLength: 2097152,
    });
    expect(mipCopyLayout(4, 4, 2)).toEqual({ bytesPerRow: 16, rowsPerImage: 1, width: 4, height: 4, byteLength: 16 });
    expect(mipCopyLayout(4, 2, 2).byteLength).toBe(16);
    expect(mipCopyLayout(4, 1, 1).width).toBe(4);
    expect(mipCopyLayout(0, 3, 2)).toEqual({ bytesPerRow: 12, rowsPerImage: 2, width: 3, height: 2, byteLength: 24 });
    // BC7（格式 12，`82176594`）与 BC3 同样是 4×4 块、每块 16 字节
    expect(mipCopyLayout(12, 2048, 1024)).toEqual(mipCopyLayout(4, 2048, 1024));
    expect(mipCopyLayout(12, 1, 1)).toEqual({ bytesPerRow: 16, rowsPerImage: 1, width: 4, height: 4, byteLength: 16 });
    // 格式表外的照抛（1/2/3/5 是 WPE 加载时转 RGBA 的旧格式，10、11 是半精度）
    for (const format of [1, 2, 3, 5, 10, 11]) expect(() => mipCopyLayout(format, 1, 1)).toThrow(SceneRenderError);
  });
  it("R8 每像素 1 字节、RG88 每像素 2 字节，紧排、不按 4 或 256 对齐", () => {
    expect(mipCopyLayout(9, 1, 1)).toEqual({ bytesPerRow: 1, rowsPerImage: 1, width: 1, height: 1, byteLength: 1 });
    expect(mipCopyLayout(9, 2, 2)).toEqual({ bytesPerRow: 2, rowsPerImage: 2, width: 2, height: 2, byteLength: 4 });
    // 语料里的奇数尺寸：strings.tex 第 2 级 125×125
    expect(mipCopyLayout(9, 125, 125)).toEqual({
      bytesPerRow: 125,
      rowsPerImage: 125,
      width: 125,
      height: 125,
      byteLength: 15625,
    });
    expect(mipCopyLayout(8, 1, 1)).toEqual({ bytesPerRow: 2, rowsPerImage: 1, width: 1, height: 1, byteLength: 2 });
    expect(mipCopyLayout(8, 2, 2)).toEqual({ bytesPerRow: 4, rowsPerImage: 2, width: 2, height: 2, byteLength: 8 });
    // 语料里的奇数尺寸：ripple_single.tex 第 4 级 14×4、waterflow_mask 1901×846
    expect(mipCopyLayout(8, 14, 4)).toEqual({
      bytesPerRow: 28,
      rowsPerImage: 4,
      width: 14,
      height: 4,
      byteLength: 112,
    });
    expect(mipCopyLayout(8, 1901, 846).byteLength).toBe(3216492);
  });
  it("BC1 每 4×4 块 8 字节、BC2 16 字节，小于 4 的 mip 也写满一块", () => {
    expect(mipCopyLayout(7, 1, 1)).toEqual({ bytesPerRow: 8, rowsPerImage: 1, width: 4, height: 4, byteLength: 8 });
    expect(mipCopyLayout(7, 2, 2)).toEqual({ bytesPerRow: 8, rowsPerImage: 1, width: 4, height: 4, byteLength: 8 });
    expect(mipCopyLayout(7, 6, 10)).toEqual({ bytesPerRow: 16, rowsPerImage: 3, width: 8, height: 12, byteLength: 48 });
    // dxt1.tex 的 620×220，以及它下一级的 310×110（不是 4 的倍数）
    expect(mipCopyLayout(7, 620, 220)).toEqual({
      bytesPerRow: 1240,
      rowsPerImage: 55,
      width: 620,
      height: 220,
      byteLength: 68200,
    });
    expect(mipCopyLayout(7, 310, 110)).toEqual({
      bytesPerRow: 624,
      rowsPerImage: 28,
      width: 312,
      height: 112,
      byteLength: 17472,
    });
    expect(mipCopyLayout(6, 1, 1)).toEqual({ bytesPerRow: 16, rowsPerImage: 1, width: 4, height: 4, byteLength: 16 });
    expect(mipCopyLayout(6, 2, 2)).toEqual({ bytesPerRow: 16, rowsPerImage: 1, width: 4, height: 4, byteLength: 16 });
    expect(mipCopyLayout(6, 6, 10)).toEqual({ bytesPerRow: 32, rowsPerImage: 3, width: 8, height: 12, byteLength: 96 });
    expect(mipCopyLayout(6, 1024, 1024).byteLength).toBe(1048576);
  });
  it("R8 / RG88 / BC1 / BC2 的 mip 链校验", () => {
    const r8 = [
      { width: 5, height: 3, bytes: new Uint8Array(15) },
      { width: 2, height: 1, bytes: new Uint8Array(2) },
      { width: 1, height: 1, bytes: new Uint8Array(1) },
    ];
    expect(planTextureUpload(texture({ format: 9, mips: r8 })).map((l) => l.bytesPerRow)).toEqual([5, 2, 1]);
    expect(() => planTextureUpload(texture({ format: 9, mips: [{ ...r8[0], bytes: new Uint8Array(14) }] }))).toThrow(
      "texture-data",
    );
    const rg88 = [
      { width: 3, height: 2, bytes: new Uint8Array(12) },
      { width: 1, height: 1, bytes: new Uint8Array(2) },
    ];
    expect(planTextureUpload(texture({ format: 8, mips: rg88 })).map((l) => l.byteLength)).toEqual([12, 2]);
    expect(() => planTextureUpload(texture({ format: 8, mips: [{ ...rg88[0], bytes: new Uint8Array(6) }] }))).toThrow(
      "texture-data",
    );
    const block = (bytes: number) => [
      { width: 8, height: 4, bytes: new Uint8Array(2 * bytes) },
      { width: 4, height: 2, bytes: new Uint8Array(bytes) },
      { width: 2, height: 1, bytes: new Uint8Array(bytes) },
      { width: 1, height: 1, bytes: new Uint8Array(bytes) },
    ];
    expect(planTextureUpload(texture({ format: 7, mips: block(8) })).map((l) => l.byteLength)).toEqual([16, 8, 8, 8]);
    expect(planTextureUpload(texture({ format: 6, mips: block(16) })).map((l) => l.byteLength)).toEqual([
      32, 16, 16, 16,
    ]);
    // BC1 的数据按 BC2 的块长算会不够
    expect(() => planTextureUpload(texture({ format: 6, mips: block(8) }))).toThrow("texture-data");
    // BC 的第 0 级必须是 4 的倍数（WebGPU 建压缩纹理的要求）
    expect(() =>
      planTextureUpload(texture({ format: 7, mips: [{ width: 6, height: 4, bytes: new Uint8Array(16) }] })),
    ).toThrow("texture-size");
  });
  it("mip 链校验", () => {
    expect(mipSize(2048, 11)).toBe(1);
    const mips = [
      { width: 8, height: 4, bytes: new Uint8Array(32) },
      { width: 4, height: 2, bytes: new Uint8Array(16) },
      { width: 2, height: 1, bytes: new Uint8Array(16) },
    ];
    expect(planTextureUpload(texture({ format: 4, mips })).map((l) => l.byteLength)).toEqual([32, 16, 16]);
    expect(() => planTextureUpload(texture({ format: 4, mips: [mips[0], mips[2]] }))).toThrow("texture-mip");
    expect(() => planTextureUpload(texture({ format: 4, mips: [{ ...mips[0], bytes: new Uint8Array(8) }] }))).toThrow(
      "texture-data",
    );
    expect(() =>
      planTextureUpload(texture({ format: 4, mips: [{ width: 6, height: 4, bytes: new Uint8Array(64) }] })),
    ).toThrow("texture-size");
    expect(() => planTextureUpload(texture({ format: 4 }))).toThrow("texture-empty");
  });
  it("采样器与所需特性", () => {
    expect(samplerDescriptor({ clampUVs: true, noInterpolation: false })).toMatchObject({
      addressModeU: "clamp-to-edge",
      magFilter: "linear",
      mipmapFilter: "linear",
      maxAnisotropy: 8,
    });
    expect(samplerDescriptor({ clampUVs: false, noInterpolation: true })).toMatchObject({
      addressModeV: "repeat",
      minFilter: "nearest",
      mipmapFilter: "nearest",
      maxAnisotropy: 1,
    });
    // 单级 mip 的纹理（effect 遮罩、视频）同样是各向异性：采样器不看 mip 级数（p12a B1）
    expect(samplerDescriptor({ clampUVs: false, noInterpolation: false })).toMatchObject({
      magFilter: "linear",
      mipmapFilter: "linear",
      maxAnisotropy: 8,
    });
    expect(requiredFeatures([{ format: 0 }, { format: 4 }, { format: 4 }])).toEqual(["texture-compression-bc"]);
    expect(requiredFeatures([{ format: 7 }])).toEqual(["texture-compression-bc"]);
    expect(requiredFeatures([{ format: 6 }])).toEqual(["texture-compression-bc"]);
    expect(requiredFeatures([{ format: 9 }, { format: 6 }, { format: 7 }, { format: 8 }])).toEqual([
      "texture-compression-bc",
    ]);
    expect(requiredFeatures([{ format: 0 }, { format: 8 }, { format: 9 }])).toEqual([]);
  });
  it("缺 BC 特性时 BC1 / BC2 场景退回 webgpu:no-bc，R8 / RG88 不受影响", () => {
    const bundle = (format: number) =>
      ({
        unsupported: [],
        textures: [texture({ format })],
        layers: [],
        scripts: { list: [] },
      }) as unknown as SceneBundle;
    expect(checkRenderable(bundle(7), new Set())).toEqual(["webgpu:no-bc"]);
    expect(checkRenderable(bundle(6), new Set())).toEqual(["webgpu:no-bc"]);
    expect(checkRenderable(bundle(7), new Set(["texture-compression-bc"]))).toEqual([]);
    expect(checkRenderable(bundle(8), new Set())).toEqual([]);
    expect(checkRenderable(bundle(9), new Set())).toEqual([]);
  });
});

describe("uniform 打包", () => {
  // eagleflag `flag`（TINT=1）的真实布局
  const flag: UniformEntry[] = [
    { name: "g_ModelViewProjectionMatrix", type: "mat4x4<f32>", declared: "mat4", offset: 0, size: 64 },
    { name: "g_Time", type: "f32", declared: "float", offset: 64, size: 4 },
    { name: "g_WaveSpeed", type: "f32", declared: "float", offset: 68, size: 4 },
    { name: "g_Color1", type: "vec3<f32>", declared: "vec3", offset: 80, size: 12 },
    { name: "g_WaveStrength", type: "f32", declared: "float", offset: 124, size: 4 },
  ];
  it("标量、vec3、mat4 按偏移写", () => {
    const block = new UniformBlock(flag, 128);
    expect(block.data.byteLength).toBe(128);
    const m = Array.from({ length: 16 }, (_, i) => i + 1);
    block.set("g_ModelViewProjectionMatrix", m);
    block.set("g_Time", [2.5]);
    block.set("g_Color1", [0.1, 0.2, 0.3, 9]);
    block.set("g_WaveStrength", [0.3]);
    block.set("missing", [1]);
    const f = new Float32Array(block.data);
    expect(Array.from(f.slice(0, 16))).toEqual(m);
    expect(f[16]).toBe(2.5);
    close(f.slice(20, 24), [0.1, 0.2, 0.3, 0]);
    close([f[31]], [0.3]);
    expect(block.has("g_Time")).toBe(true);
    expect(block.has("missing")).toBe(false);
  });
  it("标量数组补成 vec4，按 16 字节步长", () => {
    const block = new UniformBlock(
      [
        {
          name: "g_AudioSpectrum16Left",
          type: "array<vec4<f32>, 4>",
          declared: "float",
          offset: 16,
          size: 64,
          array: 4,
          stride: 16,
        },
      ],
      80,
    );
    block.set("g_AudioSpectrum16Left", [1, 2, 3, 4]);
    const f = new Float32Array(block.data);
    expect([f[4], f[5], f[8], f[12], f[16]]).toEqual([1, 0, 2, 3, 4]);
  });
  it("音频频谱 uniform（P11a）：frameBuiltins 给的就是场景频谱的六个数组，按真实反射每个元素写 .x", () => {
    // 步骤 0 用真翻译器翻 p11-audio 的 CLK 着色器得到的反射（offset 照抄）
    const layout = [
      ["g_AudioSpectrum16Left", 16, 96],
      ["g_AudioSpectrum16Right", 16, 352],
      ["g_AudioSpectrum32Left", 32, 608],
      ["g_AudioSpectrum32Right", 32, 1120],
      ["g_AudioSpectrum64Left", 64, 1632],
      ["g_AudioSpectrum64Right", 64, 2656],
    ] as const;
    const block = new UniformBlock(
      layout.map(([name, n, offset]) => ({
        name,
        type: `array<vec4<f32>, ${n}>`,
        declared: "float",
        offset,
        size: n * 16,
        array: n,
        stride: 16,
      })),
    );
    const spectrum = new SceneSpectrum();
    // 直接填三块（不经归一化），每个值不同，便于认出写错了位置
    spectrum.spec64.forEach((_, i, a) => (a[i] = 1 + i));
    spectrum.spec32.forEach((_, i, a) => (a[i] = 1000 + i));
    spectrum.spec16.forEach((_, i, a) => (a[i] = 2000 + i));
    const frame = frameBuiltins({
      time: 0,
      frametime: 0,
      daytime: 0,
      pointer: [0, 0],
      pointerLast: [0, 0],
      cursor: [0, 0],
      audio: spectrum,
    });
    expect(frame.g_AudioSpectrum16Right).toBe(spectrum.R16);
    expect(frame.g_AudioSpectrum64Left).toBe(spectrum.L64);
    for (const [name] of layout) block.set(name, frame[name]);
    const f = new Float32Array(block.data);
    const expected: Record<string, ArrayLike<number>> = {
      g_AudioSpectrum16Left: spectrum.L16,
      g_AudioSpectrum16Right: spectrum.R16,
      g_AudioSpectrum32Left: spectrum.L32,
      g_AudioSpectrum32Right: spectrum.R32,
      g_AudioSpectrum64Left: spectrum.L64,
      g_AudioSpectrum64Right: spectrum.R64,
    };
    for (const [name, n, offset] of layout)
      for (let i = 0; i < n; i++) {
        const at = (offset + 16 * i) >> 2;
        expect(f[at], `${name}[${i}]`).toBe(expected[name][i]);
        // .yzw 保持 0
        expect([f[at + 1], f[at + 2], f[at + 3]], `${name}[${i}].yzw`).toEqual([0, 0, 0]);
      }
  });
  it("mat3 列步长 16、整数写成 i32", () => {
    const block = new UniformBlock([
      { name: "m", type: "mat3x3<f32>", declared: "mat3", offset: 0, size: 48 },
      { name: "n", type: "vec2<i32>", declared: "ivec2", offset: 48, size: 8 },
    ]);
    block.set("m", [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    block.set("n", [-3.7, 5]);
    const f = new Float32Array(block.data);
    expect(Array.from(f.slice(0, 12))).toEqual([1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0]);
    expect(Array.from(new Int32Array(block.data, 48, 2))).toEqual([-3, 5]);
  });
  it("类型解析", () => {
    expect(parseShape("mat4x4<f32>")).toEqual({ scalar: "f32", columns: 4, rows: 4 });
    expect(parseShape("array<vec4<f32>, 16>")).toEqual({ scalar: "f32", columns: 1, rows: 4 });
    expect(parseShape("vec3u")).toEqual({ scalar: "u32", columns: 1, rows: 3 });
    expect(parseShape("i32")).toEqual({ scalar: "i32", columns: 1, rows: 1 });
    expect(declaredComponents("vec3", parseShape("vec3<f32>"))).toBe(3);
    expect(declaredComponents("float", parseShape("vec4<f32>"))).toBe(1);
    expect(declaredComponents("mat4", parseShape("mat4x4<f32>"))).toBe(16);
    expect(declaredComponents(undefined, parseShape("mat3x3<f32>"))).toBe(9);
  });
  it("内置值：纹理分辨率、颜色、帧值", () => {
    const values = staticBuiltins({
      modelViewProjection: identity(),
      modelViewProjectionInverse: identity(),
      model: identity(),
      viewProjection: identity(),
      layer: { alpha: 0.5, color: [1, 0.5, 0.25] },
      textures: [undefined, { width: 1920, height: 1080, textureWidth: 2048, textureHeight: 2048 }],
      screenSize: [1920, 1080],
      eye: [0, 0, 1],
    });
    expect(values.g_Texture1Resolution).toEqual([2048, 2048, 1920, 1080]);
    expect(values.g_Texture1Texel).toEqual([1 / 2048, 1 / 2048, 2048, 2048]);
    // 空槽（WPE `FUN_1400d8300`）
    expect(values.g_Texture0Resolution).toEqual([2, 2, 2, 2]);
    expect(values.g_Texture0Texel).toEqual([0.5, 0.5, 2, 2]);
    expect(values.g_Color4).toEqual([1, 0.5, 0.25, 0.5]);
    expect(values.g_TexelSize).toEqual([1 / 1920, 1 / 1080]);
    expect(values.g_Screen).toEqual([1920, 1080, 1920 / 1080]);
    const frame = frameBuiltins({
      time: 3,
      frametime: 0.016,
      daytime: 0.5,
      pointer: [0.1, 0.2],
      pointerLast: [0, 0],
      cursor: [0.7, 0.8],
    });
    expect(frame.g_Time).toEqual([3]);
    expect(frame.g_Frametime).toEqual([0.016]);
    expect(frame.g_PointerState).toEqual([0, 0, 0, 0]);
    // 音频频谱（P11a）：不给时六个全 0、长度 16 / 32 / 64
    for (const [name, length] of [
      ["g_AudioSpectrum16Left", 16],
      ["g_AudioSpectrum16Right", 16],
      ["g_AudioSpectrum32Left", 32],
      ["g_AudioSpectrum32Right", 32],
      ["g_AudioSpectrum64Left", 64],
      ["g_AudioSpectrum64Right", 64],
    ] as const) {
      expect(frame[name].length, name).toBe(length);
      expect(
        Array.from(frame[name]).every((v) => v === 0),
        name,
      ).toBe(true);
    }
    // h/24 + m/1440 + s/86400 + ms/8.64e7
    expect(daytimeOf(new Date(2026, 0, 1, 12, 30, 15, 500))).toBeCloseTo(
      0.5 + 30 / 1440 + 15 / 86400 + 500 / 8.64e7,
      9,
    );
  });
});

describe("程序", () => {
  it("混合状态照 LWE", () => {
    expect(blendState("translucent")?.color).toEqual({
      operation: "add",
      srcFactor: "src-alpha",
      dstFactor: "one-minus-src-alpha",
    });
    expect(blendState("additive")?.alpha).toMatchObject({ srcFactor: "src-alpha", dstFactor: "one" });
    expect(blendState("normal")?.color).toMatchObject({ srcFactor: "one", dstFactor: "zero" });
    expect(blendState("disabled")).toBeUndefined();
  });
  it("顶点布局按 location 交错，未知属性补 0", () => {
    const packing = vertexPacking([
      { name: "a_Position", location: 0, type: "vec3" },
      { name: "a_TexCoord", location: 1, type: "vec2" },
      { name: "a_Bones", location: 2, type: "mat4" },
    ]);
    expect(packing.layout.arrayStride).toBe(20 + 64);
    expect(Array.from(packing.layout.attributes, (a) => [a.shaderLocation, a.offset, a.format])).toEqual([
      [0, 0, "float32x3"],
      [1, 12, "float32x2"],
      [2, 20, "float32x4"],
      [3, 36, "float32x4"],
      [4, 52, "float32x4"],
      [5, 68, "float32x4"],
    ]);
    const data = new Float32Array(packing.pack(layerQuad([2, 2], [0.5, 1])));
    expect(Array.from(data.slice(0, 5))).toEqual([-1, 1, 0, 0, 0]);
    expect(data[42 + 3]).toBe(0.5); // 第 3 个顶点（右上）的 u；顶点顺序改成左上、左下、右上、右下后原来的第 2 个顶点（右下）挪到了第 4 个
    expect(() => vertexPacking([{ name: "x", location: 0, type: "dvec2" }])).toThrow("render:attribute");
  });
  it("bind group layout 照翻译结果", () => {
    const entries = bindGroupLayoutEntries({
      ok: true,
      uniforms: [{ name: "g_Time", type: "f32", offset: 0, size: 4 }],
      textures: [
        { slot: 0, name: "g_Texture0", kind: "2d", binding: 1, samplerBinding: 2 },
        { slot: 3, name: "g_Texture3", kind: "2d-comparison", binding: 7, samplerBinding: 8 },
      ],
    });
    expect(entries.map((e) => [e.binding, e.buffer?.type ?? e.texture?.sampleType ?? e.sampler?.type])).toEqual([
      [0, "uniform"],
      [1, "float"],
      [2, "filtering"],
      [7, "depth"],
      [8, "comparison"],
    ]);
    expect(bindGroupLayoutEntries({ ok: true, textures: [] })).toEqual([]);
  });
});

describe("时钟与节流", () => {
  it("暂停期间不走时，恢复后接着走", () => {
    let now = 1000;
    const clock = new PausableClock(() => now);
    expect(clock.seconds()).toBe(0);
    clock.resume();
    now += 2000;
    clock.pause();
    now += 5000;
    expect(clock.seconds()).toBe(2);
    clock.resume();
    clock.resume();
    now += 500;
    expect(clock.seconds()).toBe(2.5);
    expect(clock.running).toBe(true);
  });
  it("144 Hz 回调节流到约 60 fps，不节流时每帧都画", () => {
    const throttle = new FrameThrottle(60);
    let frames = 0;
    for (let i = 0; i < 1440; i++) if (throttle.ready(i * (1000 / 144))) frames++;
    expect(frames).toBeGreaterThan(560);
    expect(frames).toBeLessThanOrEqual(601);
    const open = new FrameThrottle(0);
    expect([0, 1, 2].every((t) => open.ready(t))).toBe(true);
    const sixty = new FrameThrottle(60);
    let all = 0;
    for (let i = 0; i < 600; i++) if (sixty.ready(i * (1000 / 60) + (i % 2 ? 0.4 : -0.4))) all++;
    expect(all).toBe(600);
  });
  it("运行中改帧上限（setMaxFps）：下一次回调立即渲染，之后按新节拍；改成 0 不节流、再改回来恢复", () => {
    const tick = 1000 / 144;
    const count = (throttle: FrameThrottle, from: number, to: number) => {
      let frames = 0;
      for (let i = from; i < to; i++) if (throttle.ready(i * tick)) frames++;
      return frames;
    };
    const throttle = new FrameThrottle(60);
    // 前 10 秒 60 fps
    expect(count(throttle, 0, 1440)).toBeGreaterThan(560);
    // 切到 10 fps：切换后第一次回调就画（不等旧节拍），之后 10 秒约 100 帧
    throttle.setMaxFps(10);
    expect(throttle.ready(1440 * tick)).toBe(true);
    // 同值不动节拍：刚画过一帧，重复设置不会把下一次回调提前放行
    throttle.setMaxFps(10);
    expect(throttle.ready(1441 * tick)).toBe(false);
    const ten = count(throttle, 1442, 2880);
    expect(ten).toBeGreaterThanOrEqual(98);
    expect(ten).toBeLessThanOrEqual(100);
    // 0 不节流：每次回调都画
    throttle.setMaxFps(0);
    expect(count(throttle, 2880, 2980)).toBe(100);
    // 改回 30：约 30 fps
    throttle.setMaxFps(30);
    const thirty = count(throttle, 2980, 2980 + 1440);
    expect(thirty).toBeGreaterThanOrEqual(295);
    expect(thirty).toBeLessThanOrEqual(301);
  });
});

describe("可渲染性自查", () => {
  const base: SceneBundle = {
    general: {
      width: 1,
      height: 1,
      fields: generalDefaults(),
      clearVariable: false,
      perspectiveOverrideFov: (95 * Math.PI) / 180,
      postprocess: { level: "disabled", bloomFlag: false, hdrFlag: false, bloom: false, hdr: false },
      bloom: { ...BLOOM_DEFAULTS, tint: [1, 1, 1] },
    },
    layers: [],
    programs: [{ ok: true } as TranslateResult],
    textures: [texture({ format: 4, mips: [{ width: 4, height: 4, bytes: new Uint8Array(16) }] })],
    bloom: null,
    unsupported: [],
    bindings: [],
    scripts: { list: [] },
  };
  const pass = {
    key: "objects/0/passes/0",
    program: 0,
    blending: "normal",
    cullmode: "nocull",
    depthtest: "disabled",
    depthwrite: "disabled",
    textures: { 0: 0 },
    runtime: {},
    uniforms: {},
    framebuffer: false,
  };
  const layer = {
    id: 1,
    object: 0,
    parent: null,
    name: "a",
    origin: [0, 0, 0],
    scale: [1, 1, 1],
    angles: [0, 0, 0],
    size: [1, 1],
    alpha: 1,
    color: [1, 1, 1],
    brightness: 1,
    visible: true,
    visibleBound: false,
    parallaxDepth: [1, 1],
    solidLayer: false,
    instanced: false,
    noPadding: false,
    perspective: false,
    passthroughModel: false,
    group: null,
    subtree: [],
    groupUpload: null,
    copyBackground: true,
    clampUVs: true,
    noInterpolation: false,
    fullscreen: false,
    fullscreenSize: null,
    passes: [pass],
    colorBlendMode: 0,
    effects: [],
    passthrough: null,
    particle: null,
  };
  it("缺 BC、多 pass、缺程序、unsupported 原样带上", () => {
    const bc = new Set(["texture-compression-bc"]);
    expect(checkRenderable({ ...base, layers: [layer] }, bc)).toEqual([]);
    expect(checkRenderable({ ...base, layers: [layer] }, new Set())).toEqual(["webgpu:no-bc"]);
    expect(checkRenderable({ ...base, layers: [{ ...layer, passes: [pass, pass] }] }, bc)).toEqual([
      "render:multi-pass",
    ]);
    expect(checkRenderable({ ...base, layers: [{ ...layer, passes: [{ ...pass, program: null }] }] }, bc)).toEqual([
      "render:no-program",
    ]);
    expect(checkRenderable({ ...base, unsupported: ["object:particle"] }, bc)).toEqual(["object:particle"]);
    expect(checkRenderable({ ...base, layers: [{ ...layer, visible: false, passes: [pass, pass] }] }, bc)).toEqual([]);
  });
  it("错误整理成原因键", () => {
    expect(reasonsOf(new SceneRenderError(["a", "b"]), "x")).toEqual(["a", "b"]);
    expect(reasonsOf(new Error("坏了\n  第二行"), "compile")).toEqual(["compile:坏了 第二行"]);
  });
});

// 本机语料：只读编译 P1 三张样本，在 Node 里走一遍渲染器的纯逻辑部分（上传布局、顶点布局、uniform 打包、几何）。
const root = process.env.KABEGAME_WPE_ROOT;
const wasm = join(__dirname, "..", "wpesl2wgsl", "wpesl2wgsl.wasm");
const reader: SceneReader = {
  async readWhole(path) {
    try {
      return new Uint8Array(readFileSync(path));
    } catch {
      throw new TypeError("Failed to fetch");
    }
  },
  async readRange(path, start, end) {
    let bytes: Buffer;
    try {
      bytes = readFileSync(path);
    } catch {
      throw new TypeError("Failed to fetch");
    }
    if (start >= bytes.length) throw new TypeError("Failed to fetch");
    return new Uint8Array(bytes.subarray(start, end));
  },
};

describe.skipIf(!root || !existsSync(wasm))("本机 P1 样本的渲染准备", () => {
  it.each(["eagleflag", "deep_space", "beach"])(
    "%s",
    async (sample) => {
      const translator = await Wpesl2wgsl.fromBytes(readFileSync(wasm));
      const bundle = await compileScene({
        projectDir: join(root!, "projects", "defaultprojects", sample),
        sceneAssets: [join(root!, "assets")],
        reader,
        translator,
        userProperties: sample === "eagleflag" ? { flagcolor2: "0 0 1" } : {},
      });
      expect(checkRenderable(bundle, new Set(["texture-compression-bc"]))).toEqual([]);
      for (const tex of bundle.textures) expect(planTextureUpload(tex).length, tex.path).toBe(tex.mips.length);
      const vp = sceneViewProjection(bundle.general);
      for (const layer of bundle.layers) {
        const pass = layer.passes[0];
        const program = bundle.programs[pass.program!];
        const packing = vertexPacking(program.attributes ?? []);
        expect(packing.layout.arrayStride).toBe(20);
        const block = new UniformBlock((program.uniforms ?? []) as UniformEntry[], program.uniformBlockSize);
        for (const [name, values] of Object.entries(pass.uniforms)) block.set(name, values);
        expect(block.data.byteLength % 16).toBe(0);
        expect(block.data.byteLength).toBeGreaterThanOrEqual(program.uniformBlockSize ?? 0);
        expect(block.has("g_ModelViewProjectionMatrix")).toBe(true);
        // 每张纹理都绑在着色器声明过的槽位上
        for (const slot of Object.keys(pass.textures).map(Number))
          expect(program.textures?.some((t) => t.slot === slot && t.kind === "2d")).toBe(true);
        // 图层中心落在场景里
        const center = ndc(multiply(vp, layerLocalMatrix(layer)), 0, 0);
        expect(Math.abs(center[0])).toBeLessThan(1);
        expect(Math.abs(center[1])).toBeLessThan(1);
      }
      if (sample === "eagleflag") {
        // 用户属性覆盖 flagcolor2 → g_Color3（材质 usershadervalues）
        expect(bundle.layers[0].passes[0].uniforms.g_Color3).toEqual([0, 0, 1]);
        const block = new UniformBlock(
          bundle.programs[0].uniforms as UniformEntry[],
          bundle.programs[0].uniformBlockSize,
        );
        block.set("g_Color3", bundle.layers[0].passes[0].uniforms.g_Color3);
        const color3 = bundle.programs[0].uniforms!.find((u) => u.name === "g_Color3")!;
        expect(Array.from(new Float32Array(block.data, color3.offset, 3))).toEqual([0, 0, 1]);
      }
      if (sample === "deep_space") {
        // flowmask 480×270 放在 512×512 里：纹理坐标收缩到实际图像
        const flow = bundle.textures.find((t) => t.path === "materials/flowmask.tex")!;
        close(textureUvExtent(flow), [480 / 512, 270 / 512]);
      }
    },
    60000,
  );
});

describe.skipIf(!root || !existsSync(wasm))("本机 P2a 样本的渲染准备", () => {
  it("razer_vortex：每层基础 pass → 合成 RT → tint 上屏，合成 RT 按图像尺寸", async () => {
    const translator = await Wpesl2wgsl.fromBytes(readFileSync(wasm));
    const bundle = await compileScene({
      projectDir: join(root!, "projects", "defaultprojects", "razer_vortex"),
      sceneAssets: [join(root!, "assets")],
      reader,
      translator,
      postprocess: "disabled",
    });
    expect(bundle.unsupported).toEqual([]);
    // 主线程解码的替身：位图尺寸就是 mip 表里的尺寸
    for (const texture of bundle.textures)
      if (texture.encoded)
        texture.mips = texture.encoded.mips.map((_, level) => ({
          width: mipSize(texture.textureWidth, level),
          height: mipSize(texture.textureHeight, level),
          bitmap: {} as ImageBitmap,
        }));
    expect(checkRenderable(bundle, new Set(["texture-compression-bc"]))).toEqual([]);
    const vortex = bundle.textures.find((t) => t.path === "materials/vortex.tex")!;
    expect(planBitmapUpload(vortex)).toBe(7);
    const plans = bundle.layers.map((layer) => planLayer(layer, bundle.textures));
    expect(plans.map((plan) => plan.composite)).toEqual([
      { count: 1, width: 3840, height: 2160 },
      { count: 1, width: 219, height: 216 },
      { count: 1, width: 64, height: 32 },
    ]);
    for (const [index, plan] of plans.entries()) {
      const steps = plan.steps.filter((step) => step.kind === "draw");
      expect(steps.map((step) => step.role)).toEqual(["base", "final"]);
      // 上屏借基础材质的 blend：vortex 是 normal，THS / led 是 translucent
      expect(steps[1].blending).toBe(bundle.layers[index].passes[0].blending);
      expect(steps[0].blending).toBeNull();
      const program = bundle.programs[steps[1].pass.program!];
      const block = new UniformBlock((program.uniforms ?? []) as UniformEntry[], program.uniformBlockSize);
      expect(block.has("g_Texture0Resolution")).toBe(true);
      expect(program.textures?.map((t) => t.slot)).toEqual([0, 1]);
    }
    // THS：219×216 放在 256×256 里，基础 pass 只采样有效区域
    const ths = plans[1].steps.find((step) => step.kind === "draw" && step.role === "base");
    if (ths?.kind === "draw") close(ths.uv, [219 / 256, 216 / 256]);
  }, 60000);
});
