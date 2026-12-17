/**
 * 能从别处直接打开并定位到的设置项：锚点名 → 所在分区。锚点名用设置键，对应那一行 `SettingRow` 的 `anchor`。
 * 分区写在这里而不从页面结构里推：紧凑布局停在一级列表时，各分区的内容还没有渲染。
 */
export const SETTING_ANCHORS = {
  wpeEngineDir: "wallpaper",
} as const;

export type SettingAnchor = keyof typeof SETTING_ANCHORS;

/** 锚点可能来自地址栏（`/settings?focus=…`），不认识的一律不理。 */
export function isSettingAnchor(value: unknown): value is SettingAnchor {
  return typeof value === "string" && Object.prototype.hasOwnProperty.call(SETTING_ANCHORS, value);
}
