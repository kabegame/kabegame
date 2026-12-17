import { computed, ref, shallowRef } from "vue";
import { defineStore } from "pinia";
import { invoke, listen, type UnlistenFn } from "../api";

export interface SurfRecord {
  id: string;
  host: string;
  name: string;
  rootUrl: string;
  cookie: string;
  icon?: number[] | null;
  lastVisitAt: number;
  createdAt: number;
  /** 安卓畅游：该站点是否以桌面版网站打开。本期只在原生菜单里可见。 */
  desktopMode?: boolean;
}

/** `surf_get_session_status` 的返回值，与事件 `surf-session-changed` 的载荷同形。 */
export interface SurfSessionStatus {
  /** 正在畅游的全部站点 host（桌面一个窗口一个，安卓一个任务一个），排序后去重。 */
  activeHosts: string[];
}

function normalizeHost(host: string) {
  return host.trim().toLowerCase();
}

function normalizeSurfRecord(raw: unknown): SurfRecord | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  const id = String(r.id ?? "").trim();
  if (!id) return null;
  return {
    id,
    host: normalizeHost(String(r.host ?? "")),
    name: String(r.name ?? ""),
    rootUrl: String(r.rootUrl ?? r.root_url ?? ""),
    cookie: String(r.cookie ?? ""),
    icon: Array.isArray(r.icon) ? (r.icon as number[]) : null,
    lastVisitAt: Number(r.lastVisitAt ?? r.last_visit_at ?? 0) || 0,
    createdAt: Number(r.createdAt ?? r.created_at ?? 0) || 0,
  };
}

export const useSurfStore = defineStore("surf", () => {
  const recordsById = ref<Record<string, SurfRecord>>({});
  const idByHost = ref<Record<string, string>>({});
  const orderedIds = ref<string[]>([]);
  /** 正在畅游的全部站点 host（与路由、Tauri 命令对外键一致）；只整体替换，不就地增删。 */
  const activeHosts = shallowRef<ReadonlySet<string>>(new Set());
  const loading = ref(false);

  let inited = false;
  let initPromise: Promise<void> | null = null;
  let unlistenRecords: UnlistenFn | null = null;
  let unlistenSession: UnlistenFn | null = null;

  const records = computed(() =>
    orderedIds.value.map((id) => recordsById.value[id]).filter((record): record is SurfRecord => !!record),
  );
  const total = computed(() => orderedIds.value.length);

  function sortOrderedIds() {
    orderedIds.value = Object.values(recordsById.value)
      .sort((a, b) => b.lastVisitAt - a.lastVisitAt || a.host.localeCompare(b.host))
      .map((record) => record.id);
  }

  function upsertRecord(record: SurfRecord) {
    const old = recordsById.value[record.id];
    if (old?.host && old.host !== record.host) {
      const oldHost = normalizeHost(old.host);
      delete idByHost.value[oldHost];
    }
    recordsById.value[record.id] = record;
    if (record.host) {
      idByHost.value[normalizeHost(record.host)] = record.id;
    }
    sortOrderedIds();
  }

  function upsertRecordRaw(recordRaw: unknown) {
    const record = normalizeSurfRecord(recordRaw);
    if (record) upsertRecord(record);
    return record;
  }

  function removeRecord(id: string) {
    const record = recordsById.value[id];
    if (record?.host) delete idByHost.value[normalizeHost(record.host)];
    delete recordsById.value[id];
    orderedIds.value = orderedIds.value.filter((item) => item !== id);
  }

  function recordById(id: string): SurfRecord | undefined {
    return recordsById.value[String(id ?? "").trim()];
  }

  function recordByHost(host: string): SurfRecord | undefined {
    const id = idByHost.value[normalizeHost(host)];
    return id ? recordsById.value[id] : undefined;
  }

  function hostById(id: string): string | undefined {
    return recordById(id)?.host;
  }

  /** 该站点当前是否开着畅游会话。 */
  function isSessionActive(host: string): boolean {
    return activeHosts.value.has(normalizeHost(host));
  }

  function applySessionStatus(status: Partial<SurfSessionStatus> | null | undefined) {
    const hosts = Array.isArray(status?.activeHosts) ? status.activeHosts : [];
    activeHosts.value = new Set(hosts.map(normalizeHost).filter(Boolean));
  }

  async function fetchRecordByHost(host: string): Promise<SurfRecord | null> {
    const normalizedHost = normalizeHost(host);
    if (!normalizedHost) return null;
    const record = await invoke<SurfRecord | null>("surf_get_record", { host: normalizedHost });
    return upsertRecordRaw(record);
  }

  async function ensureRecordsByIds(ids: string[]): Promise<SurfRecord[]> {
    const missingIds = Array.from(
      new Set(ids.map((id) => String(id ?? "").trim()).filter((id) => id && !recordsById.value[id])),
    );
    if (missingIds.length === 0) {
      return ids.map((id) => recordById(id)).filter((record): record is SurfRecord => !!record);
    }
    const fetched = await invoke<SurfRecord[]>("surf_get_records_by_ids", { ids: missingIds });
    for (const raw of fetched) upsertRecordRaw(raw);
    return ids.map((id) => recordById(id)).filter((record): record is SurfRecord => !!record);
  }

  async function ensureRecordByHost(host: string): Promise<SurfRecord | null> {
    const cached = recordByHost(host);
    if (cached) return cached;
    return fetchRecordByHost(host);
  }

  async function applySurfRecordChanged(id: string, diff: Record<string, unknown>) {
    let rec = recordsById.value[id];
    if (!rec) {
      await ensureRecordsByIds([id]);
      rec = recordsById.value[id];
      if (!rec) return;
    }
    const n = (k: string) => {
      const v = diff[k];
      return v != null && Number.isFinite(Number(v)) ? Number(v) : undefined;
    };
    const patch: Partial<SurfRecord> = {};
    const nv = n("lastVisitAt");
    if (nv !== undefined) patch.lastVisitAt = nv;
    if (typeof diff.name === "string") patch.name = diff.name;
    if (typeof diff.rootUrl === "string") patch.rootUrl = diff.rootUrl;
    if (typeof diff.cookie === "string") patch.cookie = diff.cookie;
    if (diff.iconChanged === true) {
      const fresh = await fetchRecordByHost(rec.host);
      if (fresh) return;
    }
    upsertRecord({ ...rec, ...patch });
  }

  async function initListeners() {
    if (unlistenRecords || unlistenSession) return;
    unlistenRecords = await listen<Record<string, unknown>>("surf-records-change", async (event) => {
      const p = (event.payload ?? {}) as Record<string, unknown>;
      const type = String(p.type ?? "");
      if (type === "SurfRecordAdded") {
        upsertRecordRaw(p.record);
      } else if (type === "SurfRecordDeleted") {
        removeRecord(String(p.surfRecordId ?? "").trim());
      } else if (type === "SurfRecordChanged") {
        const id = String(p.surfRecordId ?? "").trim();
        const diff = p.diff;
        if (id && diff && typeof diff === "object" && !Array.isArray(diff)) {
          await applySurfRecordChanged(id, diff as Record<string, unknown>);
        }
      }
    });

    unlistenSession = await listen<SurfSessionStatus>("surf-session-changed", (event) => {
      applySessionStatus(event.payload);
    });
  }

  async function checkSession() {
    applySessionStatus(await invoke<SurfSessionStatus>("surf_get_session_status"));
  }

  async function init(): Promise<void> {
    if (inited) return initPromise ?? Promise.resolve();
    if (initPromise) return initPromise;
    loading.value = true;
    initPromise = (async () => {
      await initListeners();
      const [allRecords] = await Promise.all([invoke<SurfRecord[]>("surf_get_all_records"), checkSession()]);
      recordsById.value = {};
      idByHost.value = {};
      for (const raw of allRecords) upsertRecordRaw(raw);
      sortOrderedIds();
      inited = true;
    })().finally(() => {
      loading.value = false;
      initPromise = null;
    });
    return initPromise;
  }

  /** 按地址打开：站点已经开着就切过去并导航到这个地址。 */
  async function startSession(url: string) {
    await init();
    // 会话状态不在这里改：后端在命令返回前已广播 `surf-session-changed`。
    const record = await invoke<SurfRecord>("surf_start_session", { url });
    upsertRecordRaw(record);
    return record;
  }

  /** 按记录打开：站点已经开着就只切过去，不动正在看的页面；没开着从记录的 rootUrl 开始。 */
  async function openRecord(host: string) {
    await init();
    const record = await invoke<SurfRecord>("surf_open_record", { host: normalizeHost(host) });
    upsertRecordRaw(record);
    return record;
  }

  async function closeSession(host?: string) {
    await invoke("surf_close_session", { host: host ? normalizeHost(host) : null });
  }

  async function getRecord(host: string) {
    await init();
    return ensureRecordByHost(host);
  }

  /** Android：把站点固定到桌面。请求发出后系统 Toast 已提示，失败时抛错。 */
  async function pinShortcut(host: string) {
    await invoke("surf_pin_shortcut", { host: normalizeHost(host) });
  }

  async function deleteRecord(host: string) {
    await init();
    await invoke("surf_delete_record", { host: normalizeHost(host) });
  }

  async function updateName(host: string, name: string) {
    await init();
    await invoke("surf_update_name", { host: normalizeHost(host), name });
    const cached = recordByHost(host);
    if (cached) upsertRecord({ ...cached, name });
  }

  async function updateRootUrl(host: string, rootUrl: string) {
    await init();
    await invoke("surf_update_root_url", { host: normalizeHost(host), rootUrl });
    const cached = recordByHost(host);
    if (cached) upsertRecord({ ...cached, rootUrl });
  }

  return {
    records,
    recordsById,
    idByHost,
    orderedIds,
    total,
    activeHosts,
    loading,
    init,
    checkSession,
    recordById,
    recordByHost,
    hostById,
    isSessionActive,
    ensureRecordsByIds,
    ensureRecordByHost,
    getRecord,
    startSession,
    openRecord,
    closeSession,
    pinShortcut,
    deleteRecord,
    updateName,
    updateRootUrl,
  };
});
