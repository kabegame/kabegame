import { IS_WINDOWS } from "@/env";
import { i18n } from "@kabegame/i18n";
import type { Album } from "@/services/albums";
import type { LocalImportInitialConfig } from "@/stores/collectDialogs";
import type { DragFileItem, DragFilePlan } from "@/utils/dragFileZones";

const normalizeLocalPath = (path: string): string => {
  const unified = path.trim().replace(/\\/g, "/");
  const withoutTrailingSlash = unified.replace(/\/+$/, "");
  const normalized = withoutTrailingSlash || (unified.startsWith("/") ? "/" : unified);
  return IS_WINDOWS ? normalized.toLowerCase() : normalized;
};

/** 路径是否是目录的直接子项；不依赖 node:path，兼容两种分隔符。 */
const isDirectChildOf = (path: string, folder: string): boolean => {
  const child = normalizeLocalPath(path);
  const parent = normalizeLocalPath(folder);
  if (!child || !parent || child === parent) return false;
  const slash = child.lastIndexOf("/");
  if (slash < 0) return false;
  const childParent = slash === 0 ? "/" : child.slice(0, slash);
  return childParent === parent;
};

/** 统一生成媒体/文件夹拖入计划；targetName 为空表示导入画廊。松手后先进本地导入弹窗确认。 */
export function buildDropPlan(items: DragFileItem[], targetName: string | null): DragFilePlan | null {
  const media = items.filter((item) => !item.isDirectory && (item.isImage || item.isVideo));
  const folders = items.filter((item) => item.isDirectory);
  if (media.length === 0 && folders.length === 0) return null;

  const t = i18n.global.t;
  const label = targetName
    ? media.length > 0 && folders.length > 0
      ? t("import.dropZone.albumMixed", {
          count: media.length,
          folders: folders.length,
          album: targetName,
        })
      : media.length > 0
        ? t("import.dropZone.albumMedia", {
            count: media.length,
            album: targetName,
          })
        : t("import.dropZone.albumFolders", {
            count: folders.length,
            album: targetName,
          })
    : media.length > 0 && folders.length > 0
      ? t("import.dropZone.galleryMixed", {
          count: media.length,
          folders: folders.length,
        })
      : media.length > 0
        ? t("import.dropZone.galleryMedia", { count: media.length })
        : t("import.dropZone.galleryFolders", { count: folders.length });

  return { label, hint: t("import.dropZone.confirmHint"), media, folders, plugins: [] };
}

/**
 * 拖入的媒体与文件夹对应的本地导入弹窗初始参数；过滤后没有可导入的路径返回 null。
 * 文件夹画册预填「复制进同步目录」（与「再次执行」同一组字段，面板提交时据此带 copy_to_dir），
 * 已位于同步目录直接下级的项跳过，免得复制出 `a (1).png`。
 */
export function dropConfigFor(plan: DragFilePlan, target: Album | null): LocalImportInitialConfig | null {
  const folderAlbum = target?.type === "local_folder" && target.syncFolder ? target : null;
  let paths = [...plan.media, ...plan.folders].map((item) => item.path);
  if (folderAlbum) {
    paths = paths.filter((path) => !isDirectChildOf(path, folderAlbum.syncFolder!));
  }
  if (paths.length === 0) return null;
  return {
    paths,
    ...(target ? { outputAlbumId: target.id } : {}),
    ...(folderAlbum ? { recursive: true, copyToDir: true, outputDir: folderAlbum.syncFolder! } : {}),
  };
}
