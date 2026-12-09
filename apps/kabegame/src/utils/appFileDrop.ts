import type { DragFileItem } from "@/utils/dragFileZones";

/** 应用层（根热区）对一批拖入项的分类结果 */
export type AppDropKind =
  /** 本地资源：媒体与文件夹交给本地导入；混在里面的插件包不处理，只提示 */
  | { kind: "local"; media: DragFileItem[]; folders: DragFileItem[]; ignoredPlugins: DragFileItem[] }
  /** 全是插件包 */
  | { kind: "plugins"; plugins: DragFileItem[] };

/**
 * 应用层的拖入分类：先去掉既不是文件夹、也不是图片 / 视频、也不是 .kgpg 的项；
 * 剩下只要有一个不是 .kgpg 就当作本地资源，全是 .kgpg 才算插件包；什么都不剩返回 null。
 */
export function classifyAppDrop(items: DragFileItem[]): AppDropKind | null {
  const folders = items.filter((item) => item.isDirectory);
  const media = items.filter((item) => !item.isDirectory && (item.isImage || item.isVideo));
  const plugins = items.filter((item) => !item.isDirectory && item.isKgpg);
  if (media.length > 0 || folders.length > 0) return { kind: "local", media, folders, ignoredPlugins: plugins };
  if (plugins.length > 0) return { kind: "plugins", plugins };
  return null;
}
