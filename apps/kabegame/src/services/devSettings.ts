//! dev 命令 `settings.get` / `settings.set`：开发工具读写应用设置。
//!
//! 键名、存在哪、写入走哪个命令都取自设置描述表，写入走设置页同一条路（`settingsStore.save`），这里不另存一份键名。
//! 读出来的形状就是能写回去的形状：`wallpaperTargets` 没有 setter，写入拆成按目标的命令，所以读出来的也只有能写的四个字段
//! （样式与过渡取当前壁纸模式的那一份）。URL query 里的键（预览图片、各页路径）是页面状态，不读也不写。

import type { SettingsWriteResult, SettingValues as Values } from "@kabegame/dev-mcp-bridge";
import { invoke } from "@/api/rpc";
import { useSettingsStore, type AppSettingKey } from "@/stores/settings";
import { buildSettingsDescriptors } from "@/stores/settingsDescriptors";

const TARGETS = "wallpaperTargets";
/** 命令返回后等 `setting-change` 落地的上限。 */
const LAND_TIMEOUT_MS = 3000;

/** 壁纸目标的可写字段 → 写它的命令。 */
const TARGET_WRITERS: Record<string, (value: unknown, target: string) => Promise<unknown>> = {
  style: (style, target) => invoke("set_wallpaper_style", { style, target }),
  transition: (transition, target) => invoke("set_wallpaper_rotation_transition", { transition, target }),
  rotationPath: (path, target) => invoke("set_wallpaper_rotation_path", { path: path ?? "", target }),
  currentImageId: (imageId, target) =>
    imageId === null
      ? invoke("clear_current_wallpaper_image_id", { target })
      : invoke("set_wallpaper_by_image_id", { imageId: String(imageId), target }),
};

const descriptors = buildSettingsDescriptors();
const isApp = (key: string) => descriptors[key as AppSettingKey]?.backend === "tauri";
const settingKeys = Object.keys(descriptors).filter(
  (key) => isApp(key) || descriptors[key as AppSettingKey]?.backend === "localStorage",
);

const isRecord = (value: unknown): value is Values =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** 后端的设置取后端的真值，本地偏好取 store 里的值；没有值的统一为 null。 */
async function readKeys(keys: readonly string[]): Promise<Values> {
  const appKeys = keys.filter(isApp);
  const wanted = appKeys.includes(TARGETS) ? [...appKeys, "wallpaperMode"] : appKeys;
  const snapshot = appKeys.length ? await invoke<Values>("get_settings", { keys: wanted }) : {};
  const local = useSettingsStore().values as Values;
  const out: Values = {};
  for (const key of keys) out[key] = JSON.parse(JSON.stringify((isApp(key) ? snapshot : local)[key] ?? null));
  if (isRecord(out[TARGETS])) {
    const mode = String(snapshot.wallpaperMode);
    out[TARGETS] = Object.fromEntries(
      Object.entries(out[TARGETS] as Record<string, Values>).map(([id, config]) => [
        id,
        {
          style: (config.style as Values)?.[mode] ?? null,
          transition: (config.transition as Values)?.[mode] ?? null,
          rotationPath: config.rotationPath ?? null,
          currentImageId: config.currentImageId ?? null,
        },
      ]),
    );
  }
  return out;
}

/** 读设置：键 → 值。`patterns` 按键名子串筛（不分大小写），不给就是全部。 */
export async function readSettings(patterns: readonly string[] = []): Promise<Values> {
  const needles = patterns.map((pattern) => pattern.toLowerCase());
  const keys = needles.length
    ? settingKeys.filter((key) => needles.some((needle) => key.toLowerCase().includes(needle)))
    : settingKeys;
  if (!keys.length) throw new Error(`没有键名包含 ${patterns.join(" / ")} 的设置`);
  return readKeys(keys);
}

/** 写之前把全部键查一遍，回所有不对的地方。 */
function problemsOf(values: Values): string[] {
  const problems: string[] = [];
  for (const [key, value] of Object.entries(values)) {
    if (!settingKeys.includes(key)) {
      problems.push(`没有这个设置：${key}`);
      continue;
    }
    // 后端的设置由命令的参数类型把关；本地偏好没人把关，写错类型会一直留在 localStorage 里
    const descriptor = descriptors[key as AppSettingKey];
    if (descriptor?.backend === "localStorage" && typeof value !== typeof descriptor.defaultValue) {
      problems.push(
        `${key} 要的是 ${typeof descriptor.defaultValue}，给的是 ${value === null ? "null" : typeof value}`,
      );
    }
    if (key !== TARGETS) continue;
    if (!isRecord(value) || !Object.values(value).every(isRecord)) {
      problems.push(`${TARGETS} 要写成 { <目标 id>: { ${Object.keys(TARGET_WRITERS).join(" / ")} } }`);
      continue;
    }
    for (const [id, fields] of Object.entries(value as Record<string, Values>)) {
      for (const field of Object.keys(fields)) {
        if (!TARGET_WRITERS[field]) problems.push(`${TARGETS}["${id}"] 没有能写的字段 ${field}`);
      }
    }
  }
  return problems;
}

async function writeTargets(targets: Record<string, Values>): Promise<void> {
  for (const [id, fields] of Object.entries(targets)) {
    for (const [field, value] of Object.entries(fields)) {
      // 每个字段写之前现读：换轮播路径会连当前壁纸一起换掉
      const now = (await readKeys([TARGETS]))[TARGETS] as Record<string, Values>;
      if (!same(now[id]?.[field] ?? null, value)) await TARGET_WRITERS[field](value, id);
    }
  }
}

/** 经 store 写一个键，等值落地。值没变的不能交给它：后端对有些键不发事件，这一项会一直停在「保存中」。 */
async function saveKey(key: string, value: unknown): Promise<void> {
  const store = useSettingsStore();
  // 这个命令收字符串，清除写成空串
  const sent = key === "wallpaperDefaultScreen" && value === null ? "" : value;
  if (!(await store.save(key as AppSettingKey, sent as never))) throw new Error("这一项正在加载或保存，没有写入");
  const deadline = Date.now() + LAND_TIMEOUT_MS;
  while (store.isSaving(key as AppSettingKey) && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  // 没等到事件：别把界面上这一项锁在「保存中」
  store.savingByKey[key as AppSettingKey] = false;
}

/** `value` 里和 `other` 不同的那部分，对象比到 `depth` 层；没有不同时为 undefined。 */
function changedPart(value: unknown, other: unknown, depth: number): unknown {
  if (same(value, other)) return undefined;
  if (depth === 0 || !isRecord(value) || !isRecord(other)) return value;
  const parts = Object.entries(value)
    .map(([key, child]) => [key, changedPart(child, other[key], depth - 1)] as const)
    .filter(([, part]) => part !== undefined);
  return parts.length ? Object.fromEntries(parts) : undefined;
}

/** 按给的顺序逐个写设置。键名或类型有一个不对就一个都不写；某个键被后端拒绝就停下抛错，前面写成的不回滚、写进错误里。 */
export async function writeSettings(values: Values): Promise<SettingsWriteResult> {
  if (!isRecord(values) || !Object.keys(values).length) throw new Error("没有给要写的设置");
  const problems = problemsOf(values);
  if (problems.length) throw new Error([...problems, "一个键都没写"].join("\n"));

  const changed: SettingsWriteResult["changed"] = {};
  const result = (): SettingsWriteResult => ({
    changed,
    restore: Object.fromEntries(
      Object.entries(changed)
        .filter(([, { from }]) => from !== undefined)
        .map(([key, { from }]) => [key, from])
        .reverse(),
    ),
  });
  const read = async (key: string) => (await readKeys([key]))[key];
  for (const [key, value] of Object.entries(values)) {
    const before = await read(key);
    let failure: string | null = null;
    try {
      if (key === TARGETS) await writeTargets(value as Record<string, Values>);
      else if (!same(before, value)) await saveKey(key, value);
    } catch (error) {
      failure = error instanceof Error ? error.message : typeof error === "string" ? error : JSON.stringify(error);
    }
    const after = await read(key);
    const depth = key === TARGETS ? 2 : 0;
    if (!same(before, after)) {
      changed[key] = { from: changedPart(before, after, depth), to: changedPart(after, before, depth) };
    }
    if (failure !== null) {
      const done = Object.keys(changed).length ? `\n已经写成的：${JSON.stringify(result())}` : "";
      throw new Error(`${key} 没写成：${failure}${done}`);
    }
  }
  return result();
}
