/**
 * 开发期的「与 WPE 同步起跑」（只在 dev 构建里有入口）：让预览里的场景和桌面上的 Wallpaper Engine
 * 从同一时刻开始放同一张壁纸，配合「对齐到桌面」（`desktopAlign.ts`）就能逐像素比两边渲染。
 *
 * 顺序为什么是「我们先、WPE 后」：实测同一张场景（`3465215190`，Windows 11 热加载）
 * WPE 从发 `-control openWallpaper` 到画出第一帧只要约 0.35 s（0.06～0.08 s 出窗口 + 0.281 s 出首帧，
 * 两轮完全一致），而我们要 1864 ms（编译 WGSL 占 1274 ms）。所以我们先加载好、在首帧处冻住时钟，
 * 再让 WPE 出发，等一个补偿延时后解冻。`-control pause` 对 WPE 没用（实测暂停期间画面照常在动），
 * 指望不上让 WPE 等我们。
 *
 * 补偿延时 = WPE 的加载时间 + 我们冻住时自己的时钟值（首帧之后还有 300 ms 的揭开延迟与事件传递）。
 * 两者都稳定，所以做成一个可调值：按钮上右键改，存在 localStorage 里。
 */
import { nextTick, ref, watch, type Ref } from "vue";
import { useLocalStorage } from "@vueuse/core";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "@/components/ui/toast";
import { messageBox } from "@/components/ui/messageBox";
import { logger } from "@/utils/logger";

/**
 * 退回固定延时时用的补偿（毫秒）：WPE 约 350 ms 加载 + 我们冻住时自己已跑的约 350 ms。
 * 正常路径走 Frida 的真实首帧信号，用不到它。
 */
const DEFAULT_DELAY_MS = 700;
/** 等场景首帧的上限：整场编译在复杂场景上要几秒，给足。 */
const LIVE_TIMEOUT_MS = 60_000;

/** `wpe_dev_sync_start` 的返回：`frida` 是等到了 WPE 的真实首帧，`delay` 是钩子没用上、要自己补偿。 */
interface WpeSyncResult {
  mode: "frida" | "delay";
  project: string;
  afterRendererMs: number | null;
  reason: string | null;
}

export interface UseWpeSyncStartOptions {
  /** 当前预览的图片 id；不是 WPE 壁纸时给 null */
  imageId: () => string | null;
  /** 预览的暂停状态（冻住场景时钟靠它） */
  paused: Ref<boolean>;
  /** 画面确定在实时渲染（`ImageContent` 的 `wallpaper-live`） */
  live: Ref<boolean>;
  /** 加一让壁纸内容整个重建，场景时钟从 0 开始 */
  reloadKey: Ref<number>;
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export function useWpeSyncStart(options: UseWpeSyncStartOptions) {
  /** 正在走流程（重载 → 冻首帧 → 发令 → 等补偿 → 解冻） */
  const running = ref(false);
  const delayMs = useLocalStorage("kb-dev-wpe-sync-delay-ms", DEFAULT_DELAY_MS);

  /** 等画面进入实时渲染；超时返回 false。 */
  const waitLive = () =>
    new Promise<boolean>((resolve) => {
      if (options.live.value) {
        resolve(true);
        return;
      }
      const timer = setTimeout(() => {
        stop();
        resolve(false);
      }, LIVE_TIMEOUT_MS);
      const stop = watch(options.live, (value) => {
        if (!value) return;
        clearTimeout(timer);
        stop();
        resolve(true);
      });
    });

  const start = async () => {
    const imageId = options.imageId();
    if (!imageId || running.value) return;
    running.value = true;
    const began = performance.now();
    try {
      // 重建壁纸内容，场景从头加载（时钟归零）；先解除暂停，否则新宿主一上来就冻着、出不了首帧
      options.paused.value = false;
      options.live.value = false;
      options.reloadKey.value += 1;
      await nextTick();

      if (!(await waitLive())) {
        toast.error("同步起跑：等场景首帧超时");
        return;
      }
      // 首帧已出，立刻冻住时钟，等 WPE 追上来
      options.paused.value = true;
      const loaded = Math.round(performance.now() - began);

      // 后端挂 Frida 钩子等 WPE 真的画出第一帧才返回；钩子不可用时它只发命令、回 delay，由这里补偿
      // 命令不收随机数种子：换掉 WPE 的 MT19937 只能让两边开头几秒的粒子一致，之后 dt 不同就会错位；
      // 逐颗对照随机发射走 P4j 的抓帧回放（wpe-renderdoc 的 seed + 回放侧 mt19937），不在这条路上做
      const result = await invoke<WpeSyncResult>("wpe_dev_sync_start", { imageId });
      if (result.mode === "delay") await sleep(delayMs.value);
      options.paused.value = false;
      logger.info(
        `[wpeSync] 同步起跑（${result.mode}）：本地加载 ${loaded} ms，` +
          (result.mode === "frida"
            ? `WPE 构造到首帧 ${result.afterRendererMs ?? "?"} ms`
            : `补偿 ${delayMs.value} ms（${result.reason ?? "原因不明"}）`) +
          `，WPE 打开 ${result.project}`,
      );
      if (result.mode === "delay" && result.reason) toast.warning(`没用上 Frida 信号：${result.reason}`);
    } catch (error) {
      // 失败也要解冻，否则预览停在首帧上
      options.paused.value = false;
      toast.error(`同步起跑失败：${String(error)}`);
      logger.warn("[wpeSync] 同步起跑失败:", error);
    } finally {
      running.value = false;
    }
  };

  /** 改补偿延时（按钮上右键）。 */
  const editDelay = async () => {
    const result = await messageBox
      .prompt("WPE 出画面之前等多少毫秒（大了我们偏晚，小了我们偏早）", "同步起跑的补偿延时", {
        inputValue: String(delayMs.value),
        inputValidator: (value: string) => {
          const n = Number(value);
          return (Number.isFinite(n) && n >= 0 && n <= 10_000) || "填 0 到 10000 之间的毫秒数";
        },
      })
      .catch(() => null);
    if (!result) return;
    delayMs.value = Math.round(Number(result.value));
    toast.success(`补偿延时 ${delayMs.value} ms`);
  };

  return { running, delayMs, start, editDelay };
}
