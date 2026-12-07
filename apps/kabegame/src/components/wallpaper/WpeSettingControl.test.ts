// @vitest-environment happy-dom
import { mount } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { describe, expect, it, vi } from "vitest";
import WpeSettingControl from "./WpeSettingControl.vue";
import { WPE_SETTING_DEFAULTS, type WpeVolumeMute } from "@/utils/wpeSettings";

vi.mock("@kabegame/i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("@/stores/ui", () => ({ useUiStore: () => ({ isCompact: false }) }));
vi.mock("@/composables/useDisplayMaxFps", () => ({ useDisplayMaxFps: () => ref(60) }));

/** 滑条桩：测试里直接发 commit */
const SliderStub = defineComponent({
  name: "WpeSettingSlider",
  props: { modelValue: Number },
  emits: ["commit"],
  setup: () => () => h("div", { class: "slider" }),
});

function mountVolume(volumeMute?: WpeVolumeMute) {
  return mount(WpeSettingControl, {
    props: {
      settingKey: "volume",
      values: { ...WPE_SETTING_DEFAULTS, volume: 0.6 },
      followAvailable: false,
      variant: "settings",
      volumeMute,
    },
    global: {
      stubs: {
        WpeSettingSlider: SliderStub,
        Tooltip: defineComponent({
          setup:
            (_, { slots }) =>
            () =>
              h("div", slots.default?.()),
        }),
      },
    },
  });
}

const muteButton = (wrapper: ReturnType<typeof mountVolume>) => wrapper.find('[data-testid="wpe-volume-mute"]');

describe("WpeSettingControl 音量旁的静音按钮", () => {
  it("没给 volumeMute（预览侧栏）：只有滑条", () => {
    const wrapper = mountVolume();
    expect(muteButton(wrapper).exists()).toBe(false);
    expect(wrapper.findComponent(SliderStub).exists()).toBe(true);
  });

  it("没静音：点按钮报静音，滑条照常", async () => {
    const wrapper = mountVolume({ muted: false });
    const button = muteButton(wrapper);
    expect(button.attributes("aria-pressed")).toBe("false");
    expect(button.attributes("aria-label")).toBe("settings.wallpaperMute");
    expect(wrapper.findComponent(SliderStub).classes()).not.toContain("opacity-50");

    await button.trigger("click");
    expect(wrapper.emitted("update:muted")).toEqual([[true]]);
  });

  it("静音中：按钮报取消静音，滑条变淡但仍显示原来的音量、照样能提交", async () => {
    const wrapper = mountVolume({ muted: true });
    const button = muteButton(wrapper);
    expect(button.attributes("aria-pressed")).toBe("true");
    expect(button.attributes("aria-label")).toBe("settings.wallpaperUnmute");
    const slider = wrapper.findComponent(SliderStub);
    expect(slider.classes()).toContain("opacity-50");
    expect(slider.props("modelValue")).toBe(0.6);

    await button.trigger("click");
    expect(wrapper.emitted("update:muted")).toEqual([[false]]);
    slider.vm.$emit("commit", 0.3);
    expect(wrapper.emitted("update")).toEqual([["volume", 0.3]]);
  });

  it("保存中：按钮不可点", () => {
    const wrapper = mountVolume({ muted: false, disabled: true });
    expect(muteButton(wrapper).attributes("disabled")).toBeDefined();
  });
});
