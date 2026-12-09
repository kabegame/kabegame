import { describe, expect, it, vi } from "vitest";
import { resolveDragDrop, type DragFileItem, type DragFilePlan, type DragFileZone } from "./dragFileZones";

const items: DragFileItem[] = [{ path: "/a.png", isDirectory: false, isImage: true, isVideo: false, isKgpg: false }];

const planOf = (label: string): DragFilePlan => ({ label, media: items, folders: [], plugins: [] });

/** 测试用热区：plan 返回给定值；el / rect 用不到，给个占位 */
function zone(plan: DragFilePlan | null, extra: { block?: boolean } = {}): DragFileZone {
  return {
    el: {} as HTMLElement,
    options: { plan: vi.fn(() => plan), onDrop: vi.fn(), ...extra },
    rect: () => ({}) as DOMRect,
  };
}

describe("resolveDragDrop：沿热区链冒泡", () => {
  it("内层接下时用内层，外层不再被询问", () => {
    const inner = zone(planOf("inner"));
    const outer = zone(planOf("outer"));
    const hit = resolveDragDrop([inner, outer], items);
    expect(hit?.zone).toBe(inner);
    expect(hit?.plan.label).toBe("inner");
    expect(outer.options.plan).not.toHaveBeenCalled();
  });

  it("内层不接时冒到外层", () => {
    const inner = zone(null);
    const outer = zone(planOf("outer"));
    const hit = resolveDragDrop([inner, outer], items);
    expect(hit?.zone).toBe(outer);
    expect(hit?.plan.label).toBe("outer");
    expect(inner.options.plan).toHaveBeenCalledWith(items);
  });

  it("block 的热区不接时到此为止，不再问外层", () => {
    const inner = zone(null, { block: true });
    const outer = zone(planOf("outer"));
    expect(resolveDragDrop([inner, outer], items)).toBeNull();
    expect(outer.options.plan).not.toHaveBeenCalled();
  });

  it("block 的热区接下时照常返回", () => {
    const inner = zone(planOf("inner"), { block: true });
    const outer = zone(planOf("outer"));
    expect(resolveDragDrop([inner, outer], items)?.zone).toBe(inner);
  });

  it("整条链都不接返回 null", () => {
    expect(resolveDragDrop([zone(null), zone(null)], items)).toBeNull();
  });

  it("空链返回 null", () => {
    expect(resolveDragDrop([], items)).toBeNull();
  });
});
