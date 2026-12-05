/** 后端 get_file_drop_kinds 的单项 */
export interface DragFileItem {
  path: string;
  isDirectory: boolean;
  isImage: boolean;
  isVideo: boolean;
  isKgpg: boolean;
}

/** plan() 的返回值：既是浮层内容，也是 onDrop 的入参 */
export interface DragFilePlan {
  /** 浮层主文案 */
  label: string;
  /** 浮层副文案；不给则浮层用 common.releaseToImport 兜底 */
  hint?: string;
  /** 本区域接受的媒体文件（图片 + 视频） */
  media: DragFileItem[];
  /** 本区域接受的文件夹 */
  folders: DragFileItem[];
  /** 本区域接受的 .kgpg 插件包 */
  plugins: DragFileItem[];
  /** 不属于媒体 / 文件夹 / 插件包的通用拖入项（路径控件用） */
  items?: DragFileItem[];
}

/** `<DragFileZone>` 的响应式 props；注册表直接持有它，命中时读到的总是最新值 */
export interface DragFileZoneProps {
  /** 决定接不接、浮层显示什么。返回 null = 本区域不接，交给外层热区（冒泡） */
  plan: (items: DragFileItem[]) => DragFilePlan | null;
  /** 松手时执行。入参就是 plan() 的返回值 */
  onDrop: (plan: DragFilePlan) => void | Promise<void>;
  /** 整体关闭该热区（例如只读画册）。true 时等同于不存在 */
  disabled?: boolean;
  /**
   * 不接时也不再往外冒泡：落在这里的拖入要么被本区域接下，要么提示「此处不支持」。
   * 给精确的表单控件用（路径输入），拖错了东西不应该落到外层的导入弹窗。
   */
  block?: boolean;
}

/** 注册表里的一条热区 */
export interface DragFileZone {
  el: HTMLElement;
  options: DragFileZoneProps;
  /** 宿主元素当前的视口矩形，浮层定位要用 */
  rect: () => DOMRect;
}

/** 模块级热区注册表：所有挂载中的 `<DragFileZone>` */
const zones = new Map<HTMLElement, DragFileZoneProps>();

export function registerDragZone(el: HTMLElement, props: DragFileZoneProps): void {
  zones.set(el, props);
}

export function unregisterDragZone(el: HTMLElement): void {
  zones.delete(el);
}

/**
 * 按 CSS 视口坐标命中热区，返回落点父链上的全部热区（由内到外）。
 * 先按 z 序取落点最上层的元素，再沿父链收集已注册的热区：
 * teleport 到 body 的弹窗会自然挡住底下页面的热区，而不需要比较 rect。
 * 跳过 disabled 的、以及 rect 宽高为 0 的（被 v-if/display:none 卸掉的情况）。
 */
export function hitTestDragZones(cssX: number, cssY: number): DragFileZone[] {
  const chain: DragFileZone[] = [];
  const top = document.elementsFromPoint(cssX, cssY)[0] ?? null;
  for (let el: HTMLElement | null = top as HTMLElement | null; el; el = el.parentElement) {
    const props = zones.get(el);
    if (!props || props.disabled) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const zoneEl = el;
    chain.push({ el: zoneEl, options: props, rect: () => zoneEl.getBoundingClientRect() });
  }
  return chain;
}

/**
 * 沿热区链冒泡：第一个 plan() 非 null 的热区接下这次拖入；
 * 遇到 block 的热区不接则到此为止（不再问外层）。没有热区接下返回 null。
 */
export function resolveDragDrop(
  chain: readonly DragFileZone[],
  items: DragFileItem[],
): { zone: DragFileZone; plan: DragFilePlan } | null {
  for (const zone of chain) {
    const plan = zone.options.plan(items);
    if (plan) return { zone, plan };
    if (zone.options.block) return null;
  }
  return null;
}
