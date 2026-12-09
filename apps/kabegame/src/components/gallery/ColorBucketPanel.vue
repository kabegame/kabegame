<template>
  <!-- 排序下拉里「颜色」一行的展开区：色桶色块 + 末尾的「其它颜色」。
       只报「用户要按哪个颜色排序」，用色桶段还是现算段由外面的 colorSortFor 定。
       宽度跟着下拉走、不向外要宽度：contain: inline-size 让内容（色块、提示文字、按钮）
       不计入下拉按内容定宽的那一步，展开这一行、打开取色面板时下拉都不变宽。
       260px 上限给紧凑布局：那时下拉放在对话框里，一行 6 个色块。 -->
  <div class="flex w-full max-w-[260px] flex-col gap-2.5 [contain:inline-size]">
    <!-- 色块固定 38×28（h-7）、间距 5px：下拉展开区 168px 的内宽里一行 4 个（4×38 + 3×5 = 167），放不下换行 -->
    <div class="grid grid-cols-[repeat(auto-fill,38px)] gap-[5px]">
      <div v-for="bucket in buckets" :key="bucket.hex" class="group relative">
        <button
          type="button"
          :class="[SWATCH_CLASS, selected === bucket.hex ? SWATCH_SELECTED_CLASS : '']"
          :style="{ backgroundColor: `#${bucket.hex}` }"
          :title="labelOf(bucket.hex)"
          :aria-label="labelOf(bucket.hex)"
          :aria-pressed="selected === bucket.hex"
          :data-color="bucket.hex"
          @click="emit('select', bucket.hex)"
        >
          <Check v-if="selected === bucket.hex" :class="checkClass(bucket.hex)" :stroke-width="2.5" />
        </button>
        <!-- 用户保存的色桶可以删：悬停出角标（触屏没有悬停，常显） -->
        <Popconfirm
          v-if="!bucket.key"
          :open="deleteConfirmHex === bucket.hex"
          :title="t('gallery.colorBucketDeleteConfirm')"
          @update:open="(v: boolean) => setDeleteConfirm(bucket.hex, v)"
          @confirm="removeBucket(bucket.hex)"
        >
          <button
            type="button"
            class="absolute -right-1.5 -top-1.5 box-border grid size-4 cursor-pointer place-items-center rounded-full border border-solid border-kb-line-strong bg-kb-surface-raised p-0 text-kb-fg-muted shadow-kb-sm transition-opacity hover:text-kb-danger focus-visible:opacity-100 group-hover:opacity-100"
            :class="uiStore.isCompact || deleteConfirmHex === bucket.hex ? 'opacity-100' : 'opacity-0'"
            :title="t('gallery.colorBucketDelete')"
            :aria-label="t('gallery.colorBucketDelete')"
            :disabled="deletingHex === bucket.hex"
            :data-delete-color="bucket.hex"
          >
            <X class="size-2.5" :stroke-width="2.5" />
          </button>
        </Popconfirm>
      </div>

      <!-- 其它颜色：当前排序的颜色不在色桶里时显示成那个颜色并带选中描边，否则是带「＋」的空块 -->
      <button
        type="button"
        :class="[SWATCH_CLASS, otherColor ? SWATCH_SELECTED_CLASS : 'border-dashed bg-transparent text-kb-fg-muted']"
        :style="otherColor ? { backgroundColor: `#${otherColor}` } : undefined"
        :title="otherTitle"
        :aria-label="otherTitle"
        :aria-expanded="pickerOpen"
        data-color-other
        @click="togglePicker"
      >
        <Check v-if="otherColor" :class="checkClass(otherColor)" :stroke-width="2.5" />
        <Plus v-else />
      </button>
    </div>

    <div v-if="pickerOpen" class="flex flex-col gap-2">
      <ColorPickerPanel v-model="pickerColor" :disabled="saving" />
      <p class="m-0 text-[11.5px] leading-snug text-kb-fg-muted" data-color-hint>{{ hintText }}</p>
      <!-- 宽度跟着下拉，两个按钮并排放不下时折行 -->
      <div class="flex flex-wrap justify-end gap-2">
        <Button size="sm" :disabled="!pickedHex || saving" data-color-sort @click="sortByPicked">
          {{ t("gallery.colorSortByThis") }}
        </Button>
        <Tooltip :content="saveBlockedReason ?? ''">
          <span class="inline-flex">
            <Button
              size="sm"
              variant="primary"
              :disabled="!pickedHex || saving || !!saveBlockedReason"
              data-color-save
              @click="saveAsBucket"
            >
              <Spinner v-if="saving" :size="12" />
              {{ t("gallery.colorSaveAsBucket") }}
            </Button>
          </span>
        </Tooltip>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "@kabegame/i18n";
import { Check, Plus, X } from "@lucide/vue";
import { Button, ColorPickerPanel, Popconfirm, Spinner, Tooltip } from "@/components/ui";
import {
  addColorBucket,
  ColorBucketError,
  deleteColorBucket,
  MAX_CUSTOM_COLOR_BUCKETS,
  normalizeColorHex,
  type ColorBucket,
} from "@/services/colorBuckets";
import { useUiStore } from "@/stores/ui";
import { colorLabel } from "@/utils/galleryFilterLabels";
import { kameMessage } from "@/utils/kameMessage";
import { logger } from "@/utils/logger";
import { isLightColor } from "@/utils/palette";

const props = defineProps<{
  /** 当前排序的颜色（六位小写十六进制）；不是颜色排序时不传。 */
  selected?: string;
  /** 色桶列表：基本色桶在前，用户保存的在后（`color_buckets://` 的顺序）。 */
  buckets: readonly ColorBucket[];
}>();

const emit = defineEmits<{
  /** 用户要按这个颜色排序。 */
  select: [hex: string];
}>();

const { t } = useI18n();
const uiStore = useUiStore();

// 色块始终带细边框：白色等浅色块不会融进面板背景。
const SWATCH_CLASS =
  "box-border flex h-7 w-full cursor-pointer items-center justify-center rounded-kb-md border border-solid border-kb-line-strong p-0 [&_svg]:size-4";
const SWATCH_SELECTED_CLASS = "outline outline-2 outline-offset-1 outline-kb-fg";
/** 取色面板的初值：没有当前颜色可沿用时用它。 */
const DEFAULT_PICKER_COLOR = "#4080ff";

const bucketHexes = computed(() => new Set(props.buckets.map((bucket) => bucket.hex)));
const customCount = computed(() => props.buckets.filter((bucket) => !bucket.key).length);

function labelOf(hex: string) {
  return colorLabel(hex, props.buckets, t);
}

/** 对勾压在色块上：浅色块用深色对勾。 */
function checkClass(hex: string) {
  return isLightColor(hex) ? "text-black/70" : "text-white";
}

// ---------- 其它颜色 ----------
/** 当前排序的颜色不在色桶里：它就是「其它颜色」那一块。 */
const otherColor = computed(() => (props.selected && !bucketHexes.value.has(props.selected) ? props.selected : null));
const otherTitle = computed(() =>
  otherColor.value ? `${t("gallery.colorOther")} · #${otherColor.value}` : t("gallery.colorOther"),
);

/**
 * 取色面板开不开：用户点过「其它颜色」就按用户的；没点过时，当前排序的颜色就是「其它颜色」则开着，
 * 停在那个颜色上，方便接着微调。色桶表没读到时（正常至少有基本色桶）不判定，免得把色桶颜色当成其它颜色闪一下。
 * 面板随「颜色」一行展开而挂载，每次打开下拉都重新判定。
 */
const pickerToggled = ref<boolean | null>(null);
const pickerOpen = computed(() => pickerToggled.value ?? (props.buckets.length > 0 && otherColor.value !== null));
const initialPickerColor = () => (props.selected ? `#${props.selected}` : DEFAULT_PICKER_COLOR);
const pickerColor = ref<string | null>(initialPickerColor());
const pickedHex = computed(() => normalizeColorHex(pickerColor.value));

function togglePicker() {
  const open = !pickerOpen.value;
  pickerToggled.value = open;
  // 每次打开从当前排序的颜色起步
  if (open) pickerColor.value = initialPickerColor();
}

function sortByPicked() {
  if (pickedHex.value && !saving.value) emit("select", pickedHex.value);
}

// ---------- 保存为色桶 ----------
const saving = ref(false);
/** 「保存为色桶」不可用的原因；可用时为 null。 */
const saveBlockedReason = computed(() => {
  if (pickedHex.value && bucketHexes.value.has(pickedHex.value)) return t("gallery.colorBucketExists");
  if (customCount.value >= MAX_CUSTOM_COLOR_BUCKETS) return t("gallery.colorBucketLimit");
  return null;
});
const hintText = computed(() => saveBlockedReason.value ?? t("gallery.colorAnyHint"));

function errorText(error: unknown) {
  return t(error instanceof ColorBucketError ? error.messageKey : "common.operationFailed");
}

async function saveAsBucket() {
  const hex = pickedHex.value;
  if (!hex || saving.value || saveBlockedReason.value) return;
  // 全库距离在同一个事务里补算，图库很大时要几秒：期间两个按钮都禁用
  saving.value = true;
  try {
    await addColorBucket(hex);
    emit("select", hex);
  } catch (error) {
    // 别处刚把它存成了色桶：用户要的结果已经有了，照常按它排序
    if (error instanceof ColorBucketError && error.code === "exists") {
      emit("select", hex);
      return;
    }
    logger.warn("保存色桶失败:", error);
    kameMessage.error(errorText(error));
  } finally {
    saving.value = false;
  }
}

// ---------- 删除用户保存的色桶 ----------
// 确认框受控，同一时刻只开一个（Popconfirm 自己接返回栈）。
const deleteConfirmHex = ref<string | null>(null);
function setDeleteConfirm(hex: string, visible: boolean) {
  if (visible) deleteConfirmHex.value = hex;
  else if (deleteConfirmHex.value === hex) deleteConfirmHex.value = null;
}

const deletingHex = ref<string | null>(null);
async function removeBucket(hex: string) {
  deleteConfirmHex.value = null;
  if (deletingHex.value) return;
  deletingHex.value = hex;
  try {
    // 写完不刷新：色桶列表等 color-buckets-change 事件；正按它排序的视图由查询行校正成现算段
    await deleteColorBucket(hex);
  } catch (error) {
    logger.warn("删除色桶失败:", error);
    kameMessage.error(errorText(error));
  } finally {
    deletingHex.value = null;
  }
}
</script>
