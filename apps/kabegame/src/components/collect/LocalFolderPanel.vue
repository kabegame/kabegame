<template>
  <div class="flex flex-col gap-4">
    <SectionTitle>{{ $t("gallery.folderSectionPaths") }}</SectionTitle>
    <Field :label="$t('albums.selectPath')">
      <div class="flex flex-wrap gap-2">
        <Button @click="handleAddFiles">
          <FileText />
          {{ $t("common.addFiles") }}
        </Button>
        <Button @click="handleAddFolder">
          <FolderOpen />
          {{ $t("common.addFolder") }}
        </Button>
      </div>
    </Field>

    <Field v-if="paths.length > 0" :label="$t('common.selectedPaths')">
      <ul
        class="m-0 box-border max-h-[200px] list-none overflow-y-auto rounded-kb-md border border-solid border-kb-line p-0"
      >
        <li
          v-for="(label, idx) in paths"
          :key="label"
          class="flex items-center gap-2 border-0 border-b border-solid border-kb-line py-1 pl-3 pr-1 last:border-b-0"
        >
          <span class="min-w-0 flex-1 break-all text-[12.5px] leading-[1.5] text-kb-fg">{{ label }}</span>
          <Tooltip :content="$t('common.remove')">
            <Button variant="ghost-danger" size="icon-sm" :aria-label="$t('common.remove')" @click="removeItem(idx)">
              <X />
            </Button>
          </Tooltip>
        </li>
      </ul>
    </Field>

    <Field :label="$t('albums.recursiveSubdirsLabel')">
      <div class="flex min-h-8 items-center">
        <Checkbox v-model="recursive">{{ $t("albums.recursiveSubdirs") }}</Checkbox>
      </div>
    </Field>

    <!-- 输出目录只在「再次执行」文件夹画册拖入的任务时隐式沿用（copy_to_dir），不露出 -->
    <TaskCommonSettings
      ref="settingsRef"
      :settings="settings"
      hide-output-dir
      hide-max-downloads
      hide-retry
      hide-http-headers
    />
  </div>
</template>

<script lang="ts">
/** 递归开关跨次打开沿用上次的选择（面板每次打开重新挂载，所以放在模块里） */
let lastRecursive = true;
</script>

<script setup lang="ts">
/** 「本地 → 文件夹」：选文件 / 文件夹交给内建 local-import 任务。宿主见 CollectDialog。 */
import { computed, reactive, ref, watch } from "vue";
import { useI18n } from "@kabegame/i18n";
import { FileText, FolderOpen, X } from "@lucide/vue";
import { Button, Checkbox, Field, SectionTitle, Tooltip, useForm } from "@/components/ui";
import { kameMessage } from "@/utils/kameMessage";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { LOCAL_IMPORT_PLUGIN_ID } from "@/stores/plugins";
import { useImageTypes } from "@/composables/useImageTypes";
import { enqueueTask } from "@/composables/useCrawlTaskLauncher";
import { defaultTaskSettings, type TaskSettings } from "@/composables/taskConfig";
import { guardDesktopOnly } from "@/utils/desktopOnlyGuard";
import TaskCommonSettings from "@/components/crawler/TaskCommonSettings.vue";
import { useCollectDialogsStore, type LocalImportInitialConfig } from "@/stores/collectDialogs";

const { t } = useI18n();
const props = defineProps<{
  /** 「再次执行」带来的初始参数，挂载时套用一次 */
  initialConfig?: LocalImportInitialConfig;
}>();

const emit = defineEmits<{ (e: "done"): void }>();

const { extensions: imageExtensions, load: loadImageTypes } = useImageTypes();
/** 新建画册名注册进这个表单，提交时检查 */
const form = useForm();

/** 任务设置（TaskCommonSettings 就地编辑）；隐藏的 outputDir 带着「再次执行」时的同步目录 */
const settings = reactive<TaskSettings>(
  defaultTaskSettings({
    outputDir: props.initialConfig?.outputDir,
    outputAlbumId: props.initialConfig?.outputAlbumId,
    isDryRun: props.initialConfig?.isDryRun,
  }),
);
const settingsRef = ref<InstanceType<typeof TaskCommonSettings> | null>(null);
const paths = ref<string[]>([...(props.initialConfig?.paths ?? [])]);
const recursive = ref(props.initialConfig?.recursive ?? lastRecursive);
watch(recursive, (value) => {
  lastRecursive = value;
});

const collectStore = useCollectDialogsStore();
// 弹窗开着时又拖入的路径：去重后追加，其它已填的不动（immediate：拖入时才切过来挂载的也要取）
watch(
  () => collectStore.pendingLocalPaths,
  () => {
    for (const p of collectStore.takePendingLocalPaths()) {
      if (p && !paths.value.includes(p)) paths.value.push(p);
    }
  },
  { immediate: true },
);
const submitting = ref(false);

async function handleAddFiles() {
  try {
    await loadImageTypes();
    const exts = imageExtensions.value.length
      ? imageExtensions.value
      : ["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "mp4", "mov"];
    const selected = await openFileDialog({
      directory: false,
      multiple: true,
      filters: [{ name: t("common.media"), extensions: exts }],
    });

    if (!selected) return;

    const arr = Array.isArray(selected) ? selected : [selected];
    for (const p of arr) {
      if (p && !paths.value.includes(p)) {
        paths.value.push(p);
      }
    }
  } catch (e) {
    if (e !== "cancel" && e !== "close") {
      console.error("选择文件失败:", e);
      kameMessage.error(t("albums.selectFileFailed"));
    }
  }
}

async function handleAddFolder() {
  try {
    const selected = await openFileDialog({
      directory: true,
      multiple: false,
    });

    if (!selected) return;

    const pathStr = typeof selected === "string" ? selected : selected?.[0];
    if (pathStr && !paths.value.includes(pathStr)) {
      paths.value.push(pathStr);
    }
  } catch (e) {
    if (e !== "cancel" && e !== "close") {
      console.error("选择文件夹失败:", e);
      kameMessage.error(t("albums.selectFolderFailed"));
    }
  }
}

function removeItem(idx: number) {
  paths.value.splice(idx, 1);
}

async function submit() {
  if (paths.value.length === 0) {
    kameMessage.warning(t("albums.addPathFirst"));
    return;
  }
  if (submitting.value) return;

  if (await guardDesktopOnly("localImport", { needSuper: true })) return;
  if (!form.validate()) return;

  // 文件夹画册「再次执行」：输出画册没改才沿用 copy_to_dir 与同步目录（新建画册必然是改了）
  const initialOutputAlbumId = props.initialConfig?.outputAlbumId ?? null;
  const preserveCopyToDir =
    props.initialConfig?.copyToDir === true &&
    typeof initialOutputAlbumId === "string" &&
    settings.outputAlbumId === initialOutputAlbumId;

  submitting.value = true;
  try {
    // 选了「新建画册」时现场建好、写回 settings.outputAlbumId
    if (!(await settingsRef.value?.ensureOutputAlbum())) return;
    const added = await enqueueTask({
      pluginId: LOCAL_IMPORT_PLUGIN_ID,
      outputDir: preserveCopyToDir ? settings.outputDir || undefined : undefined,
      userConfig: {
        paths: paths.value,
        recursive: recursive.value,
        ...(preserveCopyToDir ? { copy_to_dir: true } : {}),
      },
      outputAlbumId: settings.outputAlbumId || undefined,
      isDryRun: settings.isDryRun,
      triggerSource: "manual",
    });
    if (!added) {
      kameMessage.error(t("gallery.localImportTaskFailed"));
      return;
    }
    emit("done");
    kameMessage.success(t("gallery.localImportTaskAdded"));
  } finally {
    submitting.value = false;
  }
}

const canSubmit = computed(() => paths.value.length > 0);

defineExpose({ submit, canSubmit, submitting });
</script>
