import { computed } from "vue";
import { titlebarHeight } from "@/utils/windowFrame";

/**
 * Reka 定位浮层（菜单、选择框、气泡、提示）的碰撞边距：四周离视口 8px，顶边再让出自绘标题栏
 * （没有标题栏的平台、窗口与全屏时为 0），靠上的浮层翻转 / 平移时不钻到标题栏下面。
 * 直接用 Reka 原语写新的定位浮层时，`:collision-padding` 传它。
 */
export const popperCollisionPadding = computed(() => ({
  top: 8 + titlebarHeight.value,
  right: 8,
  bottom: 8,
  left: 8,
}));
