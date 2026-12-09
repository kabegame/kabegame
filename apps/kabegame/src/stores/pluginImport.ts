import { defineStore } from "pinia";
import { ref } from "vue";
import { i18n } from "@kabegame/i18n";
import { invoke } from "@/api/rpc";
import { messageBox } from "@/components/ui/messageBox";
import { pluginActionStateOf, type PluginActionState } from "@/composables/usePluginActionState";
import { resolvePluginRecordDisplayName, usePluginStore, type Plugin } from "@/stores/plugins";
import { kameMessage } from "@/utils/kameMessage";
import { logger } from "@/utils/logger";

/** 导入列表里的一个 .kgpg 包 */
export interface PluginImportEntry {
  /** 包的本地路径，也是列表里的唯一键 */
  path: string;
  /** 解析出来的插件；解析失败为 null */
  plugin: Plugin | null;
  /** 解析失败或导入失败的原因 */
  error: string | null;
  selected: boolean;
}

export interface PluginImportRequestOptions {
  /**
   * 跳过已导入（同 id 同版本）的包：拖入与「导入源」选文件用。一批里常混着装过的包，逐个列出来没有意义；
   * 双击 / IPC 打开的单个包不过滤，照常可以再次安装。
   */
  skipImported?: boolean;
}

/** 能不能勾选：解析失败的没有东西可装，不兼容的后端会拒绝安装 */
export function isPluginImportSelectable(entry: PluginImportEntry): boolean {
  return !!entry.plugin && !entry.plugin.minAppIncompatible;
}

/** Tauri invoke 的错误可能是字符串或 Error */
function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message || String(error);
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

const CONFIRM_TITLE_KEY: Record<Exclude<PluginActionState, "installed">, string> = {
  install: "plugins.confirmInstall",
  update: "plugins.confirmUpdate",
  reinstall: "plugins.confirmReinstall",
};

/**
 * .kgpg 导入弹窗的状态。所有入口（全局拖入、双击 / IPC 的 `app-import-plugin`、Android 回调、
 * 插件页「导入源」）都只调 `request`，界面由全局唯一的 `PluginImportDialog` 承载。
 */
export const usePluginImportStore = defineStore("pluginImport", () => {
  const open = ref(false);
  const entries = ref<PluginImportEntry[]>([]);
  const installing = ref(false);
  /**
   * 落地链：解析并行进行，落地按调用顺序一个接一个。
   * 并发的两次 request 因此各自整批进列表：前一批打开弹窗，后一批追加，不会互相覆盖。
   */
  let landing: Promise<void> = Promise.resolve();

  const installedOf = (plugin: Plugin): Plugin | null =>
    usePluginStore().plugins.find((p) => p.id === plugin.id) ?? null;

  async function parse(path: string): Promise<PluginImportEntry> {
    try {
      const plugin = await invoke<Plugin>("preview_import_plugin", { zipPath: path });
      return { path, plugin, error: null, selected: !plugin.minAppIncompatible };
    } catch (error) {
      logger.warn("解析插件包失败", path, error);
      return { path, plugin: null, error: errorText(error), selected: false };
    }
  }

  function land(batch: PluginImportEntry[], skipImported: boolean) {
    const t = i18n.global.t;
    let fresh = batch;
    if (skipImported) {
      fresh = batch.filter((entry) => !(entry.plugin && installedOf(entry.plugin)?.version === entry.plugin.version));
      const skipped = batch.length - fresh.length;
      if (fresh.length === 0) {
        kameMessage.info(t("import.allPluginsImported"));
        return;
      }
      if (skipped > 0) kameMessage.info(t("import.skippedImportedPlugins", { count: skipped }));
    }
    if (open.value) {
      const known = new Set(entries.value.map((entry) => entry.path));
      entries.value.push(...fresh.filter((entry) => !known.has(entry.path)));
      return;
    }
    entries.value = fresh;
    open.value = true;
  }

  /**
   * 唯一入口：先把每个包解析完，再决定开不开弹窗（不会先弹再关）。
   * 弹窗开着时追加（按路径去重），否则换成这一批并打开。
   */
  function request(paths: string[], options: PluginImportRequestOptions = {}): Promise<void> {
    const unique = [...new Set(paths.filter(Boolean))];
    if (unique.length === 0) return Promise.resolve();
    const parsed = Promise.all(unique.map(parse));
    const run = landing.then(async () => land(await parsed, !!options.skipImported));
    landing = run.catch(() => {});
    return run;
  }

  /** 不带包打开（「导入源」按钮）：弹窗里给「选择文件」，也可以直接把包拖进来 */
  function show() {
    open.value = true;
  }

  /** 依次导入勾选的条目；成功的移出列表，失败的留下并写 error；全部成功后关闭 */
  async function installSelected(): Promise<void> {
    if (installing.value) return;
    const t = i18n.global.t;
    const picked = entries.value.filter((entry) => entry.selected && isPluginImportSelectable(entry));
    if (picked.length === 0) return;
    /** 此刻已在列表里的；确认与导入期间又拖进来的不在其中，收尾时不能被一并清掉 */
    const listed = new Set(entries.value.map((entry) => entry.path));

    try {
      if (picked.length === 1) {
        const plugin = picked[0]!.plugin!;
        await messageBox.confirm(
          t("plugins.installLocalConfirm", { name: resolvePluginRecordDisplayName(plugin) }),
          t(CONFIRM_TITLE_KEY[pluginActionStateOf(installedOf(plugin), plugin)]),
          {
            type: "warning",
            confirmButtonText: t("plugins.installButton"),
            cancelButtonText: t("common.cancel"),
          },
        );
      } else {
        await messageBox.confirm(
          t("plugins.installLocalConfirmMany", { count: picked.length }),
          t("plugins.confirmImport"),
          {
            type: "warning",
            confirmButtonText: t("plugins.importButton"),
            cancelButtonText: t("common.cancel"),
          },
        );
      }
    } catch {
      return;
    }

    installing.value = true;
    let succeeded = 0;
    let failed = 0;
    try {
      for (const entry of picked) {
        entry.error = null;
        try {
          await invoke("import_plugin_from_zip", { zipPath: entry.path });
          succeeded++;
          // plugin-added / plugin-changed 事件会更新插件 store，这里只管列表
          entries.value = entries.value.filter((item) => item.path !== entry.path);
        } catch (error) {
          failed++;
          logger.warn("导入插件包失败", entry.path, error);
          entry.error = errorText(error);
        }
      }
    } finally {
      installing.value = false;
    }

    if (succeeded > 0) kameMessage.success(t("import.importedPluginsCount", { count: succeeded }));
    if (failed === 0 && entries.value.every((entry) => listed.has(entry.path))) close();
  }

  /** 关闭并清空列表。导入进行中不关：导入是逐个进行的，关掉后失败的条目就没处显示了 */
  function close() {
    if (installing.value) return;
    open.value = false;
    entries.value = [];
  }

  return { open, entries, installing, request, show, installSelected, close };
});
