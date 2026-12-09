import { computed, onScopeDispose, onUnmounted, shallowRef, watchEffect, type ComputedRef, type ShallowRef } from "vue";

export const APP_NAME = "Kabegame";

type TitlePart = "preview" | "subject";
type TitleSource = { get: () => string | null | undefined };
const parts: Record<TitlePart, ShallowRef<TitleSource | null>> = {
  preview: shallowRef(null),
  subject: shallowRef(null),
};
/** 页面名的来源（`useWindowTitleSync` 的 `section`）；启动页没有，读到空串。 */
const section = shallowRef<TitleSource | null>(null);
/** 登记了视图路径的图片网格；同时在的可以不止一个（keep-alive 缓存的页面），非激活的给空串。 */
const viewBodies = shallowRef<readonly TitleSource[]>([]);

const read = (source: TitleSource | null) => source?.get()?.trim() ?? "";

/** 视图 / 预览弹窗登记一段；卸载时只撤自己登记的那份。 */
export function useWindowTitlePart(part: TitlePart, get: TitleSource["get"]): void {
  const source = { get };
  parts[part].value = source;
  onUnmounted(() => {
    if (parts[part].value === source) parts[part].value = null;
  });
}

/**
 * 图片网格登记当前视图路径（`paged.viewBody`：过滤 + 排序，不含分页尾）。自己不是当前激活页或路径无效时返回空串。
 * 只给自绘标题栏显示与复制，不进 `document.title`；卸载时撤掉。
 */
export function useWindowViewBody(get: () => string): void {
  const source = { get };
  viewBodies.value = [...viewBodies.value, source];
  onUnmounted(() => {
    viewBodies.value = viewBodies.value.filter((item) => item !== source);
  });
}

// 自绘标题栏读下面三个只读值。都不依赖 pinia 与 vue-i18n 插件：启动页也能读（那时全是空串）。

/** 正在预览的图片名；没有预览时是空串。 */
export const windowPreviewName: ComputedRef<string> = computed(() => read(parts.preview.value));
/** 当前页面名（路由 `meta.title` 的翻译）。 */
export const windowPageName: ComputedRef<string> = computed(() => read(section.value));
/** 当前视图路径（见 `useWindowViewBody`）；当前页没有图片网格或路径无效时是空串。 */
export const windowViewBody: ComputedRef<string> = computed(() => {
  for (const source of viewBodies.value) {
    const body = read(source);
    if (body) return body;
  }
  return "";
});

/** App 根组件调用一次，路由、内容或语言变化时同步文档标题。 */
export function useWindowTitleSync(get: () => string): void {
  const source = { get };
  section.value = source;
  onScopeDispose(() => {
    if (section.value === source) section.value = null;
  });
  watchEffect(() => {
    document.title = [parts.preview.value?.get(), parts.subject.value?.get(), get(), APP_NAME]
      .map((part) => part?.trim())
      .filter(Boolean)
      .join(" - ");
  });
}

/** 图片标题名：显示名 → 本地路径文件名 → 空段。 */
export function imageTitleName(img: { displayName?: string | null; localPath?: string } | null | undefined): string {
  if (img?.displayName) return img.displayName;
  if (!img?.localPath) return "";
  // 同时支持 Windows 与 Unix 路径分隔符。
  return img.localPath.split(/[/\\]/).pop() || img.localPath;
}
