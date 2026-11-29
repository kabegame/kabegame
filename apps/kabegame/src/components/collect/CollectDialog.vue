<template>
  <!-- 正文与底部按钮只写一份：桌面 Dialog 与紧凑档 AndroidDrawer 共用 -->
  <DefineBody>
    <!-- 每次打开换 key：面板重新挂载，草稿从干净的开始（插件来源的参数在全局 taskConfig 里，不受影响） -->
    <div :key="store.openSeq" class="flex flex-col gap-4" :class="{ 'py-2': uiStore.isCompact }">
      <SegmentedControl
        v-if="sources.length > 1"
        v-model="source"
        :options="sourceOptions"
        :class="{ 'max-w-[360px]': !uiStore.isCompact }"
      />
      <!-- 来源第一次切过去才挂载，之后 v-show 留着：本次打开内来回切换不丢草稿。
           外面包一层 div：CrawlerTaskForm 等是多根节点，v-show 直接放上去不生效 -->
      <template v-for="key in sources" :key="key">
        <div v-if="visited.has(key)" v-show="source === key">
          <component
            :is="SOURCES[key].component"
            :ref="panelRef[key]"
            v-bind="SOURCES[key].props?.() ?? {}"
            @done="store.close()"
          />
        </div>
      </template>
    </div>
  </DefineBody>

  <DefineFooter>
    <Button
      v-if="active?.secondary"
      variant="outline"
      :class="{ 'mr-auto': !uiStore.isCompact }"
      :disabled="active.secondary.disabled"
      @click="active.secondary.run()"
    >
      {{ active.secondary.label }}
    </Button>
    <span v-else-if="active?.hint" class="mr-auto text-[12px] text-kb-fg-muted">{{ active.hint }}</span>
    <Button v-if="!uiStore.isCompact" variant="outline" @click="store.close()">{{ $t("common.cancel") }}</Button>
    <Button variant="primary" :disabled="!active?.canSubmit || active?.submitting" @click="active?.submit()">
      <Spinner v-if="active?.submitting" :size="14" />
      {{ $t(entry.submitLabel) }}
    </Button>
  </DefineFooter>

  <!-- 紧凑档（Android / 窄屏 Web）：全宽抽屉；紧凑档的「本地」是 MediaPicker，不会走到这里 -->
  <AndroidDrawer v-if="uiStore.isCompact" v-model="open" show-close-button>
    <template #header>
      <div class="flex items-center justify-between gap-3">
        <h3 class="m-0 text-[17px] font-600 text-kb-fg">{{ $t(GROUP_TITLES[group]) }}</h3>
        <Button v-if="entry.runConfigsLink" variant="ghost" size="sm" @click="goRunConfigs">
          {{ $t("plugins.runConfig") }}
        </Button>
      </div>
    </template>
    <ReuseBody />
    <div class="mt-2 flex items-center justify-end gap-2 border-0 border-t border-solid border-kb-line px-5 pt-4">
      <ReuseFooter />
    </div>
  </AndroidDrawer>

  <Dialog v-else v-model:open="open" :width="640" @open-auto-focus="focusCheckedSource">
    <template #title>
      <span class="flex items-center justify-between gap-3">
        {{ $t(GROUP_TITLES[group]) }}
        <!-- 定时只在自动配置页编辑：插件来源给个跳转 -->
        <Button v-if="entry.runConfigsLink" variant="ghost" size="sm" class="-my-1" @click="goRunConfigs">
          {{ $t("plugins.runConfig") }}
          <ArrowUpRight />
        </Button>
      </span>
    </template>
    <ReuseBody />
    <template #footer>
      <ReuseFooter />
    </template>
  </Dialog>
</template>

<script setup lang="ts">
/**
 * 收集弹窗：「本地」与「网络」两组共用的一个组件，顶部分段切换来源，每个来源一个面板。
 * 面板只画正文（详细配置 → TaskCommonSettings 的任务设置 / 高级设置），经 defineExpose 交出 panel.ts 的约定；
 * 这里只画标题、分段与底部按钮，不认识具体来源——来源的标签、主按钮文字、面板与 props 都登记在 `SOURCES`。
 * 插件来源的表单编辑全局唯一的 `taskConfig`：调用方「先写再打开」（`writeTaskConfig` + `openNetwork("plugin")`）。
 */
import { computed, reactive, ref, shallowReactive, watch, type Component } from "vue";
import { useRouter } from "vue-router";
import { createReusableTemplate } from "@vueuse/core";
import { useI18n } from "@kabegame/i18n";
import { ArrowUpRight } from "@lucide/vue";
import AndroidDrawer from "@/components/AndroidDrawer.vue";
import { Button, Dialog, SegmentedControl, Spinner } from "@/components/ui";
import CrawlerTaskForm from "@/components/crawler/CrawlerTaskForm.vue";
import { useUiStore } from "@/stores/ui";
import { usePluginStore } from "@/stores/plugins";
import {
  SOURCES_BY_GROUP,
  useCollectDialogsStore,
  type CollectGroup,
  type CollectSource,
} from "@/stores/collectDialogs";
import LocalFolderPanel from "./LocalFolderPanel.vue";
import WpeLocalPanel from "./WpeLocalPanel.vue";
import WebpageCollectPanel from "./WebpageCollectPanel.vue";
import SteamImportPanel from "./SteamImportPanel.vue";
import type { CollectPanelApi } from "./panel";

const { t } = useI18n();
const router = useRouter();
const uiStore = useUiStore();
const pluginStore = usePluginStore();
const store = useCollectDialogsStore();

const [DefineBody, ReuseBody] = createReusableTemplate({ name: "CollectDialogBody" });
const [DefineFooter, ReuseFooter] = createReusableTemplate({ name: "CollectDialogFooter" });

interface SourceEntry {
  /** 分段文字的 i18n 键 */
  label: string;
  /** 主按钮文字的 i18n 键 */
  submitLabel: string;
  component: Component;
  props?: () => Record<string, unknown>;
  /** 标题右侧「运行配置」跳转（定时只在自动配置页编辑） */
  runConfigsLink?: boolean;
}

/** 各来源的登记表；哪些来源出现在哪一组、各平台的显隐见 `SOURCES_BY_GROUP` */
const SOURCES: Record<CollectSource, SourceEntry> = {
  folder: {
    label: "gallery.collectSourceFolder",
    submitLabel: "albums.startImport",
    component: LocalFolderPanel,
    props: () => ({ initialConfig: store.localImportInitial }),
  },
  wpe: { label: "gallery.collectSourceWpe", submitLabel: "albums.startImport", component: WpeLocalPanel },
  plugin: {
    label: "gallery.collectSourcePlugin",
    submitLabel: "gallery.startCollect",
    component: CrawlerTaskForm,
    runConfigsLink: true,
  },
  webpage: {
    label: "gallery.webpage",
    submitLabel: "gallery.startCollect",
    component: WebpageCollectPanel,
    props: () => ({ initialConfig: store.webpageInitial }),
  },
  steam: { label: "gallery.collectSourceSteam", submitLabel: "albums.startImport", component: SteamImportPanel },
};

const GROUP_TITLES: Record<CollectGroup, string> = {
  local: "gallery.collectLocalTitle",
  network: "gallery.collectNetworkTitle",
};

/** 关闭动画期间 `openGroup` 已是 null：沿用最后打开的那一组，标题与分段不跳 */
const lastGroup = ref<CollectGroup>("network");
watch(
  () => store.openGroup,
  (value) => {
    if (value) lastGroup.value = value;
  },
  { flush: "sync" },
);
const group = computed<CollectGroup>(() => store.openGroup ?? lastGroup.value);

const open = computed({
  // 紧凑档的「本地」是系统媒体选择器，不开这个弹窗
  get: () => !!store.openGroup && !(store.openGroup === "local" && uiStore.isCompact),
  set: (value: boolean) => {
    if (!value) store.close();
  },
});

const sources = computed(() => SOURCES_BY_GROUP[group.value]);
const sourceOptions = computed(() => sources.value.map((value) => ({ label: t(SOURCES[value].label), value })));
/** 当前来源：两组各记一个「上次的来源」（store 持有，localStorage 记忆） */
const source = computed<CollectSource>({
  get: () => (group.value === "local" ? store.localSource : store.networkSource),
  set: (value) => {
    if (group.value === "local") store.localSource = value as typeof store.localSource;
    else store.networkSource = value as typeof store.networkSource;
  },
});
const entry = computed(() => SOURCES[source.value]);

/** 本次打开里切到过的来源；换一次打开清空 */
const visited = reactive(new Set<CollectSource>());
watch(
  () => [store.openSeq, source.value] as const,
  ([seq], old) => {
    if (old && old[0] !== seq) visited.clear();
    visited.add(source.value);
  },
);

const panels = shallowReactive<Partial<Record<CollectSource, CollectPanelApi | null>>>({});
/** 每个来源一个稳定的函数 ref（内联箭头函数每次渲染都是新的） */
const panelRef = {} as Record<CollectSource, (el: unknown) => void>;
for (const key of Object.keys(SOURCES) as CollectSource[]) {
  panelRef[key] = (el) => {
    panels[key] = (el as CollectPanelApi | null) ?? null;
  };
}
const active = computed(() => panels[source.value] ?? null);

/** 跳自动配置页（定时只在那边编辑） */
function goRunConfigs() {
  store.close();
  void router.push({ name: "AutoConfigs" });
}

// 打开「网络」时刷新一次已安装源（插件下拉与网页表单的字段定义都来自它）
watch(
  () => store.openGroup,
  async (value) => {
    if (value !== "network") return;
    try {
      await pluginStore.loadPlugins();
    } catch (e) {
      console.debug("收集弹窗打开时刷新已安装源失败（忽略）：", e);
    }
  },
);

/**
 * 打开时焦点落在选中的来源上：默认会落到第一个分段，它的焦点环看起来像「选中」，
 * 上次停在别的来源时很容易误读。只有一个来源（没有分段）时走默认。
 */
function focusCheckedSource(e: Event) {
  const checked = (e.target as HTMLElement | null)?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]');
  if (!checked) return;
  e.preventDefault();
  checked.focus();
}
</script>
