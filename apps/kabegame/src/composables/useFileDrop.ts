import { Ref, onUnmounted } from "vue";
import { kameMessage } from "@/utils/kameMessage";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { invoke } from "@/api/rpc";
import { DragFileItem, DragFilePlan, DragFileZone, hitTestDragZones, resolveDragDrop } from "@/utils/dragFileZones";
import { IS_ANDROID, IS_WEB } from "@/env";
import { claimInternalDrag } from "@/utils/dragExport";
// #region debug-drag
import { sendDebugEvent } from "@/debugIngest";
// #endregion debug-drag
import { i18n } from "@kabegame/i18n";

/** 后端根据路径推断类型（扩展名 + infer），用于拖入文件分类 */
const getFileDropKinds = async (paths: string[]): Promise<DragFileItem[]> => {
  if (paths.length === 0) return [];
  return invoke<DragFileItem[]>("get_file_drop_kinds", { paths });
};

/** 本次拖放会话（enter → drop/leave 期间有效），跨多次 over 事件复用探测结果 */
let sessionPaths: string[] | null = null;
let sessionItems: DragFileItem[] | null = null;
/** 会话是否已开始（首个 enter/over/drop 到达）；enter 可能缺席，不能只在 enter 里开会话 */
let sessionStarted = false;
/** 本会话是否为应用内拖拽（会话开始时认领），是则全程静默 */
let sessionInternal = false;
/**
 * over 阶段的冒泡结果缓存，键是热区链上最内层热区的元素：落点还在同一个最内层热区里时，
 * 链不变，不重复沿链调 plan()。lastHit 为 null 表示整条链都不接。
 */
let lastInnerEl: HTMLElement | null = null;
let lastHit: { zone: DragFileZone; plan: DragFilePlan } | null = null;

const clearSession = () => {
  sessionPaths = null;
  sessionItems = null;
  sessionStarted = false;
  sessionInternal = false;
  lastInnerEl = null;
  lastHit = null;
};

/** 坐标换算：Tauri 事件 position 是物理像素，DOM rect 是 CSS 像素 */
const toCss = (p: { x: number; y: number }) => {
  const r = window.devicePixelRatio || 1;
  return { x: p.x / r, y: p.y / r };
};

/** 落点上的热区链（由内到外） */
const resolveChain = (p: { x: number; y: number }): DragFileZone[] => {
  const css = toCss(p);
  // 兜底：多显示器不同缩放时，Rust 侧用的是主显示器的 scale factor，
  // 换算可能偏；按 CSS 坐标全 miss 时再用原始物理值重试一次。
  const chain = hitTestDragZones(css.x, css.y);
  return chain.length > 0 ? chain : hitTestDragZones(p.x, p.y);
};

/**
 * 文件拖拽 composable：路由层。
 * 只做类型探测 + 落点命中，具体接不接、导入什么行为下沉到各热区（DragFileZone）自己决定；
 * 落点上的热区由内到外依次询问，内层不接就冒到外层（见 resolveDragDrop）。
 */
export function useFileDrop(fileDropOverlayRef: Ref<any>) {
  let fileDropUnlisten: (() => void) | null = null;
  let currentWindow: ReturnType<typeof getCurrentWebviewWindow> | null = null;

  // 将窗口带到前台并聚焦（只在 enter 时调一次，避免每个 over 都发一次 IPC）
  const bringWindowToFront = async () => {
    if (!currentWindow) {
      currentWindow = getCurrentWebviewWindow();
    }
    try {
      await currentWindow.setFocus();
    } catch (error) {
      console.warn("[FileDrop] 将窗口带到前台失败:", error);
    }
  };

  const init = async () => {
    // 安卓与 web 下不支持拖拽导入，直接返回
    if (IS_ANDROID || IS_WEB) {
      return;
    }

    try {
      currentWindow = getCurrentWebviewWindow();

      fileDropUnlisten = await currentWindow.onDragDropEvent(async (event) => {
        // #region debug-drag
        void sendDebugEvent(
          "tauri_drag",
          {
            type: event.payload.type,
            sessionInternal,
            hasItems: !!sessionItems,
            paths: "paths" in event.payload ? event.payload.paths : undefined,
          },
          { sessionId: "drag-internal" },
        );
        // #endregion debug-drag
        // 会话开始：认领应用内起手。Linux CEF 上内部拖拽有时不发 enter，首个事件就是 over。
        if (event.payload.type === "enter" || (!sessionStarted && event.payload.type !== "leave")) {
          sessionStarted = true;
          sessionInternal = claimInternalDrag();
          // #region debug-drag
          void sendDebugEvent(
            "session_start",
            { via: event.payload.type, sessionInternal },
            { sessionId: "drag-internal" },
          );
          // #endregion debug-drag
        }

        if (event.payload.type === "enter") {
          if (sessionInternal) {
            sessionPaths = null;
            sessionItems = null;
            lastInnerEl = null;
            lastHit = null;
            fileDropOverlayRef.value?.hide();
            return;
          }
          // enter 的 position 恒为 (0,0)，不可信，这里只做全量类型探测，不命中、不显示浮层
          const paths = event.payload.paths ?? [];
          try {
            sessionItems = await getFileDropKinds(paths);
            sessionPaths = paths;
          } catch (error) {
            sessionItems = null;
            sessionPaths = null;
          }
          lastInnerEl = null;
          lastHit = null;
          await bringWindowToFront();
        } else if (event.payload.type === "over") {
          if (sessionInternal || !sessionItems) return;

          const chain = resolveChain(event.payload.position);
          const innerEl = chain[0]?.el ?? null;
          if (!innerEl) {
            if (lastInnerEl) {
              fileDropOverlayRef.value?.hide();
              lastInnerEl = null;
              lastHit = null;
            }
            return;
          }

          if (innerEl !== lastInnerEl) {
            lastInnerEl = innerEl;
            lastHit = resolveDragDrop(chain, sessionItems);
          }

          // 浮层框住接下拖入的那个热区，不一定是最内层的
          if (lastHit) {
            fileDropOverlayRef.value?.show({
              rect: lastHit.zone.rect(),
              label: lastHit.plan.label,
              hint: lastHit.plan.hint,
            });
          } else {
            fileDropOverlayRef.value?.hide();
          }
        } else if (event.payload.type === "drop") {
          if (sessionInternal) {
            fileDropOverlayRef.value?.hide();
            clearSession();
            return;
          }
          fileDropOverlayRef.value?.hide();
          lastInnerEl = null;
          lastHit = null;

          const droppedPaths = event.payload.paths ?? [];
          // 没有任何文件（拖文字/链接、或拖出时未带文件）：无可导入内容，静默，不提示「此处不支持」
          if (droppedPaths.length === 0 && !sessionPaths?.length) {
            clearSession();
            return;
          }
          let items = sessionItems;
          const pathsChanged =
            !sessionPaths ||
            droppedPaths.length !== sessionPaths.length ||
            droppedPaths.some((p, i) => p !== sessionPaths![i]);
          if (pathsChanged) {
            try {
              items = await getFileDropKinds(droppedPaths);
            } catch (error) {
              items = null;
            }
          }

          const chain = resolveChain(event.payload.position);
          const hit = items ? resolveDragDrop(chain, items) : null;
          clearSession();

          if (!hit) {
            // #region debug-drag
            void sendDebugEvent(
              "drop_unsupported",
              { zone: chain.length > 0, plan: false, items: items?.length },
              { sessionId: "drag-internal" },
            );
            // #endregion debug-drag
            kameMessage.info(i18n.global.t("import.dropUnsupportedHere"));
            return;
          }

          try {
            await hit.zone.options.onDrop(hit.plan);
          } catch (error) {
            console.error("[FileDrop] 处理文件拖入失败:", error);
            kameMessage.error(
              `${i18n.global.t("import.fileDropFailed")}: ${error instanceof Error ? error.message : String(error)}`,
            );
          }
        } else if (event.payload.type === "leave") {
          fileDropOverlayRef.value?.hide();
          clearSession();
        }
      });
    } catch (error) {
      console.error("[FileDrop] 注册文件拖拽事件监听失败:", error);
    }
  };

  const cleanup = () => {
    if (fileDropUnlisten) {
      fileDropUnlisten();
      fileDropUnlisten = null;
    }
    currentWindow = null;
  };

  onUnmounted(() => {
    cleanup();
  });

  return {
    init,
    cleanup,
  };
}
