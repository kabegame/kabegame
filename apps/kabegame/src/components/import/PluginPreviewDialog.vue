<template>
  <!-- 桌面是工作台尺寸的大对话框（详情主体自己管内部滚动）；紧凑档铺满屏幕。只看不装：导入在列表弹窗里 -->
  <Dialog
    v-model:open="open"
    :title="pageTitle"
    :width="isCompact ? '100vw' : 'min(1120px, 92vw)'"
    :height="isCompact ? undefined : preview ? 'min(720px, 82vh)' : undefined"
    :fullscreen="isCompact"
    :body-class="preview ? '!p-0 !overflow-hidden flex flex-col' : ''"
  >
    <PluginDetailContent v-if="preview" :loading="false" :show-skeleton="false" :plugin="preview" :is-remote="true" />
    <Alert v-else-if="errorMsg" tone="danger" :title="t('common.parseFailed')" :description="errorMsg" />
    <div v-else class="flex h-[200px] items-center justify-center gap-2 text-[13px] text-kb-fg-muted">
      <Spinner :size="16" />
      {{ t("common.loading") }}
    </div>

    <template #footer>
      <div class="flex w-full items-center gap-2 border-t border-t-solid border-kb-line pt-3">
        <template v-if="preview">
          <Tag size="sm" class="font-mono">{{ preview.id }}</Tag>
          <Tag size="sm" class="font-mono">v{{ preview.version }}</Tag>
        </template>
        <div class="flex-1" />
        <Button @click="open = false">{{ t("common.close") }}</Button>
      </div>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
/**
 * .kgpg 包的详情预览（只读）。由导入列表弹窗持有，点某一行的名称时打开。
 * 每次打开都重新解析一次：后端只保留最近 8 个预览 token，列表里早先解析出的 token 可能已经失效，
 * 详情里的文档、图标、配图都按 token 读包内文件。
 */
import { computed, ref, watch } from "vue";
import { useI18n, usePluginManifestI18n } from "@kabegame/i18n";
import { invoke } from "@/api/rpc";
import type { Plugin } from "@/stores/plugins";
import { useUiStore } from "@/stores/ui";
import PluginDetailContent from "@/components/plugin/PluginDetailContent.vue";
import { Alert, Button, Dialog, Spinner, Tag } from "@/components/ui";

const props = defineProps<{
  /** 要预览的 .kgpg 路径 */
  path: string | null;
}>();

/** 开关（Dialog 自己接 Android 返回栈与层级） */
const open = defineModel<boolean>("open", { default: false });

const { t } = useI18n();
const { pluginName } = usePluginManifestI18n();
const uiStore = useUiStore();
const isCompact = computed(() => uiStore.isCompact);

const preview = ref<Plugin | null>(null);
const errorMsg = ref<string | null>(null);
/** 请求序号：关掉或换了路径之后才回来的结果丢弃 */
let seq = 0;

const pageTitle = computed(() => (preview.value ? pluginName(preview.value) : "") || t("common.importPlugin"));

async function load(path: string) {
  const mine = ++seq;
  preview.value = null;
  errorMsg.value = null;
  try {
    const plugin = await invoke<Plugin>("preview_import_plugin", { zipPath: path });
    if (mine === seq) preview.value = plugin;
  } catch (e: any) {
    if (mine === seq) errorMsg.value = typeof e === "string" ? e : String(e?.message || e);
  }
}

watch(
  [open, () => props.path] as const,
  ([isOpen, path]) => {
    if (isOpen && path) {
      void load(path);
      return;
    }
    if (!isOpen) {
      seq++;
      preview.value = null;
      errorMsg.value = null;
    }
  },
  { immediate: true },
);
</script>
