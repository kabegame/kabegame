import { effectScope, nextTick } from "vue";
import { describe, expect, it, vi } from "vitest";
import { openSettings, useSettingsRequests } from "./useSettingsEntry";

describe("useSettingsEntry", () => {
  it("请求交给宿主，同样的请求连着两次也各触发一次；宿主没了就没人接", async () => {
    const handler = vi.fn();
    const scope = effectScope();
    scope.run(() => useSettingsRequests(handler));

    openSettings({ focus: "wpeEngineDir" });
    await nextTick();
    openSettings({ focus: "wpeEngineDir" });
    await nextTick();
    expect(handler.mock.calls).toEqual([[{ focus: "wpeEngineDir" }], [{ focus: "wpeEngineDir" }]]);

    openSettings();
    await nextTick();
    expect(handler).toHaveBeenLastCalledWith({});

    scope.stop();
    openSettings();
    await nextTick();
    expect(handler).toHaveBeenCalledTimes(3);
  });
});
