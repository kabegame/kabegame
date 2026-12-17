// 设备丢失后的重建失败时，退回原因要带上丢失的原因（Linux 场景壁纸的 WebGPU 修复，点 4）。
import { describe, expect, it } from "vitest";
import { mergeLostReasons } from "./errors";

const LOST = ["webgpu:device-lost:unknown:vkAllocateMemory failed with VK_ERROR_OUT_OF_DEVICE_MEMORY"];

describe("mergeLostReasons", () => {
  it("没有丢失过：原样返回", () => {
    expect(mergeLostReasons(null, ["webgpu:no-adapter"])).toEqual(["webgpu:no-adapter"]);
    expect(mergeLostReasons([], ["webgpu:no-adapter"])).toEqual(["webgpu:no-adapter"]);
  });

  it("重建在取适配器 / 建设备时失败：丢失原因放在前面", () => {
    expect(mergeLostReasons(LOST, ["webgpu:no-adapter"])).toEqual([...LOST, "webgpu:no-adapter"]);
    expect(mergeLostReasons(LOST, ["webgpu:no-adapter:OperationError: boom"])).toEqual([
      ...LOST,
      "webgpu:no-adapter:OperationError: boom",
    ]);
    expect(mergeLostReasons(LOST, ["webgpu:device-failed:OperationError: lost"])).toEqual([
      ...LOST,
      "webgpu:device-failed:OperationError: lost",
    ]);
    expect(mergeLostReasons(LOST, ["webgpu:unavailable"])).toEqual([...LOST, "webgpu:unavailable"]);
  });

  it("重建在别处失败：不并丢失原因", () => {
    expect(mergeLostReasons(LOST, ["webgpu:no-bc"])).toEqual(["webgpu:no-bc"]);
    expect(mergeLostReasons(LOST, ["webgpu:device-lost:unknown:again"])).toEqual(["webgpu:device-lost:unknown:again"]);
    expect(mergeLostReasons(LOST, ["webgpu:no-adapter", "render:text-layout"])).toEqual([
      "webgpu:no-adapter",
      "render:text-layout",
    ]);
    // 前缀相同但不是这几个键
    expect(mergeLostReasons(LOST, ["webgpu:no-adapterx"])).toEqual(["webgpu:no-adapterx"]);
    expect(mergeLostReasons(LOST, [])).toEqual([]);
  });
});
