//! 安卓畅游：内容页是 `SurfActivity` 的 Tauri 主 webview，顶部导航栏是 Kotlin 原生控件。
//!
//! 与 Phase 1 的主次对调后，桌面那套「按 webview label 认会话」的命令（`surf_collect_*`、
//! `surf_download_image`、`surf_import_media`、`crawl_fs_*` / `crawl_ffmpeg_*`）在安卓上原样可用。
//! Kotlin 只负责三件事：原生工具栏直接操作 `RustWebView`、把 IPC 限制在主框架、拦截页面自发下载。
//!
//! 会话模型同桌面：每个站点最多一个会话，不同站点可以同时开。每个会话是一个单独的 Android 任务
//! （最近任务里一张卡片）；同一站点再次打开时把已有任务带到前台，不新建。
//!
//! 窗口绑到哪个 Activity 分两种（[`SessionTarget`]）：在应用里打开时由这里拉起新的 `SurfActivity`；
//! 快捷方式与从最近任务恢复时 `SurfActivity` 已经在了，经 `android_window_host` 来请求窗口
//! （[`request_entry`]），不需要主界面，进程里可以只有畅游。
use super::surf_common::{
    normalize_surf_host, parse_external_url, resolve_root_url, surf_initialization_scripts,
    surf_toast_for_host, SurfSessionStatus,
};
use kabegame_core::crawler::favicon::fetch_favicon;
use kabegame_core::media::image_type;
use kabegame_core::storage::{Storage, SurfRecord};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};
use url::Url;

#[derive(Debug, Clone)]
struct AndroidSurfSession {
    host: String,
    record_id: String,
    label: String,
    /// 主框架 IPC 是否可用。设备不支持 `WEB_MESSAGE_LISTENER` 时关闭，只能浏览、不能一键下载。
    ipc_available: bool,
    /// 该站点是否以桌面版网站打开（`surf_records.desktop_mode`）。
    desktop_mode: bool,
}

/// 进行中的会话，按 host 索引（每个站点最多一个）。BTreeMap 让 `active_hosts` 天然有序。
///
/// label 带进程内序号（`surf-<host>:<n>`）：同站点关掉又重开后，旧 Activity 的迟到事件按 label
/// 对不上表里的会话，一律丢弃。
static SESSIONS: Mutex<BTreeMap<String, AndroidSurfSession>> = Mutex::new(BTreeMap::new());
/// 正在建会话的 host：同一站点连点两次时，第二次不再建第二个任务（见 [`OpeningGuard`]）。
static OPENING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
/// 正在处理的入口页（Activity 的 wry id）→ 它是否已经被关掉。
///
/// 页关掉后进程里可能一个 Activity 都不剩，这时再调 Kotlin 插件会 panic（wry 的 `dispatch` 要借一个活着的
/// Activity）；记下来就不用再去结束它，也能把「用户自己关掉了」和真的失败分开。
static ENTRIES: Mutex<BTreeMap<i32, bool>> = Mutex::new(BTreeMap::new());

pub struct SurfAndroid<R: Runtime>(PluginHandle<R>);

/// 原生工具栏文案。Rust 侧统一用 `t!()` 取，i18n 只维护一处。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SurfToolbarTexts {
    back: String,
    forward: String,
    reload: String,
    address: String,
    collect: String,
    cancel: String,
    open_app: String,
    open_in_browser: String,
    close: String,
    close_popup: String,
    more: String,
    desktop_site: String,
    add_to_home: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AttachArgs {
    label: String,
    host: String,
    url: String,
    events: Channel<serde_json::Value>,
    texts: SurfToolbarTexts,
    /// 派生不出桌面 UA（系统默认 UA 尚未登记）时为 `None`，Kotlin 隐藏「桌面版网站」菜单项。
    desktop_user_agent: Option<String>,
    /// 记录当前是否以桌面版打开；Kotlin 据此在配置变化重建后纠正 webview 的 UA。
    desktop_mode: bool,
    /// 任务卡片标题：站点名称，没有名称时是 host。
    title: String,
    /// 任务卡片图标：favicon 的 base64（同快捷方式那份）；还没抓到时为 `None`。
    icon: Option<String>,
    /// 窗口绑在已有的入口页上时是它的 wry id：页在绑上之前关掉时，Kotlin 据此立即拒绝，不用等到超时。
    activity_id: Option<i32>,
}

/// 站点改名或 favicon 抓到后刷新任务卡片。
#[derive(Serialize)]
struct TaskArgs {
    label: String,
    title: String,
    icon: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachResponse {
    ipc_available: bool,
}

#[derive(Serialize)]
struct LabelArgs {
    label: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CollectRunningArgs {
    label: String,
    running: bool,
}

#[derive(Serialize)]
struct CookieArgs {
    url: String,
}

#[derive(Deserialize)]
struct CookieResponse {
    cookie: String,
}

/// 结束一个没得到窗口的入口页。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryArgs {
    activity_id: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShortcutArgs {
    host: String,
    label: String,
    /// favicon 的 base64；没有时 Kotlin 画首字母图标。
    icon: Option<String>,
    hint: String,
    already_pinned_hint: String,
}

#[derive(Serialize)]
struct ShortcutDisableArgs {
    host: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PinShortcutResponse {
    supported: bool,
    requested: bool,
}

#[derive(serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum SurfContentEvent {
    // Kotlin 仍会附 `url`（地址同步用的旧协议字段）；serde 默认忽略未知字段。
    PageFinished {
        cookie: String,
    },
    Closed {
        cookie: String,
    },
    /// 原生工具栏的一键下载按钮。
    CollectToggle,
    /// `setDownloadListener` 拦到的页面自发下载。
    PageDownload {
        url: String,
        suggested_name: Option<String>,
        mime_type: Option<String>,
    },
    /// 「更多」菜单里的「桌面版网站」开关（Kotlin 立即生效并刷新后才上报）。
    DesktopModeChanged {
        desktop: bool,
    },
    /// 「更多」菜单里的「添加到桌面」。
    PinShortcut,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefaultUserAgentResponse {
    user_agent: String,
}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kabegame-surf")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.kabegame", "SurfPlugin")?;
            // 内容页移动模式保持系统 WebView 默认 UA；登记给 `Kabegame.cefUserAgent()`，
            // 让插件请求与 Cookie（如 cf_clearance）的签发 UA 一致。畅游下载补 User-Agent、
            // 以及桌面模式派生 `android_desktop_user_agent()` 都以它为基准。
            let ua_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                match ua_handle
                    .run_mobile_plugin_async::<DefaultUserAgentResponse>("getDefaultUserAgent", ())
                    .await
                {
                    Ok(res) => {
                        kabegame_core::plugin::v8::set_android_webview_user_agent(&res.user_agent)
                    }
                    Err(e) => tracing::warn!("读取 WebView 默认 UA 失败: {e}"),
                }
            });
            app.manage(SurfAndroid(handle));
            Ok(())
        })
        .build()
}

fn sessions() -> Result<MutexGuard<'static, BTreeMap<String, AndroidSurfSession>>, String> {
    SESSIONS.lock().map_err(|e| format!("读取畅游会话失败: {e}"))
}

/// 该站点进行中的会话。
fn session_by_host(host: &str) -> Option<AndroidSurfSession> {
    let host = normalize_surf_host(host);
    sessions().ok()?.get(&host).cloned()
}

/// 该站点会话的 label（供页内 toast 与运行态回推定位内容 webview）。
pub(crate) fn session_label_for_host(host: &str) -> Option<String> {
    session_by_host(host).map(|session| session.label)
}

/// 事件是否来自仍然有效的会话（label 还在表里）；已关闭会话的迟到事件一律丢弃。
fn is_live_session(label: &str) -> bool {
    sessions()
        .ok()
        .is_some_and(|sessions| sessions.values().any(|session| session.label == label))
}

/// 只删 label 相同的那一条，返回删掉的会话。同站重开后，旧 Activity 的迟到事件删不到新会话。
fn remove_session(label: &str) -> Option<AndroidSurfSession> {
    let mut sessions = sessions().ok()?;
    let host = sessions
        .iter()
        .find(|(_, session)| session.label == label)
        .map(|(host, _)| host.clone())?;
    sessions.remove(&host)
}

/// 会话结束后的清理，与桌面 Destroyed 分支同口径：会话 VFS（按 host）与一键下载槽位（按 label）。
fn discard_session(session: &AndroidSurfSession) {
    super::surf_session::drop_session(&session.host);
    super::surf_collect::drop_slot(&session.label);
}

/// 进行中的全部站点 host，已排序。
fn active_hosts() -> Vec<String> {
    sessions()
        .map(|sessions| sessions.keys().cloned().collect())
        .unwrap_or_default()
}

/// 会话变化统一从这里广播；载荷与 `surf_get_session_status` 同形，与桌面同名事件一致。
fn emit_sessions_changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(
        "surf-session-changed",
        serde_json::json!({ "activeHosts": active_hosts() }),
    );
}

/// 该 label 的会话是否以桌面版网站打开该站点。
///
/// 供畅游下载补头使用；爬虫会话等非畅游 label 一律返回 false（保持系统默认 UA）。
pub(crate) fn is_desktop_session(label: &str) -> bool {
    sessions()
        .ok()
        .and_then(|sessions| {
            sessions
                .values()
                .find(|session| session.label == label)
                .map(|session| session.desktop_mode)
        })
        .unwrap_or(false)
}

/// 某个站点「正在建会话」的占位，离开作用域时释放。
///
/// 建会话要等 Activity 起来（attach 最多 10 s），期间表里还没有这个站点；同一站点连点两次时，
/// 没有这个占位就会建出两个任务。
struct OpeningGuard(String);

impl OpeningGuard {
    /// 占到返回 `Some`；该站点已有一次打开在进行时返回 `None`。
    fn acquire(host: &str) -> Result<Option<Self>, String> {
        let mut opening = OPENING
            .lock()
            .map_err(|e| format!("读取畅游会话失败: {e}"))?;
        Ok(opening
            .insert(host.to_string())
            .then(|| Self(host.to_string())))
    }
}

impl Drop for OpeningGuard {
    fn drop(&mut self) {
        if let Ok(mut opening) = OPENING.lock() {
            opening.remove(&self.0);
        }
    }
}

fn next_label(host: &str) -> String {
    let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    let base = super::surf_common::surf_label(host);
    format!("{base}:{id}")
}

fn toolbar_texts() -> SurfToolbarTexts {
    use kabegame_i18n::t;
    SurfToolbarTexts {
        back: t!("surf.toolbar.back"),
        forward: t!("surf.toolbar.forward"),
        reload: t!("surf.toolbar.reload"),
        address: t!("surf.toolbar.address"),
        collect: t!("surf.toolbar.collect"),
        cancel: t!("surf.toolbar.cancel"),
        open_app: t!("surf.toolbar.openApp"),
        open_in_browser: t!("surf.toolbar.openInBrowser"),
        close: t!("surf.toolbar.close"),
        close_popup: t!("surf.toolbar.closePopup"),
        more: t!("surf.toolbar.more"),
        desktop_site: t!("surf.toolbar.desktopSite"),
        add_to_home: t!("surf.toolbar.addToHome"),
    }
}

fn on_content_event<R: Runtime>(
    app: &AppHandle<R>,
    session: &AndroidSurfSession,
    event: SurfContentEvent,
) {
    match event {
        SurfContentEvent::PageFinished { cookie, .. } => {
            // 已关闭会话的迟到事件不得覆盖新会话的 Cookie。
            if !is_live_session(&session.label) {
                return;
            }
            let _ =
                Storage::global().update_surf_record_cookie_if_changed(&session.record_id, &cookie);
        }
        SurfContentEvent::Closed { cookie } => {
            // 页内关闭、Rust 关闭、用户在最近任务里划掉卡片都走这里。只认表里仍在的 label：
            // 同站重开后旧 Activity 的迟到 closed 删不到新会话，也不落库。
            let Some(removed) = remove_session(&session.label) else {
                return;
            };
            let _ =
                Storage::global().update_surf_record_cookie_if_changed(&removed.record_id, &cookie);
            discard_session(&removed);
            emit_sessions_changed(app);
        }
        SurfContentEvent::CollectToggle => {
            // `ipc_available` 在 attach 返回后才写进表，取表里那一份。
            let Some(current) = session_by_host(&session.host)
                .filter(|current| current.label == session.label)
            else {
                return;
            };
            if !current.ipc_available {
                surf_toast_for_host(
                    app,
                    &session.host,
                    &kabegame_i18n::translate("surf.collect.ipcUnavailable"),
                    "failed",
                );
                return;
            }
            if let Err(error) = super::surf_collect::toggle(app, &session.label) {
                surf_toast_for_host(app, &session.host, &error, "failed");
            }
        }
        SurfContentEvent::DesktopModeChanged { desktop } => {
            // Kotlin 是显示状态权威，记录是持久化权威：核对会话仍有效后同时更新两者。
            {
                let Ok(mut sessions) = sessions() else {
                    return;
                };
                let Some(active) = sessions
                    .values_mut()
                    .find(|active| active.label == session.label)
                else {
                    return;
                };
                active.desktop_mode = desktop;
            }
            let _ = Storage::global().set_surf_record_desktop_mode(&session.record_id, desktop);
        }
        SurfContentEvent::PinShortcut => {
            let (app, host) = (app.clone(), session.host.clone());
            tauri::async_runtime::spawn(async move {
                // 成功时 Kotlin 已弹系统 Toast；失败提示放进内容页。
                if let Err(error) = pin_shortcut(&app, &host).await {
                    surf_toast_for_host(&app, &host, &error, "failed");
                }
            });
        }
        SurfContentEvent::PageDownload {
            url,
            suggested_name,
            mime_type,
        } => {
            let (app, session) = (app.clone(), session.clone());
            tauri::async_runtime::spawn(async move {
                on_page_download(
                    &app,
                    &session,
                    &url,
                    suggested_name.as_deref(),
                    mime_type.as_deref(),
                )
                .await;
            });
        }
    }
}

/// 页面自发下载（`Content-Disposition: attachment` 或 WebView 渲染不了的 MIME）。
///
/// - http(s)：先拒绝安卓安装包（apk / apks / xapk / aab）与明确的压缩包，都不是再按文件名 / MIME
///   判定是否支持的媒体；是则与脚本下载共用 `enqueue_surf_download`（同样补 Cookie / UA / Referer），
///   直接入图库。
/// - `data:` / `blob:`：字节只在页面里，转回 `media_download.js` 的 `__kb_media_download__`。
async fn on_page_download<R: Runtime>(
    app: &AppHandle<R>,
    session: &AndroidSurfSession,
    url: &str,
    name: Option<&str>,
    mime_type: Option<&str>,
) {
    let Some(webview) = app.get_webview(&session.label) else {
        return;
    };
    let toast = |key: &str| {
        surf_toast_for_host(app, &session.host, &kabegame_i18n::translate(key), "failed");
    };
    let Ok(parsed) = Url::parse(url) else {
        return;
    };
    match parsed.scheme() {
        "data" | "blob" => {
            // 与 surf_bootstrap.js 的 triggerDownload 同口径：这类 URL 在页面外取不到字节。
            let url_json = serde_json::to_string(url).unwrap_or_default();
            let options = serde_json::to_string(&serde_json::json!({ "name": name }))
                .unwrap_or_else(|_| "{}".to_string());
            let _ = webview
                .eval(format!("window.__kb_media_download__?.({url_json}, {options});").as_str());
        }
        "http" | "https" => {
            // 安装包既不是媒体也不在压缩包名单：提前拒绝，否则会入队、下载完才报「格式不受支持」。
            if super::surf_common::is_app_package_download(name, mime_type) {
                toast("surf.download.appPackage");
                return;
            }
            let by_name = name.is_some_and(|name| image_type::is_media_by_path(Path::new(name)));
            let by_mime = mime_type.is_some_and(image_type::is_supported_media_mime);
            // 只提前拒绝明确的压缩包：解压属于各爬虫插件自己的事（Kabegame.archive），畅游只收媒体。
            // 认不出类型的（octet-stream + 无扩展名很常见）照样入队，由后处理按字节判定。
            if !(by_name || by_mime) && super::surf_common::is_archive_download(name, mime_type) {
                toast("surf.download.unsupportedType");
                return;
            }
            let request = super::surf_receive::SurfDownloadRequest {
                url: parsed,
                name: name.map(ToOwned::to_owned),
                headers: HashMap::new(),
                metadata: None,
                metadata_id: None,
                collect_run_id: None,
                source_url: webview.url().ok().map(|url| url.to_string()),
            };
            if let Err(error) = super::surf_receive::enqueue_surf_download(&webview, request).await
            {
                surf_toast_for_host(app, &session.host, &error, "failed");
            }
        }
        _ => toast("surf.download.unsupportedScheme"),
    }
}

/// 结束某个会话的 Activity（连同任务卡片）；Kotlin 的 `onDestroy` 照常发 `closed`。
async fn close_label<R: Runtime>(app: &AppHandle<R>, label: String) -> Result<(), String> {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    plugin
        .run_mobile_plugin_async::<()>("close", LabelArgs { label })
        .await
        .map_err(|e| format!("关闭畅游页面失败: {e}"))
}

/// 把某个会话的任务带到前台。Activity 已经没了（closed 还在路上）时返回错误。
async fn focus_label<R: Runtime>(app: &AppHandle<R>, label: String) -> Result<(), String> {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    plugin
        .run_mobile_plugin_async::<()>("focus", LabelArgs { label })
        .await
        .map_err(|e| format!("切换到畅游页面失败: {e}"))
}

/// 下载补头用的 `Cookie` 头值；该 URL 没有 Cookie 时返回 `None`。
///
/// 经 SurfPlugin 读 CookieManager，而不是 wry 的 `cookies_for_url`：后者生成的 Kotlin 把
/// `getCookie` 当作非空，没有 Cookie 的 URL（媒体 CDN 很常见）会让主线程 NPE 崩溃。
pub(crate) async fn cookie_header_for_url<R: Runtime>(
    app: &AppHandle<R>,
    url: &url::Url,
) -> Option<String> {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    let args = CookieArgs {
        url: url.to_string(),
    };
    match plugin
        .run_mobile_plugin_async::<CookieResponse>("getCookie", args)
        .await
    {
        Ok(res) => (!res.cookie.trim().is_empty()).then_some(res.cookie),
        Err(e) => {
            tracing::warn!("读取 Cookie 失败: {e}");
            None
        }
    }
}

/// 回推一键下载运行态到原生工具栏。
pub(crate) fn set_collect_running<R: Runtime>(app: &AppHandle<R>, label: &str, running: bool) {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    let args = CollectRunningArgs {
        label: label.to_string(),
        running,
    };
    tauri::async_runtime::spawn(async move {
        let _ = plugin
            .run_mobile_plugin_async::<()>("setCollectRunning", args)
            .await;
    });
}

/// 按地址打开：同站点已有会话就把它的任务带到前台并导航到这个地址，否则新建会话（新任务）。
#[tauri::command]
pub async fn surf_start_session<R: Runtime>(
    app: AppHandle<R>,
    url: String,
) -> Result<serde_json::Value, String> {
    let (record, start_url) = record_for_url(&url)?;
    open_session(&app, &record, start_url, true, SessionTarget::NewActivity).await?;
    serde_json::to_value(record).map_err(|e| e.to_string())
}

/// 按地址打开时的站点记录（没有就建一条）与起始地址。
fn record_for_url(url: &str) -> Result<(SurfRecord, Url), String> {
    let parsed = parse_external_url(url.trim())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL 缺少 host".to_string())?
        .to_lowercase();
    let record = Storage::global().get_or_create_surf_record(&host, &resolve_root_url(&parsed))?;
    Ok((touch_record(record)?, parsed))
}

/// 记一次访问，返回更新后的记录。
fn touch_record(record: SurfRecord) -> Result<SurfRecord, String> {
    let storage = Storage::global();
    storage.update_surf_record_visit(&record.id)?;
    Ok(storage.get_surf_record(&record.id)?.unwrap_or(record))
}

/// 会话窗口绑到哪个 Activity。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionTarget {
    /// 在应用里打开：拉起一个新的 `SurfActivity`。
    NewActivity,
    /// 快捷方式与恢复：`SurfActivity` 已经在了（它的 wry id）。
    Activity(i32),
}

/// 打开会话的主体。不关别的站点的会话。
///
/// 返回 true 表示新建了会话；false 表示没有新建：同站点已经开着（带到前台，`navigate` 时再导航到 `start_url`），
/// 或正在打开。`target` 是已有的 Activity 时，没有新建或失败都由调用方结束那一页。
async fn open_session<R: Runtime>(
    app: &AppHandle<R>,
    record: &SurfRecord,
    start_url: Url,
    navigate: bool,
    target: SessionTarget,
) -> Result<bool, String> {
    let host = normalize_surf_host(&record.host);

    // 先占住这个站点再查表：同一站点连点两次时，第二次直接返回，不建第二个任务。
    let Some(_opening) = OpeningGuard::acquire(&host)? else {
        tracing::info!("畅游站点 {host} 正在打开，忽略重复请求");
        return Ok(false);
    };

    // 同站点只保留一个会话：已有就把它的任务带到前台，按地址打开时再导航过去（同桌面复用窗口）。
    if let Some(existing) = session_by_host(&host) {
        match focus_label(app, existing.label.clone()).await {
            Ok(()) => {
                if navigate {
                    match app.get_webview(&existing.label) {
                        Some(webview) => {
                            if let Err(error) = webview.navigate(start_url) {
                                tracing::warn!("复用畅游会话导航失败: {error}");
                            }
                        }
                        None => tracing::warn!("复用畅游会话时找不到内容页 {}", existing.label),
                    }
                }
                emit_sessions_changed(app);
                return Ok(false);
            }
            // 通常是 Activity 已经没了（closed 还在路上；或系统只回收了那一页、进程还在，这时不会有 closed，
            // 来恢复的正是同一张卡片）：删掉旧条目，按新会话建。
            // 旧 Activity 迟到的 closed 按 label 对不上，不会再删新会话。
            Err(error) => {
                tracing::warn!("畅游会话带到前台失败，新建会话: {error}");
                if let Some(stale) = remove_session(&existing.label) {
                    discard_session(&stale);
                }
                // Activity 万一还在（只是找不到它的任务）：尽力关掉，同一站点不留两张卡片。
                // 已经没了时这里报「畅游页面未打开」，忽略。
                let _ = close_label(app, existing.label).await;
            }
        }
    }

    // 每次会话使用新 label：旧 Activity 的迟到 closed 事件不会误清同站点的新会话，
    // 也不依赖 Tauri 在 Activity 销毁后立即从窗口表移除旧 label。
    // Activity 由 manifest 的 documentLaunchMode="always" 放进自己的任务（最近任务里单独一张卡片）。
    let label = next_label(&host);

    // 内容页直接作为 Tauri 主 webview：注入脚本、on_page_load、按 label 认会话的命令与桌面一致。
    let desktop_user_agent = kabegame_core::plugin::v8::android_desktop_user_agent();
    // builder 放进块作用域：泛型 runtime 下它不是 Send，不能活过后面的 await（入口页在 spawn 里调用本函数）。
    let window = {
        let mut builder =
            WebviewWindowBuilder::new(app, &label, WebviewUrl::External(start_url.clone()))
                // 超过阈值（JSON 8 KiB / raw 1 KiB）的 invoke 响应与 Channel 消息要靠 fetch
                // `<scheme>://ipc.localhost` 取。安卓默认 http，在 https 页面里属于混合内容，改用 https。
                .use_https_scheme(true);
        builder = match target {
            SessionTarget::NewActivity => {
                let builder = builder.activity_name("SurfActivity");
                // 主界面在就从它那里拉起，不在时由 tao 挑一个活着的 Activity。
                // 名字要从主窗口读：tao 用 getLocalClassName() 登记，类名不以 applicationId 开头时（dev 包
                // applicationId = app.kabegame.dev，类为 app.kabegame.MainActivity）登记的是全限定名，
                // 写死 "MainActivity" 会匹配不到而报 failed to create window。
                match app
                    .get_webview_window("main")
                    .and_then(|main| main.activity_name().ok())
                {
                    Some(creator) => builder.created_by_activity_name(creator),
                    None => builder,
                }
            }
            SessionTarget::Activity(activity_id) => builder.activity_id(activity_id),
        };
        for script in surf_initialization_scripts() {
            builder = builder.initialization_script(script);
        }
        // 桌面模式：首个请求就带桌面 UA。强制跳应用商店 / 下发 apk 往往发生在首个请求，
        // 等 Kotlin 收到 attach 再换 UA 已经晚了一步。
        if record.desktop_mode {
            if let Some(user_agent) = desktop_user_agent.as_deref() {
                builder = builder.user_agent(user_agent);
            }
        }
        let builder = builder
            .on_navigation(|url| matches!(url.scheme(), "http" | "https"))
            .on_page_load({
                let app = app.clone();
                let label = label.clone();
                move |_webview, payload| {
                    if payload.event() == PageLoadEvent::Started {
                        // 整页导航会销毁内容脚本：结束其一键下载 run，工具栏停止转圈。
                        super::surf_collect::on_content_page_started(&app, &label);
                    }
                }
            });
        builder
            .build()
            .map_err(|e| format!("创建畅游窗口失败: {e}"))?
    };

    let session = AndroidSurfSession {
        host: host.clone(),
        record_id: record.id.clone(),
        label: label.clone(),
        ipc_available: false,
        desktop_mode: record.desktop_mode,
    };
    sessions()?.insert(host.clone(), session.clone());

    let events = Channel::new({
        let app = app.clone();
        let session = session.clone();
        move |body| {
            if let InvokeResponseBody::Json(json) = body {
                if let Ok(event) = serde_json::from_str::<SurfContentEvent>(&json) {
                    on_content_event(&app, &session, event);
                }
            }
            Ok(())
        }
    });
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    // attach 要等 Activity 的 setContentView 完成（IPC 替换在那里做）才会 resolve，
    // 期间 RustWebView 已经在加载首个文档；超时则视为 Activity 没起来，销毁窗口。
    let attached = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        plugin.run_mobile_plugin_async::<AttachResponse>(
            "attach",
            AttachArgs {
                label: label.clone(),
                host: host.clone(),
                url: start_url.to_string(),
                events,
                texts: toolbar_texts(),
                desktop_user_agent,
                desktop_mode: record.desktop_mode,
                title: site_title(record),
                icon: site_icon_base64(record),
                activity_id: match target {
                    SessionTarget::NewActivity => None,
                    SessionTarget::Activity(activity_id) => Some(activity_id),
                },
            },
        ),
    )
    .await;
    let timed_out = attached.is_err();
    let failure = match attached {
        Ok(Ok(response)) => {
            if let Ok(mut sessions) = sessions() {
                if let Some(active) = sessions
                    .get_mut(&host)
                    .filter(|active| active.label == label)
                {
                    active.ipc_available = response.ipc_available;
                }
            }
            None
        }
        Ok(Err(error)) => Some(format!("绑定畅游内容页失败: {error}")),
        Err(_) => Some("绑定畅游内容页超时".to_string()),
    };
    if let Some(error) = failure {
        let _ = window.destroy();
        if let Some(removed) = remove_session(&label) {
            discard_session(&removed);
        }
        emit_sessions_changed(app);
        if timed_out {
            // Kotlin 可能恰好在超时那一刻绑上了：尽力关掉，不留一张没有会话的卡片。没绑上时这里报错，忽略。
            let _ = close_label(app, label).await;
        }
        return Err(error);
    }

    emit_sessions_changed(app);

    let record_id_for_icon = record.id.clone();
    let host_for_icon = host.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(icon) = fetch_favicon(&host_for_icon).await {
            let _ = Storage::global().update_surf_record_icon(&record_id_for_icon, &icon);
            // 固定时 favicon 可能还没抓到（用的是首字母图标）、任务卡片建时也可能还没有：
            // 抓到后刷新已固定的快捷方式与这个站点的任务卡片。
            refresh_site_appearance(&app, &host_for_icon).await;
        }
    });

    Ok(true)
}

/// 畅游页自己来要窗口（快捷方式经跳板拉起，或从最近任务恢复），由 `android_window_host` 调用。
///
/// 先登记再 spawn：随后到达的 [`entry_gone`] 一定找得到它。各个请求互不等待。
pub(crate) fn request_entry<R: Runtime>(
    app: &AppHandle<R>,
    activity_id: i32,
    host: String,
    url: Option<String>,
    navigate: bool,
) {
    if let Ok(mut entries) = ENTRIES.lock() {
        entries.insert(activity_id, false);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let opened = open_entry(&app, activity_id, &host, url.as_deref(), navigate).await;
        let gone = ENTRIES
            .lock()
            .ok()
            .and_then(|mut entries| entries.remove(&activity_id))
            .unwrap_or(false);
        match opened {
            // 窗口已经绑在这一页上，它不再是等窗口的入口页（Kotlin 在 attach 时把它移出了等待表）。
            Ok(true) => return,
            Ok(false) => {}
            Err(error) if gone => {
                tracing::debug!("畅游入口 {host} 在打开之前就被关掉了: {error}")
            }
            Err(error) => tracing::warn!("畅游入口 {host} 没能打开: {error}"),
        }
        // 没有得到窗口的页不会再有内容，不结束它就会留下一张空白卡片。
        if !gone {
            finish_entry(&app, activity_id).await;
        }
    });
}

/// 入口页在拿到窗口之前就被关掉了（用户按返回、划掉卡片）。
pub(crate) fn entry_gone(activity_id: i32) {
    if let Ok(mut entries) = ENTRIES.lock() {
        if let Some(gone) = entries.get_mut(&activity_id) {
            *gone = true;
        }
    }
}

fn is_entry_gone(activity_id: i32) -> bool {
    ENTRIES
        .lock()
        .is_ok_and(|entries| entries.get(&activity_id) == Some(&true))
}

/// 返回值同 [`open_session`]：true 表示会话就建在这一页上。
async fn open_entry<R: Runtime>(
    app: &AppHandle<R>,
    activity_id: i32,
    host: &str,
    url: Option<&str>,
    navigate: bool,
) -> Result<bool, String> {
    // 冷启动时请求早于全局初始化，`Storage::global()` 还不能用（直接访问会 panic）。
    if !wait_startup_ready().await {
        return Err("启动没有完成".to_string());
    }
    if is_entry_gone(activity_id) {
        return Err("页面已经关闭".to_string());
    }
    let (record, start_url) = match url {
        // 按地址打开：没有记录就建一条，同在输入框里输入地址。
        Some(url) if navigate => record_for_url(url)?,
        // 快捷方式与恢复：只认已有记录，站点已经开着时不导航。记录已删除时快捷方式本该被禁用；
        // 外部应用伪造的 intent 同样在这里止步。
        _ => {
            let record = Storage::global()
                .get_surf_record_by_host(&normalize_surf_host(host))?
                .ok_or_else(|| "畅游记录不存在".to_string())?;
            // 恢复到原来的页面；它不在本站（跳去了登录站之类）时从记录的根地址开始，会话仍属于这个站点。
            let page = url
                .and_then(|url| parse_external_url(url).ok())
                .filter(|url| {
                    url.host_str()
                        .is_some_and(|page_host| normalize_surf_host(page_host) == record.host)
                });
            let start_url = match page {
                Some(page) => page,
                None => parse_external_url(&record.root_url)?,
            };
            (touch_record(record)?, start_url)
        }
    };
    open_session(
        app,
        &record,
        start_url,
        navigate,
        SessionTarget::Activity(activity_id),
    )
    .await
}

/// 等启动到终态，返回是否就绪；超时（30 s）、通道关闭或启动失败都算没就绪。
async fn wait_startup_ready() -> bool {
    use kabegame_core::storage::startup_state::{self, StartupPhase};
    let mut startup = startup_state::subscribe();
    let waited = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        startup.wait_for(StartupPhase::is_terminal),
    )
    .await;
    matches!(waited, Ok(Ok(phase)) if matches!(*phase, StartupPhase::Ready))
}

/// 结束没得到窗口的入口页，连同它的任务卡片。
async fn finish_entry<R: Runtime>(app: &AppHandle<R>, activity_id: i32) {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    if let Err(e) = plugin
        .run_mobile_plugin_async::<()>("finishEntry", EntryArgs { activity_id })
        .await
    {
        tracing::warn!("结束畅游入口页失败: {e}");
    }
}

/// 站点显示名（快捷方式标签与任务卡片标题）：有自定义名称用名称，否则用 host。
fn site_title(record: &SurfRecord) -> String {
    let name = record.name.trim();
    if name.is_empty() {
        record.host.clone()
    } else {
        name.to_string()
    }
}

/// 站点 favicon 的 base64（快捷方式与任务卡片共用）；还没抓到时为 `None`。
fn site_icon_base64(record: &SurfRecord) -> Option<String> {
    use base64::Engine;
    record
        .icon
        .as_deref()
        .filter(|icon| !icon.is_empty())
        .map(|icon| base64::engine::general_purpose::STANDARD.encode(icon))
}

fn shortcut_args(record: &SurfRecord) -> ShortcutArgs {
    ShortcutArgs {
        host: record.host.clone(),
        label: site_title(record),
        icon: site_icon_base64(record),
        hint: kabegame_i18n::t!("surf.shortcut.requested"),
        already_pinned_hint: kabegame_i18n::t!("surf.shortcut.alreadyPinned"),
    }
}

/// 把站点固定到桌面。只认已有记录：快捷方式只带 host，打开时按记录的 `root_url` 进入。
async fn pin_shortcut<R: Runtime>(app: &AppHandle<R>, host: &str) -> Result<(), String> {
    let host = normalize_surf_host(host);
    let record = Storage::global()
        .get_surf_record_by_host(&host)?
        .ok_or_else(|| "畅游记录不存在".to_string())?;
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    let response = plugin
        .run_mobile_plugin_async::<PinShortcutResponse>("pinShortcut", shortcut_args(&record))
        .await
        .map_err(|e| e.to_string())?;
    if !response.supported {
        return Err(kabegame_i18n::t!("surf.shortcut.unsupported"));
    }
    if !response.requested {
        return Err(kabegame_i18n::t!("surf.shortcut.failed"));
    }
    Ok(())
}

/// 站点名称或图标变化后，刷新已固定的快捷方式（未固定时 Kotlin 什么也不做）与这个站点开着的
/// 畅游任务卡片（没开着时跳过）。
pub(crate) async fn refresh_site_appearance<R: Runtime>(app: &AppHandle<R>, host: &str) {
    let Ok(Some(record)) = Storage::global().get_surf_record_by_host(&normalize_surf_host(host))
    else {
        return;
    };
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    if let Err(e) = plugin
        .run_mobile_plugin_async::<()>("updateShortcut", shortcut_args(&record))
        .await
    {
        tracing::warn!("刷新桌面快捷方式失败: {e}");
    }
    let Some(label) = session_label_for_host(&record.host) else {
        return;
    };
    let args = TaskArgs {
        label,
        title: site_title(&record),
        icon: site_icon_base64(&record),
    };
    if let Err(e) = plugin
        .run_mobile_plugin_async::<()>("updateTask", args)
        .await
    {
        tracing::warn!("刷新畅游任务卡片失败: {e}");
    }
}

/// 站点记录删除后禁用桌面快捷方式（应用删不掉桌面图标，点击时系统显示提示）。
pub(crate) async fn disable_shortcut<R: Runtime>(app: &AppHandle<R>, host: &str) {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    if let Err(e) = plugin
        .run_mobile_plugin_async::<()>(
            "disableShortcut",
            ShortcutDisableArgs {
                host: normalize_surf_host(host),
                message: kabegame_i18n::t!("surf.shortcut.recordDeleted"),
            },
        )
        .await
    {
        tracing::warn!("禁用桌面快捷方式失败: {e}");
    }
}

/// 前端站点菜单的「添加到桌面」。
#[tauri::command]
pub async fn surf_pin_shortcut<R: Runtime>(app: AppHandle<R>, host: String) -> Result<(), String> {
    pin_shortcut(&app, &host).await
}

/// 关闭畅游：给了 host 只关那个站点，没给关全部（同桌面）。会话表与广播由各自的 `closed` 处理。
#[tauri::command]
pub async fn surf_close_session<R: Runtime>(
    app: AppHandle<R>,
    host: Option<String>,
) -> Result<(), String> {
    let labels: Vec<String> = match host {
        Some(host) => session_label_for_host(&host).into_iter().collect(),
        None => sessions()?
            .values()
            .map(|session| session.label.clone())
            .collect(),
    };
    let mut first_error = None;
    for label in labels {
        if let Err(error) = close_label(&app, label).await {
            tracing::warn!("{error}");
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

#[tauri::command]
pub async fn surf_get_session_status() -> Result<SurfSessionStatus, String> {
    Ok(SurfSessionStatus {
        active_hosts: active_hosts(),
    })
}
