<template>
  <Dialog
    v-model:open="dialogOpen"
    :title="t('plugins.importList.title')"
    :width="isCompact ? '100vw' : 600"
    :fullscreen="isCompact"
    :close-on-overlay="false"
    :close-on-esc="!store.installing"
    :hide-close="store.installing"
    body-class="!px-3 !py-2"
  >
    <!-- 从「导入源」打开时列表是空的：在这里选文件，或者直接把包拖进来 -->
    <div v-if="rows.length === 0" class="flex flex-col items-center gap-3 py-8 text-center">
      <p class="m-0 text-[13px] text-kb-fg-muted">{{ t("plugins.importList.pickHint") }}</p>
      <Button @click="pickPluginPackages()">
        <FolderOpen />
        {{ t("plugins.importList.pickFiles") }}
      </Button>
    </div>
    <ul v-else class="m-0 flex list-none flex-col gap-0.5 p-0">
      <li
        v-for="{ entry, status } in rows"
        :key="entry.path"
        class="flex items-start gap-3 rounded-kb-md px-2 py-2 transition-colors duration-150 hover:bg-kb-hover"
      >
        <Checkbox
          class="mt-2"
          :model-value="entry.selected"
          :disabled="!isPluginImportSelectable(entry) || store.installing"
          @update:model-value="(value) => (entry.selected = value === true)"
        />
        <!-- 名称区域：点开只读预览；解析失败的没有可预览的内容 -->
        <button
          type="button"
          class="group flex min-w-0 flex-1 cursor-pointer items-start gap-3 rounded-kb-sm border-0 bg-transparent p-0 text-left [font:inherit] text-kb-fg outline-none focus-visible:ring-2 focus-visible:ring-kb-ring disabled:cursor-default"
          :disabled="!entry.plugin"
          :title="entry.plugin ? t('plugins.importList.viewDetail') : undefined"
          @click="openPreview(entry)"
        >
          <span class="grid size-9 shrink-0 place-items-center overflow-hidden rounded-kb-sm bg-kb-fill">
            <img
              v-if="iconUrlOf(entry)"
              :src="iconUrlOf(entry)"
              alt=""
              draggable="false"
              class="size-full object-contain"
            />
            <Puzzle v-else class="size-5 text-kb-fg-muted" />
          </span>
          <span class="flex min-w-0 flex-1 flex-col gap-1">
            <span
              class="truncate text-[13.5px] font-500 leading-5"
              :class="entry.plugin ? 'group-hover:underline' : ''"
            >
              {{ displayNameOf(entry) }}
            </span>
            <span v-if="entry.plugin" class="flex min-w-0 flex-wrap items-center gap-1.5">
              <Tag size="sm" class="font-mono">{{ entry.plugin.id }}</Tag>
              <Tag size="sm" class="font-mono">v{{ entry.plugin.version }}</Tag>
              <span class="text-[12px] text-kb-fg-muted">{{ formatBytes(entry.plugin.sizeBytes) }}</span>
            </span>
            <span v-else class="break-all font-mono text-[12px] leading-[1.5] text-kb-fg-muted">{{ entry.path }}</span>
            <span v-if="entry.error" class="break-all text-[12px] leading-[1.5] text-kb-danger">{{ entry.error }}</span>
          </span>
        </button>
        <Tooltip v-if="status.tip" :content="status.tip">
          <span class="mt-2 inline-flex">
            <Tag size="sm" :tone="status.tone">{{ status.label }}</Tag>
          </span>
        </Tooltip>
        <Tag v-else size="sm" class="mt-2" :tone="status.tone">{{ status.label }}</Tag>
      </li>
    </ul>

    <template #footer>
      <div v-if="rows.length > 0" class="mr-auto flex items-center gap-3">
        <Button variant="outline" size="sm" :disabled="store.installing" @click="pickPluginPackages()">
          <FolderOpen />
          {{ t("plugins.importList.pickFiles") }}
        </Button>
        <span class="text-[12.5px] text-kb-fg-muted">
          {{ t("plugins.importList.selectedCount", { count: selectedCount, total: store.entries.length }) }}
        </span>
      </div>
      <Button :disabled="store.installing" @click="store.close()">{{ t("common.cancel") }}</Button>
      <Button variant="primary" :disabled="selectedCount === 0 || store.installing" @click="store.installSelected()">
        <Spinner v-if="store.installing" :size="14" />
        {{ t("plugins.importList.importCount", { count: selectedCount }) }}
      </Button>
    </template>
  </Dialog>

  <!-- 后打开，层级在列表之上 -->
  <PluginPreviewDialog v-model:open="previewOpen" :path="previewPath" />
</template>

<script setup lang="ts">
/**
 * .kgpg 导入弹窗：列出待导入的包，勾选后一次导入。状态在 `stores/pluginImport.ts`，
 * 带包的入口都经 `request` 打开，「导入源」按钮经 `show` 空着打开、在这里选文件；全局唯一，挂在 `App.vue`。
 * 点某一行的名称打开只读预览。
 */
import { computed, ref, watch } from "vue";
import { FolderOpen, Puzzle } from "@lucide/vue";
import { useI18n, usePluginManifestI18n } from "@kabegame/i18n";
import { APP_VERSION } from "@/env";
import { pickPluginPackages } from "@/composables/pickPluginPackages";
import { pluginActionStateOf } from "@/composables/usePluginActionState";
import { isPluginImportSelectable, usePluginImportStore, type PluginImportEntry } from "@/stores/pluginImport";
import { pluginIconToDataUrl, usePluginStore } from "@/stores/plugins";
import { useUiStore } from "@/stores/ui";
import { formatBytes } from "@/utils/formatBytes";
import PluginPreviewDialog from "@/components/import/PluginPreviewDialog.vue";
import { Button, Checkbox, Dialog, Spinner, Tag, Tooltip } from "@/components/ui";

type Tone = "neutral" | "accent" | "success" | "warning" | "danger";

const { t } = useI18n();
const { pluginName } = usePluginManifestI18n();
const store = usePluginImportStore();
const pluginStore = usePluginStore();
const uiStore = useUiStore();
const isCompact = computed(() => uiStore.isCompact);

/** Dialog 的开关接到 store：关闭一律经 close()（清空列表、导入中不关） */
const dialogOpen = computed({
  get: () => store.open,
  set: (value: boolean) => {
    if (!value) store.close();
  },
});

const rows = computed(() => store.entries.map((entry) => ({ entry, status: statusOf(entry) })));

const selectedCount = computed(
  () => store.entries.filter((entry) => entry.selected && isPluginImportSelectable(entry)).length,
);

const previewOpen = ref(false);
const previewPath = ref<string | null>(null);

function openPreview(entry: PluginImportEntry) {
  if (!entry.plugin) return;
  previewPath.value = entry.path;
  previewOpen.value = true;
}

// 列表关掉时预览一起关
watch(
  () => store.open,
  (isOpen) => {
    if (!isOpen) previewOpen.value = false;
  },
);

const iconUrlOf = (entry: PluginImportEntry) => pluginIconToDataUrl(entry.plugin?.iconPngBase64);

/** 解析失败时没有名字，退到文件名 */
function displayNameOf(entry: PluginImportEntry): string {
  if (entry.plugin) return pluginName(entry.plugin) || entry.plugin.id;
  return entry.path.split(/[\\/]/).pop() || entry.path;
}

function statusOf(entry: PluginImportEntry): { label: string; tone: Tone; tip?: string } {
  const plugin = entry.plugin;
  if (!plugin) return { label: t("plugins.importList.statusParseFailed"), tone: "danger" };
  if (plugin.minAppIncompatible) {
    return {
      label: t("plugins.importList.statusIncompatible"),
      tone: "danger",
      tip: t("plugins.detail.appVersionBad", { app: APP_VERSION ?? "?", min: plugin.minAppVersion ?? "?" }),
    };
  }
  if (entry.error) return { label: t("plugins.importList.statusImportFailed"), tone: "danger" };
  const installed = pluginStore.plugins.find((p) => p.id === plugin.id) ?? null;
  switch (pluginActionStateOf(installed, plugin)) {
    case "update":
      return {
        label: t("plugins.importList.statusUpdate", { from: installed?.version ?? "?", to: plugin.version }),
        tone: "accent",
      };
    case "reinstall":
      return { label: t("plugins.importList.statusReinstall"), tone: "neutral" };
    default:
      return { label: t("plugins.importList.statusInstall"), tone: "success" };
  }
}
</script>
