// @vitest-environment happy-dom

import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { i18n, setLocale } from "@kabegame/i18n";
import { useWindowTitlePart, useWindowTitleSync, useWindowViewBody } from "@/composables/useWindowTitle";
import WindowTitleBar from "./WindowTitleBar.vue";

const writeClipboardText = vi.hoisted(() => vi.fn(async (_text: string) => {}));
const openUrl = vi.hoisted(() => vi.fn(async (_url: string) => {}));
/** 窗口焦点事件的监听（`useWindowFrameState` 全窗口只登记一次）。 */
const focusListeners = vi.hoisted(() => [] as Array<(event: { payload: boolean }) => void>);

// 钉成 Linux（标题栏的窗口按钮、边线按平台不同），不随跑测试的机器变；macOS 见 WindowTitleBar.macos.test.ts
vi.mock("@/env", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/env")>()),
  IS_LINUX: true,
  IS_MACOS: false,
  IS_WINDOWS: false,
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
    // useWindowFrameState 在有自绘标题栏的平台上会读窗口状态
    isMaximized: async () => false,
    isFullscreen: async () => false,
    isFocused: async () => true,
    // 没有阴影边距（两者相等）= 没有圆角
    innerSize: async () => ({ width: 1200, height: 800 }),
    outerSize: async () => ({ width: 1200, height: 800 }),
    onResized: async () => () => {},
    onFocusChanged: async (listener: (event: { payload: boolean }) => void) => {
      focusListeners.push(listener);
      return () => {};
    },
  }),
}));
vi.mock("@/utils/imageLabels", () => ({ writeClipboardText }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

const PATH = ".font-mono";
const GITHUB = ".github-link";
const page = ref("");
const preview = ref("");
const viewBody = ref("");
let wrapper: VueWrapper | undefined;
/** 标题栏那一行（组件另有一个 teleport 出去的窗口边线，不是单根）。 */
const bar = (mounted: VueWrapper) => mounted.get("header");

/** 主界面的样子：根组件登记页面名，预览弹窗登记图片名，图片网格登记视图路径。 */
function mountInApp(): VueWrapper {
  wrapper = mount(
    defineComponent({
      setup() {
        useWindowTitleSync(() => page.value);
        useWindowTitlePart("preview", () => preview.value);
        useWindowViewBody(() => viewBody.value);
        return () => h(WindowTitleBar);
      },
    }),
    { attachTo: document.body },
  );
  return wrapper;
}

beforeEach(() => {
  page.value = "画廊";
  preview.value = "";
  viewBody.value = "";
  writeClipboardText.mockClear();
  openUrl.mockClear();
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  vi.useRealTimers();
});

describe("WindowTitleBar", () => {
  it("启动页（什么都没登记）：左边 logo，中间只有应用名", () => {
    wrapper = mount(WindowTitleBar, { attachTo: document.body });
    const [left, center, right] = bar(wrapper).element.children;
    expect(left.querySelectorAll("img")).toHaveLength(1);
    expect(left.children).toHaveLength(1);
    expect(center.textContent?.trim()).toBe("Kabegame");
    expect(center.querySelector(PATH)).toBeNull();
    expect(center.querySelector("button")).toBeNull();
    // 右栏是 GitHub + 页面画的三个窗口按钮，GitHub 在最左
    const buttons = right.querySelectorAll("button");
    expect(buttons).toHaveLength(4);
    expect(buttons[0].classList.contains("github-link")).toBe(true);
  });

  it("没有视图路径的页面只显示页面名", () => {
    const [left, center] = bar(mountInApp()).element.children;
    expect(center.textContent?.trim()).toBe("画廊");
    expect(center.querySelector(PATH)).toBeNull();
    expect(center.querySelector("button")).toBeNull();
    expect(left.children).toHaveLength(1);
  });

  it("有视图路径时显示完整路径（与轮播路径同一个函数的结果），文字连起来就是原串", async () => {
    viewBody.value = "hide/album/a1/sort/by-album-order";
    const app = mountInApp();
    expect(app.get(PATH).element.textContent).toBe("images://gallery/hide/album/a1/sort/by-album-order");
    expect(bar(app).element.children[1].children[0].textContent?.trim()).toBe("画廊");

    viewBody.value = "";
    await flushPromises();
    expect(app.find(PATH).exists()).toBe(false);
  });

  it("预览打开时 logo 右边是图片名，关闭后消失", async () => {
    const app = mountInApp();
    preview.value = "a.jpg";
    await flushPromises();
    const left = bar(app).element.children[0];
    expect(left.children).toHaveLength(2);
    expect(left.children[1].textContent?.trim()).toBe("a.jpg");

    preview.value = "";
    await flushPromises();
    expect(left.children).toHaveLength(1);
  });

  it("复制按钮写入完整路径，图标变对勾 1.2 秒后还原", async () => {
    vi.useFakeTimers();
    viewBody.value = "hide/sort/by-time/_kb_desc";
    const app = mountInApp();
    const copy = app.get(`${PATH} + button`);
    expect(copy.attributes("title")).toBe(i18n.global.t("window.copyViewPath"));

    await copy.trigger("click");
    await flushPromises();
    expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith("images://gallery/hide/sort/by-time/_kb_desc");
    expect(copy.attributes("title")).toBe(i18n.global.t("window.viewPathCopied"));
    expect(copy.find(".lucide-check").exists()).toBe(true);

    vi.advanceTimersByTime(1199);
    await flushPromises();
    expect(copy.find(".lucide-check").exists()).toBe(true);
    vi.advanceTimersByTime(1);
    await flushPromises();
    expect(copy.find(".lucide-check").exists()).toBe(false);
    expect(copy.attributes("title")).toBe(i18n.global.t("window.copyViewPath"));
  });

  it("写剪贴板失败时不显示对勾", async () => {
    writeClipboardText.mockRejectedValueOnce(new Error("denied"));
    viewBody.value = "hide/sort/by-time";
    const copy = mountInApp().get(`${PATH} + button`);
    await copy.trigger("click");
    await flushPromises();
    expect(copy.find(".lucide-check").exists()).toBe(false);
  });

  it("窗口失去焦点时左、中、右三块内容降到 60%，回来后恢复", async () => {
    viewBody.value = "hide/sort/by-time";
    const groups = [...bar(mountInApp()).element.children];
    const dimmed = () => groups.map((el) => el.classList.contains("opacity-60"));
    await flushPromises();
    expect(dimmed()).toEqual([false, false, false]);

    for (const listener of focusListeners) listener({ payload: false });
    await flushPromises();
    expect(dimmed()).toEqual([true, true, true]);

    for (const listener of focusListeners) listener({ payload: true });
    await flushPromises();
    expect(dimmed()).toEqual([false, false, false]);
  });

  it("拖动区：整行可拖，路径、复制按钮、GitHub 按钮与窗口按钮不可拖", () => {
    viewBody.value = "hide/sort/by-time";
    const app = mountInApp();
    const [left, center, right] = bar(app).element.children;
    expect(bar(app).classes()).toContain("app-drag");
    expect(app.get(PATH).classes()).toContain("app-no-drag");
    expect(app.get(`${PATH} + button`).classes()).toContain("app-no-drag");
    expect(app.get(GITHUB).classes()).toContain("app-no-drag");
    expect(right.lastElementChild?.classList.contains("app-no-drag")).toBe(true);
    expect(right.lastElementChild?.querySelectorAll("button")).toHaveLength(3);
    // 页面名、logo、图片名那几格与右栏的空白没有单独声明，继承整行的拖动
    for (const el of [left, center, center.children[0], right]) {
      expect(el.classList.contains("app-no-drag")).toBe(false);
    }
  });

  it("GitHub 按钮交给系统浏览器打开仓库主页", async () => {
    const github = mountInApp().get(GITHUB);
    expect(github.attributes("title")).toBe(i18n.global.t("window.github"));
    expect(github.find("svg path").attributes("d")).toMatch(/^M12 /);
    await github.trigger("click");
    expect(openUrl).toHaveBeenCalledExactlyOnceWith("https://github.com/kabegame/kabegame");
  });
});

describe("WindowTitleBar 的 QQ 群（只在中文界面）", () => {
  const QQ = ".qq-group-link";
  const DIALOG = ".qq-group-dialog";
  const columnsOf = (mounted: VueWrapper) =>
    (bar(mounted).element as HTMLElement).style.gridTemplateColumns.replace(/\s/g, "");

  afterEach(() => {
    setLocale("en");
  });

  it("非中文界面不显示，右栏只给 GitHub 与三个窗口按钮留位", () => {
    for (const locale of ["en", "ja", "ko"] as const) {
      setLocale(locale);
      const app = mountInApp();
      expect(app.find(QQ).exists()).toBe(false);
      expect(columnsOf(app)).toBe("minmax(64px,1fr)autominmax(174px,1fr)");
      app.unmount();
      wrapper = undefined;
    }
  });

  it("简体、繁体中文都在 GitHub 左边显示，右栏多留 32px，按钮不是拖动区", () => {
    for (const locale of ["zh", "zhtw"] as const) {
      setLocale(locale);
      const app = mountInApp();
      const buttons = bar(app).element.children[2].querySelectorAll("button");
      expect(buttons[0].classList.contains("qq-group-link")).toBe(true);
      expect(buttons[1].classList.contains("github-link")).toBe(true);
      expect(app.get(QQ).classes()).toContain("app-no-drag");
      expect(app.get(QQ).attributes("title")).toBe(i18n.global.t("window.qqGroup"));
      expect(columnsOf(app)).toBe("minmax(64px,1fr)autominmax(206px,1fr)");
      app.unmount();
      wrapper = undefined;
    }
  });

  it("点按钮弹出群二维码与提示，再点关掉；语言换走后按钮消失", async () => {
    setLocale("zh");
    const app = mountInApp();
    await app.get(QQ).trigger("click");
    await flushPromises();
    const dialog = document.querySelector<HTMLElement>(DIALOG);
    expect(dialog).not.toBeNull();
    // 对话框经 Portal 挂到 body，不在标题栏（拖动区）里
    expect(bar(app).element.contains(dialog)).toBe(false);
    expect(dialog!.textContent).toContain("如果你遇到任何问题可加群得到快速解决");
    expect(dialog!.querySelector("img")?.getAttribute("src")).toMatch(/qq-group-qrcode/);

    await app.get(QQ).trigger("click");
    await flushPromises();
    expect(document.querySelector(DIALOG)).toBeNull();

    // 底部「我知道啦」也关掉
    await app.get(QQ).trigger("click");
    await flushPromises();
    const gotIt = document.querySelector<HTMLButtonElement>(`${DIALOG} .qq-group-got-it`);
    expect(gotIt?.textContent?.trim()).toBe("我知道啦");
    gotIt!.click();
    await flushPromises();
    expect(document.querySelector(DIALOG)).toBeNull();

    setLocale("en");
    await flushPromises();
    expect(app.find(QQ).exists()).toBe(false);
  });
});
