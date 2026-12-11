<template>
  <WpeSettingsFields
    variant="settings"
    :fields="fields"
    :values="values"
    :follow-available="followAvailable"
    :disabled-keys="disabledKeys"
    :volume-mute="volumeMute"
    @update="onUpdate"
    @update:muted="setMuted"
  />
</template>

<script setup lang="ts">
import { computed } from "vue";
import WpeSettingsFields from "@/components/wallpaper/WpeSettingsFields.vue";
import { useSettingKeyState } from "@/composables/settings/useSettingKeyState";
import { useWpeFollowAvailable } from "@/composables/useWpeFollowAvailable";
import {
  WPE_SETTING_DEFAULTS,
  WPE_SETTING_GLOBAL_KEYS,
  WPE_SETTING_KEYS,
  wpeFpsValueOf,
  type WpeSettingKey,
  type WpeSettingValues,
  type WpeVolumeMute,
} from "@/utils/wpeSettings";

/**
 * 设置页的「壁纸设置」：桌面（壁纸窗口）用的全局设置，所有壁纸共用，字段全部显示（当前壁纸用不上的照样显示，
 * 只是不起作用）。每个字段接一个全局设置键（`WPE_SETTING_GLOBAL_KEYS`）。`fields` 由设置页按平台给出。
 * 音量前面的静音按钮接 `wallpaperMuted`（托盘「壁纸静音」同一个设置）：只改开关、不动音量；静音时拖音量滑条同时取消静音（同系统音量）。
 */
const props = defineProps<{ fields: readonly WpeSettingKey[] }>();

const states = Object.fromEntries(
  WPE_SETTING_KEYS.map((key) => [key, useSettingKeyState(WPE_SETTING_GLOBAL_KEYS[key])]),
) as Record<WpeSettingKey, ReturnType<typeof useSettingKeyState>>;
const followAvailable = useWpeFollowAvailable();
const mutedState = useSettingKeyState("wallpaperMuted");
const muted = computed(() => mutedState.settingValue.value === true);
const volumeMute = computed<WpeVolumeMute>(() => ({
  muted: muted.value,
  disabled: mutedState.disabled.value || mutedState.showDisabled.value,
}));

const values = computed<WpeSettingValues>(() => {
  const read = <K extends WpeSettingKey>(key: K): WpeSettingValues[K] => {
    const value = states[key].settingValue.value;
    return (
      typeof value === typeof WPE_SETTING_DEFAULTS[key] ? value : WPE_SETTING_DEFAULTS[key]
    ) as WpeSettingValues[K];
  };
  return {
    paused: read("paused"),
    volume: read("volume"),
    playbackRate: read("playbackRate"),
    mediaIntegration: read("mediaIntegration"),
    // 帧率是数值或 `follow`，上面按默认值类型比较的读法会把 `follow` 当非法，单独读
    fps: wpeFpsValueOf(states.fps.settingValue.value),
    postprocess: read("postprocess"),
    reflection: read("reflection"),
    shadows: read("shadows"),
    volumetrics: read("volumetrics"),
    forceRender: read("forceRender"),
  };
});
/** 读取 / 保存中不可改（同原来的 Setting*Control） */
const disabledKeys = computed(() =>
  props.fields.filter((key) => states[key].disabled.value || states[key].showDisabled.value),
);

function onUpdate(key: WpeSettingKey, value: boolean | number | string) {
  void states[key].set(value as never);
  // 静音时调音量：想听到新音量，顺带取消静音
  if (key === "volume" && muted.value) setMuted(false);
}

function setMuted(value: boolean) {
  void mutedState.set(value);
}
</script>
