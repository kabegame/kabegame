//! 安卓上由系统拉起的 Activity 自己来要 Tauri 窗口，这里按它的 wry id 建出来（`WebviewWindowBuilder::activity_id`）。
//!
//! - `MainActivity` 每次真正新建（冷启动、主界面结束后再起来；配置变化重建除外）都请求 `main`。
//! - `SurfActivity` 自己当入口（桌面快捷方式、打开网址、分享）或从最近任务恢复时请求畅游窗口，交给 `surf_android`。
//!   在应用里打开的畅游由 Rust 按 `activity_name` 拉起，窗口在拉起时就绑好了，不经过这里。
//!
//! 主界面结束时只有 `main` 随之销毁：Tauri 只在窗口表空了时才退出（`tauri-runtime-wry` 的
//! `TaoWindowEvent::Destroyed`），畅游、爬虫窗口还在就留着进程，主界面与它们各自独立。
//! 所以安卓的 `tauri.conf` 不能配 `main`：配置里的窗口只在启动时建一次，会绑到进程里第一个 Activity（可能是
//! 畅游页），主界面结束后也再建不回来。
use crate::commands::surf_android;
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::mpsc;

const MAIN_LABEL: &str = "main";
/// 等旧 `main` 走完 `Destroyed` 的上限。主界面结束后再起来时，旧实例的销毁事件可能还在事件循环里排着。
const WAIT_OLD_MAIN: Duration = Duration::from_secs(5);

#[derive(serde::Serialize)]
struct ListenArgs {
    events: Channel<serde_json::Value>,
}

/// Kotlin `WindowHost` 发来的消息，字段名与那边一一对应。
#[derive(Debug, serde::Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum WindowRequest {
    Main {
        activity_id: i32,
    },
    Surf {
        activity_id: i32,
        host: String,
        /// 没有指定从哪里开始时 Kotlin 不带这个键。
        url: Option<String>,
        navigate: bool,
    },
    /// 请求过窗口的畅游页在拿到窗口之前就关掉了。
    SurfGone {
        activity_id: i32,
    },
}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kabegame-window-host")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.kabegame", "WindowHostPlugin")?;

            // 主界面的请求排队逐个处理：每个都要先等旧的 main 销毁。畅游的在 surf_android 里各自 spawn，
            // 它们要等启动完成，不能挡住主界面，也不互相等。
            let (main_requests, mut main_queue) = mpsc::unbounded_channel::<i32>();
            let main_app = app.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(activity_id) = main_queue.recv().await {
                    // 最常见的原因是主界面在这期间已经结束，Activity 没了；下一个主界面会再请求。
                    if let Err(e) = create_main(&main_app, activity_id).await {
                        tracing::warn!("没能为主界面建 main 窗口: {e}");
                    }
                }
            });

            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let events = Channel::new(move |body| {
                    match parse_request(body) {
                        Ok(WindowRequest::Main { activity_id }) => {
                            let _ = main_requests.send(activity_id);
                        }
                        Ok(WindowRequest::Surf {
                            activity_id,
                            host,
                            url,
                            navigate,
                        }) => surf_android::request_entry(&app, activity_id, host, url, navigate),
                        Ok(WindowRequest::SurfGone { activity_id }) => {
                            surf_android::entry_gone(activity_id)
                        }
                        Err(e) => tracing::error!("窗口请求解析失败，请求方将没有内容: {e}"),
                    }
                    Ok(())
                });
                // 冷启动时请求早于这里到达，Kotlin 排队后在注册时按序投递。
                if let Err(e) = handle
                    .run_mobile_plugin_async::<()>("listenWindowRequests", ListenArgs { events })
                    .await
                {
                    tracing::error!("注册窗口请求失败，主界面与畅游入口将没有内容: {e}");
                }
            });
            Ok(())
        })
        .build()
}

fn parse_request(body: InvokeResponseBody) -> Result<WindowRequest, String> {
    match body {
        InvokeResponseBody::Json(json) => {
            serde_json::from_str(&json).map_err(|e| format!("{e}（{json}）"))
        }
        InvokeResponseBody::Raw(_) => Err("不是 JSON".to_string()),
    }
}

async fn create_main<R: Runtime>(app: &AppHandle<R>, activity_id: i32) -> Result<(), String> {
    let started = Instant::now();
    while app.get_webview_window(MAIN_LABEL).is_some() {
        if started.elapsed() >= WAIT_OLD_MAIN {
            return Err(format!("旧的 main 窗口 {WAIT_OLD_MAIN:?} 内没有销毁"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .activity_id(activity_id)
        .title("Kabegame")
        .devtools(cfg!(debug_assertions))
        .build()
        .map_err(|e| e.to_string())?;
    tracing::info!(
        "已为主界面建 main 窗口（Activity {activity_id}，等旧窗口 {} ms）",
        started.elapsed().as_millis()
    );
    Ok(())
}
