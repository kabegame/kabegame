import { i18n } from "@kabegame/i18n";
import { enqueueTask } from "@/composables/useCrawlTaskLauncher";
import type { TaskSettings } from "@/composables/taskConfig";
import { guardDesktopOnly } from "@/utils/desktopOnlyGuard";
import { kameMessage } from "@/utils/kameMessage";

/**
 * 提交一个内建 wpe-import 任务（「本地 → WPE 壁纸」与「网络 → Steam」共用）。
 * `settings` 里的输出画册须已解析成真实 id（调用方先 `ensureOutputAlbum()`）；
 * 本机导入不露出失败重试，`retryCount` 保持 0。成功返回 true 并提示；失败已提示，返回 false。
 */
export async function addWpeImportTask(userConfig: Record<string, unknown>, settings: TaskSettings): Promise<boolean> {
  if (await guardDesktopOnly("localImport", { needSuper: true })) return false;
  const t = i18n.global.t;
  const added = await enqueueTask({
    pluginId: "wpe-import",
    userConfig,
    outputAlbumId: settings.outputAlbumId || undefined,
    isDryRun: settings.isDryRun,
    retryCount: settings.retryCount,
    triggerSource: "manual",
  });
  if (!added) {
    kameMessage.error(t("gallery.wpeTaskFailed"));
    return false;
  }
  kameMessage.success(t("gallery.wpeTaskAdded"));
  return true;
}
