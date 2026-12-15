// 窗口壁纸模块 - 类似 Wallpaper Engine 的实现

use crate::wallpaper::screens::ScreenInfo;
use std::collections::HashSet;
use std::sync::{Condvar, Mutex, OnceLock};
use tauri::{Runtime, WebviewWindow};

// 已完全初始化（前端 DOM + Vue 组件 + 事件监听器都已就绪）的壁纸窗口 label。
// 由 wallpaper_window_ready 命令按调用方 label 登记，并通过 notify_all 唤醒所有等待者；
// 每个壁纸窗口各等各的。
struct ReadyNotify {
    ready: Mutex<HashSet<String>>,
    cv: Condvar,
}

static WALLPAPER_WINDOW_READY: OnceLock<ReadyNotify> = OnceLock::new();

fn ready_notify() -> &'static ReadyNotify {
    WALLPAPER_WINDOW_READY.get_or_init(|| ReadyNotify {
        ready: Mutex::new(HashSet::new()),
        cv: Condvar::new(),
    })
}

/// 一个壁纸窗口。窗口模式下每块在线屏一个（见 [`super::WindowWallpaperManager`]），各有各的就绪握手与 ping 看门狗。
///
/// 窗口始终停在应用页（`index.html?window=wallpaper`，`WallpaperWindow.vue`），图片 / 视频 / 网页壁纸
/// 都由 `Wallpaper` 自驱动渲染：网页壁纸（`x-wpe/web`）是 `WpeWallpaperContent` 里的 `file:` iframe，与图库预览
/// 同一套组件与代码路径，窗口本身不再导航。后端只负责挂载与 ping 看门狗；桌面鼠标由网页壁纸 / 场景宿主的
/// iframe 自己向 `tauri-plugin-cursor` 登记（点击规则：光标下是桌面）。
pub struct WallpaperWindow<R: Runtime> {
    window: WebviewWindow<R>,
    /// ping 看门狗：mount 完成后启动，随本对象丢弃而停止。
    pinger: Option<super::ping::Pinger>,
    /// Linux（插件模式）：离屏 browser 的帧推到这一路 PipeWire 流；随本对象丢弃而断开，帧接收器同时摘掉。
    #[cfg(target_os = "linux")]
    stream: Option<std::sync::Arc<crate::wallpaper::manager::plasma::pipewire::WallpaperStream>>,
    /// Linux（layer-shell 模式）：离屏 browser 的帧直接提交到 Wayland `zwlr_layer_shell_v1` 背景层。
    #[cfg(target_os = "linux")]
    layer_surface: Option<std::sync::Arc<crate::wallpaper::manager::layer_shell::surface::LayerShellSink>>,
    /// Linux：窗口登记成了光标的外部来源（挂载后为真），随本对象丢弃注销。
    #[cfg(target_os = "linux")]
    external_pointer: bool,
}

/// Linux 离屏壁纸窗口的最高帧率（CEF `windowless_frame_rate`，也是 PipeWire 流的 `maxFramerate`）。
#[cfg(target_os = "linux")]
pub const OFFSCREEN_MAX_FPS: u32 = 60;

/// 插件模式的零帧看门狗：开始推流后这么久一帧都没收到，就判定共享纹理采集停了。推流期间每秒还会请一次整帧（心跳），
/// 正常机器上第一帧远早于它。
#[cfg(target_os = "linux")]
pub const FIRST_FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

impl<R: Runtime> WallpaperWindow<R> {
    /// 由 `WindowWallpaperManager::init()` 在确保窗口已创建后调用。
    pub fn new(window: WebviewWindow<R>) -> Self {
        Self {
            window,
            pinger: None,
            #[cfg(target_os = "linux")]
            stream: None,
            #[cfg(target_os = "linux")]
            layer_surface: None,
            #[cfg(target_os = "linux")]
            external_pointer: false,
        }
    }

    /// 标记壁纸窗口 `label` 已完全初始化（由 wallpaper_window_ready 命令按调用方 label 调用）
    pub fn mark_ready(label: &str) {
        let n = ready_notify();
        // poisoned 也照常登记，不阻断主流程
        n.ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(label.to_string());
        n.cv.notify_all();
    }

    /// 撤销 `label` 的 ready 标记。**必须**在销毁该壁纸窗口时调用：标记是进程级静态、label 会被复用，
    /// 不撤销的话下次用同一个 label 重建窗口时 `wait_ready` 会立刻返回，挂载会打在一个
    /// 前端尚未加载的窗口上。
    pub fn reset_ready(label: &str) {
        ready_notify()
            .ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(label);
    }

    /// 等待窗口 `label` ready（挂载前阻塞等待前端加载完成）
    pub fn wait_ready(label: &str, timeout: std::time::Duration) -> Result<(), String> {
        let n = ready_notify();
        let guard = n
            .ready
            .lock()
            .map_err(|_| "WALLPAPER_WINDOW_READY mutex poisoned".to_string())?;

        let (guard, wait_res) =
            n.cv.wait_timeout_while(guard, timeout, |ready| !ready.contains(label))
                .map_err(|_| "WALLPAPER_WINDOW_READY condvar wait failed".to_string())?;

        if guard.contains(label) {
            Ok(())
        } else if wait_res.timed_out() {
            Err(format!("壁纸窗口 {label} 初始化超时，放弃挂载"))
        } else {
            Err(format!("壁纸窗口 {label} 等待就绪失败"))
        }
    }

    /// 把窗口挂到桌面层并显示。窗口在其存续期间保持挂载与常显，故本方法只在
    /// `WindowWallpaperManager` 建立窗口时调用一次；之后屏的位置 / 尺寸变了用 [`Self::place`]。
    ///
    /// `screen` 是窗口要铺满的屏；`None`（没有屏幕信息的平台）时铺满窗口所在的屏。
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub fn mount(
        &mut self,
        screen: Option<&ScreenInfo>,
        #[cfg(target_os = "linux")] linux_backend: super::LinuxBackend,
        #[cfg(target_os = "linux")] session_gen: u64,
    ) -> Result<(), String> {
        // 等待前端 ready（由 mark_ready() -> notify_all() 唤醒）后再挂载：
        // 挂载会读取窗口句柄并改其父子/样式，必须等 webview 真正建起来。
        Self::wait_ready(self.window.label(), std::time::Duration::from_secs(100))?;

        #[cfg(target_os = "windows")]
        tauri_plugin_wemt::attach_window(&self.window, None).map_err(|e| e.to_string())?;

        #[cfg(target_os = "macos")]
        tauri_plugin_wemt::mount_to_desktop(&self.window, screen.map(desktop_rect))?;

        // 建窗时是 visible(false)（避免挂载前闪一下窗口），挂好后转常显。
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        self.window
            .show()
            .map_err(|e| format!("显示壁纸窗口失败: {}", e))?;

        // Linux（Plasma）：没有桌面层可挂，离屏 browser 的帧推到 PipeWire，由 Plasma 壁纸插件显示。离屏 browser 建成时是隐藏的，
        // 有消费者拉流才显示、出帧（流的状态回调）。
        // Linux（layer-shell）：离屏 browser 的帧由 Wayland 线程直接挂到 `zwlr_layer_shell_v1` 背景层。
        // Linux（GNOME）：普通窗口，显示出来后由 Kabegame 的 Shell 扩展按标题认出、挂到桌面层。
        #[cfg(target_os = "linux")]
        match linux_backend {
            super::LinuxBackend::PipeWire => self.attach_stream(screen, session_gen)?,
            super::LinuxBackend::LayerShell => self.attach_layer_shell(session_gen)?,
            super::LinuxBackend::Windowed => {
                self.window
                    .show()
                    .map_err(|e| format!("显示壁纸窗口失败: {}", e))?;
                crate::wallpaper::manager::pointer_socket::set_windowed_wallpaper(
                    self.window.label(),
                    true,
                );
            }
        }
        // 外部光标来源：Plasma 插件、GNOME 下 Kabegame 的 Shell 扩展经输入 socket 把桌面上的鼠标发回来（`pointer_socket`）；
        // iframe 照 Windows / macOS 登记 frame 注入
        #[cfg(target_os = "linux")]
        {
            tauri_plugin_cursor::register_external_pointer(self.window.label());
            self.external_pointer = true;
        }

        let target = self.window.clone();
        self.pinger = Some(super::ping::Pinger::start(
            self.window.label().to_string(),
            // 重载当前文档；窗口已销毁时 reload 返回错误，只记日志。
            move || {
                if let Err(error) = target.reload() {
                    tracing::warn!("重载壁纸窗口失败: {error}");
                    return;
                }
                // 旧文档主 frame 的 JS 监听（含 wallpaper-ping）随重载作废，Tauri 不会自己清；
                // 网页壁纸 iframe 的监听随 frame 销毁（`SubframeDestroyed`）清掉，这里一并清也无妨。
                target.clear_js_listeners();
            },
        ));
        Ok(())
    }

    /// 建这个窗口的 PipeWire 流并挂成离屏 browser 的帧接收器。流的状态变了就让离屏 browser 停帧或恢复：没有消费者时
    /// 不出帧省 GPU，恢复时请一整帧（静态页面不会自己再出帧）。节点属性里带输入 socket，插件把桌面上的鼠标发回来。
    ///
    /// 离屏 browser 走共享纹理时另有零帧看门狗（[`watch_first_frame`]）：CEF 的帧采集器第一帧就分配不到缓冲时会永久停止、
    /// 不报错，桌面一直是黑的；开始推流后 [`FIRST_FRAME_TIMEOUT`] 内一帧都没收到，就关掉本会话的共享纹理、重建壁纸窗口。
    #[cfg(target_os = "linux")]
    fn attach_stream(&mut self, screen: Option<&ScreenInfo>, session_gen: u64) -> Result<(), String> {
        use crate::wallpaper::manager::plasma::pipewire::{StreamProps, WallpaperStream};
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;

        let label = self.window.label().to_string();
        let slot = crate::wallpaper::WALLPAPER_LABELS
            .iter()
            .position(|pooled| *pooled == label)
            .unwrap_or(0) as u32;
        let size = self
            .window
            .inner_size()
            .map_err(|e| format!("读取壁纸窗口 {label} 的尺寸失败: {e}"))?;
        let state_label = label.clone();
        let idle_label = label.clone();
        // 与建窗时登记的共享纹理一致（manager::window::create_window）
        let dmabuf = crate::wallpaper::manager::plasma::pipewire::dmabuf_enabled();
        // 帧数由流累加；状态回调与看门狗只拿弱引用，流销毁后看门狗自然作废
        let frames = Arc::new(AtomicU64::new(0));
        let watched_frames = Arc::downgrade(&frames);
        // 流的状态每变一次加一：看门狗到点时它没变，才说明从开始推流起一直在推
        let state_epoch = Arc::new(AtomicU64::new(0));
        let stream = WallpaperStream::new(
            StreamProps {
                node_name: format!("kabegame-wallpaper-{slot}"),
                description: format!("Kabegame Wallpaper {slot}"),
                slot,
                screen: screen.map(|screen| screen.id.clone()),
                // 应用启动时已经起好（init_post），这里只取路径
                input: crate::wallpaper::manager::pointer_socket::ensure_started(|| {
                    crate::wallpaper::manager::pointer_socket::main_window_probe(
                        tauri::Manager::app_handle(&self.window).clone(),
                    )
                }),
                max_fps: OFFSCREEN_MAX_FPS,
                dmabuf,
            },
            size.width,
            size.height,
            Box::new(move |streaming| {
                let epoch = state_epoch.fetch_add(1, Ordering::AcqRel) + 1;
                if let Err(e) = tauri_runtime_kbcef::set_offscreen_hidden(&state_label, !streaming) {
                    tracing::warn!("切换壁纸窗口 {state_label} 的离屏出帧失败: {e}");
                }
                if streaming {
                    if let Err(e) = tauri_runtime_kbcef::invalidate_offscreen(&state_label) {
                        tracing::warn!("请壁纸窗口 {state_label} 重画失败: {e}");
                    }
                    // 共享纹理采集第一帧就分配失败时，CEF 的帧采集器永久停止且不报错：从开始推流起计时（离屏窗口只在有消费者时出帧）
                    if dmabuf {
                        watch_first_frame(
                            state_label.clone(),
                            session_gen,
                            watched_frames.clone(),
                            state_epoch.clone(),
                            epoch,
                        );
                    }
                }
            }),
            // 静态页面不出帧：后连上来的消费者靠它拿到第一帧
            Box::new(move || {
                if let Err(e) = tauri_runtime_kbcef::invalidate_offscreen(&idle_label) {
                    tracing::debug!("请壁纸窗口 {idle_label} 重画失败: {e}");
                }
            }),
            frames,
        )
        .map_err(|e| format!("建壁纸窗口 {label} 的 PipeWire 流失败: {e}"))?;
        tracing::info!(
            "壁纸窗口 {label} 推流到 PipeWire 节点 {}（{}x{}）",
            stream.node_name(),
            size.width,
            size.height
        );
        let stream = std::sync::Arc::new(stream);
        tauri_runtime_kbcef::set_offscreen_frame_sink(&label, Some(stream.clone()));
        self.stream = Some(stream);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn layer_shell_sink_id(&self) -> Option<u64> {
        self.layer_surface.as_ref().map(|sink| sink.health().sink_id())
    }

    #[cfg(target_os = "linux")]
    fn attach_layer_shell(&mut self, session_gen: u64) -> Result<(), String> {
        use crate::wallpaper::manager::layer_shell::surface::LayerShellSink;

        let label = self.window.label().to_string();
        let expect_dmabuf = crate::wallpaper::manager::plasma::pipewire::dmabuf_enabled();
        let stalled_label = label.clone();
        let fatal_label = label.clone();
        let sink = LayerShellSink::new(
            label.clone(),
            expect_dmabuf,
            move |health| {
                let cb_label = stalled_label.clone();
                expect_dmabuf.then(|| {
                    std::sync::Arc::new(move || {
                        if let Some(controller) =
                            crate::wallpaper::manager::WallpaperController::try_global()
                        {
                            if let Err(e) = controller.recover_layer_shell(
                                session_gen,
                                &cb_label,
                                &health,
                                true,
                                None,
                            ) {
                                tracing::warn!("dmabuf 降级到共享内存后重建壁纸窗口失败: {e}");
                            }
                        }
                    }) as std::sync::Arc<dyn Fn() + Send + Sync>
                })
            },
            move |health| {
                let cb_label = fatal_label.clone();
                Some(std::sync::Arc::new(move |reason: String| {
                    if let Some(controller) =
                        crate::wallpaper::manager::WallpaperController::try_global()
                    {
                        if let Err(e) = controller.recover_layer_shell(
                            session_gen,
                            &cb_label,
                            &health,
                            false,
                            Some(&reason),
                        ) {
                            tracing::error!("layer-shell 后端异常退出且恢复失败: {e}");
                        }
                    }
                }) as std::sync::Arc<dyn Fn(String) + Send + Sync>)
            },
        )
        .map_err(|e| format!("建壁纸窗口 {label} 的 layer-shell 表面失败: {e}"))?;
        let sink = std::sync::Arc::new(sink);
        tauri_runtime_kbcef::set_offscreen_frame_sink(&label, Some(sink.clone()));
        // 若 Configure 早于挂 sink 触发了首帧，这里补请一次重画，保证静态壁纸不会白屏。
        let _ = tauri_runtime_kbcef::invalidate_offscreen(&label);
        self.layer_surface = Some(sink);
        Ok(())
    }

    /// 已挂载的壁纸窗口重新铺到 `screen`（屏的位置 / 尺寸变了、系统重排后）。只动窗口的 frame 与层级，
    /// 页面不重载。会同步等主线程，调用方不能持 manager 的窗口表锁。
    ///
    /// Windows 目前没有显示器枚举（只有一个窗口、铺主屏），不会走到这里。
    #[cfg(target_os = "macos")]
    pub fn place(window: &WebviewWindow<R>, screen: &ScreenInfo) -> Result<(), String> {
        tauri_plugin_wemt::mount_to_desktop(window, Some(desktop_rect(screen))).map(|_| ())
    }
}

/// 插件模式的零帧看门狗：流在第 `armed_epoch` 次状态变化时开始推流，[`FIRST_FRAME_TIMEOUT`] 之后帧源仍一帧都没交、
/// 流也一直在推（状态没再变过），就请壁纸控制器关掉本会话的共享纹理采集、重建壁纸窗口（退到 `OnPaint` 共享内存）。
/// 流已销毁（`frames` 升级失败）时什么都不做。
#[cfg(target_os = "linux")]
fn watch_first_frame(
    label: String,
    session_gen: u64,
    frames: std::sync::Weak<std::sync::atomic::AtomicU64>,
    state_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    armed_epoch: u64,
) {
    use std::sync::atomic::Ordering;

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_FRAME_TIMEOUT).await;
        let Some(frames) = frames.upgrade() else {
            return;
        };
        if !first_frame_missing(
            frames.load(Ordering::Relaxed),
            state_epoch.load(Ordering::Acquire),
            armed_epoch,
        ) {
            return;
        }
        drop(frames);
        // 重建要持窗口管理器的锁、同步等主线程与页面就绪，不能占着异步运行时的工作线程
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let Some(controller) = crate::wallpaper::manager::WallpaperController::try_global() else {
                return;
            };
            if let Err(e) = controller.recover_offscreen_dmabuf(session_gen, &label) {
                tracing::warn!("离屏壁纸窗口 {label} 没出帧，改走共享内存后重建失败: {e}");
            }
        });
    });
}

/// 零帧看门狗到点时该不该降级（纯函数）：一帧都没收到，且流的状态从开始推流起没再变过。
#[cfg(target_os = "linux")]
fn first_frame_missing(frames: u64, epoch_now: u64, armed_epoch: u64) -> bool {
    frames == 0 && epoch_now == armed_epoch
}

/// macOS：屏的矩形（左上原点的点坐标）交给 `tauri-plugin-wemt` 的桌面层挂载。
#[cfg(target_os = "macos")]
fn desktop_rect(screen: &ScreenInfo) -> tauri_plugin_wemt::DesktopRect {
    (
        f64::from(screen.x),
        f64::from(screen.y),
        f64::from(screen.width),
        f64::from(screen.height),
    )
}

#[cfg(target_os = "linux")]
impl<R: Runtime> Drop for WallpaperWindow<R> {
    fn drop(&mut self) {
        // 帧接收器表里还有一份流的引用：先摘掉，流随本对象最后一份引用断开、销毁节点
        if self.stream.take().is_some() {
            tauri_runtime_kbcef::set_offscreen_frame_sink(self.window.label(), None);
        }
        if let Some(sink) = self.layer_surface.take() {
            tauri_runtime_kbcef::set_offscreen_frame_sink(self.window.label(), None);
            sink.shutdown();
        }
        // 外部光标来源一并注销：已登记的 frame 下一轮收到收尾（补抬起与离开）
        if self.external_pointer {
            tauri_plugin_cursor::unregister_external_pointer(self.window.label());
        }
        crate::wallpaper::manager::pointer_socket::set_windowed_wallpaper(self.window.label(), false);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::first_frame_missing;

    #[test]
    fn first_frame_watchdog_fires_only_without_frames_while_still_streaming() {
        // 开始推流（第 1 次状态变化）后一帧都没收到、一直在推：降级
        assert!(first_frame_missing(0, 1, 1));
        // 收到过帧：采集在工作
        assert!(!first_frame_missing(1, 1, 1));
        // 期间停过（或停了又开）：这一个看门狗作废，由最近一次开始推流时起的那个判断
        assert!(!first_frame_missing(0, 2, 1));
        assert!(!first_frame_missing(0, 3, 1));
    }
}
