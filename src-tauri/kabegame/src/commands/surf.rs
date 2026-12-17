use super::surf_common::SurfSessionStatus;
pub(crate) use super::surf_common::{
    encode_query_value, host_from_surf_label, is_surf_content_label, normalize_surf_host,
    parse_external_url, record_for_host, record_for_url, resolve_root_url,
    surf_initialization_scripts, surf_label, surf_navbar_label, touch_record,
};
use kabegame_core::crawler::favicon::fetch_favicon;
use kabegame_core::crawler::TaskScheduler;
use kabegame_core::storage::{Storage, SurfRecord};
use std::collections::HashMap;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::Emitter;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, Webview, WebviewUrl,
    WebviewWindowBuilder,
};
use url::Url;

/// 畅游窗口图标的边长上限（像素）。favicon 多数不超过 128；更大的缩到这个尺寸，
/// X11 上图标的像素整张写进窗口属性，不必带更大的。
#[cfg(not(target_os = "android"))]
const SURF_WINDOW_ICON_MAX: u32 = 256;

/// 把畅游记录的 favicon（站点返回的原始字节：ico / png / jpg / gif / webp 等）解成窗口图标。
/// 解不了（SVG、损坏的数据）返回 `None`，窗口保持应用图标。
#[cfg(not(target_os = "android"))]
fn surf_window_icon(bytes: &[u8]) -> Option<tauri::image::Image<'static>> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width().max(image.height()) > SURF_WINDOW_ICON_MAX {
        image.resize(
            SURF_WINDOW_ICON_MAX,
            SURF_WINDOW_ICON_MAX,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(tauri::image::Image::new_owned(
        rgba.into_raw(),
        width,
        height,
    ))
}

/// RFC6265 风格的域匹配：`.example.com` 与 `www.example.com` 等子域。
fn cookie_domain_matches_site_host(cookie_domain: &str, site_host: &str) -> bool {
    let cd = cookie_domain.trim_start_matches('.').to_lowercase();
    let rh = site_host.to_lowercase();
    cd == rh || rh.ends_with(&format!(".{}", cd))
}

/// 合并 `cookies_for_url(root)` 与全量 `cookies()` 中域属于本站点的项。
/// 仅 `cookies_for_url(www)` 时，部分 WebView 实现会漏掉与登录相关的 Cookie（开发者工具仍可见）。
///
/// 注意：surf 窗口带 navbar 子 webview，不再是 Tauri 的 `WebviewWindow`
/// （`is_webview_window()` 为 false），必须用 `Webview` 级 API 操作内容页。
fn collect_surf_cookie_string<R: Runtime>(
    surf_webview: &Webview<R>,
    site_host: &str,
    root_url: &str,
) -> Result<String, String> {
    let mut merged: HashMap<String, String> = HashMap::new();

    if let Ok(parsed) = url::Url::parse(root_url) {
        if let Ok(for_url) = surf_webview.cookies_for_url(parsed) {
            for c in for_url {
                merged.insert(c.name().to_string(), c.value().to_string());
            }
        }
    }

    let all = surf_webview
        .cookies()
        .map_err(|e| format!("获取 Cookie 失败: {}", e))?;
    for c in all {
        let Some(d) = c.domain().filter(|s| !s.is_empty()) else {
            continue;
        };
        if cookie_domain_matches_site_host(d, site_host) {
            merged.insert(c.name().to_string(), c.value().to_string());
        }
    }

    let mut pairs: Vec<String> = merged
        .into_iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect();
    pairs.sort();
    Ok(pairs.join("; "))
}

fn surf_content_webview<R: Runtime>(
    app: &AppHandle<R>,
    host: Option<&str>,
) -> Result<Webview<R>, String> {
    if let Some(host) = host {
        let host = normalize_surf_host(host);
        return app
            .get_webview(&surf_label(&host))
            .ok_or_else(|| "畅游窗口未打开".to_string());
    }

    app.webviews()
        .into_iter()
        .find_map(|(label, webview)| is_surf_content_label(&label).then_some(webview))
        .ok_or_else(|| "畅游窗口未打开".to_string())
}

/// 由 surf 导航栏通过 `invoke` 调用，打开对应畅游内容 webview 的开发者工具。
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_open_devtools<R: Runtime>(
    app: AppHandle<R>,
    host: Option<String>,
) -> Result<(), String> {
    let webview = surf_content_webview(&app, host.as_deref())?;
    webview.open_devtools();
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_go_back<R: Runtime>(app: AppHandle<R>, host: String) -> Result<(), String> {
    let webview = surf_content_webview(&app, Some(&host))?;
    webview
        .eval("history.back()")
        .map_err(|e| format!("后退失败: {}", e))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_go_forward<R: Runtime>(app: AppHandle<R>, host: String) -> Result<(), String> {
    let webview = surf_content_webview(&app, Some(&host))?;
    webview
        .eval("history.forward()")
        .map_err(|e| format!("前进失败: {}", e))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_reload<R: Runtime>(app: AppHandle<R>, host: String) -> Result<(), String> {
    let webview = surf_content_webview(&app, Some(&host))?;
    webview
        .eval("location.reload()")
        .map_err(|e| format!("刷新失败: {}", e))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_navigate<R: Runtime>(
    app: AppHandle<R>,
    host: String,
    url: String,
) -> Result<(), String> {
    let parsed = parse_external_url(url.trim())?;
    let webview = surf_content_webview(&app, Some(&host))?;
    webview
        .navigate(parsed)
        .map_err(|e| format!("导航失败: {}", e))
}

/// 内容页脚本(surf_url_report.js)在 SPA 导航(pushState 等)时调用,
/// 把当前 URL 转发给同窗口导航栏。这类导航不触发 page load,
/// 仅靠 on_page_load 时导航栏地址会停在旧值。
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_report_url<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    url: String,
) -> Result<(), String> {
    let label = webview.label().to_string();
    if !is_surf_content_label(&label) {
        return Err(format!("Not a surf content webview: {label}"));
    }
    let _ = app.emit_to(format!("{label}-navbar").as_str(), "surf-url-changed", url);
    Ok(())
}

fn save_surf_session_cookies_for_host<R: Runtime>(app: &AppHandle<R>, host: &str) {
    let Some(surf_webview) = app.get_webview(&surf_label(host)) else {
        return;
    };
    let Ok(Some(record)) = Storage::global().get_surf_record_by_host(host) else {
        return;
    };
    let site_host = record.host.as_str();
    let root_url = record.root_url.as_str();
    let Ok(cookie_string) = collect_surf_cookie_string(&surf_webview, site_host, root_url) else {
        return;
    };
    let _ = Storage::global().update_surf_record_cookie(&record.id, &cookie_string);
}

/// 按地址打开：站点的窗口已经开着就切过去并导航到这个地址，否则新开窗口。
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_start_session<R: Runtime>(
    app: AppHandle<R>,
    url: String,
) -> Result<serde_json::Value, String> {
    let (record, start_url) = record_for_url(&url)?;
    open_session(&app, &record, start_url, true)?;
    serde_json::to_value(record).map_err(|e| e.to_string())
}

/// 按记录打开：站点的窗口已经开着就只切过去，不动正在看的页面；没开着从记录的 `rootUrl` 开始。
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_open_record<R: Runtime>(
    app: AppHandle<R>,
    host: String,
) -> Result<serde_json::Value, String> {
    let record = touch_record(record_for_host(&host)?)?;
    let start_url = parse_external_url(&record.root_url)?;
    open_session(&app, &record, start_url, false)?;
    serde_json::to_value(record).map_err(|e| e.to_string())
}

/// 打开会话的主体。每个站点一个窗口：已经开着就切过去，`navigate` 时再导航到 `start_url`。
#[cfg(not(target_os = "android"))]
fn open_session<R: Runtime>(
    app: &AppHandle<R>,
    record: &SurfRecord,
    start_url: Url,
    navigate: bool,
) -> Result<(), String> {
    let host = normalize_surf_host(&record.host);
    let root_url = resolve_root_url(&start_url);
    let label = surf_label(&host);
    // surf 窗口含 navbar 子 webview,不是 WebviewWindow;按窗口 label 查 Window。
    if let Some(win) = app.get_window(&label) {
        if win.is_minimized().unwrap_or(false) {
            let _ = win.unminimize();
        }
        let _ = win.show();
        let _ = win.set_focus();
        if navigate {
            if let Ok(webview) = surf_content_webview(app, Some(&host)) {
                if let Err(error) = webview.navigate(start_url) {
                    tracing::warn!("复用畅游窗口导航失败: {error}");
                }
            }
        }
    } else {
        let host_for_plugin_id = host.clone();
        let record_id_for_download = record.id.clone();
        let navbar_label = surf_navbar_label(&host);
        let title_kind = crate::window_title::WebPageWindow::Surf { host: host.clone() };
        // 注入脚本的单一来源（安卓同一份，只是多一层顶层守卫、少一段 URL 上报）。
        let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(start_url))
            .title(crate::window_title::initial_title(&title_kind))
            .on_document_title_changed(move |window, title| {
                crate::window_title::on_page_title(&window, title_kind.clone(), title);
            })
            .inner_size(1200.0, 800.0)
            .devtools(true);
        for script in surf_initialization_scripts() {
            builder = builder.initialization_script(script);
        }
        // 窗口图标取畅游记录的 favicon。记录还没有图标（或解不了）时先用应用图标，
        // 本次抓到 favicon 后再换（见函数末尾）。
        if let Some(icon) = record.icon.as_deref().and_then(surf_window_icon) {
            builder = builder
                .icon(icon)
                .map_err(|e| format!("设置 surf 窗口图标失败: {}", e))?;
        }
        let builder = builder
            .on_page_load({
                let app = app.clone();
                let host = host.clone();
                let navbar_label = navbar_label.clone();
                move |surf_webview, payload| {
                    if payload.event() == PageLoadEvent::Started {
                        // 整页导航会销毁内容脚本：结束其一键下载 run，导航栏停止转圈。
                        super::surf_collect::on_content_page_started(&app, surf_webview.label());
                    }
                    // Started 也上报:整页导航一发起地址栏即更新,不必等加载完;
                    // SPA 内部跳转(pushState 等)不经过这里,由 surf_report_url 补上。
                    let _ = app.emit_to(
                        navbar_label.as_str(),
                        "surf-url-changed",
                        payload.url().as_str(),
                    );
                    if payload.event() == PageLoadEvent::Finished {
                        // cookies_for_url 内部使用 wait_with_pump（重入 Win32 消息泵），
                        // 不能在 WebView2 COM 事件回调（UI线程）中同步调用，否则可能与
                        // NewWindowRequested 等其他 COM 事件交叉导致死锁。
                        // 移到 blocking 线程执行。
                        let app = app.clone();
                        let host = host.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            save_surf_session_cookies_for_host(&app, &host);
                        });
                    }
                }
            })
            .on_new_window({
                let app = app.clone();
                let label = label.clone();
                move |url, features| {
                    let scheme = url.scheme();
                    // 真正的 window.open(url, name, "width=..,height=..") 弹窗(OAuth 登录、
                    // 分享等)会带上窗口尺寸;此类流程依赖 window.open() 返回可用的
                    // WindowProxy 并与 opener 双向 postMessage(如 Google Identity
                    // Services),Deny 后 window.open() 返回 null,页面会在
                    // popup.postMessage 处抛 "Cannot read properties of null" 并白屏。
                    // 放行为真实弹窗。(CEF runtime 该闭包不被调用,弹窗裁决见
                    // tauri-runtime-kbcef 的 PopupToNavigationLifeSpanHandler。)
                    if matches!(scheme, "http" | "https") && features.size().is_some() {
                        return NewWindowResponse::Allow;
                    }
                    // 其余(target="_blank"、无尺寸的 window.open):维持 surf 单窗口语义,
                    // http/https 目标改在当前窗口内导航。
                    if matches!(scheme, "http" | "https") {
                        if let Some(webview) = app.get_webview(&label) {
                            let _ = webview.navigate(url);
                        }
                    }
                    NewWindowResponse::Deny
                }
            })
            .on_download({
                let host = host_for_plugin_id.clone();
                let surf_record_id = record_id_for_download.clone();
                move |webview, event| match event {
                    DownloadEvent::Requested { url, destination } => {
                        let suggested_name = destination
                            .file_name()
                            .and_then(|name| name.to_str())
                            .map(ToOwned::to_owned);
                        if crate::commands::crawler::claim_native_download_destination(
                            None,
                            Some(&surf_record_id),
                            &url,
                            destination,
                        ) {
                            return true;
                        }

                        let dq = TaskScheduler::global().download_queue();
                        if dq.has_active_native_owner_url(None, Some(&surf_record_id), url.as_str())
                        {
                            return false;
                        }

                        let session =
                            match crate::commands::surf_session::get_or_create_session(&host) {
                                Ok(session) => session,
                                Err(error) => {
                                    crate::commands::crawler::notify_page_download(
                                        &webview,
                                        serde_json::json!({
                                            "url": url.as_str(),
                                            "success": false,
                                            "error": error,
                                        }),
                                    );
                                    return false;
                                }
                            };
                        if let Err(error) =
                            crate::commands::crawler::assign_page_download_destination(
                                &session.vfs,
                                session.handle,
                                &url,
                                suggested_name.as_deref(),
                                destination,
                            )
                        {
                            crate::commands::crawler::notify_page_download(
                                &webview,
                                serde_json::json!({
                                    "url": url.as_str(),
                                    "success": false,
                                    "error": error,
                                }),
                            );
                            return false;
                        }
                        true
                    }
                    DownloadEvent::Finished { url, path, success } => {
                        match path
                            .as_deref()
                            .and_then(crate::commands::crawler::native_download_id_from_path)
                        {
                            Some(_) => crate::commands::crawler::finish_native_download(
                                None,
                                Some(&surf_record_id),
                                &url,
                                path,
                                success,
                            ),
                            None => match path {
                                Some(path) => {
                                    // 已知且接受：关窗后迟到的 Finished 会重建空会话注册表项；不写目录，残留由启动时 clear_stale_sessions 兜底。
                                    match crate::commands::surf_session::get_or_create_session(
                                        &host,
                                    ) {
                                        Ok(session) => {
                                            crate::commands::crawler::finish_page_download(
                                                &webview,
                                                &session.vfs,
                                                session.handle,
                                                &url,
                                                &path,
                                                success,
                                            );
                                        }
                                        Err(_) => {
                                            let _ = std::fs::remove_file(path);
                                        }
                                    }
                                }
                                None => crate::commands::crawler::finish_native_download(
                                    None,
                                    Some(&surf_record_id),
                                    &url,
                                    None,
                                    success,
                                ),
                            },
                        }
                        true
                    }
                    _ => true,
                }
            });
        let window = builder
            .build()
            .map_err(|e| format!("创建 surf 窗口失败: {}", e))?;
        let navbar_url = WebviewUrl::App(
            format!(
                "surf-navbar.html?host={}&url={}",
                encode_query_value(&host),
                encode_query_value(&root_url)
            )
            .into(),
        );
        let navbar = WebviewBuilder::new(&navbar_label, navbar_url).devtools(true);
        window
            .as_ref()
            .window()
            .add_child(
                navbar,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1200.0, 40.0),
            )
            .map_err(|e| format!("创建 surf 导航栏失败: {}", e))?;
        let _ = window.show();
        let _ = window.set_focus();
    }

    // 新窗口在 build() 返回时已登记进窗口表，列表里含本站点；复用窗口时列表不变，照发一次无妨。
    emit_surf_session_changed(app, None);

    let record_id_for_icon = record.id.clone();
    let host_for_icon = host.clone();
    let icon_before = record.icon.clone();
    let app_for_icon = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(icon) = fetch_favicon(&host_for_icon).await {
            let _ = Storage::global().update_surf_record_icon(&record_id_for_icon, &icon);
            // `update_surf_record_icon` 内已通过 GlobalEmitter 发出 `SurfRecordChanged`（iconChanged）

            // 窗口图标跟着记录走：建窗时记录还没有图标（新站点）或图标换了，就在这里补上。
            if icon_before.as_deref() != Some(icon.as_slice()) {
                if let (Some(window), Some(image)) =
                    (app_for_icon.get_window(&label), surf_window_icon(&icon))
                {
                    if let Err(error) = window.set_icon(image) {
                        tracing::warn!("设置畅游窗口图标失败: {error}");
                    }
                }
            }
        }
    });

    Ok(())
}

/// 当前全部畅游站点的 host（一个站点一个窗口），排序后去重。
///
/// `closing_label` 是正在关闭、可能还留在窗口表里的那个窗口，不计入。
#[cfg(not(target_os = "android"))]
fn active_surf_hosts<R: Runtime>(app: &AppHandle<R>, closing_label: Option<&str>) -> Vec<String> {
    // 用 windows() 而非 webview_windows():surf 窗口含 navbar 子 webview,
    // 不满足 is_webview_window,会被 webview_windows() 过滤掉。
    // host_from_surf_label 不认导航栏 label，其它窗口（主窗口、壁纸、爬虫）也不以 `surf-` 开头。
    let mut hosts: Vec<String> = app
        .windows()
        .into_keys()
        .filter(|label| closing_label != Some(label.as_str()))
        .filter_map(|label| host_from_surf_label(&label))
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// 广播 `surf-session-changed`，载荷与 `SurfSessionStatus` 同形：`{ activeHosts: string[] }`。
#[cfg(not(target_os = "android"))]
fn emit_surf_session_changed<R: Runtime>(app: &AppHandle<R>, closing_label: Option<&str>) {
    let status = SurfSessionStatus {
        active_hosts: active_surf_hosts(app, closing_label),
    };
    let _ = app.emit("surf-session-changed", status);
}

/// 在会话窗口被关闭时由 lib 的 on_window_event 调用，通知前端仍在畅游的全部站点。
#[cfg(not(target_os = "android"))]
pub fn notify_surf_session_closed<R: Runtime>(app: &AppHandle<R>, closing_label: Option<&str>) {
    emit_surf_session_changed(app, closing_label);
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_close_session<R: Runtime>(
    app: AppHandle<R>,
    host: Option<String>,
) -> Result<(), String> {
    match host {
        Some(host) => {
            if let Some(win) = app.get_window(&surf_label(&normalize_surf_host(&host))) {
                let _ = win.destroy();
            }
        }
        None => {
            for (label, win) in app.windows() {
                if !label.starts_with("surf-") {
                    continue;
                }
                let _ = win.destroy();
            }
        }
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_get_session_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SurfSessionStatus, String> {
    Ok(SurfSessionStatus {
        active_hosts: active_surf_hosts(&app, None),
    })
}

/// 返回当前畅游会话对应站点的 Cookie（与浏览器请求头中发送的一致，含 HttpOnly）。
#[cfg(not(target_os = "android"))]
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfCookiesResult {
    pub cookie_string: String,
    pub host: Option<String>,
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn surf_get_cookies<R: Runtime>(app: AppHandle<R>) -> Result<SurfCookiesResult, String> {
    let host = app
        .windows()
        .into_keys()
        .find_map(|label| host_from_surf_label(&label))
        .ok_or_else(|| "当前无畅游会话".to_string())?;

    let record = Storage::global()
        .get_surf_record_by_host(&host)?
        .ok_or_else(|| "畅游记录不存在".to_string())?;
    let site_host = record.host.clone();
    let root_url = record.root_url.clone();

    let app2 = app.clone();
    let cookie_string = tauri::async_runtime::spawn_blocking(move || {
        let webview = app2
            .get_webview(&surf_label(&site_host))
            .ok_or_else(|| "畅游窗口未打开".to_string())?;
        collect_surf_cookie_string(&webview, &site_host, &root_url)
    })
    .await
    .map_err(|e| format!("Cookie 读取任务失败: {}", e))??;

    Ok(SurfCookiesResult {
        cookie_string,
        host: Some(host),
    })
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::{surf_window_icon, SURF_WINDOW_ICON_MAX};
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    #[test]
    fn favicon_formats_decode_to_rgba() {
        // `/favicon.ico` 多是 ico，Google 的 favicon 服务给 png
        for format in [ImageFormat::Ico, ImageFormat::Png] {
            let icon = surf_window_icon(&encoded(32, 32, format)).unwrap();
            assert_eq!((icon.width(), icon.height()), (32, 32));
            assert_eq!(icon.rgba().len(), 32 * 32 * 4);
            assert_eq!(&icon.rgba()[..4], &[10, 20, 30, 255]);
        }
    }

    #[test]
    fn oversized_favicon_is_scaled_down_keeping_aspect() {
        let icon = surf_window_icon(&encoded(1024, 512, ImageFormat::Png)).unwrap();
        assert_eq!(
            (icon.width(), icon.height()),
            (SURF_WINDOW_ICON_MAX, SURF_WINDOW_ICON_MAX / 2)
        );
        assert_eq!(icon.rgba().len() as u32, icon.width() * icon.height() * 4);
    }

    #[test]
    fn undecodable_favicon_keeps_the_app_icon() {
        // SVG 与抓回来的错误页都解不了：返回 None，窗口保持应用图标
        assert!(surf_window_icon(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").is_none());
        assert!(surf_window_icon(b"<!doctype html><title>404</title>").is_none());
        assert!(surf_window_icon(&[]).is_none());
    }
}
