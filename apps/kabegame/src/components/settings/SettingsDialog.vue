<template>
  <!-- 设置是「导航 + 面板」的整体布局，正文贴边（去掉 Dialog 正文的内边距，滚动交给面板） -->
  <Dialog
    v-model:open="open"
    :title="$t('settings.title')"
    width="min(1040px, calc(100vw - 80px))"
    :fullscreen="fullscreen"
    body-class="!p-0 !overflow-hidden"
  >
    <Settings :fullscreen="fullscreen" :focus="focus" />
  </Dialog>
</template>

<script setup lang="ts">
import { computed } from "vue";
import Dialog from "@/components/ui/Dialog.vue";
import { IS_ANDROID } from "@/env";
import { useUiStore } from "@/stores/ui";
import Settings from "@/views/Settings.vue";

/** 打开后定位到的设置项（`useSettingFocus`） */
defineProps<{ focus?: string }>();
/** 关闭时内容随 Reka 的 DialogContent 卸载（同原 destroy-on-close） */
const open = defineModel<boolean>("open", { default: false });

const uiStore = useUiStore();
/** 安卓一律铺满：横屏手机等矮屏放不下普通弹窗 */
const fullscreen = computed(() => IS_ANDROID || uiStore.isCompact);
</script>
