<template>
  <!-- 宿主（CollectDialog）画外壳、来源分段与底部按钮；这里只有表单 -->
  <form class="flex flex-col gap-4" @submit.prevent>
    <SectionTitle>{{ $t("gallery.webpageSectionPage") }}</SectionTitle>
    <Field v-if="urlVarDef" :label="varDisplayName(urlVarDef)" required :error="urlErrorText">
      <Input
        ref="urlInputRef"
        v-model="form.url"
        :placeholder="varDescripts(urlVarDef) || 'https://'"
        clearable
        @update:model-value="urlError = null"
        @keyup.enter="handleSubmit"
      />
    </Field>
    <PluginVarsForm v-model="form.vars" :plugin-vars="visibleVarDefs" />
    <TaskCommonSettings
      ref="settingsRef"
      :settings="settings"
      hide-max-downloads
      :hide-http-headers="!isV8"
      :http-headers-hint="$t('gallery.webpageHeadersHint')"
    />
  </form>
</template>

<script setup lang="ts">
/** 「网络 → 网页」：内建 webpage 插件的表单。宿主见 CollectDialog。 */
import { computed, nextTick, reactive, ref } from "vue";
import { useI18n, usePluginConfigI18n } from "@kabegame/i18n";
import { Field, Input, useForm } from "@/components/ui";
import PluginVarsForm from "@/components/crawler/PluginVarsForm.vue";
import TaskCommonSettings from "@/components/crawler/TaskCommonSettings.vue";
import SectionTitle from "@/components/ui/SectionTitle.vue";
import { useUiStore } from "@/stores/ui";
import { IS_WEB } from "@/env";
import { trackEvent } from "@/track/umami";
import { kameMessage } from "@/utils/kameMessage";
import { visibleVarDefs as resolveVisibleVarDefs } from "@/utils/pluginVarWhen";
import { expandVarsForBackend, normalizeVarsForUI, type PluginVarDef } from "@/utils/pluginVarForm";
import { usePluginStore } from "@/stores/plugins";
import { WEBPAGE_PLUGIN_ID } from "@/stores/plugins";
import { enqueueTask } from "@/composables/useCrawlTaskLauncher";
import { defaultTaskSettings, type TaskSettings } from "@/composables/taskConfig";
import { validateWebpageUrl, type WebpageUrlError } from "@/utils/webpageCollect";
import type { WebpageCollectInitialConfig } from "@/stores/collectDialogs";

const props = defineProps<{
  /** 「再次执行」带来的初始参数，挂载时套用一次 */
  initialConfig?: WebpageCollectInitialConfig;
}>();
const emit = defineEmits<{ (e: "done"): void }>();

const { t } = useI18n();
const { varDisplayName, varDescripts } = usePluginConfigI18n();
const uiStore = useUiStore();
const pluginStore = usePluginStore();

/** 插件变量（PluginVarsForm 里的 Field）与新建画册名注册进这个表单，提交时一起校验必填等 */
const formApi = useForm();

/** 字段定义来自内置插件 `webpage.config.vars`（URL / 后端 / Cookie / UA），不在前端另写一套 */
const varDefs = computed<PluginVarDef[]>(() => {
  const plugin = pluginStore.plugins.find((p) => p.id === WEBPAGE_PLUGIN_ID);
  return ((plugin?.config?.vars as PluginVarDef[] | undefined) ?? []).map((def) => ({ ...def }));
});
const urlVarDef = computed(() => varDefs.value.find((def) => def.key === "url"));
const visibleVarDefs = computed(() =>
  resolveVisibleVarDefs(varDefs.value, form.value.vars).filter((def) => def.key !== "url"),
);

const form = ref({ url: "", vars: {} as Record<string, any> });
/**
 * 任务设置与高级设置（TaskCommonSettings 就地编辑）。Header 草稿：本次打开期间切到 WebView 再切回仍保留，
 * 但 WebView 提交时强制为空
 */
const settings = reactive<TaskSettings>(defaultTaskSettings(props.initialConfig));
const settingsRef = ref<InstanceType<typeof TaskCommonSettings> | null>(null);
const urlError = ref<WebpageUrlError | null>(null);
const urlInputRef = ref<InstanceType<typeof Input> | null>(null);
const submitting = ref(false);

const isV8 = computed(() => form.value.vars.backend !== "webview");
const urlErrorText = computed(() => (urlError.value ? t(`gallery.webpageUrlError.${urlError.value}`) : ""));

// 每次打开都重新挂载：从空白开始，再套用「再次执行」带来的初始参数（任务设置已在上面套用）
const { url: initialUrl, ...initialVars } = props.initialConfig?.userConfig ?? {};
form.value = {
  url: typeof initialUrl === "string" ? initialUrl : "",
  vars: normalizeVarsForUI(
    initialVars,
    varDefs.value.filter((def) => def.key !== "url"),
  ),
};
// 套用草稿会让各字段的校验结果变化、被记成「改过」；等这一轮 watcher 跑完再清，免得一打开就标红
void nextTick(() => formApi.reset());

async function handleSubmit() {
  if (submitting.value) return;
  const checked = validateWebpageUrl(form.value.url);
  urlError.value = checked.ok ? null : checked.error;
  // 地址与插件变量一起检查，两边的错误同时显示
  const varsOk = formApi.validate();
  // 地址错了就把焦点送回地址框并滚回去：它在最上面，从底部按钮提交时可能不在视野里（已聚焦时 focus 不滚动）
  if (!checked.ok) {
    urlInputRef.value?.focus?.();
    (urlInputRef.value?.$el as HTMLElement | undefined)?.scrollIntoView?.({ block: "center" });
  }
  if (!checked.ok || !varsOk) return;
  submitting.value = true;
  try {
    const albumChoice =
      settings.outputAlbumId === "__create_new__" ? "new" : settings.outputAlbumId ? "existing" : "none";
    // 选了「新建画册」时现场建好、写回 settings.outputAlbumId
    if (!(await settingsRef.value?.ensureOutputAlbum())) return;

    // 只提交当前可见的变量（切到 WebView 后 Cookie / UA 开关不入任务参数）
    const visibleKeys = new Set(visibleVarDefs.value.map((def) => def.key));
    const visibleVars = Object.fromEntries(Object.entries(form.value.vars).filter(([key]) => visibleKeys.has(key)));
    const userConfig: Record<string, any> = {
      ...expandVarsForBackend(visibleVars, visibleVarDefs.value),
      url: checked.url,
    };
    const httpHeaders = isV8.value ? { ...settings.httpHeaders } : {};
    const added = await enqueueTask({
      pluginId: WEBPAGE_PLUGIN_ID,
      outputDir: uiStore.isCompact ? undefined : settings.outputDir || undefined,
      userConfig,
      outputAlbumId: settings.outputAlbumId || undefined,
      httpHeaders,
      isDryRun: settings.isDryRun,
      retryCount: settings.retryCount,
      triggerSource: "manual",
    });
    if (!added) {
      kameMessage.error(t("gallery.webpageTaskFailed"));
      return;
    }
    if (IS_WEB) {
      // 只上报布尔 / 计数，不含 URL、Header 名值或页面内容
      trackEvent("gallery_import_start", {
        source: "webpage",
        backend: userConfig.backend,
        has_output_dir: !!settings.outputDir,
        output_album: albumChoice,
        has_http_headers: Object.keys(httpHeaders).length > 0,
        http_header_count: Object.keys(httpHeaders).length,
        inject_surf_cookie: userConfig.injectSurfCookie === true,
        inject_cef_ua: userConfig.injectCefUserAgent === true,
      });
    }
    kameMessage.success(t("gallery.webpageTaskAdded"));
    emit("done");
  } finally {
    submitting.value = false;
  }
}

// submit / canSubmit / submitting 给宿主（见 panel.ts），其余供单测驱动表单
defineExpose({
  submit: handleSubmit,
  canSubmit: true,
  submitting,
  form,
  settings,
  urlError,
  visibleVarDefs,
  handleSubmit,
});
</script>
