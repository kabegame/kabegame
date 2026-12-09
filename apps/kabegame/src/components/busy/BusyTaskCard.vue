<template>
  <article
    class="box-border flex flex-col gap-2 rounded-kb-md border border-solid border-kb-line bg-kb-surface-raised px-3 py-2.5"
  >
    <div class="flex min-w-0 items-center gap-2">
      <span class="grid size-4 shrink-0 place-items-center text-kb-fg-muted [&_svg]:size-4">
        <slot name="icon"><component :is="icon" v-if="icon" /></slot>
      </span>
      <div class="flex min-w-0 flex-1 flex-col gap-0.5">
        <span class="truncate text-[13px] font-600 text-kb-fg">{{ title }}</span>
        <span v-if="subtitle" class="truncate text-[12px] text-kb-fg-muted">{{ subtitle }}</span>
      </div>
      <span v-if="meta" class="shrink-0 text-[12px] tabular-nums text-kb-fg-muted">{{ meta }}</span>
      <slot name="actions" />
      <Tooltip v-if="cancellable" :content="t('common.cancel')">
        <Button
          variant="ghost"
          size="icon-xs"
          class="-mr-1"
          :aria-label="t('common.cancel')"
          @click.stop="emit('cancel')"
        >
          <X />
        </Button>
      </Tooltip>
    </div>
    <Progress v-if="progress !== undefined" :value="progress" />
    <!-- 明细一行：左边默认插槽（进度计数）固定不动；右边 #detail 靠右，放不下时不截断、横向滚动查看。
         滚轮也能横滚，文字在两缘淡出提示还有内容（v-hscroll-fade 的遮罩变体）；不用 ScrollArea：它悬停时浮出的
         滚动条会压在这一行 12px 的字上，原生滚动条也藏掉；overscroll-x-contain：横滑到头不把手势传给外层
         （外层若能横滚会跟着动，macOS 触控板还会触发「后退」）。靠右用 ml-auto 而不是 justify-end：后者溢出到左边、滚不到。 -->
    <div
      v-if="$slots.default || $slots.detail"
      class="flex min-w-0 items-center gap-2.5 whitespace-nowrap text-[12px] tabular-nums text-kb-fg-muted"
    >
      <slot />
      <div v-if="$slots.detail" v-hscroll-fade class="kb-hscroll-fade-mask min-w-0 flex-1">
        <div
          data-kb-hscroll-viewport
          class="flex overflow-x-auto overflow-y-hidden overscroll-x-contain [scrollbar-width:none]"
        >
          <span class="ml-auto flex-none"><slot name="detail" /></span>
        </div>
      </div>
    </div>
  </article>
</template>

<script setup lang="ts">
/**
 * 后台任务卡片的共用外壳（整理、清理隐藏、文件夹同步、元数据迁移、回填、下载更新）：
 * 图标 + 标题 / 副标题 + 右侧百分比 + 取消，下面一条进度，再下面一行明细：
 * 默认插槽在左（进度计数，固定），`#detail` 在右（补充说明，放不下时横向滚动）。
 * 各卡片只管取数；中性底色，进行中的进度用强调色。
 */
import type { Component } from "vue";
import { X } from "@lucide/vue";
import { useI18n } from "@kabegame/i18n";
import { Button, Progress, Tooltip } from "@/components/ui";

withDefaults(
  defineProps<{
    title: string;
    subtitle?: string;
    icon?: Component;
    /** 标题行右侧的短文字（百分比、等待中） */
    meta?: string;
    /** 0–100；null 为不定进度；不传不显示进度条 */
    progress?: number | null;
    cancellable?: boolean;
  }>(),
  { progress: undefined },
);
const emit = defineEmits<{ cancel: [] }>();
const { t } = useI18n();
</script>
