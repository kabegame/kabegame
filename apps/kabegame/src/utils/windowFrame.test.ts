// @vitest-environment happy-dom

import { describe, expect, it } from "vitest";
import { windowControlInsets } from "./windowFrame";

describe("windowControlInsets", () => {
  it("按钮在右边：右端占掉视口宽度减去可用区域", () => {
    // KDE 默认布局，实测：1200 宽的窗口，三个按钮占右端 104 px
    expect(windowControlInsets({ x: 0, width: 1096 }, 1200)).toEqual({ left: 0, right: 104 });
  });

  it("按钮在左边：左端占掉可用区域的起点", () => {
    expect(windowControlInsets({ x: 104, width: 1096 }, 1200)).toEqual({ left: 104, right: 0 });
  });

  it("两边都有按钮", () => {
    expect(windowControlInsets({ x: 36, width: 1096 }, 1200)).toEqual({ left: 36, right: 68 });
  });

  it("没有原生按钮（区域为空或没有接口）时两边都是 0", () => {
    expect(windowControlInsets({ x: 0, width: 0 }, 1200)).toEqual({ left: 0, right: 0 });
    expect(windowControlInsets(null, 1200)).toEqual({ left: 0, right: 0 });
    expect(windowControlInsets(undefined, 1200)).toEqual({ left: 0, right: 0 });
  });

  it("小数与越界取整并夹到 0", () => {
    expect(windowControlInsets({ x: 0.4, width: 1200.6 }, 1200)).toEqual({ left: 0, right: 0 });
  });
});
