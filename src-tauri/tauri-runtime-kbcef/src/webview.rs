//! CEF Views-backed Tauri webviews.

mod imp {
    use std::{
        cell::RefCell,
        collections::BTreeMap,
        io,
        path::PathBuf,
        rc::Rc,
        sync::{
            atomic::{AtomicI32, Ordering},
            mpsc::{channel, RecvTimeoutError, Sender},
            Arc, Mutex,
        },
        time::Duration,
    };

    use base64::Engine as _;
    use cef::{self, *};
    use tauri_runtime::{
        dpi::{PhysicalPosition, PhysicalSize, Rect as RuntimeRect, Size},
        webview::{
            DetachedWebview, PageLoadEvent, PendingWebview, PermissionKind, PermissionResponse,
            SubframeId,
        },
        window::{DragDropEvent, WebviewEvent, WindowEvent, WindowId},
        Cookie, Error, Result, UserEvent, WebviewDispatch, WebviewEventId,
    };
    use tauri_utils::config::Color;
    use tokio::sync::oneshot;
    use url::Url;

    use crate::{ipc, protocol, runtime, Cef};

    // 前端同名常量见 `apps/kabegame/src/utils/dragExport.ts`。
    const DRAG_IMAGE_ID_MIME: &str = "application/x-kabegame-image-id";

    static WEBVIEW_BROWSER_IDS: std::sync::OnceLock<Mutex<BTreeMap<String, i32>>> =
        std::sync::OnceLock::new();

    fn webview_browser_ids() -> &'static Mutex<BTreeMap<String, i32>> {
        WEBVIEW_BROWSER_IDS.get_or_init(|| Mutex::new(BTreeMap::new()))
    }

    fn register_webview_browser(label: &str, browser_id: i32) {
        if let Ok(mut map) = webview_browser_ids().lock() {
            map.insert(label.to_string(), browser_id);
        }
    }

    fn remove_webview_browser(browser_id: i32) {
        if let Ok(mut map) = webview_browser_ids().lock() {
            map.retain(|_, id| *id != browser_id);
        }
    }

    type CefUiTaskCallback = Box<dyn FnOnce() + Send>;

    wrap_task! {
        struct CefUiTask {
            task: Arc<Mutex<Option<CefUiTaskCallback>>>,
        }

        impl Task {
            fn execute(&self) {
                let Some(task) = self
                    .task
                    .lock()
                    .expect("CEF UI task mutex poisoned")
                    .take()
                else {
                    return;
                };
                task();
            }
        }
    }

    pub(crate) fn start_download(
        webview_label: &str,
        url: &str,
    ) -> std::result::Result<(), String> {
        let label = webview_label.to_string();
        let url = url.to_string();
        let (tx, rx) = channel();
        let mut task = CefUiTask::new(Arc::new(Mutex::new(Some(Box::new(move || {
            let browser_id = webview_browser_ids()
                .lock()
                .ok()
                .and_then(|map| map.get(&label).copied());
            let Some(browser_id) = browser_id else {
                let _ = tx.send(Err(format!("CEF webview not found: {label}")));
                return;
            };
            let Some(browser) = browser_host_get_browser_by_identifier(browser_id) else {
                let _ = tx.send(Err(format!("CEF browser not found: {label}")));
                return;
            };
            let Some(host) = browser.host() else {
                let _ = tx.send(Err(format!("CEF browser host not found: {label}")));
                return;
            };
            host.start_download(Some(&CefString::from(url.as_str())));
            let _ = tx.send(Ok(()));
        }) as CefUiTaskCallback))));
        if cef::post_task(ThreadId::UI, Some(&mut task)) == 0 {
            return Err("CEF failed to post start_download task".to_string());
        }
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "CEF start_download timed out".to_string())?
    }

    /// 投递到 CEF UI 线程，对 `webview_label` 的离屏 browser 做一件事（不等回执）。browser 不在、或不是离屏
    /// browser 时什么都不做；投递失败（CEF 未运行）返回 Err。
    pub(crate) fn with_offscreen_browser(
        webview_label: &str,
        f: impl FnOnce(&Browser, &crate::offscreen::OffscreenView) + Send + 'static,
    ) -> std::result::Result<(), String> {
        let label = webview_label.to_string();
        let mut task = CefUiTask::new(Arc::new(Mutex::new(Some(Box::new(move || {
            let Some(view) = crate::offscreen::view_for(&label) else {
                return;
            };
            let browser_id = webview_browser_ids()
                .lock()
                .ok()
                .and_then(|map| map.get(&label).copied());
            let Some(browser) = browser_id.and_then(browser_host_get_browser_by_identifier) else {
                return;
            };
            f(&browser, &view);
        }) as CefUiTaskCallback))));
        if cef::post_task(ThreadId::UI, Some(&mut task)) == 0 {
            return Err(format!("CEF failed to post an offscreen task for '{webview_label}'"));
        }
        Ok(())
    }

    /// 截图的超时：覆盖 UI 线程排队、合成一帧、编码与回传。
    const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

    /// 截图的 DevTools 消息 id。CEF 要求同一 browser 上递增，比上一个小的 id 会被它改写；这里是唯一用
    /// `ExecuteDevToolsMethod` 的地方，在 UI 线程上取号、紧接着发出，进程级递增一定满足。不传 0 让 CEF 分配：
    /// 参数校验失败的回包可能在调用返回之前就同步回调，observer 必须在调用之前就知道自己等哪个 id。
    static NEXT_CAPTURE_MESSAGE_ID: AtomicI32 = AtomicI32::new(1);

    /// CDP 回包（是否成功 + result / error 对象的 JSON），或没能发出调用的原因。
    type CaptureBody = std::result::Result<(bool, Vec<u8>), String>;
    type CaptureReply = Arc<Mutex<Option<oneshot::Sender<CaptureBody>>>>;

    fn send_capture_reply(reply: &CaptureReply, body: CaptureBody) {
        if let Some(sender) = reply.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = sender.send(body);
        }
    }

    wrap_dev_tools_message_observer! {
        struct CaptureObserver {
            message_id: i32,
            reply: CaptureReply,
        }

        impl DevToolsMessageObserver {
            fn on_dev_tools_method_result(
                &self,
                _browser: Option<&mut Browser>,
                message_id: ::std::os::raw::c_int,
                success: ::std::os::raw::c_int,
                result: Option<&[u8]>,
            ) {
                if message_id != self.message_id {
                    return;
                }
                // 回包有几 MB：这里只拷贝，解析放到等待方，不占 UI 线程。
                let body = result.unwrap_or_default().to_vec();
                send_capture_reply(&self.reply, Ok((success != 0, body)));
            }
        }
    }

    /// `Page.captureScreenshot` 的参数。质量留足，封面还要再裁剪缩放、编码一次。
    fn capture_params() -> Option<DictionaryValue> {
        let params = dictionary_value_create()?;
        params.set_string(
            Some(&CefString::from("format")),
            Some(&CefString::from("jpeg")),
        );
        params.set_int(Some(&CefString::from("quality")), 95);
        params.set_bool(Some(&CefString::from("optimizeForSpeed")), 1);
        Some(params)
    }

    /// 挂上 observer 并发出调用，必须在 CEF UI 线程上。返回的注册释放时 observer 摘除。
    fn begin_capture(
        label: &str,
        reply: &CaptureReply,
    ) -> std::result::Result<Registration, String> {
        let browser_id = webview_browser_ids()
            .lock()
            .ok()
            .and_then(|map| map.get(label).copied())
            .ok_or_else(|| format!("CEF webview not found: {label}"))?;
        let browser = browser_host_get_browser_by_identifier(browser_id)
            .ok_or_else(|| format!("CEF browser not found: {label}"))?;
        let host = browser
            .host()
            .ok_or_else(|| format!("CEF browser host not found: {label}"))?;
        let mut params = capture_params().ok_or("CEF failed to create capture params")?;
        let message_id = NEXT_CAPTURE_MESSAGE_ID.fetch_add(1, Ordering::Relaxed);
        let mut observer = CaptureObserver::new(message_id, reply.clone());
        let registration = host
            .add_dev_tools_message_observer(Some(&mut observer))
            .ok_or("CEF failed to add DevTools observer")?;
        let method = CefString::from("Page.captureScreenshot");
        if host.execute_dev_tools_method(message_id, Some(&method), Some(&mut params)) != message_id
        {
            return Err("CEF failed to execute Page.captureScreenshot".to_string());
        }
        Ok(registration)
    }

    /// 解析 `Page.captureScreenshot` 的回包：成功时是 `{ "data": "<base64>" }`，失败时是 CDP 错误对象。
    pub(crate) fn decode_capture_result(
        success: bool,
        body: &[u8],
    ) -> std::result::Result<Vec<u8>, String> {
        let value: serde_json::Value = serde_json::from_slice(body)
            .map_err(|error| format!("Invalid Page.captureScreenshot result: {error}"))?;
        if !success {
            let message = value.get("message").and_then(|message| message.as_str());
            return Err(format!(
                "Page.captureScreenshot failed: {}",
                message.unwrap_or("unknown error")
            ));
        }
        let data = value
            .get("data")
            .and_then(|data| data.as_str())
            .ok_or("Page.captureScreenshot result has no data")?;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|error| format!("Invalid Page.captureScreenshot data: {error}"))
    }

    /// 经 CEF 的 `ExecuteDevToolsMethod` 截 webview 的内容，不需要 DevTools 前端或远程调试端口。
    pub(crate) async fn capture_screenshot(
        webview_label: &str,
    ) -> std::result::Result<Vec<u8>, String> {
        let label = webview_label.to_string();
        let (tx, rx) = oneshot::channel();
        let reply: CaptureReply = Arc::new(Mutex::new(Some(tx)));
        // 注册由等待方持有到返回，超时也一样；最后一个引用释放时 observer 摘除。
        // CEF 的注册对象是 DELETE_ON_UIT，在哪个线程释放都行。
        let registration = Arc::new(Mutex::new(None::<Registration>));
        let slot = registration.clone();
        let begin: CefUiTaskCallback = Box::new(move || match begin_capture(&label, &reply) {
            Ok(observing) => {
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(observing);
                }
            }
            Err(error) => send_capture_reply(&reply, Err(error)),
        });
        let mut task = CefUiTask::new(Arc::new(Mutex::new(Some(begin))));
        if cef::post_task(ThreadId::UI, Some(&mut task)) == 0 {
            return Err("CEF failed to post capture_screenshot task".to_string());
        }
        drop(task);
        let outcome = tokio::time::timeout(CAPTURE_TIMEOUT, rx).await;
        drop(registration);
        let (success, body) = outcome
            .map_err(|_| "CEF capture_screenshot timed out".to_string())?
            .map_err(|_| "CEF capture_screenshot reply dropped".to_string())??;
        decode_capture_result(success, &body)
    }

    /// 各 frame 的注入状态，键是 `(webview label, frame 标识)`。只在 CEF UI 线程上读写。
    static FRAME_MOUSE_STATES: std::sync::OnceLock<
        Mutex<std::collections::HashMap<(String, String), crate::frame_mouse::FrameMouseState>>,
    > = std::sync::OnceLock::new();
    /// libcef 不带补丁 11 的 warn 已记过。
    static FRAME_MOUSE_UNSUPPORTED_WARNED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    fn frame_mouse_states() -> &'static Mutex<
        std::collections::HashMap<(String, String), crate::frame_mouse::FrameMouseState>,
    > {
        FRAME_MOUSE_STATES.get_or_init(Default::default)
    }

    /// libcef 带不带补丁 11 的三个方法：`_cef_frame_t` 由 libcef 分配，`base.size` 是它实际的大小；旧 libcef
    /// 分配的结构体比绑定短，读新字段会越界，所以调用前必须先比大小。
    fn frame_supports_mouse_injection(frame: &Frame) -> bool {
        let raw = frame.get_raw();
        !raw.is_null()
            && unsafe { (*raw).base.size } >= std::mem::size_of::<cef::sys::_cef_frame_t>()
    }

    /// 浏览器视图坐标 → frame 坐标与 frame 视口尺寸（UI 线程）。
    fn frame_point_from_view(frame: &Frame, x: f64, y: f64) -> Option<((f64, f64), (f64, f64))> {
        let (mut fx, mut fy, mut fw, mut fh) = (0.0, 0.0, 0.0, 0.0);
        let converted = frame.convert_point_from_view(
            x,
            y,
            Some(&mut fx),
            Some(&mut fy),
            Some(&mut fw),
            Some(&mut fh),
        );
        (converted != 0).then_some(((fx, fy), (fw, fh)))
    }

    fn send_frame_action(frame: &Frame, action: crate::frame_mouse::FrameAction) {
        use crate::frame_mouse::FrameAction;
        // `EVENTFLAG_LEFT_MOUSE_BUTTON`（cef_types.h：1 << 4）。
        let left_flag = cef::sys::cef_event_flags_t::EVENTFLAG_LEFT_MOUSE_BUTTON.0 as u32;
        match action {
            FrameAction::Move { x, y } => frame.send_mouse_move_event_to_frame(x, y, 0, 0),
            FrameAction::Leave { x, y } => frame.send_mouse_move_event_to_frame(x, y, 0, 1),
            FrameAction::LeftDown { x, y } => {
                frame.send_mouse_click_event_to_frame(x, y, left_flag, MouseButtonType::LEFT, 0, 1)
            }
            FrameAction::LeftUp { x, y } => {
                frame.send_mouse_click_event_to_frame(x, y, 0, MouseButtonType::LEFT, 1, 1)
            }
        }
    }

    /// 向 `webview_label` 里标识为 `frame_id` 的 frame 注入鼠标输入（见 `crate::frame_mouse`）。
    ///
    /// 移动是高频的：只 `post_task` 不等回执。移动一律不带按键标志（与 WPE 的 `modifiers=0` 一致）：Blink 只在
    /// 移动事件 `button == kLeft` 时进入拖动处理（`MouseEventManager::HandleMouseDraggedEvent`），带上左键标志
    /// 会让拖动页面图片启动原生拖放；Windows 上那是阻塞 UI 线程的模态循环，而真实的抬起本线程收不到，拖放就挂住。
    pub(crate) fn frame_mouse(
        webview_label: &str,
        frame_id: &str,
        input: crate::FrameMouse,
    ) -> std::result::Result<(), String> {
        use crate::frame_mouse::PointerKind;
        use crate::FrameMouse;
        let key = (webview_label.to_string(), frame_id.to_string());
        let mut task = CefUiTask::new(Arc::new(Mutex::new(Some(Box::new(move || {
            let frame = webview_browser_ids()
                .lock()
                .ok()
                .and_then(|map| map.get(&key.0).copied())
                .and_then(browser_host_get_browser_by_identifier)
                .and_then(|browser| {
                    browser.frame_by_identifier(Some(&CefString::from(key.1.as_str())))
                })
                .filter(|frame| frame.is_valid() == 1);
            let (kind, x, y) = match input {
                FrameMouse::Release => {
                    let state = frame_mouse_states()
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&key));
                    // frame 已不在（销毁后才收尾）：只清状态
                    if let (Some(mut state), Some(frame)) = (state, frame) {
                        if frame_supports_mouse_injection(&frame) {
                            for action in state.release() {
                                send_frame_action(&frame, action);
                            }
                        }
                    }
                    return;
                }
                FrameMouse::Move { x, y } => (PointerKind::Move, x, y),
                FrameMouse::Down { x, y } => (PointerKind::Down, x, y),
                FrameMouse::Up { x, y } => (PointerKind::Up, x, y),
            };
            // frame 已销毁：插件随 `SubframeDestroyed` 收尾，这里静默丢弃
            let Some(frame) = frame else {
                return;
            };
            if !frame_supports_mouse_injection(&frame) {
                if !FRAME_MOUSE_UNSUPPORTED_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    tracing::warn!("libcef 不带 frame 鼠标注入（CEF 补丁 11），壁纸收不到鼠标");
                }
                return;
            }
            let mapped = frame_point_from_view(&frame, x, y);
            let action = {
                let Ok(mut states) = frame_mouse_states().lock() else {
                    return;
                };
                let state = states.entry(key.clone()).or_default();
                match mapped {
                    Some((point, size)) => state.input(kind, point, size),
                    None => {
                        // frame 刚登记、还没合成（第一次采样常常如此）时换算不出，之后就好；
                        // 一直不好（同进程 frame、display:none）才 warn
                        if state.mapping_failed() {
                            tracing::warn!(
                                "frame 坐标连续 {} 次换算失败，不注入鼠标: {} / {}",
                                crate::frame_mouse::MAPPING_WARN_AFTER,
                                key.0,
                                key.1
                            );
                        } else {
                            tracing::trace!("frame 坐标换算失败: {} / {}", key.0, key.1);
                        }
                        None
                    }
                }
            };
            // 出锁再注入
            if let Some(action) = action {
                send_frame_action(&frame, action);
            }
        }) as CefUiTaskCallback))));
        if cef::post_task(ThreadId::UI, Some(&mut task)) == 0 {
            return Err("CEF failed to post frame_mouse task".to_string());
        }
        Ok(())
    }

    #[derive(Clone)]
    pub struct CefWebviewDispatcher<T: UserEvent> {
        pub(crate) window_id: WindowId,
        pub(crate) webview_id: runtime::WebviewId,
        pub(crate) context: runtime::CefContext<T>,
    }

    impl<T: UserEvent> std::fmt::Debug for CefWebviewDispatcher<T> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("CefWebviewDispatcher")
                .field("window_id", &self.window_id)
                .field("webview_id", &self.webview_id)
                .finish()
        }
    }

    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl<T: UserEvent> Sync for CefWebviewDispatcher<T> {}

    impl<T: UserEvent> WebviewDispatch<T> for CefWebviewDispatcher<T> {
        type Runtime = Cef<T>;

        fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
            self.context.send(runtime::Message::Task(Box::new(f)))
        }

        fn on_webview_event<F: Fn(&WebviewEvent) + Send + 'static>(&self, f: F) -> WebviewEventId {
            let id = self.context.next_webview_event_id();
            let _ = self.context.send(runtime::Message::Webview(
                self.webview_id,
                runtime::WebviewMessage::AddEventListener(id, Box::new(f)),
            ));
            id
        }

        fn with_webview<F: FnOnce(Box<dyn std::any::Any>) + Send + 'static>(
            &self,
            f: F,
        ) -> Result<()> {
            self.context.send(runtime::Message::Webview(
                self.webview_id,
                runtime::WebviewMessage::WithWebview(Box::new(f)),
            ))
        }

        fn open_devtools(&self) {
            let _ = self.send(runtime::WebviewMessage::OpenDevTools);
        }
        fn close_devtools(&self) {
            let _ = self.send(runtime::WebviewMessage::CloseDevTools);
        }
        fn is_devtools_open(&self) -> Result<bool> {
            webview_getter(self, runtime::WebviewGetter::DevToolsOpen)
        }
        fn url(&self) -> Result<String> {
            webview_getter(self, runtime::WebviewGetter::Url)
        }
        fn bounds(&self) -> Result<RuntimeRect> {
            Ok(RuntimeRect {
                position: PhysicalPosition::new(0, 0).into(),
                size: self.size()?.into(),
            })
        }
        fn position(&self) -> Result<PhysicalPosition<i32>> {
            Ok(PhysicalPosition::new(0, 0))
        }
        fn size(&self) -> Result<PhysicalSize<u32>> {
            webview_getter(self, runtime::WebviewGetter::Size)
        }
        fn navigate(&self, url: Url) -> Result<()> {
            self.send(runtime::WebviewMessage::Navigate(url.to_string()))
        }
        fn reload(&self) -> Result<()> {
            self.send(runtime::WebviewMessage::Reload)
        }
        fn print(&self) -> Result<()> {
            unsupported()
        }
        fn close(&self) -> Result<()> {
            self.send(runtime::WebviewMessage::Close)
        }
        fn set_bounds(&self, bounds: RuntimeRect) -> Result<()> {
            self.set_size(bounds.size)
        }
        fn set_size(&self, size: Size) -> Result<()> {
            self.send(runtime::WebviewMessage::SetSize(size))
        }
        fn set_position(&self, _: tauri_runtime::dpi::Position) -> Result<()> {
            Ok(())
        }
        fn set_focus(&self) -> Result<()> {
            self.send(runtime::WebviewMessage::SetFocus)
        }
        fn hide(&self) -> Result<()> {
            self.send(runtime::WebviewMessage::SetVisible(false))
        }
        fn show(&self) -> Result<()> {
            self.send(runtime::WebviewMessage::SetVisible(true))
        }
        fn eval_script<S: Into<String>>(&self, script: S) -> Result<()> {
            self.send(runtime::WebviewMessage::Eval(script.into()))
        }
        fn eval_script_in_subframe(&self, id: &SubframeId, script: String) -> Result<()> {
            self.send(runtime::WebviewMessage::EvalInSubframe(id.clone(), script))
        }
        fn reparent(&self, _: WindowId) -> Result<()> {
            unsupported()
        }
        fn cookies_for_url(&self, url: Url) -> Result<Vec<Cookie<'static>>> {
            visit_cef_cookies(&self.context, Some(url.to_string()))
        }
        fn cookies(&self) -> Result<Vec<Cookie<'static>>> {
            visit_cef_cookies(&self.context, None)
        }
        fn set_cookie(&self, cookie: Cookie<'_>) -> Result<()> {
            set_cef_cookie(&self.context, cookie.into_owned(), self.url().ok())
        }
        fn delete_cookie(&self, cookie: Cookie<'_>) -> Result<()> {
            delete_cef_cookie(&self.context, cookie.into_owned(), self.url().ok())
        }
        fn eval_script_with_callback<S: Into<String>>(
            &self,
            script: S,
            callback: impl Fn(String) + Send + 'static,
        ) -> Result<()> {
            self.eval_script(script)?;
            callback(String::new());
            Ok(())
        }
        fn set_auto_resize(&self, auto_resize: bool) -> Result<()> {
            self.send(runtime::WebviewMessage::SetAutoResize(auto_resize))
        }
        fn set_zoom(&self, scale_factor: f64) -> Result<()> {
            self.send(runtime::WebviewMessage::SetZoom(scale_factor))
        }
        fn set_background_color(&self, _: Option<Color>) -> Result<()> {
            Ok(())
        }
        fn clear_all_browsing_data(&self) -> Result<()> {
            Ok(())
        }
    }

    impl<T: UserEvent> CefWebviewDispatcher<T> {
        fn send(&self, message: runtime::WebviewMessage) -> Result<()> {
            self.context
                .send(runtime::Message::Webview(self.webview_id, message))
        }
    }

    fn webview_getter<T: UserEvent, R: Send + 'static>(
        dispatcher: &CefWebviewDispatcher<T>,
        getter: runtime::WebviewGetter<R>,
    ) -> Result<R> {
        let (tx, rx) = channel();
        dispatcher.context.send(runtime::Message::Webview(
            dispatcher.webview_id,
            runtime::WebviewMessage::Get(getter.kind, tx),
        ))?;
        rx.recv()
            .map_err(|_| Error::FailedToReceiveMessage)?
            .and_then(|boxed| {
                boxed
                    .downcast::<R>()
                    .map(|value| *value)
                    .map_err(|_| Error::FailedToReceiveMessage)
            })
    }

    fn unsupported<T>() -> Result<T> {
        Err(Error::CreateWebview(Box::new(std::io::Error::other(
            "operation is not implemented by the CEF runtime yet",
        ))))
    }

    fn cef_runtime_error<T>(message: impl Into<String>) -> Result<T> {
        Err(Error::CreateWebview(Box::new(io::Error::other(
            message.into(),
        ))))
    }

    const COOKIE_WAIT_TIMEOUT: Duration = Duration::from_secs(2);

    wrap_cookie_visitor! {
        pub(crate) struct TauriCefCookieVisitor {
            cookies: Arc<Mutex<Vec<Cookie<'static>>>>,
            tx: Sender<Result<Vec<Cookie<'static>>>>,
        }
        impl CookieVisitor {
            fn visit(
                &self,
                cookie: Option<&cef::Cookie>,
                count: ::std::os::raw::c_int,
                total: ::std::os::raw::c_int,
                _delete_cookie: Option<&mut ::std::os::raw::c_int>,
            ) -> ::std::os::raw::c_int {
                if let Some(cookie) = cookie {
                    if let Some(cookie) = cef_cookie_to_tauri(cookie) {
                        if let Ok(mut cookies) = self.cookies.lock() {
                            cookies.push(cookie);
                        }
                    }
                }
                if total <= 0 || count + 1 >= total {
                    let cookies = self
                        .cookies
                        .lock()
                        .map(|cookies| cookies.clone())
                        .unwrap_or_default();
                    let _ = self.tx.send(Ok(cookies));
                }
                1
            }
        }
    }

    wrap_set_cookie_callback! {
        pub(crate) struct TauriCefSetCookieCallback {
            tx: Sender<bool>,
        }
        impl SetCookieCallback {
            fn on_complete(&self, success: ::std::os::raw::c_int) {
                let _ = self.tx.send(success != 0);
            }
        }
    }

    wrap_delete_cookies_callback! {
        pub(crate) struct TauriCefDeleteCookiesCallback {
            tx: Sender<i32>,
        }
        impl DeleteCookiesCallback {
            fn on_complete(&self, num_deleted: ::std::os::raw::c_int) {
                let _ = self.tx.send(num_deleted);
            }
        }
    }

    fn cef_cookie_to_tauri(cookie: &cef::Cookie) -> Option<Cookie<'static>> {
        let name = cookie.name.to_string();
        if name.is_empty() {
            return None;
        }
        let value = cookie.value.to_string();
        let mut out = Cookie::build((name, value)).build();

        let domain = cookie.domain.to_string();
        if !domain.is_empty() {
            out.set_domain(domain);
        }
        let path = cookie.path.to_string();
        if !path.is_empty() {
            out.set_path(path);
        }
        out.set_secure(cookie.secure != 0);
        out.set_http_only(cookie.httponly != 0);
        match cookie.same_site.get_raw() {
            raw if raw == CookieSameSite::NO_RESTRICTION.get_raw() => {
                out.set_same_site(cookie::SameSite::None);
            }
            raw if raw == CookieSameSite::LAX_MODE.get_raw() => {
                out.set_same_site(cookie::SameSite::Lax);
            }
            raw if raw == CookieSameSite::STRICT_MODE.get_raw() => {
                out.set_same_site(cookie::SameSite::Strict);
            }
            _ => {}
        }
        Some(out.into_owned())
    }

    fn tauri_cookie_to_cef(cookie: &Cookie<'_>) -> cef::Cookie {
        let mut out = cef::Cookie::default();
        out.name = CefString::from(cookie.name());
        out.value = CefString::from(cookie.value());
        if let Some(domain) = cookie.domain() {
            out.domain = CefString::from(domain);
        }
        out.path = CefString::from(cookie.path().unwrap_or("/"));
        out.secure = i32::from(cookie.secure().unwrap_or(false));
        out.httponly = i32::from(cookie.http_only().unwrap_or(false));
        if let Some(same_site) = cookie.same_site() {
            out.same_site = match same_site {
                cookie::SameSite::None => CookieSameSite::NO_RESTRICTION,
                cookie::SameSite::Lax => CookieSameSite::LAX_MODE,
                cookie::SameSite::Strict => CookieSameSite::STRICT_MODE,
            };
        }
        out
    }

    fn cookie_url(cookie: &Cookie<'_>, fallback_url: Option<String>) -> String {
        if let Some(domain) = cookie.domain().filter(|d| !d.trim().is_empty()) {
            let scheme = if cookie.secure().unwrap_or(false) {
                "https"
            } else {
                "http"
            };
            let host = domain.trim_start_matches('.');
            let path = cookie.path().filter(|p| !p.is_empty()).unwrap_or("/");
            let normalized_path = if path.starts_with('/') {
                path.to_string()
            } else {
                format!("/{path}")
            };
            format!("{scheme}://{host}{normalized_path}")
        } else {
            fallback_url.unwrap_or_else(|| "http://localhost/".to_string())
        }
    }

    fn wait_for_cookie_result<T>(rx: std::sync::mpsc::Receiver<Result<T>>, empty: T) -> Result<T> {
        match rx.recv_timeout(COOKIE_WAIT_TIMEOUT) {
            Ok(result) => result,
            // CEF explicitly documents that CookieVisitor may never be called
            // when no cookies match. Treat that case as an empty result.
            Err(RecvTimeoutError::Timeout) => Ok(empty),
            Err(RecvTimeoutError::Disconnected) => Err(Error::FailedToReceiveMessage),
        }
    }

    fn visit_cef_cookies<T: UserEvent>(
        context: &runtime::CefContext<T>,
        url: Option<String>,
    ) -> Result<Vec<Cookie<'static>>> {
        let (tx, rx) = channel();
        context.send(runtime::Message::Task(Box::new(move || {
            let Some(manager) = cookie_manager_get_global_manager(None) else {
                let _ = tx.send(cef_runtime_error("CEF cookie manager is unavailable"));
                return;
            };
            let cookies = Arc::new(Mutex::new(Vec::new()));
            let mut visitor = TauriCefCookieVisitor::new(cookies, tx.clone());
            let ok = if let Some(url) = url {
                manager.visit_url_cookies(
                    Some(&CefString::from(url.as_str())),
                    1,
                    Some(&mut visitor),
                )
            } else {
                manager.visit_all_cookies(Some(&mut visitor))
            };
            if ok == 0 {
                let _ = tx.send(cef_runtime_error("CEF cookies cannot be accessed"));
            }
        })))?;
        wait_for_cookie_result(rx, Vec::new())
    }

    fn set_cef_cookie<T: UserEvent>(
        context: &runtime::CefContext<T>,
        cookie: Cookie<'static>,
        fallback_url: Option<String>,
    ) -> Result<()> {
        let (tx, rx) = channel();
        context.send(runtime::Message::Task(Box::new(move || {
            let Some(manager) = cookie_manager_get_global_manager(None) else {
                let _ = tx.send(false);
                return;
            };
            let url = cookie_url(&cookie, fallback_url);
            let cef_cookie = tauri_cookie_to_cef(&cookie);
            let mut callback = TauriCefSetCookieCallback::new(tx.clone());
            let ok = manager.set_cookie(
                Some(&CefString::from(url.as_str())),
                Some(&cef_cookie),
                Some(&mut callback),
            );
            if ok == 0 {
                let _ = tx.send(false);
            }
        })))?;
        match rx.recv_timeout(COOKIE_WAIT_TIMEOUT) {
            Ok(true) => Ok(()),
            Ok(false) => cef_runtime_error("CEF failed to set cookie"),
            Err(RecvTimeoutError::Timeout) => cef_runtime_error("CEF set_cookie timed out"),
            Err(RecvTimeoutError::Disconnected) => Err(Error::FailedToReceiveMessage),
        }
    }

    fn delete_cef_cookie<T: UserEvent>(
        context: &runtime::CefContext<T>,
        cookie: Cookie<'static>,
        fallback_url: Option<String>,
    ) -> Result<()> {
        let (tx, rx) = channel();
        context.send(runtime::Message::Task(Box::new(move || {
            let Some(manager) = cookie_manager_get_global_manager(None) else {
                let _ = tx.send(-1);
                return;
            };
            let url = cookie_url(&cookie, fallback_url);
            let mut callback = TauriCefDeleteCookiesCallback::new(tx.clone());
            let ok = manager.delete_cookies(
                Some(&CefString::from(url.as_str())),
                Some(&CefString::from(cookie.name())),
                Some(&mut callback),
            );
            if ok == 0 {
                let _ = tx.send(-1);
            }
        })))?;
        match rx.recv_timeout(COOKIE_WAIT_TIMEOUT) {
            Ok(n) if n >= 0 => Ok(()),
            Ok(_) => cef_runtime_error("CEF failed to delete cookie"),
            Err(RecvTimeoutError::Timeout) => cef_runtime_error("CEF delete_cookie timed out"),
            Err(RecvTimeoutError::Disconnected) => Err(Error::FailedToReceiveMessage),
        }
    }

    type PageLoadHandler = Rc<Box<dyn Fn(Url, PageLoadEvent) + Send>>;

    // 与 PageLoadHandler 一样，文档标题回调只在 CEF UI 线程调用。
    type TauriDocumentTitleFn = Rc<Box<dyn Fn(String) + Send>>;

    type TauriDownloadFn =
        Arc<dyn for<'a> Fn(tauri_runtime::webview::DownloadEvent<'a>) -> bool + Send + Sync>;

    // Rc 而非 Arc:RequestHandler 回调只在 CEF UI 线程调用,无需 Sync。
    // 与 PageLoadHandler 同模式。
    type TauriNavigationFn = Rc<Box<dyn Fn(&Url) -> bool + Send>>;

    type TauriPermissionFn = Rc<Box<dyn Fn(PermissionKind) -> PermissionResponse + Send + Sync>>;

    fn download_identity_url(item: &DownloadItem) -> String {
        let original = CefString::from(&item.original_url()).to_string();
        if original.is_empty() {
            CefString::from(&item.url()).to_string()
        } else {
            original
        }
    }

    wrap_display_handler! {
        pub(crate) struct TauriCefDisplayHandler {
            handler: TauriDocumentTitleFn,
        }
        impl DisplayHandler {
            // 真实弹窗与 DevTools 沿用本 client，它们的标题不能写进 opener 窗口。
            fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
                if browser.map_or(true, |b| b.is_popup() != 0) { return; }
                (self.handler)(title.map(CefString::to_string).unwrap_or_default());
            }
        }
    }

    wrap_load_handler! {
        pub(crate) struct InitializationLoadHandler {
            on_page_load: Option<PageLoadHandler>,
            // 登记了不随 Ctrl+滚轮缩放（`page_zoom`，CEF 补丁 10）：主 frame 加载完时把缩放复位
            reset_zoom: bool,
        }
        impl LoadHandler {
            fn on_load_start(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition: TransitionType) {
                let Some(frame) = frame else { return };
                emit_page_load(frame, &self.on_page_load, PageLoadEvent::Started);
            }
            fn on_load_end(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: ::std::os::raw::c_int) {
                let Some(frame) = frame else { return };
                if self.reset_zoom && frame.is_main() == 1 {
                    reset_stale_zoom(browser);
                }
                emit_page_load(frame, &self.on_page_load, PageLoadEvent::Finished);
            }
        }
    }

    /// 补丁 10 之前 Ctrl+滚轮在 iframe 上缩放过的，级别按主 frame 的 host 存在 profile 里、重启后仍在：
    /// 主 frame 加载完（此时 host 已是应用页的）不是默认值就复位，复位会删掉这个 host 的记录。
    /// 弹窗与 DevTools 沿用本 client，不碰它们。
    fn reset_stale_zoom(browser: Option<&mut Browser>) {
        let Some(browser) = browser else { return };
        if browser.is_popup() != 0 {
            return;
        }
        let Some(host) = browser.host() else { return };
        if host.zoom_level() != host.default_zoom_level() {
            host.set_zoom_level(0.0);
        }
    }

    wrap_download_handler! {
        pub(crate) struct TauriCefDownloadHandler {
            handler: TauriDownloadFn,
        }
        impl DownloadHandler {
            // CEF 默认 can_download 返回 0(取消),必须显式返回 1 才会进入
            // on_before_download。否则所有下载在回调链最前面就被静默取消。
            fn can_download(
                &self,
                _browser: Option<&mut Browser>,
                _url: Option<&CefString>,
                _request_method: Option<&CefString>,
            ) -> ::std::os::raw::c_int {
                1
            }

            fn on_before_download(
                &self,
                _browser: Option<&mut Browser>,
                download_item: Option<&mut DownloadItem>,
                suggested_name: Option<&CefString>,
                callback: Option<&mut BeforeDownloadCallback>,
            ) -> ::std::os::raw::c_int {
                // Alloy 风格下:返回 0 = 默认处理(取消);返回 1 必须执行 callback
                // 继续或取消下载。
                let (Some(item), Some(cb)) = (download_item, callback) else {
                    return 0;
                };
                let url_str = download_identity_url(item);
                let Ok(url) = Url::parse(&url_str) else { return 0 };
                let suggested = suggested_name
                    .map(CefString::to_string)
                    .unwrap_or_default();
                let mut destination = PathBuf::from(&suggested);
                let allow = (self.handler)(tauri_runtime::webview::DownloadEvent::Requested {
                    url,
                    destination: &mut destination,
                });
                if !allow {
                    return 0;
                }
                let dest_str = destination.to_string_lossy();
                cb.cont(Some(&CefString::from(dest_str.as_ref())), 0);
                1
            }

            fn on_download_updated(
                &self,
                _browser: Option<&mut Browser>,
                download_item: Option<&mut DownloadItem>,
                _callback: Option<&mut DownloadItemCallback>,
            ) {
                let Some(item) = download_item else { return };
                let is_complete = item.is_complete() != 0;
                let is_canceled = item.is_canceled() != 0;
                let is_interrupted = item.is_interrupted() != 0;
                // 仅在终止态(成功/取消/中断)上报一次 Finished;in-progress 更新忽略。
                if !is_complete && !is_canceled && !is_interrupted {
                    return;
                }
                let url_str = download_identity_url(item);
                let Ok(url) = Url::parse(&url_str) else { return };
                let path_str = CefString::from(&item.full_path()).to_string();
                let path = if path_str.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(&path_str))
                };
                (self.handler)(tauri_runtime::webview::DownloadEvent::Finished {
                    url,
                    path,
                    success: is_complete,
                });
            }
        }
    }

    wrap_request_handler! {
        pub(crate) struct TauriCefRequestHandler {
            label: String,
            handler: Option<TauriNavigationFn>,
        }
        impl RequestHandler {
            // 纯导航闸门,语义与 wry 的 with_navigation_handler 对齐:仅裁决主框架
            // 导航,handler 返回 false 时 return 1(取消导航)。具体「取消后做什么」
            // (例如改为触发下载)由上层 on_navigation 闭包决定,本层不耦合下载逻辑。
            fn on_before_browse(
                &self,
                browser: Option<&mut Browser>,
                frame: Option<&mut Frame>,
                request: Option<&mut Request>,
                _user_gesture: ::std::os::raw::c_int,
                _is_redirect: ::std::os::raw::c_int,
            ) -> ::std::os::raw::c_int {
                let Some(handler) = self.handler.as_ref() else { return 0 };
                let Some(frame) = frame else { return 0 };
                let is_main = frame.is_main() == 1;
                let Some(req) = request else { return 0 };
                let url_str = CefString::from(&req.url()).to_string();
                if !is_main {
                    return 0;
                }
                let Ok(url) = Url::parse(&url_str) else { return 0 };
                // true = 允许导航, false = 取消并改为原生下载
                if (handler)(&url) {
                    return 0;
                }
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.start_download(Some(&CefString::from(url_str.as_str())));
                }
                1
            }

            // 渲染进程 5s(runtime.rs 的 RendererHangWatcher 参数)+ 1s ping 未回执
            // 输入事件(Chromium hung-renderer 判定,只有可见窗口会有输入;DevTools /
            // CDP 附着时 Chromium 不报)。爬虫隐藏窗口的卡死由调度器心跳看门狗负责,不在此处理
            // 壁纸窗口没有输入，卡死由应用层 wallpaper::manager::window::ping 看门狗负责。
            // ("crawler-" 前缀与 kabegame-core crawler_window_label 约定一致,
            // 标签特判先例见 ViewsBrowserViewDelegate 的 "-navbar")。
            fn on_render_process_unresponsive(
                &self,
                _browser: Option<&mut Browser>,
                callback: Option<&mut UnresponsiveProcessCallback>,
            ) -> ::std::os::raw::c_int {
                if self.label.starts_with("crawler-") {
                    return 0;
                }
                let Some(callback) = callback else { return 0 };
                tracing::warn!(
                    "renderer unresponsive for webview '{}', terminating for reload",
                    self.label
                );
                // 杀掉渲染进程 → 触发 on_render_process_terminated → reload 恢复
                callback.terminate();
                1
            }

            // 渲染进程终止(被上面 terminate 或真崩溃)。可见窗口直接重载重新拉起
            // 渲染进程;爬虫窗口不重载(刷新会导致任务状态不稳定),由心跳超时结束任务。
            fn on_render_process_terminated(
                &self,
                browser: Option<&mut Browser>,
                status: TerminationStatus,
                error_code: ::std::os::raw::c_int,
                error_string: Option<&CefString>,
            ) {
                tracing::warn!(
                    "renderer terminated for webview '{}': {status:?} ({error_code}) {}",
                    self.label,
                    error_string.map(|s| s.to_string()).unwrap_or_default()
                );
                if self.label.starts_with("crawler-") {
                    return;
                }
                if let Some(browser) = browser {
                    browser.reload();
                }
            }

            // start_download 发起的是「无来源页」的程序化下载,默认不带 Referer,
            // 会被 i.pximg.net 等校验 referer 的 CDN 403。这里对下载请求补回
            // Referer = 当前主框架页(即用户正在浏览的来源页),还原浏览器从页面 P
            // 点击下载图片时本应带的 Referer(策略 ORIGIN:仅发送来源页 origin)。
            //
            // 请求归属只在此处读取 CEF 补丁 07 的文档头。
            fn resource_request_handler(
                &self,
                browser: Option<&mut Browser>,
                frame: Option<&mut Frame>,
                request: Option<&mut Request>,
                is_navigation: ::std::os::raw::c_int,
                is_download: ::std::os::raw::c_int,
                request_initiator: Option<&CefString>,
                _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
            ) -> Option<ResourceRequestHandler> {
                if is_download != 1 {
                    let request = request?;
                    let url = CefString::from(&request.url()).to_string();
                    let ipc_scheme = crate::protocol::ipc_scheme(&url);
                    let is_file_request = crate::file_access::is_file_url(&url);
                    if ipc_scheme.is_none() && !is_file_request {
                        return None;
                    }
                    let initiator = request_initiator.map(|i| i.to_string()).unwrap_or_default();
                    let doc = crate::protocol::DocumentAttribution::of_request(request);
                    if let Some(scheme) = ipc_scheme {
                        // 导航到 ipc 的请求交给 scheme factory 的 null 来源兜底。
                        if is_navigation != 0 {
                            return None;
                        }
                        if !doc.patched && crate::file_access::is_file_url(&initiator) {
                            crate::protocol::report_missing_document_patch();
                        }
                        let origin = crate::protocol::ipc_origin(&initiator, &doc);
                        return Some(crate::protocol::IpcResourceRequestHandler::new(
                            scheme, origin,
                        ));
                    }
                    if !crate::file_access::is_file_document_webview(&self.label) {
                        return None;
                    }
                    let frame_is_main = frame.as_ref().is_some_and(|frame| frame.is_main() == 1);
                    let app_page_subresource = is_navigation == 0
                        && frame_is_main
                        && !initiator.is_empty()
                        && initiator != "null"
                        && !crate::file_access::is_file_url(&initiator)
                        && !doc.document.as_deref().is_some_and(crate::file_access::is_file_url);
                    if app_page_subresource && crate::file_access::app_page_open(&self.label) {
                        return None;
                    }
                    if !doc.patched {
                        crate::protocol::report_missing_document_patch();
                    }
                    let requester = crate::file_access::classify_file_requester(
                        frame_is_main,
                        is_navigation != 0,
                        doc.document.as_deref(),
                        doc.parent.as_deref(),
                    );
                    return Some(FileDocumentGuardHandler::new(self.label.clone(), requester));
                }
                let referrer = browser
                    .and_then(|b| b.main_frame())
                    .map(|f| CefString::from(&f.url()).to_string())
                    .filter(|s| !s.is_empty());
                Some(DownloadReferrerHandler::new(referrer))
            }
        }
    }

    wrap_permission_handler! {
        pub(crate) struct TauriCefPermissionHandler {
            handler: TauriPermissionFn,
        }
        impl PermissionHandler {
            fn on_request_media_access_permission(
                &self,
                _browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                _requesting_origin: Option<&CefString>,
                requested_permissions: u32,
                callback: Option<&mut MediaAccessCallback>,
            ) -> ::std::os::raw::c_int {
                let response = evaluate_media_permission_request(
                    self.handler.as_ref(),
                    requested_permissions,
                );
                match (response, callback) {
                    (PermissionResponse::Allow, Some(callback)) => {
                        callback.cont(requested_permissions);
                        1
                    }
                    (PermissionResponse::Deny, Some(callback)) => {
                        callback.cancel();
                        1
                    }
                    _ => 0,
                }
            }

            fn on_show_permission_prompt(
                &self,
                _browser: Option<&mut Browser>,
                _prompt_id: u64,
                _requesting_origin: Option<&CefString>,
                requested_permissions: u32,
                callback: Option<&mut PermissionPromptCallback>,
            ) -> ::std::os::raw::c_int {
                let response = evaluate_permission_request(
                    self.handler.as_ref(),
                    requested_permissions,
                );
                match (response, callback) {
                    (PermissionResponse::Allow, Some(callback)) => {
                        callback.cont(PermissionRequestResult::ACCEPT);
                        1
                    }
                    (PermissionResponse::Deny, Some(callback)) => {
                        callback.cont(PermissionRequestResult::DENY);
                        1
                    }
                    _ => 0,
                }
            }
        }
    }

    fn evaluate_media_permission_request(
        handler: &Box<dyn Fn(PermissionKind) -> PermissionResponse + Send + Sync>,
        requested: u32,
    ) -> PermissionResponse {
        let audio = MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw() as u32;
        let video = MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw() as u32;
        let desktop_audio = MediaAccessPermissionTypes::DESKTOP_AUDIO_CAPTURE.get_raw() as u32;
        let desktop_video = MediaAccessPermissionTypes::DESKTOP_VIDEO_CAPTURE.get_raw() as u32;
        let known = audio | video | desktop_audio | desktop_video;
        let mut kinds = Vec::new();
        if requested & audio != 0 {
            kinds.push(PermissionKind::Microphone);
        }
        if requested & video != 0 {
            kinds.push(PermissionKind::Camera);
        }
        if requested & (desktop_audio | desktop_video) != 0 {
            kinds.push(PermissionKind::DisplayCapture);
        }
        if requested & !known != 0 || kinds.is_empty() {
            kinds.push(PermissionKind::Other);
        }
        evaluate_permission_kinds(handler, kinds)
    }

    fn evaluate_permission_request(
        handler: &Box<dyn Fn(PermissionKind) -> PermissionResponse + Send + Sync>,
        requested: u32,
    ) -> PermissionResponse {
        let mappings = [
            (
                PermissionRequestTypes::CAMERA_STREAM,
                PermissionKind::Camera,
            ),
            (
                PermissionRequestTypes::CAPTURED_SURFACE_CONTROL,
                PermissionKind::DisplayCapture,
            ),
            (
                PermissionRequestTypes::CLIPBOARD,
                PermissionKind::ClipboardRead,
            ),
            (
                PermissionRequestTypes::LOCAL_FONTS,
                PermissionKind::LocalFonts,
            ),
            (
                PermissionRequestTypes::GEOLOCATION,
                PermissionKind::Geolocation,
            ),
            (
                PermissionRequestTypes::MIC_STREAM,
                PermissionKind::Microphone,
            ),
            (PermissionRequestTypes::MIDI_SYSEX, PermissionKind::Midi),
            (
                PermissionRequestTypes::MULTIPLE_DOWNLOADS,
                PermissionKind::AutomaticDownloads,
            ),
            (
                PermissionRequestTypes::NOTIFICATIONS,
                PermissionKind::Notifications,
            ),
            (
                PermissionRequestTypes::POINTER_LOCK,
                PermissionKind::PointerLock,
            ),
            (
                PermissionRequestTypes::PROTECTED_MEDIA_IDENTIFIER,
                PermissionKind::MediaKeySystemAccess,
            ),
            (
                PermissionRequestTypes::WINDOW_MANAGEMENT,
                PermissionKind::WindowManagement,
            ),
            (
                PermissionRequestTypes::FILE_SYSTEM_ACCESS,
                PermissionKind::FileSystemAccess,
            ),
            (PermissionRequestTypes::SENSORS, PermissionKind::Sensors),
        ];
        let mut known = 0u32;
        let mut kinds = Vec::new();
        for (permission, kind) in mappings {
            // bindgen 枚举在 MSVC 上是 i32、Linux 上是 u32,统一成回调参数的 u32
            let permission = permission.get_raw() as u32;
            known |= permission;
            if requested & permission != 0 {
                kinds.push(kind);
            }
        }
        if requested & !known != 0 || kinds.is_empty() {
            kinds.push(PermissionKind::Other);
        }
        evaluate_permission_kinds(handler, kinds)
    }

    fn evaluate_permission_kinds(
        handler: &Box<dyn Fn(PermissionKind) -> PermissionResponse + Send + Sync>,
        kinds: Vec<PermissionKind>,
    ) -> PermissionResponse {
        let mut aggregate = PermissionResponse::Allow;
        for kind in kinds {
            match handler(kind) {
                PermissionResponse::Deny => return PermissionResponse::Deny,
                PermissionResponse::Default => aggregate = PermissionResponse::Default,
                PermissionResponse::Allow => {}
            }
        }
        aggregate
    }

    wrap_resource_request_handler! {
        pub(crate) struct DownloadReferrerHandler {
            referrer: Option<String>,
        }
        impl ResourceRequestHandler {
            fn on_before_resource_load(
                &self,
                _browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                request: Option<&mut Request>,
                _callback: Option<&mut Callback>,
            ) -> ReturnValue {
                if let (Some(req), Some(referrer)) = (request, self.referrer.as_ref()) {
                    req.set_referrer(
                        Some(&CefString::from(referrer.as_str())),
                        ReferrerPolicy::ORIGIN,
                    );
                }
                ReturnValue::CONTINUE
            }
        }
    }

    // 开了文件访问的 webview 的 `file:` 请求闸门，按归属文档解析访问范围。
    wrap_resource_request_handler! {
        pub(crate) struct FileDocumentGuardHandler {
            label: String,
            requester: crate::file_access::FileRequester,
        }
        impl ResourceRequestHandler {
            fn on_before_resource_load(
                &self,
                _browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                request: Option<&mut Request>,
                _callback: Option<&mut Callback>,
            ) -> ReturnValue {
                let Some(request) = request else {
                    return ReturnValue::CANCEL;
                };
                let url = CefString::from(&request.url()).to_string();
                let access =
                    crate::file_access::registered_scope_for_request(&self.requester, &url)
                        .unwrap_or_default();
                match crate::file_access::check_file_request(&url, &access) {
                    Ok(_) => ReturnValue::CONTINUE,
                    // 文件不存在不是越权：场景宿主等调用方会按查找顺序先探再退（如 `SceneFs` 先探工程散文件），记 debug、不写「deny」
                    Err(crate::file_access::FileDeny::NotFound) => {
                        tracing::debug!(
                            "file: not found: {url} (requester {:?}) webview '{}'",
                            self.requester,
                            self.label
                        );
                        ReturnValue::CANCEL
                    }
                    Err(reason) => {
                        let root = access.root
                            .as_deref()
                            .map(|root| root.display().to_string())
                            .unwrap_or_else(|| "<none>".to_string());
                        tracing::info!(
                            "deny file: {url} (outside {root}; grants {}; {reason:?}; requester {:?}) webview '{}'",
                            access.grants.len(),
                            self.requester,
                            self.label
                        );
                        ReturnValue::CANCEL
                    }
                }
            }
        }
    }

    fn emit_page_load(frame: &Frame, handler: &Option<PageLoadHandler>, event: PageLoadEvent) {
        if frame.is_main() != 1 {
            return;
        }
        let Some(handler) = handler else {
            return;
        };
        if let Ok(url) = Url::parse(&CefString::from(&frame.url()).to_string()) {
            handler(url, event);
        }
    }

    /// 一次外部拖放会话的累积状态。
    ///
    /// CEF 的三个回调各自只带一部分信息:`OnDragEnter` 有文件路径但没有位置,
    /// `OnDragOver` 有位置但没有路径,`OnDrop` 有路径但没有位置。Tauri 的
    /// `DragDropEvent` 每一态都要「路径 + 位置」,所以在会话内把两者攒起来。
    #[derive(Default)]
    pub(crate) struct DragSession {
        paths: Vec<PathBuf>,
        position: PhysicalPosition<f64>,
    }

    /// 从 `DragData` 抽出本地文件绝对路径。
    ///
    /// 对齐 wry 的 `collect_paths`:只认文件拖放,拖 URL / 选中文本得到空列表,
    /// 上层据此不会误报一次「文件拖入」。
    fn drag_data_paths(drag_data: Option<&mut DragData>) -> Vec<PathBuf> {
        let Some(drag_data) = drag_data else {
            return Vec::new();
        };
        if drag_data.is_file() != 1 {
            return Vec::new();
        }
        let mut paths = CefStringList::default();
        if drag_data.file_paths(Some(&mut paths)) != 1 {
            return Vec::new();
        }
        paths
            .into_iter()
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .collect()
    }

    /// CEF 回调给的 `client_pt` 是 DIP(逻辑像素),Tauri `DragDropEvent` 要物理像素。
    ///
    /// 拖放跨屏时理应按光标所在 display 换算,但回调里拿不到窗口句柄,只能用主屏
    /// 的 scale。多屏异构 DPI 下位置会有偏差 —— 可接受:位置只用于上层做命中判断,
    /// 路径才是载重信息(wry 在 macOS 上干脆不换算,直接把 DIP 当物理像素报出去)。
    fn dip_to_physical(client_pt: &Point) -> PhysicalPosition<f64> {
        let scale = display_get_primary()
            .map(|display| display.device_scale_factor() as f64)
            .unwrap_or(1.0);
        PhysicalPosition::new(client_pt.x as f64 * scale, client_pt.y as f64 * scale)
    }

    // 把 CEF 的拖放回调翻成 Tauri 的 `WindowEvent::DragDrop` 四态,语义对齐 wry 的
    // `with_drag_drop_handler`。
    //
    // 关键点是 `on_drop` 返回 1:CEF 侧据此中止投递给渲染进程(见
    // `third-patches/cef/0002`),Chromium 默认的「导航到被拖入的文件」因此不会发生
    // —— 等价于 wry `performDragOperation` 返回 `YES` 且不调 `super`。
    wrap_drag_handler! {
        pub(crate) struct TauriCefDragHandler {
            emitter: runtime::WindowEventEmitter,
            session: Rc<RefCell<DragSession>>,
            label: String,
            // webview 的 `drag_drop_handler_enabled`。为 false 时文件拖入 / 拖出的回调照「没有 handler」的
            // 行为返回，handler 只为转发拖动区而存在。
            drop_enabled: bool,
            // label 登记了自绘标题栏（`crate::custom_titlebar`）：把页面的拖动区交给窗口。
            forward_drag_regions: bool,
        }
        impl DragHandler {
            /// 把前端提议的图片 id 翻成 app 授权的真实文件。
            ///
            /// 自定义 mime 里的 id 只是提议;能否导出、实际导出哪个文件由 app 注入的
            /// resolver 决定。handler 是 per-webview 的,label 在构造时已经确定,
            /// surf navbar 与内容页天然属于不同实例,不需要通过注册表反查来源。
            fn on_start_dragging(
                &self,
                _browser: Option<&mut Browser>,
                drag_data: Option<&mut DragData>,
            ) {
                // 三个桌面平台共用:Linux / Windows 走 aura 推模型(OSExchangeData),macOS 走
                // WebDragSource 拉模型;哪个平台真会回调由 CEF 补丁 03 决定,未带补丁的 CEF
                // 不会进来。
                if !self.drop_enabled {
                    return;
                }
                let Some(drag_data) = drag_data else { return };
                let custom_data = drag_data
                    .custom_data(Some(&CefString::from(DRAG_IMAGE_ID_MIME)));
                // 先判空指针再转 CefString:`From<&CefStringUserfreeUtf16>` 对 null
                // 是容错的,但会往 stderr 刷一行 "Invalid UTF-16 string" —— 而不带本
                // 自定义 mime 的拖拽(拖文字、拖链接)是常态,不能每次都刷。
                // 裸 sys 类型经 `cef` 再导出的 `sys` 取得(cef-rs lib.rs 的
                // `pub use cef_dll_sys as sys`),本 crate 不直接依赖 cef-dll-sys。
                let custom_data_ref: Option<&cef::sys::_cef_string_utf16_t> =
                    (&custom_data).into();
                if custom_data_ref.is_none() {
                    return;
                }
                let id = CefString::from(&custom_data).to_string();
                if id.is_empty() {
                    return;
                }
                let Some(resolver) = runtime::drag_file_resolver() else {
                    return;
                };
                let Some(path) = resolver(&self.label, &id) else {
                    return;
                };
                let Some(path_str) = path.to_str() else {
                    return;
                };
                // 三个平台的落地文件名都取自 path 本身、忽略 display_name(Windows 是
                // CF_HDROP 里的路径,Linux 是 text/uri-list,macOS 是 public.file-url,接收端
                // 都取最后一段);仍填入 basename,保证 CEF 的 GetFileNames() 语义自洽。
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
                drag_data.add_file(
                    Some(&CefString::from(path_str)),
                    Some(&CefString::from(name)),
                );
            }

            fn on_drag_enter(
                &self,
                _browser: Option<&mut Browser>,
                drag_data: Option<&mut DragData>,
                _mask: DragOperationsMask,
            ) -> ::std::os::raw::c_int {
                if !self.drop_enabled {
                    // 0 = 不取消，交给 CEF / Chromium 默认处理（页面自己的 HTML5 dnd 可用）
                    return 0;
                }
                let paths = drag_data_paths(drag_data);
                // Enter 没有位置,先按原点上报;紧随其后的第一个 Over 会带来真实
                // 位置。上层(kabegame 前端)只用 paths 判断可导入性。
                let position = PhysicalPosition::new(0.0, 0.0);
                *self.session.borrow_mut() = DragSession {
                    paths: paths.clone(),
                    position,
                };
                (self.emitter)(WindowEvent::DragDrop(DragDropEvent::Enter {
                    paths,
                    position,
                }));
                // 0 = 不取消拖放。取消会让后续 over/drop 全部消失,拿不到落点。
                0
            }

            fn on_drag_over(
                &self,
                _browser: Option<&mut Browser>,
                client_pt: Option<&Point>,
                _mask: DragOperationsMask,
            ) {
                if !self.drop_enabled {
                    return;
                }
                let Some(client_pt) = client_pt else { return };
                let position = dip_to_physical(client_pt);
                self.session.borrow_mut().position = position;
                (self.emitter)(WindowEvent::DragDrop(DragDropEvent::Over { position }));
            }

            fn on_drag_leave(&self, _browser: Option<&mut Browser>) {
                if !self.drop_enabled {
                    return;
                }
                *self.session.borrow_mut() = DragSession::default();
                (self.emitter)(WindowEvent::DragDrop(DragDropEvent::Leave));
            }

            fn on_drop(
                &self,
                _browser: Option<&mut Browser>,
                drag_data: Option<&mut DragData>,
            ) -> ::std::os::raw::c_int {
                if !self.drop_enabled {
                    // 0 = 不消费，照常投递给渲染进程
                    return 0;
                }
                let mut session = std::mem::take(&mut *self.session.borrow_mut());
                // Drop 自带 drag_data,但拖放途中 CEF 会重建 DragData;以本次为准,
                // 拿不到时回落到 enter 时缓存的路径。
                let paths = match drag_data_paths(drag_data) {
                    paths if paths.is_empty() => std::mem::take(&mut session.paths),
                    paths => paths,
                };
                // 位置沿用最后一次 Over —— OnDrop 本身不带坐标,而松手点必然等于
                // 最后一次拖动经过的点。
                (self.emitter)(WindowEvent::DragDrop(DragDropEvent::Drop {
                    paths,
                    position: session.position,
                }));
                // 1 = 消费本次 drop,渲染进程收不到,默认的文件导航被抑制。
                1
            }

            /// 页面拖动区（CSS `app-region`）→ 窗口。Blink 在布局变化后重报整份列表，这里原样转发、不存状态；
            /// CEF 的框架视图在命中测试里把拖动区答成标题栏。
            ///
            /// 区域是 BrowserView 坐标（DIP），窗口要窗口坐标。主窗口的 BrowserView 铺满客户区，换算是恒等的，
            /// 照 cefclient（`ViewsWindow::SetDraggableRegions`）仍逐个换算。
            fn on_draggable_regions_changed(
                &self,
                browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                regions: Option<&[DraggableRegion]>,
            ) {
                if !self.forward_drag_regions {
                    return;
                }
                let regions = regions.unwrap_or_default();
                // 离屏 browser 没有 BrowserView；BrowserView 还没挂到窗口时拿不到窗口。
                let view = browser_view_get_for_browser(browser);
                let window = view.as_ref().and_then(|view| view.window());
                let (Some(view), Some(window)) = (view, window) else {
                    return;
                };
                let regions: Vec<DraggableRegion> = regions
                    .iter()
                    .map(|region| {
                        let mut origin = Point {
                            x: region.bounds.x,
                            y: region.bounds.y,
                        };
                        view.convert_point_to_window(Some(&mut origin));
                        DraggableRegion {
                            bounds: Rect {
                                x: origin.x,
                                y: origin.y,
                                ..region.bounds.clone()
                            },
                            draggable: region.draggable,
                        }
                    })
                    .collect();
                window.set_draggable_regions(Some(&regions));
            }
        }
    }

    wrap_client! {
        pub(crate) struct ViewsClient {
            load_handler: LoadHandler,
            display_handler: Option<DisplayHandler>,
            keyboard_handler: KeyboardHandler,
            context_menu_handler: ContextMenuHandler,
            download_handler: Option<DownloadHandler>,
            permission_handler: Option<PermissionHandler>,
            request_handler: Option<RequestHandler>,
            life_span_handler: Option<LifeSpanHandler>,
            drag_handler: Option<DragHandler>,
            frame_handler: FrameHandler,
            // 只有离屏 browser 有
            render_handler: Option<RenderHandler>,
        }
        impl Client {
            fn render_handler(&self) -> Option<RenderHandler> { self.render_handler.clone() }
            fn load_handler(&self) -> Option<LoadHandler> { Some(self.load_handler.clone()) }
            fn display_handler(&self) -> Option<DisplayHandler> { self.display_handler.clone() }
            fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(self.keyboard_handler.clone()) }
            fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(self.context_menu_handler.clone()) }
            fn download_handler(&self) -> Option<DownloadHandler> { self.download_handler.clone() }
            fn permission_handler(&self) -> Option<PermissionHandler> { self.permission_handler.clone() }
            fn request_handler(&self) -> Option<RequestHandler> { self.request_handler.clone() }
            fn life_span_handler(&self) -> Option<LifeSpanHandler> { self.life_span_handler.clone() }
            fn drag_handler(&self) -> Option<DragHandler> { self.drag_handler.clone() }
            fn frame_handler(&self) -> Option<FrameHandler> { Some(self.frame_handler.clone()) }
        }
    }

    wrap_frame_handler! {
        // 子 frame 销毁时向该 webview 的事件回调发 `WebviewEvent::SubframeDestroyed`,Tauri 据此删掉这个
        // frame 登记的 JS 监听与未取走的 Channel 数据。主 frame 不报:它按 webview 寻址,清理靠
        // `clear_js_listeners`。CEF 跨源加载子 frame 时先建、后销毁的临时 frame(从未 attach、没登记过
        // 监听)也会报一次,Tauri 侧删除是空操作;沿用本 client 的弹窗里的 frame 同理。
        pub(crate) struct SubframeLifecycleHandler {
            emitter: runtime::WebviewEventEmitter,
        }
        impl FrameHandler {
            fn on_frame_destroyed(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>) {
                let Some(frame) = frame else { return };
                if frame.is_main() == 1 {
                    return;
                }
                let id = CefString::from(&frame.identifier()).to_string();
                if id.is_empty() {
                    return;
                }
                (self.emitter)(WebviewEvent::SubframeDestroyed(SubframeId::new(id)));
            }
        }
    }

    wrap_context_menu_handler! {
        pub(crate) struct DisabledContextMenuHandler {}
        impl ContextMenuHandler {
            // 清空菜单模型:CEF 在 Client 未提供 ContextMenuHandler 时会退回内置的
            // 默认菜单(后退/前进/重新加载/查看网页源代码/检查元素…),与裸 Chromium
            // 一致。kabegame 前端用自有的 Vue 右键菜单(TaskContextMenu 等),这里
            // 全局清空模型抑制原生菜单,交给页面 JS 的 contextmenu 处理。
            fn on_before_context_menu(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _params: Option<&mut ContextMenuParams>, model: Option<&mut MenuModel>) {
                if let Some(model) = model {
                    model.clear();
                }
            }
        }
    }

    wrap_life_span_handler! {
        // popup 拦截:Linux 上 tauri-runtime 的 NewWindowFeatures/NewWindowOpener
        // 携带 webkit2gtk::WebView 字段,CEF runtime 无法构造,因此无法把 popup
        // 请求转交给 tauri 的 new_window_handler 闭包裁决。折中语义:凡上层注册了
        // on_new_window 的 webview,tab 类 disposition(target="_blank"、Ctrl/中键
        // 点击等)视为「禁止弹新窗口」,一律取消,http/https 目标改为在 opener 主
        // 框架内导航(与 wry 平台上 surf 的 navigate + Deny 行为对齐)。
        //
        // 例外:真正的 `window.open(url, name, "width=..,height=..")` 弹窗以
        // NEW_POPUP disposition 到达。OAuth 登录、分享等流程依赖 window.open() 返回
        // 可用的 WindowProxy 并与 opener 双向 postMessage(如 Google Identity
        // Services),取消后 window.open() 返回 null,页面会在 popup.postMessage
        // 处抛 "Cannot read properties of null (reading 'postMessage')" 并白屏。
        // 对 NEW_POPUP 放行,退回 CEF 默认弹窗行为(与未注册 on_new_window 的
        // webview 一致,生成可与 opener 通信的真实弹窗)。
        //
        // 所有 webview 都挂本 handler,以便 popup 继承 renderer document-start
        // initialization scripts;是否把 tab 类 popup 改为本页导航仍由
        // redirect_tab_popups 区分。devtools 走 on_before_dev_tools_popup,不受影响。
        pub(crate) struct PopupToNavigationLifeSpanHandler {
            initialization_scripts_payload: String,
            subframe_bridge_payload: String,
            redirect_tab_popups: bool,
            // 离屏 browser 才有：建好时按 label 登记、写协议表，关掉时注销并通知窗口状态（窗口 browser 的这两件事由
            // ViewsBrowserViewDelegate 做）。离屏 browser 一律不开弹窗。
            offscreen: Option<OffscreenLifecycle>,
        }
        impl LifeSpanHandler {
            fn on_after_created(&self, browser: Option<&mut Browser>) {
                let (Some(offscreen), Some(browser)) = (&self.offscreen, browser) else {
                    return;
                };
                let id = browser.identifier();
                register_webview_browser(&offscreen.label, id);
                if let Some(p) = offscreen.pending_protocols.lock().unwrap().take() {
                    protocol::insert_browser_protocols(id, p);
                }
            }

            fn on_before_close(&self, browser: Option<&mut Browser>) {
                let (Some(offscreen), Some(browser)) = (&self.offscreen, browser) else {
                    return;
                };
                remove_webview_browser(browser.identifier());
                protocol::remove_browser_protocols(browser.identifier());
                (offscreen.on_closed)();
            }

            fn on_before_popup(
                &self,
                browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                _popup_id: ::std::os::raw::c_int,
                target_url: Option<&CefString>,
                _target_frame_name: Option<&CefString>,
                target_disposition: WindowOpenDisposition,
                _user_gesture: ::std::os::raw::c_int,
                _popup_features: Option<&PopupFeatures>,
                _window_info: Option<&mut WindowInfo>,
                _client: Option<&mut Option<Client>>,
                _settings: Option<&mut BrowserSettings>,
                extra_info: Option<&mut Option<DictionaryValue>>,
                _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
            ) -> ::std::os::raw::c_int {
                if let Some(extra_info) = extra_info {
                    match crate::subprocess::initialization_scripts_extra_info(
                        &self.initialization_scripts_payload,
                        &self.subframe_bridge_payload,
                    ) {
                        Ok(initialization_scripts) => *extra_info = Some(initialization_scripts),
                        Err(error) => tracing::warn!(
                            "failed to attach popup initialization scripts: {error}"
                        ),
                    }
                }
                if self.offscreen.is_some() {
                    return 1;
                }
                // 返回 0 = 放行,让 CEF 以默认弹窗行为生成真实窗口(见上方注释)。
                if target_disposition == WindowOpenDisposition::NEW_POPUP {
                    return 0;
                }
                if !self.redirect_tab_popups {
                    return 0;
                }
                let url = target_url.map(CefString::to_string).unwrap_or_default();
                let is_web_url = Url::parse(&url)
                    .map(|u| matches!(u.scheme(), "http" | "https"))
                    .unwrap_or(false);
                if is_web_url {
                    if let Some(main_frame) = browser.and_then(|b| b.main_frame()) {
                        main_frame.load_url(Some(&CefString::from(url.as_str())));
                    }
                }
                // 返回 1 = 取消 popup(about:blank 等非 web scheme 仅取消,不导航)
                1
            }
        }
    }

    wrap_keyboard_handler! {
        pub(crate) struct DevToolsKeyboardHandler {}
        impl KeyboardHandler {
            #[cfg(target_os = "linux")]
            fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: Option<&mut cef::sys::XEvent>, _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>) -> ::std::os::raw::c_int {
                handle_devtools_shortcut(browser, event)
            }

            #[cfg(target_os = "windows")]
            fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: Option<&mut cef::sys::MSG>, _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>) -> ::std::os::raw::c_int {
                handle_devtools_shortcut(browser, event)
            }

            #[cfg(target_os = "macos")]
            fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: *mut u8, _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>) -> ::std::os::raw::c_int {
                handle_devtools_shortcut(browser, event)
            }
        }
    }

    fn handle_devtools_shortcut(
        browser: Option<&mut Browser>,
        event: Option<&KeyEvent>,
    ) -> ::std::os::raw::c_int {
        let Some(event) = event else { return 0 };
        let devtools_modifiers = event_flag_primary_modifier() | event_flag_shift();
        if event.type_ != KeyEventType::RAWKEYDOWN
            || event.windows_key_code != b'D' as i32
            || event.modifiers & devtools_modifiers != devtools_modifiers
        {
            return 0;
        }
        if let Some(host) = browser.and_then(|browser| browser.host()) {
            host.show_dev_tools(
                Some(&WindowInfo::default()),
                None,
                Some(&BrowserSettings::default()),
                None,
            );
            return 1;
        }
        0
    }

    #[cfg(target_os = "macos")]
    fn event_flag_primary_modifier() -> u32 {
        cef::sys::cef_event_flags_t::EVENTFLAG_COMMAND_DOWN.0 as u32
    }
    #[cfg(not(target_os = "macos"))]
    fn event_flag_primary_modifier() -> u32 {
        cef::sys::cef_event_flags_t::EVENTFLAG_CONTROL_DOWN.0 as u32
    }
    fn event_flag_shift() -> u32 {
        cef::sys::cef_event_flags_t::EVENTFLAG_SHIFT_DOWN.0 as u32
    }

    /// Surf 顶部导航栏 webview 的固定高度(DIP;CEF Views 坐标系为 DIP,由 Chromium
    /// 按显示器缩放自动转物理像素)。导航栏 label 以 `-navbar` 结尾。
    pub(crate) const SURF_NAVBAR_DIP_HEIGHT: i32 = 40;

    wrap_browser_view_delegate! {
        pub(crate) struct ViewsBrowserViewDelegate {
            label: String,
            // on_browser_created 时一次性取出写入全局注册表。
            pending_protocols: Arc<Mutex<Option<protocol::WebviewProtocols>>>,
        }
        impl ViewDelegate {
            fn preferred_size(&self, _view: Option<&mut View>) -> cef::Size {
                // Surf 导航栏以固定 DIP 高度参与窗口的垂直 BoxLayout;内容 webview 用
                // flex=1 撑满剩余高度。
                //
                // 两个维度都必须非 0:CEF(view_view.h)仅在 delegate 返回的 Size
                // 非 empty(gfx::Size::IsEmpty() = 任一维度为 0)时才采用,否则回退
                // 到 views::WebView 自身的 preferred size(跟随视图当前尺寸变化,
                // 会导致导航栏高度锁死在历史尺寸)。宽度由 BoxLayout 的 cross-axis
                // STRETCH 拉伸到窗口宽,这里的值不参与布局,取 1 即可。
                if self.label.ends_with("-navbar") {
                    cef::Size { width: 1, height: SURF_NAVBAR_DIP_HEIGHT }
                } else {
                    cef::Size { width: 1, height: 1 }
                }
            }
        }
        impl BrowserViewDelegate {
            fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }

            fn on_browser_created(
                &self,
                _browser_view: Option<&mut BrowserView>,
                browser: Option<&mut Browser>,
            ) {
                let Some(browser) = browser else { return };
                let id = browser.identifier();
                register_webview_browser(&self.label, id);
                if let Some(p) = self.pending_protocols.lock().unwrap().take() {
                    protocol::insert_browser_protocols(id, p);
                }
            }

            fn on_browser_destroyed(
                &self,
                _browser_view: Option<&mut BrowserView>,
                browser: Option<&mut Browser>,
            ) {
                if let Some(browser) = browser {
                    remove_webview_browser(browser.identifier());
                    protocol::remove_browser_protocols(browser.identifier());
                }
            }
        }
    }

    pub(crate) struct CefBrowserView {
        pub(crate) inner: BrowserView,
    }
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for CefBrowserView {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for CefBrowserView {}

    /// 离屏 browser（见 `offscreen.rs`）：没有 BrowserView，browser 与视图几何由窗口状态持有。
    #[derive(Clone)]
    pub(crate) struct OffscreenBrowser {
        pub(crate) browser: Browser,
        pub(crate) view: Arc<crate::offscreen::OffscreenView>,
    }
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for OffscreenBrowser {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for OffscreenBrowser {}

    /// 离屏 browser 关掉时的回调（在 CEF UI 线程上）。
    pub(crate) type OffscreenClosed = Arc<dyn Fn() + Send + Sync>;

    /// 离屏 browser 的生命周期钩子，挂在 `PopupToNavigationLifeSpanHandler` 上。
    #[derive(Clone)]
    pub(crate) struct OffscreenLifecycle {
        label: String,
        pending_protocols: Arc<Mutex<Option<protocol::WebviewProtocols>>>,
        on_closed: OffscreenClosed,
    }

    pub(crate) struct CefWebviewState {
        pub(crate) label: String,
        pub(crate) browser_view: Option<CefBrowserView>,
        pub(crate) offscreen: Option<OffscreenBrowser>,
        pub(crate) url: String,
        pub(crate) auto_resize: bool,
        pub(crate) visible: bool,
        pub(crate) listeners: crate::window::WebviewListeners,
    }

    impl CefWebviewState {
        pub(crate) fn resolve_browser(&self) -> Option<Browser> {
            self.browser_view
                .as_ref()
                .and_then(|view| view.inner.browser())
                .or_else(|| self.offscreen.as_ref().map(|o| o.browser.clone()))
        }
    }

    /// 建 browser 前两种形态共用的部分：IPC 桥、协议表、初始化脚本、`extra_info` 与 client。
    struct PreparedBrowser {
        client: Client,
        url: String,
        extra_info: DictionaryValue,
        webview_label: String,
        pending_protocols: Arc<Mutex<Option<protocol::WebviewProtocols>>>,
    }

    fn prepare_browser<T: UserEvent>(
        window_id: WindowId,
        webview_id: runtime::WebviewId,
        context: runtime::CefContext<T>,
        pending: &mut PendingWebview<T, Cef<T>>,
        offscreen: Option<(Arc<crate::offscreen::OffscreenView>, OffscreenClosed)>,
    ) -> Result<PreparedBrowser> {
        let context_for_drag = context.clone();
        let frame_events = runtime::webview_event_emitter(webview_id, context.clone());
        let detached = detached_webview(pending.label.clone(), window_id, webview_id, context);
        ipc::install_post_message_bridge(pending, detached);
        // 从 pending 取出所有协议 handler 并向 CEF 全局注册各 scheme factory(每个
        // scheme 首次注册时才实际调用 register_scheme_handler_factory)。
        // 协议表在 on_browser_created 时通过 delegate 以 browser id 为键写入注册表。
        let webview_label = pending.label.clone();
        let (label, schemes) = protocol::take_webview_protocols(pending)?;
        let pending_protocols = Arc::new(Mutex::new(Some(protocol::WebviewProtocols {
            label,
            schemes,
        })));
        let scripts = std::mem::take(&mut pending.webview_attributes.initialization_scripts);
        let initialization_scripts = scripts
            .into_iter()
            .map(|script| crate::subprocess::InitializationScript {
                script: script.script,
                for_main_frame_only: script.for_main_frame_only,
            })
            .collect::<Vec<_>>();
        let initialization_scripts_payload = crate::subprocess::encode_initialization_scripts(
            &initialization_scripts,
        )
        .map_err(|error| {
            Error::CreateWebview(Box::new(io::Error::other(format!(
                "failed to encode CEF initialization scripts: {error}"
            ))))
        })?;
        // Tauri 的 IPC 桥(含本 runtime 的回退 shim):渲染进程无条件注入每个子 frame,先于其它初始化脚本;
        // 子 frame 能调什么由 ACL 决定(见 tauri 补丁 19 与 subprocess.rs)。
        let subframe_bridge_scripts =
            std::mem::take(&mut pending.webview_attributes.subframe_bridge_scripts);
        let subframe_bridge_payload = crate::subprocess::encode_subframe_bridge_scripts(
            &subframe_bridge_scripts,
        )
        .map_err(|error| {
            Error::CreateWebview(Box::new(io::Error::other(format!(
                "failed to encode CEF subframe bridge scripts: {error}"
            ))))
        })?;
        let initialization_scripts_extra_info =
            crate::subprocess::initialization_scripts_extra_info(
                &initialization_scripts_payload,
                &subframe_bridge_payload,
            )
            .map_err(|error| Error::CreateWebview(Box::new(io::Error::other(error))))?;
        // 登记过文件访问能力的 webview：同一个字典里按能力带上 bool 键（值都为 true）——
        // `kabegame.allow_file_access_from_file_urls`（CEF 补丁 04：只给这个 browser 打开
        // `allow_file_access_from_file_urls`）与 `kabegame.allow_local_resources`（补丁 05：
        // 应用页可加载 `file:`；补丁 06 按同一键给最外层主 frame 补 `file:` 子资源工厂）。弹窗路径
        // （on_before_popup）另建字典、不带这些键，能力不随弹窗扩散；DevTools 窗口会复制本字典，但
        // 0005 / 0006 都不授弹窗。弹窗的初始 `about:blank` 空文档会按 Blink 自身规则从 opener 继承
        // `CanDisplay(file:)`，它沿用本窗口的 client，`file:` 子 frame 照样过下面的闸门（弹窗没有
        // 0006 的子资源工厂，自身的 `file:` 子资源加载不了）。
        // 不随 Ctrl+滚轮缩放（`kabegame.disable_wheel_zoom`，CEF 补丁 10）同样只进本字典，弹窗不带。
        let zoom_key = crate::page_zoom::wheel_zoom_disabled(&webview_label)
            .then_some(crate::page_zoom::DISABLE_WHEEL_ZOOM_EXTRA_INFO_KEY);
        for key in crate::file_access::extra_info_keys(&webview_label)
            .into_iter()
            .chain(zoom_key)
        {
            if initialization_scripts_extra_info.set_bool(Some(&CefString::from(key)), 1) == 0 {
                return Err(Error::CreateWebview(Box::new(io::Error::other(format!(
                    "CEF failed to write extra_info key '{key}'"
                )))));
            }
        }
        if crate::file_access::app_page_open(&webview_label) {
            if let Ok(url) = Url::parse(&pending.url) {
                if let Some(origin) = crate::protocol::web_origin(&url) {
                    if !crate::file_access::grant_app_fetch_file(&origin) {
                        eprintln!("[cef-runtime] cross-origin whitelist for {origin} -> file failed (webview '{webview_label}')");
                    }
                }
            }
        }
        let on_page_load = pending.on_page_load_handler.take().map(Rc::new);
        let display_handler = pending
            .document_title_changed_handler
            .take()
            .map(Rc::new)
            .map(TauriCefDisplayHandler::new);
        let download_handler = pending
            .download_handler
            .take()
            .map(TauriCefDownloadHandler::new);
        let permission_handler = pending
            .permission_request_handler
            .take()
            .map(Rc::new)
            .map(TauriCefPermissionHandler::new);
        // RequestHandler 无条件挂载:除导航闸门外,还承担渲染进程无响应/终止的
        // 看门狗回调(可见窗口 terminate + reload,爬虫窗口交给调度器心跳超时)。
        let request_handler = Some(TauriCefRequestHandler::new(
            webview_label.clone(),
            pending.navigation_handler.take().map(Rc::new),
        ));
        // 无法在 Linux 上调用 new_window_handler 本体(见 PopupToNavigationLifeSpanHandler
        // 注释),仅以其存在与否作为「取消 popup 改本页导航」的开关。
        let redirect_tab_popups = pending.new_window_handler.take().is_some();
        let render_handler = offscreen
            .as_ref()
            .map(|(view, _)| crate::offscreen::OffscreenRenderHandler::new(view.clone()));
        let life_span_handler = Some(PopupToNavigationLifeSpanHandler::new(
            initialization_scripts_payload,
            subframe_bridge_payload,
            redirect_tab_popups,
            offscreen.map(|(_, on_closed)| OffscreenLifecycle {
                label: webview_label.clone(),
                pending_protocols: pending_protocols.clone(),
                on_closed,
            }),
        ));
        // 与 wry 后端一致:`drag_drop_handler_enabled` 为 false 时拖放回落到 CEF/Chromium 默认行为
        // (页面自己的 HTML5 dnd 可用)。登记了自绘标题栏的 label 另需要 handler 转发拖动区：拖动区不能挂在
        // 「文件拖放开关」上，否则关掉拖放就丢了标题栏；此时拖放回调各自按 `drop_enabled` 早退。
        let drop_enabled = pending.webview_attributes.drag_drop_handler_enabled;
        let forward_drag_regions = crate::titlebar::height(&webview_label).is_some();
        let drag_handler = (drop_enabled || forward_drag_regions).then(|| {
            let emitter = runtime::window_event_emitter(window_id, context_for_drag);
            TauriCefDragHandler::new(
                emitter,
                Rc::new(RefCell::new(DragSession::default())),
                webview_label.clone(),
                drop_enabled,
                forward_drag_regions,
            )
        });
        let client = ViewsClient::new(
            InitializationLoadHandler::new(
                on_page_load,
                crate::page_zoom::wheel_zoom_disabled(&webview_label),
            ),
            display_handler,
            DevToolsKeyboardHandler::new(),
            DisabledContextMenuHandler::new(),
            download_handler,
            permission_handler,
            request_handler,
            life_span_handler,
            drag_handler,
            SubframeLifecycleHandler::new(frame_events),
            render_handler,
        );
        Ok(PreparedBrowser {
            client,
            url: pending.url.clone(),
            extra_info: initialization_scripts_extra_info,
            webview_label,
            pending_protocols,
        })
    }

    pub(crate) fn create_cef_browser_view<T: UserEvent>(
        window_id: WindowId,
        webview_id: runtime::WebviewId,
        context: runtime::CefContext<T>,
        mut pending: PendingWebview<T, Cef<T>>,
    ) -> Result<(CefWebviewState, BrowserView)> {
        let mut prepared = prepare_browser(window_id, webview_id, context, &mut pending, None)?;
        let mut delegate =
            ViewsBrowserViewDelegate::new(prepared.webview_label, prepared.pending_protocols);
        // request_context = None: 使用全局 RequestContext(由 CefSettings.cache_path 决定落盘)。
        // 全局 context 在 cef_initialize 期间同步初始化,不会触发异步 15s 超时。
        let browser_view = browser_view_create(
            Some(&mut prepared.client),
            Some(&CefString::from(prepared.url.as_str())),
            Some(&BrowserSettings::default()),
            Some(&mut prepared.extra_info),
            None,
            Some(&mut delegate),
        )
        .ok_or_else(|| {
            Error::CreateWebview(Box::new(std::io::Error::other(
                "CEF failed to create a BrowserView",
            )))
        })?;
        let state = CefWebviewState {
            label: pending.label,
            browser_view: Some(CefBrowserView {
                inner: browser_view.clone(),
            }),
            offscreen: None,
            url: prepared.url,
            auto_resize: true,
            visible: true,
            listeners: Vec::new(),
        };
        Ok((state, browser_view))
    }

    /// 建离屏 browser（`offscreen.rs`）：同一套 client 加上渲染回调，`CreateBrowserSync` 直接建、不建 BrowserView。
    /// label 登记与协议表在 `on_after_created` 里写，`on_closed` 在 browser 关掉时调用。
    pub(crate) fn create_cef_offscreen_browser<T: UserEvent>(
        window_id: WindowId,
        webview_id: runtime::WebviewId,
        context: runtime::CefContext<T>,
        mut pending: PendingWebview<T, Cef<T>>,
        opts: &crate::offscreen::OffscreenOptions,
        on_closed: OffscreenClosed,
    ) -> Result<(CefWebviewState, OffscreenBrowser)> {
        let view = crate::offscreen::OffscreenView::register(&pending.label, opts.geometry);
        let mut prepared = prepare_browser(
            window_id,
            webview_id,
            context,
            &mut pending,
            Some((view.clone(), on_closed)),
        )?;
        let browser = browser_host_create_browser_sync(
            Some(&crate::offscreen::window_info(opts)),
            Some(&mut prepared.client),
            Some(&CefString::from(prepared.url.as_str())),
            Some(&crate::offscreen::browser_settings(opts)),
            Some(&mut prepared.extra_info),
            None,
        )
        .ok_or_else(|| {
            view.unregister();
            Error::CreateWebview(Box::new(std::io::Error::other(
                "CEF failed to create an offscreen browser",
            )))
        })?;
        let offscreen = OffscreenBrowser { browser, view };
        let state = CefWebviewState {
            label: pending.label,
            browser_view: None,
            offscreen: Some(offscreen.clone()),
            url: prepared.url,
            auto_resize: true,
            visible: true,
            listeners: Vec::new(),
        };
        Ok((state, offscreen))
    }

    pub(crate) fn detached_webview<T: UserEvent>(
        label: String,
        window_id: WindowId,
        webview_id: runtime::WebviewId,
        context: runtime::CefContext<T>,
    ) -> DetachedWebview<T, Cef<T>> {
        DetachedWebview {
            label,
            dispatcher: CefWebviewDispatcher {
                window_id,
                webview_id,
                context,
            },
        }
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::decode_capture_result;

    #[test]
    fn capture_result_decodes_base64_data() {
        assert_eq!(
            decode_capture_result(true, br#"{"data":"/9j/"}"#).unwrap(),
            vec![0xff, 0xd8, 0xff]
        );
    }

    #[test]
    fn capture_failure_reports_the_cdp_message() {
        let error = decode_capture_result(
            false,
            br#"{"code":-32000,"message":"Cannot take screenshot with 0 width."}"#,
        )
        .unwrap_err();
        assert!(
            error.contains("Cannot take screenshot with 0 width."),
            "{error}"
        );
    }

    #[test]
    fn capture_result_without_usable_data_is_an_error() {
        assert!(decode_capture_result(true, b"{}").is_err());
        assert!(decode_capture_result(true, b"").is_err());
        assert!(decode_capture_result(true, br#"{"data":"***"}"#).is_err());
    }
}
