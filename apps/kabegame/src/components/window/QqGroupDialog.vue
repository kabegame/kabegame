<template>
  <!-- 外观同 ui/Dialog（遮罩、层级、动画、右上角 ×）。不直接用它：它在 setup 里调 useI18n()，
       启动页（Init app）不装 i18n、会抛错，这里的文案走全局 composer -->
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay
        data-kb-motion
        class="fixed inset-app bg-[var(--kb-overlay)] data-[state=open]:animate-[kb-fade-in_160ms_ease-out] data-[state=closed]:animate-[kb-fade-out_120ms_ease-in]"
        :style="{ zIndex }"
      />
      <DialogContent
        data-kb-trap
        data-kb-motion
        class="qq-group-dialog fixed inset-app m-auto box-border h-fit max-h-[min(85vh,calc(100vh_-_var(--kb-titlebar-h,0px)_-_32px))] w-[340px] max-w-[calc(100vw-32px)] overflow-y-auto rounded-kb-lg bg-kb-surface-raised px-5 pb-5 pt-4 text-kb-fg shadow-kb-lg outline-none data-[state=open]:animate-[kb-pop-in_180ms_var(--kb-ease-out)] data-[state=closed]:animate-[kb-pop-out_120ms_ease-in]"
        :style="{ zIndex }"
        @pointer-down-outside="keepOpenOnToast"
        @focus-outside="keepOpenOnToast"
        @interact-outside="keepOpenOnToast"
      >
        <DialogTitle class="m-0 pr-8 text-[15px] font-600 leading-6 text-kb-fg">{{ t("window.qqGroup") }}</DialogTitle>
        <DialogDescription class="m-0 mt-0.5 text-[12.5px] leading-[1.6] text-kb-fg-muted">
          {{ t("window.qqGroupHint") }}
        </DialogDescription>
        <!-- 图里自带圆角（四角透明）与群号，按原分辨率存、缩到对话框宽显示 -->
        <img
          :src="qqGroupQrcodeUrl"
          :alt="t('window.qqGroup')"
          class="mt-3 block h-auto w-full select-none"
          draggable="false"
        />
        <footer class="mt-4 flex justify-end">
          <DialogClose as-child>
            <Button variant="primary" class="qq-group-got-it">{{ t("window.qqGroupGotIt") }}</Button>
          </DialogClose>
        </footer>
        <!-- × 放在最后：打开时自动聚焦的是第一个可聚焦元素，落在「我知道啦」上 -->
        <DialogClose as-child>
          <Button variant="ghost" size="icon-sm" class="!absolute right-3 top-3.5" :aria-label="t('window.close')">
            <X />
          </Button>
        </DialogClose>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<script setup lang="ts">
/**
 * 标题栏 QQ 按钮打开的 QQ 群二维码（只在中文界面显示，见 WindowTitleBar.vue）。
 * 与标题栏一样不依赖 pinia 与已安装的 vue-i18n：启动页与主界面都挂它。
 */
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { X } from "@lucide/vue";
import { i18n } from "@kabegame/i18n";
import qqGroupQrcodeUrl from "@/assets/qq-group-qrcode.webp";
import Button from "@/components/ui/Button.vue";
import { keepOpenOnToast, useLayerZIndex } from "@/components/ui/layer";
import { useModalBack } from "@/composables/useModalBack";

const open = defineModel<boolean>("open", { default: false });
useModalBack(open);
const zIndex = useLayerZIndex(open, { modal: true });
const t = (key: string) => i18n.global.t(key);
</script>
