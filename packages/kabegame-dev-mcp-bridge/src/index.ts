/**
 * dev 命令：应用前端用 `listenDevCmd` 登记、开发工具（kabegame-dev MCP 与 vite 上的 kabegame-dev 插件）按名字调的命令，
 * 这里是两边共用的名字、参数与返回值。
 *
 * 只放类型，用的地方一律 `import type`：vite 加载配置时不编译 node_modules 里的 TS，运行时的东西放进来会加载失败。
 * 参数与返回值要经 CDP 传，都得能转成 JSON。
 */

/** 全部 dev 命令。加一个命令先在这里写一条，登记与调用两边的类型就都有了。 */
export interface DevCmds {
  /** 调应用命令（Tauri 命令），回它的返回值；命令 reject 时原样抛出。 */
  "app.invoke": { args: { command: string; args?: Record<string, unknown> }; result: unknown };
  /** 主窗口页面此刻的状态。 */
  "app.state": { args: NoArgs; result: PageState };
  /** 读设置。`keys` 按键名子串筛（不分大小写），不给就是全部。 */
  "settings.get": { args: { keys?: string[] }; result: SettingValues };
  /** 按给的顺序逐个写设置。 */
  "settings.set": { args: { values: SettingValues }; result: SettingsWriteResult };
  /** 挂一个屏外的场景宿主 iframe。 */
  "sceneHost.mount": { args: SceneHostMount; result: void };
  /** 卸掉它。 */
  "sceneHost.unmount": { args: Pick<SceneHostMount, "elementId">; result: void };
  /** 图片预览与网格的状态。`preview.*` 由图片网格登记，没有网格的页面上没有这几条。 */
  "preview.state": { args: NoArgs; result: PreviewState };
  /** 按图片 id 打开预览；不在当前视图里也可以。 */
  "preview.open": { args: { imageId: string }; result: void };
  "preview.close": { args: NoArgs; result: void };
}

export type DevCmdName = keyof DevCmds;
export type DevCmdArgs<N extends DevCmdName> = DevCmds[N]["args"];
export type DevCmdResult<N extends DevCmdName> = DevCmds[N]["result"];

/** 不收参数。 */
export type NoArgs = Record<string, never>;

export interface PageState {
  url: string;
  /** 路径加 query。 */
  route: string;
  /** 文档加载的时刻（`performance.timeOrigin`）：每次加载都不同，靠它认出重载完了。 */
  loadedAt: number;
  readyState: string;
  /** `document.visibilityState`：被别的窗口完全挡住、最小化时是 hidden。 */
  visibilityState: string;
  hasFocus: boolean;
}

/** 设置：键 → 值。 */
export type SettingValues = Record<string, unknown>;

export interface SettingsWriteResult {
  /** 变了的键：写之前与写之后的值（后端会钳制或规整，`to` 不一定等于给的）。 */
  changed: Record<string, { from: unknown; to: unknown }>;
  /** 改回去要写的值，直接交给 `settings.set`。次序与写入相反：样式存在当前壁纸模式名下，先切模式再改样式的要倒着还原。 */
  restore: SettingValues;
}

export interface SceneHostMount {
  /** iframe 的元素 id，卸载时按它找。 */
  elementId: string;
  /** 宿主的 `kbScene`（图片 id）与 `kbInstance`。 */
  scene: string;
  instance: string;
}

export interface PreviewState {
  preview: PreviewInfo;
  /** 网格持有的行：行数与首尾 id，用来看有没有跳页。 */
  grid: string;
}

/** 主窗口里的图片预览弹窗。 */
export interface PreviewInfo {
  open: boolean;
  /** 弹窗的目标图片 id（没开为 null）。 */
  imageId: string | null;
  /** 弹窗画的确实是这张（单图路线要等按 id 取回）。 */
  resolved: boolean;
  /**
   * `in-view`：图在当前视图里，网格已跳到它所在的页；`single`：不在视图里（或关了「预览自动跟随视图翻页」），
   * 降级成单图预览；`locating`：还拿着旧对象、网格在跳页。
   */
  mode: "in-view" | "single" | "locating" | null;
  /** 网格当前持有的行里有没有这张。 */
  inView: boolean;
  /** 网格当前页码（1 起）与每页条数。 */
  page: number | null;
  pageSize: number | null;
}
