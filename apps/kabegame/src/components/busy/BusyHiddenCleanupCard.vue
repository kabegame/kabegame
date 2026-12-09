<template>
  <BusyTaskCard
    :icon="Trash2"
    :title="t('gallery.hiddenCleanupTitle')"
    :meta="`${store.progressPercentage}%`"
    :progress="store.progressPercentage"
    cancellable
    @cancel="hiddenCleanupService.cancel()"
  >
    <span>
      {{ store.progress.processed.toLocaleString() }} / {{ store.progress.total.toLocaleString() }}
    </span>
    <template #detail>
      {{ t("gallery.hiddenCleanupDetail", { removed: store.progress.removed }) }}
    </template>
  </BusyTaskCard>
</template>

<script setup lang="ts">
import { Trash2 } from "@lucide/vue";
import { useI18n } from "@kabegame/i18n";
import { useHiddenCleanupStore } from "@/stores/hiddenCleanup";
import * as hiddenCleanupService from "@/services/hiddenCleanup";
import BusyTaskCard from "./BusyTaskCard.vue";

const { t } = useI18n();
const store = useHiddenCleanupStore();
</script>
