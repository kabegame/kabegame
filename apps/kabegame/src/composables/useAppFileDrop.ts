import { onBeforeUnmount, onMounted } from "vue";
import { i18n } from "@kabegame/i18n";
import { IS_ANDROID, IS_WEB } from "@/env";
import { useCollectDialogsStore } from "@/stores/collectDialogs";
import { usePluginImportStore } from "@/stores/pluginImport";
import { classifyAppDrop } from "@/utils/appFileDrop";
import { buildDropPlan, dropConfigFor } from "@/utils/dragFileImport";
import {
  registerDragZone,
  unregisterDragZone,
  type DragFileItem,
  type DragFilePlan,
  type DragFileZoneProps,
} from "@/utils/dragFileZones";
import { kameMessage } from "@/utils/kameMessage";

/**
 * 应用层拖入：登记在 `document.body` 上的根热区。
 * 弹窗都 teleport 到 body，落点父链到 body 为止，所以任何落点（页面、侧栏、弹窗上）
 * 在内层热区不接时最后都冒到这里，不需要再包一层 DOM。分类规则见 `classifyAppDrop`：
 * 全是插件包进插件包导入弹窗（`stores/pluginImport.ts`），其余进本地导入弹窗（`dropLocal`）。
 * 拖入只在桌面存在（`useFileDrop.init` 对 Android / Web 直接返回），这两端不登记。
 */
export function useAppFileDrop() {
  if (IS_ANDROID || IS_WEB) return;
  const collectStore = useCollectDialogsStore();
  const pluginImportStore = usePluginImportStore();
  const t = i18n.global.t;

  const plan = (items: DragFileItem[]): DragFilePlan | null => {
    const kind = classifyAppDrop(items);
    if (!kind) return null;
    if (kind.kind === "plugins") {
      return {
        label: t("import.dropZone.plugins", { count: kind.plugins.length }),
        hint: t("import.dropZone.confirmHint"),
        media: [],
        folders: [],
        plugins: kind.plugins,
      };
    }
    const base = buildDropPlan([...kind.media, ...kind.folders], null);
    if (!base) return null;
    // 本地导入弹窗已经开着：松手只是把路径追加进它的列表（见 dropLocal），浮层照实说
    const label =
      collectStore.openGroup === "local"
        ? t("import.dropZone.appendPaths", { count: base.media.length + base.folders.length })
        : base.label;
    // 混在里面的插件包放进 plugins，只用来在松手后提示被忽略了几个
    return { ...base, label, plugins: kind.ignoredPlugins };
  };

  const onDrop = async (dropPlan: DragFilePlan) => {
    // 没有媒体与文件夹的计划只可能来自「全是插件包」：进插件包导入弹窗，已导入的不列出
    if (dropPlan.media.length === 0 && dropPlan.folders.length === 0) {
      const paths = dropPlan.plugins.map((item) => item.path);
      await pluginImportStore.request(paths, { skipImported: true });
      return;
    }
    const config = dropConfigFor(dropPlan, null);
    if (config) collectStore.dropLocal(config);
    if (dropPlan.plugins.length > 0) {
      kameMessage.info(t("import.dropIgnoredPlugins", { count: dropPlan.plugins.length }));
    }
  };

  const zone: DragFileZoneProps = { plan, onDrop };
  onMounted(() => registerDragZone(document.body, zone));
  onBeforeUnmount(() => unregisterDragZone(document.body));
}
