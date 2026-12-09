import { open } from "@tauri-apps/plugin-dialog";
import { pickKgpgFile } from "tauri-plugin-picker-api";
import { i18n } from "@kabegame/i18n";
import { IS_ANDROID } from "@/env";
import { usePluginImportStore } from "@/stores/pluginImport";
import { guardDesktopOnly } from "@/utils/desktopOnlyGuard";
import { kameMessage } from "@/utils/kameMessage";
import { logger } from "@/utils/logger";

/**
 * 选 .kgpg 交给插件包导入列表。桌面可多选；Android 经 picker 插件把 content:// 复制到应用私有目录，
 * 返回可读路径，一次一个。与拖入同口径：已安装同版本的包不列出，全是这种只提示。
 */
export async function pickPluginPackages(): Promise<void> {
  if (await guardDesktopOnly("picker")) return;
  const t = i18n.global.t;
  try {
    let paths: string[];
    if (IS_ANDROID) {
      const filePath = await pickKgpgFile();
      paths = filePath ? [filePath] : [];
    } else {
      const selected = await open({
        multiple: true,
        filters: [{ name: t("import.plugin"), extensions: ["kgpg"] }],
      });
      paths = !selected ? [] : Array.isArray(selected) ? selected : [selected];
    }
    if (paths.length === 0) return;
    await usePluginImportStore().request(paths, { skipImported: true });
  } catch (error) {
    logger.error("选择插件包失败", error);
    kameMessage.error(t("plugins.selectFileFailed"));
  }
}
