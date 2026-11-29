<template>
  <div class="flex flex-col gap-4 pb-1">
    <!-- 插件设置：选择源 + 插件变量 -->
    <SectionTitle>{{ $t("plugins.pluginSettings") }}</SectionTitle>
    <Field :label="$t('plugins.selectSource')" :error="crawlDialogMinAppErrorText || undefined">
      <div class="flex w-full min-w-0 items-start gap-2">
        <PluginPickerField
          class="min-w-0 flex-1"
          :model-value="tc?.pluginId || null"
          :plugins="plugins"
          :placeholder="$t('plugins.selectSourcePlaceholder')"
          :select-trigger="IS_ANDROID"
          show-labels
          @update:model-value="onPluginChange"
        />
        <Tooltip :content="$t('plugins.detail.goSurfLogin')">
          <!-- 包一层 span：按钮禁用时悬停提示照样能弹 -->
          <span class="inline-flex shrink-0">
            <Button
              variant="outline"
              size="icon"
              :aria-label="$t('plugins.detail.goSurfLogin')"
              :disabled="!selectedPluginSurfUrl"
              @click="openSelectedPluginInSurf"
            >
              <Compass />
            </Button>
          </span>
        </Tooltip>
      </div>
    </Field>

    <PluginConfigForm
      v-if="tc"
      ref="pluginConfigFormRef"
      :key="crawlerStore.taskConfigRevision"
      v-model="tc.userConfig"
      :plugin-id="tc.pluginId"
    />

    <!-- 任务设置 + 高级设置：未选源时编辑本地草稿，选到源后并入 taskConfig -->
    <TaskCommonSettings ref="settingsRef" :settings="settings" />
  </div>

  <!-- 保存为配置弹窗 -->
  <Dialog v-model:open="saveConfigOpen" :title="$t('plugins.saveAsConfig')" :width="400" :close-on-overlay="false">
    <div class="flex flex-col gap-4">
      <Field :label="$t('common.name')" required>
        <Input
          v-model="saveConfigName"
          :placeholder="$t('common.configNamePlaceholder')"
          maxlength="80"
          @keyup.enter="confirmSaveConfig"
        />
      </Field>
      <Field :label="$t('common.description')">
        <Textarea v-model="saveConfigDescription" :placeholder="$t('common.configDescPlaceholder')" :rows="2" />
      </Field>
    </div>
    <template #footer>
      <Button variant="outline" @click="saveConfigOpen = false">{{ $t("common.cancel") }}</Button>
      <Button variant="primary" @click="confirmSaveConfig">{{ $t("common.save") }}</Button>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
/**
 * 「网络 → 插件」：收集弹窗的插件表单（桌面 / 紧凑共用），直接响应式编辑全局 `crawlerStore.taskConfig`，
 * 不判断来源——调用方「先写再打开」。提交与「保存为配置」都在这里完成；宿主见 CollectDialog（约定见 panel.ts）。
 */
import { computed, reactive, ref } from "vue";
import { storeToRefs } from "pinia";
import { useI18n, usePluginConfigI18n } from "@kabegame/i18n";
import { Compass } from "@lucide/vue";
import { Button, Dialog, Field, Input, SectionTitle, Textarea, Tooltip, useForm } from "@/components/ui";
import { useCrawlerStore } from "@/stores/crawler";
import { usePluginStore } from "@/stores/plugins";
import { useApp } from "@/stores/app";
import PluginPickerField from "@/components/PluginPickerField.vue";
import PluginConfigForm from "@/components/crawler/PluginConfigForm.vue";
import TaskCommonSettings from "@/components/crawler/TaskCommonSettings.vue";
import { kameMessage } from "@/utils/kameMessage";
import { IS_ANDROID, IS_WEB } from "@/env";
import { trackEvent } from "@/track/umami";
import { useSurfStore } from "@/stores/surf";
import type { PluginVarDef } from "@/utils/pluginVarForm";
import { enqueueTask, guardPluginPlatform } from "@/composables/useCrawlTaskLauncher";
import {
  buildSubmitUserConfig,
  defaultTaskSettings,
  writeTaskConfig,
  type TaskSettings,
} from "@/composables/taskConfig";

const emit = defineEmits<{
  (e: "done"): void;
}>();

const { t } = useI18n();
const { varDisplayName } = usePluginConfigI18n();
const crawlerStore = useCrawlerStore();
const pluginStore = usePluginStore();
const appStore = useApp();
const { version: appVersion } = storeToRefs(appStore);
const surfStore = useSurfStore();

/** 全局唯一的 task config；Dialog 只响应式编辑它，不判断来源 */
const tc = computed(() => crawlerStore.taskConfig);
const plugins = computed(() => pluginStore.plugins);
const pluginConfigFormRef = ref<InstanceType<typeof PluginConfigForm> | null>(null);
const settingsRef = ref<InstanceType<typeof TaskCommonSettings> | null>(null);
/** 表单校验：插件变量（PluginVarsForm 的 Field）与新建画册名都注册在这里 */
const form = useForm();
const hasPlugin = computed(() => !!tc.value?.pluginId);
const submitting = ref(false);

function pluginDefs(pluginId: string): PluginVarDef[] {
  return (pluginStore.plugins.find((p) => p.id === pluginId)?.config?.vars as PluginVarDef[] | undefined) ?? [];
}

function trackCrawlerEvent(name: string, data: Record<string, unknown> = {}) {
  if (!IS_WEB) return;
  trackEvent(name, data);
}

const selectedPlugin = computed(() => {
  const id = tc.value?.pluginId;
  return id ? (plugins.value.find((p) => p.id === id) ?? null) : null;
});
const selectedPluginSurfUrl = computed(() => selectedPlugin.value?.baseUrl?.trim() ?? "");
const selectedPluginMinAppIncompatible = computed(() => !!selectedPlugin.value?.minAppIncompatible);
const crawlDialogMinAppErrorText = computed(() => {
  if (!selectedPluginMinAppIncompatible.value) return "";
  const minV = (selectedPlugin.value?.minAppVersion ?? "").trim();
  const cur = (appVersion.value ?? "").trim();
  return t("plugins.crawlDialogMinAppError", { required: minV, current: cur });
});

async function openSelectedPluginInSurf() {
  const url = selectedPluginSurfUrl.value;
  if (!url) return;
  try {
    await surfStore.startSession(url);
    kameMessage.success(t("surf.sessionStartSuccess"));
  } catch (error: any) {
    kameMessage.error(error?.message || String(error) || t("surf.sessionStartFailed"));
  }
}

/** 改选来源插件本身也是一次外部写入：vars / outputDir / headers 取用户默认 > 插件默认 */
function onPluginChange(id: string | null | undefined) {
  trackCrawlerEvent("gallery_import_plugin_select", { plugin_id: id ?? "", has_plugin: !!id });
  if (!id) {
    void writeTaskConfig(null);
    return;
  }
  // 还没选源时用户可能先填了任务设置/高级设置，选到源后并入，避免这两块的白填
  const carried = tc.value ? {} : { ...draft, httpHeaders: { ...draft.httpHeaders } };
  void writeTaskConfig({ pluginId: id, ...carried });
}

/**
 * 任务设置 / 高级设置编辑的对象：选了源就是全局 taskConfig 本身，
 * 未选源时（`taskConfig` 为 null）是本地草稿，选到源时由 `onPluginChange` 整个并入。
 */
const draft = reactive<TaskSettings>(defaultTaskSettings());
const settings = computed<TaskSettings>(() => tc.value ?? draft);

/* ---------- 保存为配置 ---------- */

const saveConfigOpen = ref(false);
const saveConfigName = ref("");
const saveConfigDescription = ref("");

function openSaveConfigDialog() {
  const cfg = tc.value;
  if (!cfg?.pluginId) {
    kameMessage.warning(t("plugins.selectSourceBeforeSave"));
    return;
  }
  saveConfigName.value = pluginStore.pluginLabel(cfg.pluginId);
  saveConfigDescription.value = "";
  saveConfigOpen.value = true;
}

async function confirmSaveConfig() {
  const cfg = tc.value;
  if (!cfg?.pluginId) {
    kameMessage.warning(t("plugins.selectSourceBeforeSave"));
    return;
  }
  const name = saveConfigName.value.trim();
  if (!name) {
    kameMessage.warning(t("common.configNamePlaceholder"));
    return;
  }
  // 选了「新建画册」时先建好，配置里存真正的画册 id
  if (!(await settingsRef.value?.ensureOutputAlbum())) return;
  try {
    await crawlerStore.addRunConfig({
      name,
      description: saveConfigDescription.value.trim() || undefined,
      pluginId: cfg.pluginId,
      url: "",
      outputDir: cfg.outputDir || undefined,
      userConfig: buildSubmitUserConfig(cfg.userConfig, pluginDefs(cfg.pluginId)),
      httpHeaders: { ...cfg.httpHeaders },
      outputAlbumId: cfg.outputAlbumId || undefined,
      maxConcurrentDownloads: cfg.maxConcurrentDownloads,
      isDryRun: cfg.isDryRun,
      retryCount: cfg.retryCount,
      // Dialog 恒为手动任务：保存出来的配置默认不定时
      scheduleEnabled: false,
    });
    kameMessage.success(t("tasks.saveConfigSuccess"));
    saveConfigOpen.value = false;
  } catch (error) {
    console.error("保存为配置失败:", error);
    kameMessage.error(t("tasks.saveFailed"));
  }
}

/* ---------- 提交 ---------- */

async function submit() {
  if (submitting.value) return;
  submitting.value = true;
  try {
    await doSubmit();
  } finally {
    submitting.value = false;
  }
}

async function doSubmit() {
  const cfg = tc.value;
  if (!(await guardPluginPlatform())) return;
  if (!cfg?.pluginId) {
    kameMessage.warning(t("plugins.selectSourcePlaceholder"));
    return;
  }

  // 先校验再建画册：画册名为空时直接在字段上标红，不先弹「请先输入画册名」
  if (!form.validate()) {
    kameMessage.warning(t("plugins.fillRequired"));
    return;
  }

  const invalid = pluginConfigFormRef.value?.firstInvalidVar();
  if (invalid) {
    kameMessage.warning(t("plugins.fillRequiredField", { name: varDisplayName(invalid) }));
    return;
  }

  // 选了「新建画册」时现场建好、写回 cfg.outputAlbumId
  const albumChoice = cfg.outputAlbumId === "__create_new__" ? "new" : cfg.outputAlbumId ? "existing" : "none";
  if (!(await settingsRef.value?.ensureOutputAlbum())) return;

  // 按真实表单结构裁剪：隐藏字段在此被清理，不传给插件脚本
  const userConfig = buildSubmitUserConfig(cfg.userConfig, pluginDefs(cfg.pluginId));
  cfg.userConfig = userConfig;
  const httpHeaders = { ...cfg.httpHeaders };

  const taskAdded = await enqueueTask({
    pluginId: cfg.pluginId,
    outputDir: cfg.outputDir || undefined,
    userConfig,
    outputAlbumId: cfg.outputAlbumId || undefined,
    httpHeaders,
    maxConcurrentDownloads: cfg.maxConcurrentDownloads,
    isDryRun: cfg.isDryRun,
    retryCount: cfg.retryCount,
    // Dialog 发起的任务一律是手动任务，不带 runConfigId
    triggerSource: "manual",
  });
  if (!taskAdded) return;

  trackCrawlerEvent("gallery_import_start", {
    source: "network",
    plugin_id: cfg.pluginId,
    has_output_dir: !!cfg.outputDir,
    output_album: albumChoice,
    run_config_id: null,
    has_run_config: false,
    schedule_enabled: false,
    visible_param_count: pluginConfigFormRef.value?.visibleVarCount() ?? 0,
    http_header_count: Object.keys(httpHeaders).length,
  });

  // 提交后重建插件表单，使被清理的隐藏字段不会在下次编辑时回填
  crawlerStore.setTaskConfig({ ...cfg, userConfig });
  emit("done");
}

// submit / canSubmit / submitting / secondary 给宿主（见 panel.ts）
defineExpose({
  submit,
  canSubmit: hasPlugin,
  submitting,
  secondary: computed(() => ({
    label: t("plugins.saveAsConfig"),
    disabled: !hasPlugin.value,
    run: openSaveConfigDialog,
  })),
});
</script>
