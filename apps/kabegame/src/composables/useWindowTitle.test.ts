// @vitest-environment happy-dom

import { mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, nextTick, ref, type Ref } from "vue";
import { afterEach, describe, expect, it } from "vitest";
import {
  useWindowTitlePart,
  useWindowTitleSync,
  useWindowViewBody,
  windowPageName,
  windowPreviewName,
  windowViewBody,
} from "./useWindowTitle";

const wrappers: VueWrapper[] = [];
/** 在一个组件的 setup 里跑登记（登记要在组件实例里，卸载时撤销）。 */
function mountWith(setup: () => void): VueWrapper {
  const wrapper = mount(defineComponent({ setup, render: () => null }));
  wrappers.push(wrapper);
  return wrapper;
}
/** 模拟一个图片网格：`active` 为假或 `body` 为空时登记的是空串。 */
function mountGrid(body: Ref<string>, active: Ref<boolean>): VueWrapper {
  return mountWith(() => useWindowViewBody(() => (active.value ? body.value : "")));
}

afterEach(() => {
  for (const wrapper of wrappers.splice(0)) wrapper.unmount();
});

describe("useWindowTitleSync", () => {
  it("文档标题是「预览名 - 主体 - 页面 - Kabegame」，空段略去", async () => {
    const preview = ref("");
    const subject = ref("");
    const page = ref("画册");
    mountWith(() => {
      useWindowTitleSync(() => page.value);
      useWindowTitlePart("preview", () => preview.value);
      useWindowTitlePart("subject", () => subject.value);
    });
    await nextTick();
    expect(document.title).toBe("画册 - Kabegame");

    subject.value = "风景";
    preview.value = " a.jpg ";
    await nextTick();
    expect(document.title).toBe("a.jpg - 风景 - 画册 - Kabegame");

    page.value = "";
    preview.value = "";
    subject.value = "";
    await nextTick();
    expect(document.title).toBe("Kabegame");
  });

  it("视图路径不进文档标题", async () => {
    mountWith(() => {
      useWindowTitleSync(() => "画廊");
      useWindowViewBody(() => "hide/sort/by-time");
    });
    await nextTick();
    expect(windowViewBody.value).toBe("hide/sort/by-time");
    expect(document.title).toBe("画廊 - Kabegame");
  });
});

describe("标题栏读的三个值", () => {
  it("没有登记时都是空串", () => {
    expect(windowPreviewName.value).toBe("");
    expect(windowPageName.value).toBe("");
    expect(windowViewBody.value).toBe("");
  });

  it("页面名与预览名跟随登记的来源，卸载后清空", async () => {
    const page = ref("画廊");
    const preview = ref("");
    const wrapper = mountWith(() => {
      useWindowTitleSync(() => page.value);
      useWindowTitlePart("preview", () => preview.value);
      // 主体（画册名、任务名）只进文档标题，标题栏不读
      useWindowTitlePart("subject", () => "主体");
    });
    expect(windowPageName.value).toBe("画廊");
    expect(windowPreviewName.value).toBe("");

    preview.value = " a.jpg ";
    page.value = "画册";
    expect(windowPreviewName.value).toBe("a.jpg");
    expect(windowPageName.value).toBe("画册");

    wrapper.unmount();
    expect(windowPageName.value).toBe("");
    expect(windowPreviewName.value).toBe("");
  });
});

describe("useWindowViewBody", () => {
  it("跟随网格的 viewBody；网格不是激活页或路径无效时是空串", () => {
    const body = ref("hide/sort/by-time/_kb_desc");
    const active = ref(true);
    mountGrid(body, active);
    expect(windowViewBody.value).toBe("hide/sort/by-time/_kb_desc");

    body.value = "hide/plugin/pixiv/sort/by-time";
    expect(windowViewBody.value).toBe("hide/plugin/pixiv/sort/by-time");

    active.value = false;
    expect(windowViewBody.value).toBe("");
  });

  it("卸载时撤掉自己的登记", () => {
    const wrapper = mountGrid(ref("task/1/sort/by-time"), ref(true));
    expect(windowViewBody.value).toBe("task/1/sort/by-time");
    wrapper.unmount();
    expect(windowViewBody.value).toBe("");
  });

  it("同时有几个网格（缓存的页面）时取给出路径的那个，与登记先后无关", () => {
    const galleryActive = ref(true);
    const albumActive = ref(false);
    mountGrid(ref("hide/sort/by-id"), galleryActive);
    const album = mountGrid(ref("hide/album/a1/sort/by-album-order"), albumActive);
    expect(windowViewBody.value).toBe("hide/sort/by-id");

    galleryActive.value = false;
    albumActive.value = true;
    expect(windowViewBody.value).toBe("hide/album/a1/sort/by-album-order");

    // 后登记的卸载不影响先登记的
    album.unmount();
    galleryActive.value = true;
    expect(windowViewBody.value).toBe("hide/sort/by-id");
  });
});
