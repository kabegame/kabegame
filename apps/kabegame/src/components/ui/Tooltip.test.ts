// @vitest-environment happy-dom
import { DOMWrapper, mount } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { h, nextTick } from "vue";
import Tooltip from "./Tooltip.vue";

/**
 * 文字提示的弹出时机：弹层 / 对话框关闭时会把焦点还给触发元素（程序化聚焦），这时不能弹；
 * 键盘聚焦与悬停照常弹。happy-dom 把 :focus-visible 当成 :focus，两种聚焦分不出来，这里按需模拟它的真假。
 */
const wrappers: ReturnType<typeof mount>[] = [];
function render() {
  const wrapper = mount(Tooltip, {
    props: { content: "提示文字", delay: 0 },
    slots: { default: () => h("button", { type: "button", class: "trigger" }, "chip") },
    attachTo: document.body,
  });
  wrappers.push(wrapper);
  return wrapper;
}
const shown = () => new DOMWrapper(document.body).text().includes("提示文字");

/** 模拟这次聚焦是不是键盘带来的（浏览器按 :focus-visible 区分） */
function stubFocusVisible(value: boolean) {
  const matches = Element.prototype.matches;
  vi.spyOn(Element.prototype, "matches").mockImplementation(function (this: Element, selector: string) {
    return selector === ":focus-visible" ? value : matches.call(this, selector);
  });
}

async function focusTrigger(wrapper: ReturnType<typeof render>) {
  (wrapper.get(".trigger").element as HTMLButtonElement).focus();
  await nextTick();
  await nextTick();
}

afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount());
  vi.restoreAllMocks();
});

describe("Tooltip", () => {
  it("不是键盘带来的聚焦（弹层关闭后把焦点还给 chip）不弹提示", async () => {
    stubFocusVisible(false);
    const wrapper = render();
    await focusTrigger(wrapper);
    expect(shown()).toBe(false);
  });

  it("键盘聚焦照常弹出", async () => {
    stubFocusVisible(true);
    const wrapper = render();
    await focusTrigger(wrapper);
    expect(shown()).toBe(true);
  });

  it("鼠标悬停照常弹出", async () => {
    const wrapper = render();
    await wrapper.get(".trigger").trigger("pointermove", { pointerType: "mouse" });
    await new Promise((resolve) => setTimeout(resolve, 10));
    await nextTick();
    expect(shown()).toBe(true);
  });
});
