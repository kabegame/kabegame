<template>
  <div class="flex flex-col gap-4">
    <SectionTitle>{{ $t("plugins.taskSettings") }}</SectionTitle>
    <Field v-if="showOutputDir" :label="$t('plugins.outputDir')">
      <OutputDirSelect v-model="settings.outputDir" :placeholder="$t('plugins.outputDirPlaceholder')" />
    </Field>

    <Field :label="$t('albums.outputAlbum')">
      <AlbumPicker
        v-model="settings.outputAlbumId"
        :scope="{ excludeIds: [HIDDEN_ALBUM_ID] }"
        expand-label-dirs
        allow-create
        :placeholder="$t('plugins.defaultGalleryOnly')"
        :picker-title="$t('albums.outputAlbum')"
        :compact-presentation="IS_ANDROID ? 'dialog' : 'overlay'"
        clearable
      />
    </Field>
    <template v-if="creatingAlbum">
      <Field
        :label="$t('albums.placeholderName')"
        required
        :validator="() => (newAlbumName.trim() ? undefined : $t('albums.enterAlbumNameFirst'))"
      >
        <Input
          ref="newAlbumNameInputRef"
          v-model="newAlbumName"
          :placeholder="$t('albums.placeholderName')"
          maxlength="50"
          @keyup.enter="createNow"
        >
          <template #suffix>
            <span class="text-[11.5px] tabular-nums">{{ newAlbumName.length }}/50</span>
          </template>
        </Input>
      </Field>
      <Field :label="$t('albums.parentAlbum')">
        <AlbumPicker
          v-model="newAlbumParentId"
          :scope="{ sections: ['normal'] }"
          :placeholder="$t('albums.selectParentAlbum')"
          :picker-title="$t('albums.parentAlbum')"
        />
      </Field>
    </template>

    <div class="flex flex-wrap gap-x-6 gap-y-4">
      <Field v-if="!hideMaxDownloads" class="min-w-56 flex-1" :label="$t('plugins.maxConcurrentDownloads')">
        <MaxDownloadsField v-model="settings.maxConcurrentDownloads" />
      </Field>
      <Field class="min-w-56 flex-1" :label="$t('plugins.dryRun')">
        <label class="inline-flex min-h-8 cursor-pointer items-center gap-2 text-[12.5px] text-kb-fg-muted">
          <Switch v-model="settings.isDryRun" />
          {{ $t("plugins.dryRunDesc") }}
        </label>
      </Field>
      <Field v-if="!hideRetry" class="min-w-56 flex-1" :label="$t('plugins.retryOnFail')">
        <RetryCountField v-model="settings.retryCount" />
      </Field>
    </div>

    <template v-if="!hideHttpHeaders">
      <SectionTitle class="mt-1">{{ $t("plugins.advancedSettings") }}</SectionTitle>
      <Field :label="$t('plugins.httpHeaders')" :description="httpHeadersHint">
        <HttpHeadersEditor v-model="settings.httpHeaders" :show-hint="!httpHeadersHint" />
      </Field>
    </template>
  </div>
</template>

<script setup lang="ts">
/**
 * 任务通用设置：「任务设置」（输出目录 / 输出画册 / 并发 / 空跑 / 重试）与「高级设置」（HTTP 头）两段。
 * 收集弹窗的各来源与自动配置编辑框共用，放在各自的详细配置下面；各处用 `hide-*` 只露出对它有意义的字段，
 * 被隐藏的字段保持调用方给的值，提交时由调用方决定传不传。
 *
 * 不走 emit：`settings` 是调用方的 reactive 对象，这里就地写字段（插件表单直接传全局 taskConfig）。
 * 新建输出画册的名字与父画册由这里持有；名字的必填校验注册进调用方的 `useForm()`，
 * 调用方提交时先 `form.validate()`，再 `await ensureOutputAlbum()`。
 */
import { computed, nextTick, ref, watch } from "vue";
import { useI18n } from "@kabegame/i18n";
import { Field, Input, SectionTitle, Switch } from "@/components/ui";
import AlbumPicker from "@/components/albums/AlbumPicker.vue";
import OutputDirSelect from "@/components/crawler/OutputDirSelect.vue";
import MaxDownloadsField from "@/components/crawler/MaxDownloadsField.vue";
import RetryCountField from "@/components/crawler/RetryCountField.vue";
import HttpHeadersEditor from "@/components/crawler/HttpHeadersEditor.vue";
import { HIDDEN_ALBUM_ID, createAlbum } from "@/services/albums";
import { useUiStore } from "@/stores/ui";
import { IS_ANDROID } from "@/env";
import { kameMessage } from "@/utils/kameMessage";
import type { TaskSettings } from "@/composables/taskConfig";

const props = defineProps<{
  /** 调用方的 reactive 对象，组件就地写字段 */
  settings: TaskSettings;
  hideOutputDir?: boolean;
  hideMaxDownloads?: boolean;
  hideRetry?: boolean;
  hideHttpHeaders?: boolean;
  /** HTTP 头下面的说明；不给时用编辑器自带的通用说明 */
  httpHeadersHint?: string;
}>();

const { t } = useI18n();
const uiStore = useUiStore();

/** 紧凑档没有目录选择，输出目录一律不露出 */
const showOutputDir = computed(() => !props.hideOutputDir && !uiStore.isCompact);

/* ---------- 新建输出画册 ---------- */

/** AlbumPicker `allow-create` 的「新建画册」选项值 */
const CREATE_NEW_ALBUM = "__create_new__";
const creatingAlbum = computed(() => props.settings.outputAlbumId === CREATE_NEW_ALBUM);
const newAlbumName = ref("");
const newAlbumParentId = ref<string | null>(null);
const newAlbumNameInputRef = ref<InstanceType<typeof Input> | null>(null);
let creating = false;

watch(
  () => props.settings.outputAlbumId,
  (value) => {
    if (value === CREATE_NEW_ALBUM) {
      void nextTick(() => newAlbumNameInputRef.value?.focus?.());
    } else {
      newAlbumName.value = "";
      newAlbumParentId.value = null;
    }
  },
);

/** 建画册；名字为空或失败时已提示，返回 null */
async function createOutputAlbum(showSuccess: boolean) {
  const name = newAlbumName.value.trim();
  if (!name) {
    kameMessage.warning(t("albums.enterAlbumNameFirst"));
    newAlbumNameInputRef.value?.focus?.();
    return null;
  }
  if (creating) return null;
  creating = true;
  try {
    const created = await createAlbum(name, { parentId: newAlbumParentId.value?.trim() || null });
    if (showSuccess) kameMessage.success(t("albums.albumCreated"));
    return created;
  } catch (error) {
    console.error("创建画册失败:", error);
    kameMessage.error((error instanceof Error && error.message) || t("albums.createAlbumFailed"));
    return null;
  } finally {
    creating = false;
  }
}

/** 名字框里回车：当场建好并选中 */
async function createNow() {
  const created = await createOutputAlbum(true);
  if (created) props.settings.outputAlbumId = created.id;
}

/**
 * 选了「新建画册」时现场建好并把 id 写回 `settings.outputAlbumId`；没选新建时直接通过。
 * 名字为空或创建失败返回 false（已提示），调用方不应创建任务或保存配置。
 */
async function ensureOutputAlbum(): Promise<boolean> {
  if (!creatingAlbum.value) return true;
  const created = await createOutputAlbum(false);
  if (!created) return false;
  props.settings.outputAlbumId = created.id;
  return true;
}

defineExpose({ ensureOutputAlbum });
</script>
