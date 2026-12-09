import { describe, expect, it } from "vitest";
import {
  alignError,
  aspectMismatch,
  centerOffset,
  coverRatio,
  monitorRectInViewport,
  viewportOriginFromEvent,
  viewportOriginFromMetrics,
} from "./desktopAlign";

/** 实测取自 Windows 11、DPR 1.5 的 dev 应用：窗口外框 (1036, 5)、内容区 (1043, 35)。 */
const METRICS = {
  screenX: 1036,
  screenY: 5,
  outerWidth: 1219,
  innerWidth: 1204,
  outerHeight: 1440,
  innerHeight: 1403,
};

const mouse = (init: Partial<MouseEvent>) => init as MouseEvent;

describe("视口原点", () => {
  it("鼠标事件的 screen 与 client 之差就是视口左上", () => {
    expect(viewportOriginFromEvent(mouse({ screenX: 1453, screenY: 345, clientX: 410, clientY: 310 }))).toEqual({
      x: 1043,
      y: 35,
    });
  });

  it("没有事件、或事件没填坐标时交给调用方退回推算", () => {
    expect(viewportOriginFromEvent(null)).toBeNull();
    expect(viewportOriginFromEvent(mouse({ screenX: 0, screenY: 0, clientX: 0, clientY: 0 }))).toBeNull();
  });

  it("按窗口外框推算出的原点与鼠标事件的结果差不到 1 像素", () => {
    const origin = viewportOriginFromMetrics(METRICS);
    expect(Math.abs(origin.x - 1043)).toBeLessThanOrEqual(1);
    expect(Math.abs(origin.y - 35)).toBeLessThanOrEqual(1);
  });
});

describe("显示器矩形换算", () => {
  it("物理像素除以缩放后再减视口原点，窗口在屏幕内时坐标为负", () => {
    const rect = monitorRectInViewport(
      { position: { x: 0, y: 0 }, size: { width: 3840, height: 2160 }, scaleFactor: 1.5 },
      { x: 1043, y: 35 },
    );
    expect(rect).toEqual({ x: -1043, y: -35, width: 2560, height: 1440 });
  });

  it("副屏的原点也换算到同一个坐标系", () => {
    const rect = monitorRectInViewport(
      { position: { x: 3840, y: 0 }, size: { width: 1920, height: 1080 }, scaleFactor: 1 },
      { x: 4000, y: 100 },
    );
    expect(rect).toEqual({ x: -160, y: -100, width: 1920, height: 1080 });
  });
});

describe("cover 倍率与居中", () => {
  const target = { x: -1043, y: -35, width: 2560, height: 1440 };

  it("同比例时按任一轴都得到相同倍率", () => {
    expect(coverRatio({ x: 0, y: 0, width: 1280, height: 720 }, target)).toBeCloseTo(2, 10);
  });

  it("比例不同时取较大的那个轴，画布盖住整块屏幕", () => {
    // 画布比屏幕窄：按宽度要 2 倍、按高度只要 1.5 倍，取 2 倍后高度溢出
    const ratio = coverRatio({ x: 0, y: 0, width: 1280, height: 960 }, target);
    expect(ratio).toBeCloseTo(2, 10);
    expect(960 * ratio).toBeGreaterThan(target.height);
  });

  it("画布量成 0 时不改倍率", () => {
    expect(coverRatio({ x: 0, y: 0, width: 0, height: 0 }, target)).toBe(1);
  });

  it("居中位移把画布中心搬到屏幕中心", () => {
    const canvas = { x: 100, y: 50, width: 2560, height: 1440 };
    const offset = centerOffset(canvas, target);
    expect(offset).toEqual({ x: -1143, y: -85 });
    const moved = { ...canvas, x: canvas.x + offset.x, y: canvas.y + offset.y };
    expect(alignError(moved, target)).toBe(0);
  });
});

describe("残差与宽高比", () => {
  const target = { x: 0, y: 0, width: 2560, height: 1440 };

  it("盖住且居中时残差为 0，溢出的那一轴不算差", () => {
    expect(alignError({ x: -100, y: 0, width: 2760, height: 1440 }, target)).toBe(0);
  });

  it("没盖满时按缺的一半计残差", () => {
    expect(alignError({ x: 20, y: 0, width: 2520, height: 1440 }, target)).toBe(20);
  });

  it("偏移也算进残差", () => {
    expect(alignError({ x: 3, y: 0, width: 2560, height: 1440 }, target)).toBe(3);
  });

  it("同比例的宽高比差为 0，不同比例给出相对差", () => {
    expect(aspectMismatch({ x: 0, y: 0, width: 1280, height: 720 }, target)).toBe(0);
    // 4:3 对 16:9：(4/3) / (16/9) - 1 = -0.25
    expect(aspectMismatch({ x: 0, y: 0, width: 1600, height: 1200 }, target)).toBeCloseTo(0.25, 10);
  });
});
