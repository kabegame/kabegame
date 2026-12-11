// @vitest-environment happy-dom
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SettingRow from "@/components/settings/SettingRow.vue";
import { useSettingFocus } from "./useSettingFocus";

const reveal = vi.fn();
const done = vi.fn();
const scrolled = vi.fn();
const animated = vi.fn();
let reducedMotion = false;

/** 分区没切过去之前不渲染那一行（紧凑布局的一级列表） */
const Page = defineComponent({
  props: { focus: String, empty: Boolean },
  setup(props) {
    const root = ref<HTMLElement | null>(null);
    const tab = ref("general");
    useSettingFocus({
      focus: () => props.focus,
      root,
      reveal: (name) => {
        reveal(name);
        tab.value = name;
      },
      done,
    });
    return () =>
      h(
        "div",
        { ref: root },
        tab.value === "wallpaper" && !props.empty
          ? [h(SettingRow, { label: "a" }), h(SettingRow, { label: "b", anchor: "wpeEngineDir" })]
          : [],
      );
  },
});

/** 走完 nextTick 与等布局稳定的两帧 */
async function settle() {
  await flushPromises();
  for (let i = 0; i < 4; i++) {
    await new Promise((resolve) => requestAnimationFrame(resolve));
    await flushPromises();
  }
}

beforeEach(() => {
  for (const fn of [reveal, done, scrolled, animated]) fn.mockClear();
  reducedMotion = false;
  vi.stubGlobal("matchMedia", () => ({ matches: reducedMotion }));
  HTMLElement.prototype.scrollIntoView = function (this: HTMLElement, options?: unknown) {
    scrolled(this.dataset.settingAnchor, options);
  } as typeof HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.animate = function (this: HTMLElement) {
    animated(this.dataset.settingAnchor);
    return {} as Animation;
  } as typeof HTMLElement.prototype.animate;
});
afterEach(() => vi.unstubAllGlobals());

describe("useSettingFocus", () => {
  it("挂载时带着锚点：切到所在分区，滚到中间并高亮那一行，完了通知", async () => {
    const wrapper = mount(Page, { props: { focus: "wpeEngineDir" }, attachTo: document.body });
    await settle();
    expect(reveal).toHaveBeenCalledExactlyOnceWith("wallpaper");
    expect(scrolled).toHaveBeenCalledExactlyOnceWith("wpeEngineDir", { block: "center", behavior: "smooth" });
    expect(animated).toHaveBeenCalledExactlyOnceWith("wpeEngineDir");
    expect(done).toHaveBeenCalledOnce();
    wrapper.unmount();
  });

  it("包着设置页的弹窗还在播弹出动画（带缩放）：等它播完再滚，不然量到的位置是缩过的；别处的动画不等", async () => {
    let finish!: () => void;
    const finished = new Promise<void>((resolve) => (finish = resolve));
    const elsewhere = document.createElement("div");
    document.getAnimations = () =>
      [
        { effect: { target: document.body }, finished },
        { effect: { target: elsewhere }, finished: new Promise(() => {}) },
      ] as unknown as Animation[];
    try {
      const wrapper = mount(Page, { props: { focus: "wpeEngineDir" }, attachTo: document.body });
      await settle();
      expect(reveal).toHaveBeenCalledOnce();
      expect(scrolled).not.toHaveBeenCalled();
      finish();
      await settle();
      expect(scrolled).toHaveBeenCalledOnce();
      wrapper.unmount();
    } finally {
      delete (document as Partial<Document>).getAnimations;
    }
  });

  it("没有锚点、锚点不认识（地址栏里乱写的、对象自带的属性名）：什么都不做", async () => {
    for (const focus of [undefined, "nope", "toString"]) {
      const wrapper = mount(Page, { props: { focus }, attachTo: document.body });
      await settle();
      wrapper.unmount();
    }
    for (const fn of [reveal, scrolled, animated, done]) expect(fn).not.toHaveBeenCalled();
  });

  it("挂着的时候锚点才来也定位", async () => {
    const wrapper = mount(Page, { attachTo: document.body });
    await settle();
    await wrapper.setProps({ focus: "wpeEngineDir" });
    await settle();
    expect(scrolled).toHaveBeenCalledOnce();
    wrapper.unmount();
  });

  it("系统开了减少动态效果：直接跳过去，照样高亮", async () => {
    reducedMotion = true;
    const wrapper = mount(Page, { props: { focus: "wpeEngineDir" }, attachTo: document.body });
    await settle();
    expect(scrolled).toHaveBeenCalledExactlyOnceWith("wpeEngineDir", { block: "center", behavior: "auto" });
    expect(animated).toHaveBeenCalledOnce();
    wrapper.unmount();
  });

  it("这个平台没有那一行：只切分区，照样通知；等待期间卸载的不再动", async () => {
    const empty = mount(Page, { props: { focus: "wpeEngineDir", empty: true }, attachTo: document.body });
    await settle();
    expect(scrolled).not.toHaveBeenCalled();
    expect(done).toHaveBeenCalledOnce();
    empty.unmount();

    done.mockClear();
    const gone = mount(Page, { props: { focus: "wpeEngineDir" }, attachTo: document.body });
    gone.unmount();
    await settle();
    expect(scrolled).not.toHaveBeenCalled();
    expect(done).not.toHaveBeenCalled();
  });
});
