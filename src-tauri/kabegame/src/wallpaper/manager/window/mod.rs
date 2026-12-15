use super::{
    style_options, transition_options, DisplayMode, Layout, Placement, WallpaperController,
    WallpaperManager, WallpaperOption, WindowAssignment,
};
use crate::wallpaper::screens::ScreenInfo;
mod ping;
pub mod wallpaper_window;

pub use wallpaper_window::WallpaperWindow;
use crate::wallpaper::WALLPAPER_LABELS;
use async_trait::async_trait;
use kabegame_i18n::t;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

/// 布置变化时发给对应壁纸窗口的事件（`emit_to(label, …)`），载荷是 [`WindowAssignment`]。
pub const ASSIGNMENT_EVENT: &str = "wallpaper-assignment";

/// 一块屏该有的窗口：铺在哪块屏、显示哪个目标、出不出声。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WindowPlan {
    /// 窗口铺满的屏。`None` 只出现在没有屏幕信息的平台（尚未实现显示器枚举）：这时只有一个窗口，
    /// 铺满它所在的屏（主屏）。
    pub screen: Option<ScreenInfo>,
    pub assignment: WindowAssignment,
}

impl WindowPlan {
    fn screen_id(&self) -> Option<&str> {
        self.screen.as_ref().map(|screen| screen.id.as_str())
    }
}

/// 按布局算出窗口表（纯函数）：每块在线屏一个窗口。
///
/// - `multiple`：各窗口显示同一个目标，只有主屏窗口出声（没有主屏标记时取第一块）；
/// - `single`：各窗口显示自己那块屏的目标，都出声；
/// - `span`：窗口模式不支持，不出窗口；
/// - 没有屏幕信息：一个不绑定屏的窗口。
///
/// 结果按「主屏第一，其余 (y, x)」排，与在线屏列表的顺序一致，和布局里默认目标排第一无关：
/// 全新建窗时主屏因此拿到池里的第一个 label。
pub(crate) fn plan_windows(layout: &Layout) -> Vec<WindowPlan> {
    let mut plans = Vec::new();
    for (target_id, placement) in &layout.targets {
        let assignment = |audible: bool| WindowAssignment {
            target_id: target_id.clone(),
            audible,
        };
        match placement {
            Placement::All { screens } if screens.is_empty() => plans.push(WindowPlan {
                screen: None,
                assignment: assignment(true),
            }),
            Placement::All { screens } => {
                let audible_index = screens
                    .iter()
                    .position(|screen| screen.primary)
                    .unwrap_or(0);
                plans.extend(
                    screens
                        .iter()
                        .enumerate()
                        .map(|(index, screen)| WindowPlan {
                            screen: Some(screen.clone()),
                            assignment: assignment(index == audible_index),
                        }),
                );
            }
            Placement::One { screen } => plans.push(WindowPlan {
                screen: Some(screen.clone()),
                assignment: assignment(true),
            }),
            Placement::Span => {}
        }
    }
    plans.sort_by_key(|plan| {
        plan.screen
            .as_ref()
            .map(|screen| (!screen.primary, screen.y, screen.x))
    });
    plans
}

/// 现有窗口与窗口表比对的结论。
#[derive(Debug, Default, PartialEq)]
struct WindowDiff {
    /// 屏已不在窗口表里的窗口（label）：销毁
    remove: Vec<String>,
    /// 留下的窗口：(label, 它对应的窗口表下标)
    keep: Vec<(String, usize)>,
    /// 还没有窗口的窗口表下标：新建
    create: Vec<usize>,
}

/// 现有窗口（label 与它铺的屏的 id）按**屏的 id** 与窗口表比对（纯函数）：同一块屏保留原窗口与 label，
/// 屏不在表里的销毁，表里多出来的屏新建。屏的位置、尺寸、布置的变化不影响这里的归类。
fn diff_windows(current: &[(String, Option<String>)], plans: &[WindowPlan]) -> WindowDiff {
    let mut diff = WindowDiff::default();
    let mut claimed = vec![false; plans.len()];
    for (label, screen_id) in current {
        let found = plans
            .iter()
            .enumerate()
            .position(|(index, plan)| !claimed[index] && plan.screen_id() == screen_id.as_deref());
        match found {
            Some(index) => {
                claimed[index] = true;
                diff.keep.push((label.clone(), index));
            }
            None => diff.remove.push(label.clone()),
        }
    }
    diff.create = (0..plans.len()).filter(|index| !claimed[*index]).collect();
    diff
}

/// 窗口表里的一项。
struct Slot<R: Runtime> {
    /// 已挂载的窗口；建窗后、页面就绪并挂载完成之前为 `None`（这期间页面已经可以来取布置）。
    window: Option<WallpaperWindow<R>>,
    screen: Option<ScreenInfo>,
    assignment: WindowAssignment,
}

/// Linux 下壁纸窗口的显示后端。
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxBackend {
    /// KDE Plasma 6：离屏 browser + PipeWire 流
    PipeWire,
    /// GNOME：普通窗口 + Shell 扩展
    Windowed,
    /// 通用 Wayland 合成器（niri / Hyprland / Sway 等）：离屏 browser + `zwlr_layer_shell_v1`
    LayerShell,
}

/// 窗口管理器的生命周期与实例代际状态：用于阻断旧 sink 迟到恢复回调对新窗口的误伤。
#[derive(Debug, Default, Clone, Copy)]
struct ActiveState {
    enabled: bool,
    generation: u64,
    #[cfg(target_os = "linux")]
    consecutive_disconnect_recoveries: u32,
}

#[cfg(target_os = "linux")]
const DISCONNECT_RECOVERY_RESET_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(target_os = "linux")]
fn decide_disconnect_recovery(
    consecutive_recoveries: u32,
    healthy_duration: std::time::Duration,
) -> (bool, u32) {
    let effective = if healthy_duration >= DISCONNECT_RECOVERY_RESET_AFTER {
        0
    } else {
        consecutive_recoveries
    };
    if effective >= 1 {
        (false, effective)
    } else {
        (true, effective + 1)
    }
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn should_apply_layer_shell_recovery(
    enabled: bool,
    current_gen: u64,
    expected_gen: u64,
    is_current_sink: bool,
    sink_cancelled: bool,
    disable_dmabuf: bool,
    frames_published: u64,
    dmabuf_unrecoverable: bool,
) -> bool {
    if !enabled || current_gen != expected_gen || !is_current_sink || sink_cancelled {
        return false;
    }
    if disable_dmabuf && frames_published > 0 && !dmabuf_unrecoverable {
        return false;
    }
    true
}

#[cfg(target_os = "linux")]
fn evaluate_recovery_under_active_lock(
    active: &ActiveState,
    expected_gen: u64,
    is_current_sink: bool,
    health: &crate::wallpaper::manager::layer_shell::surface::SinkHealth,
    disable_dmabuf: bool,
) -> bool {
    should_apply_layer_shell_recovery(
        active.enabled,
        active.generation,
        expected_gen,
        is_current_sink,
        health.is_cancelled(),
        disable_dmabuf,
        health.frames_published(),
        health.dmabuf_unrecoverable(),
    )
}

/// 窗口模式壁纸管理器：**每块在线屏一个壁纸窗口**，窗口矩形就是那块屏，各自完整渲染一幅画面。
/// label 取自固定的池 [`WALLPAPER_LABELS`]。窗口是**懒建**的：只在 `wallpaperMode` 为本后端的壁纸模式且壁纸开着期间存在。
///
/// 几种用法：Windows / macOS 的窗口模式（`window`，窗口挂到桌面层）；Linux 的插件模式（`plasma-plugin`：
/// Plasma 是离屏 browser + PipeWire 流，GNOME 是普通窗口 + Shell 扩展）及支持 `wlr-layer-shell` 合成器上的原生模式
/// （`native`：离屏 browser + `zwlr_layer_shell_v1`）。
///
/// 窗口集合的**生命周期**：`init()` 进入窗口模式并把窗口集合对齐到当前布局，`reconcile()` 在显示器模式或在线屏
/// 变化后重新对齐（同一块屏保留原窗口、屏矩形变了重铺、布置变了推一条新的、多的销毁、缺的新建），`cleanup()`
/// 销毁全部窗口。窗口一旦建立即常显，中途不 hide/show。
///
/// 窗口的**内容**：图片 / 视频 / 网页壁纸都由壁纸页面（`WallpaperWindow.vue` → `Wallpaper`）自驱动渲染。
/// 后端只给每个窗口一条布置 [`WindowAssignment`]（显示哪个目标、出不出声），样式、过渡与当前壁纸由页面从
/// `setting-change` 里的 `wallpaperTargets[targetId]` 自己读；网页壁纸（`x-wpe/web`）是 web 层里的 `file:` iframe，
/// 窗口不导航，`set_wallpaper` 在后端没有要做的事。桌面鼠标由网页壁纸 / 场景宿主的 iframe 自己向
/// `tauri-plugin-cursor` 登记（`attach_frame`），不经这里。
///
/// 两把锁：`active` 让 init / reconcile / cleanup 串行（对齐期间要等页面就绪，可能持有数秒）；`slots` 只在读写
/// 窗口表的瞬间持有，持有期间不调用会同步等主线程的窗口接口——页面初始化时的命令、轮播线程都要读它。
pub struct WindowWallpaperManager<R: Runtime> {
    app: AppHandle<R>,
    /// 本后端所属的壁纸模式（`window` / `plasma-plugin` / `native`）：布局按这个模式下生效的显示器模式现算。
    wallpaper_mode: &'static str,
    /// 值：是否处于窗口模式（`init` 之后、`cleanup` 之前）及实例代际。锁本身让对齐串行。
    active: Mutex<ActiveState>,
    /// label → 窗口
    slots: Mutex<BTreeMap<String, Slot<R>>>,
    #[cfg(target_os = "linux")]
    linux_backend: LinuxBackend,
}

/// Linux 普通壁纸窗口的标题前缀，后跟 label 在池里的序号（`kabegame-wallpaper 0`）。GNOME Shell 扩展按它认出壁纸窗口。
#[cfg(target_os = "linux")]
pub const WINDOWED_TITLE_PREFIX: &str = "kabegame-wallpaper ";

impl<R: Runtime> WindowWallpaperManager<R> {
    pub fn new(app: AppHandle<R>, wallpaper_mode: &'static str) -> Self {
        Self {
            app,
            wallpaper_mode,
            active: Mutex::new(ActiveState::default()),
            slots: Mutex::new(BTreeMap::new()),
            #[cfg(target_os = "linux")]
            linux_backend: LinuxBackend::PipeWire,
        }
    }

    /// Linux：壁纸窗口是普通窗口（GNOME）。
    #[cfg(target_os = "linux")]
    pub fn new_windowed(app: AppHandle<R>, wallpaper_mode: &'static str) -> Self {
        Self {
            linux_backend: LinuxBackend::Windowed,
            ..Self::new(app, wallpaper_mode)
        }
    }

    /// Linux：离屏 browser + Wayland `zwlr_layer_shell_v1`（niri / Hyprland / Sway 等）。
    #[cfg(target_os = "linux")]
    pub fn new_layer_shell(app: AppHandle<R>, wallpaper_mode: &'static str) -> Self {
        Self {
            linux_backend: LinuxBackend::LayerShell,
            ..Self::new(app, wallpaper_mode)
        }
    }

    #[cfg(target_os = "linux")]
    fn is_offscreen(&self) -> bool {
        !matches!(self.linux_backend, LinuxBackend::Windowed)
    }

    fn lock_active(&self) -> MutexGuard<'_, ActiveState> {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_slots(&self) -> MutexGuard<'_, BTreeMap<String, Slot<R>>> {
        self.slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 窗口后端此刻该对齐到的布局：按「本后端的壁纸模式下生效的显示器模式」现算（切入这个模式时
    /// `wallpaperMode` 还没落盘，不能读当前模式），缺的目标顺带补种。
    fn current_layout(&self) -> Layout {
        let controller = WallpaperController::global();
        controller.layout_for(controller.display_mode_for(self.wallpaper_mode), None)
    }

    /// 绊线：本 manager 的内容类方法**不会**兜底建窗（窗口不存在时 `set_wallpaper`
    /// 什么都不做）。
    ///
    /// 窗口只由 `init()` / `reconcile()` 创建，而 `init()` 只在两个地方被调用：启动
    /// （`startup.rs` → `WallpaperController::init()`）和模式/开关切换
    /// （`commands/wallpaper.rs` 的 `apply_backend_lifecycle` / `set_wallpaper_enabled`）。
    /// 任何新增的"让壁纸生效"路径若漏调 `init()`，症状是**静默无窗口**——
    /// 类型系统抓不到（去掉兜底建窗后已连续踩到三次：模式切换的无壁纸早返回、
    /// 切换中止路径、关闭壁纸后重新开启）。这行日志把它变成可见的。
    fn warn_if_window_missing(&self, who: &str) {
        if self.lock_slots().is_empty() {
            tracing::warn!(
                "{}: 处于 window 模式但没有任何壁纸窗口 —— 某条路径漏调了 \
                 WindowWallpaperManager::init()，壁纸不会显示",
                who
            );
        }
    }

    /// 建立一个壁纸窗口本体（不挂载），铺在 `screen` 上；`None` 时全屏到它所在的屏。
    fn create_window(
        &self,
        label: &str,
        screen: Option<&ScreenInfo>,
    ) -> Result<WebviewWindow<R>, String> {
        // 网页壁纸是 web 层里的 file: iframe，页面要读同目录文件：建窗前登记 label，CEF 只给这个 browser
        // 打开文件访问偏好（补丁 04），file: 文档的请求由运行时按网页壁纸目录索引约束。
        tauri_runtime_kbcef::allow_file_documents(label);
        // 壁纸窗口的 Vue 页用 <img> / <video> 显示图库媒体（file://），也要给 iframe 赋 file: src：登记
        // CEF 补丁 05 + 0006，应用页主 frame 的 file: 子资源免检，iframe 导航须落进库里某个网页壁纸目录。
        tauri_runtime_kbcef::allow_app_local_resources(label);
        // 补丁 10：壁纸 iframe 上的 Ctrl+滚轮不缩放；缩放按 host 存，这里和主窗口是同一个 host
        tauri_runtime_kbcef::disable_wheel_zoom(label);
        // Linux（Plasma 插件模式）：不建原生窗口，建离屏 browser，帧由挂载时建的 PipeWire 流接走。尺寸按屏的逻辑尺寸与缩放；
        // 没有屏幕信息时给 0，runtime 换成主显示器。GNOME 建普通窗口，不登记。
        #[cfg(target_os = "linux")]
        if self.is_offscreen() {
            tauri_runtime_kbcef::register_offscreen(
                label,
                tauri_runtime_kbcef::OffscreenOptions {
                    geometry: tauri_runtime_kbcef::OffscreenGeometry {
                        width: screen.map_or(0, |screen| screen.width),
                        height: screen.map_or(0, |screen| screen.height),
                        scale_factor: screen.map_or(1.0, |screen| screen.scale),
                    },
                    frame_rate: wallpaper_window::OFFSCREEN_MAX_FPS,
                    // GPU 上下文可用（Wayland、合成器的主设备上 EGL / GBM 正常）时走共享纹理：帧是 dmabuf，GPU 拷进流的缓冲；
                    // 否则软件绘制、整帧像素拷进共享内存
                    shared_texture: super::plasma::pipewire::dmabuf_enabled(),
                },
            );
        }

        // 与主窗口同一个 index.html，前端 main.ts 按 ?window= 分发到壁纸 bootstrap。
        // `slot` 是 label 在池里的序号，页面不读它：各壁纸窗口的地址因此互不相同，调试工具能按 URL 认出是哪一个。
        let slot = WALLPAPER_LABELS
            .iter()
            .position(|pooled| *pooled == label)
            .unwrap_or(0);
        // 固定标题，便于脚本/调试定位到正确窗口。Linux 的普通壁纸窗口由 GNOME Shell 扩展按标题认出，标题不翻译、带序号。
        #[cfg(target_os = "linux")]
        let title = if self.is_offscreen() {
            t!("window.wallpaperTitle").to_string()
        } else {
            format!("{WINDOWED_TITLE_PREFIX}{slot}")
        };
        #[cfg(not(target_os = "linux"))]
        let title = t!("window.wallpaperTitle").to_string();
        let builder = WebviewWindowBuilder::new(
            &self.app,
            label,
            WebviewUrl::App(format!("index.html?window=wallpaper&slot={slot}").into()),
        )
        .title(title)
        // WPE 网页壁纸垫片：只在顶层的直接子 file: iframe 里启用，应用页里第一行就返回。
        .initialization_script_for_all_frames(crate::commands::wpe_web::WPE_SHIM_JS)
        .decorations(false)
        .skip_taskbar(true);

        // Linux 的普通窗口（GNOME）不能自己定位与全屏：位置与尺寸由 Shell 扩展按屏设，全屏会把它抬到全屏层
        #[cfg(target_os = "linux")]
        let positioned_by_shell = !self.is_offscreen();
        #[cfg(not(target_os = "linux"))]
        let positioned_by_shell = false;
        let builder = match screen {
            _ if positioned_by_shell => builder,
            // 建窗时就放到目标屏的矩形上（挂载时再精确铺一次），避免挂载前落在主屏。
            // 坐标是屏幕枚举给的平台桌面坐标；目前只有 macOS 有枚举，单位是点，与这里的逻辑坐标一致。
            Some(screen) => builder
                .position(f64::from(screen.x), f64::from(screen.y))
                .inner_size(f64::from(screen.width), f64::from(screen.height)),
            None => builder.fullscreen(true),
        };

        #[cfg(target_os = "windows")]
        let builder = builder.transparent(true);

        // 建成时不可见：挂载会把它改成背景 WorkerW 的子窗口并搬到桌面层，
        // 期间若可见会先在屏幕上闪一下窗口。`mount()` 内部挂完即 show，
        // 之后在窗口的整个生命周期里保持常显、不再 hide。
        builder
            .visible(false)
            .build()
            .map_err(|e| format!("创建壁纸窗口 {label} 失败: {:?}", e))
    }

    /// 销毁 `label` 的窗口本体（不存在则只撤销 ready 标记）。调用前先把它的 [`Slot`] 从表里摘掉并丢弃
    /// （看门狗随之停止）。
    fn destroy_window(&self, label: &str) -> Result<(), String> {
        let result = match self.app.get_webview_window(label) {
            Some(window) => {
                // 窗口挂载时被改成了 WorkerW 的子窗口（WS_CHILD + 改过的扩展样式），先解绑再销毁。
                #[cfg(target_os = "windows")]
                if let Err(error) = tauri_plugin_wemt::detach_window(&window) {
                    tracing::warn!("解绑桌面窗口失败，仍将销毁窗口: {error}");
                }
                // `destroy()` 而非 `close()`：这是程序化拆除，不是「请求关闭」。
                // `close()` 会走 CloseRequested 事件，可被 `api.prevent_close()` 拦下
                // （`lib.rs` 已对 `crawler-*` 这么做）——一旦哪天拦截条件放宽到本窗口，
                // 窗口就关不掉，而「窗口存在 ⟺ mode==window ∧ !disabled」会**静默**失效。
                // 仓库内其他程序化销毁（surf / startup）也都用 `destroy()`。
                window
                    .destroy()
                    .map_err(|e| format!("销毁壁纸窗口 {label} 失败: {:?}", e))
            }
            None => Ok(()),
        };
        // Linux：摘掉帧接收器（通常已随 WallpaperWindow 丢弃摘掉）并撤销离屏登记，label 复用时由下次建窗重新登记
        #[cfg(target_os = "linux")]
        {
            tauri_runtime_kbcef::set_offscreen_frame_sink(label, None);
            tauri_runtime_kbcef::unregister_offscreen(label);
        }
        // ready 标记按 label 记在进程级静态里、label 会复用，必须随窗口一起撤销，否则下次用这个 label
        // 重建时 wait_ready 会立刻返回，挂载会打在一个前端尚未加载的新窗口上。
        WallpaperWindow::<R>::reset_ready(label);
        result
    }

    /// 建窗或挂载失败：把登记的 slot 摘掉、窗口销毁，不留半成品。
    fn discard(&self, label: &str) {
        let slot = self.lock_slots().remove(label);
        drop(slot);
        if let Err(e) = self.destroy_window(label) {
            tracing::warn!("{e}");
        }
    }

    /// 把窗口集合对齐到 `layout`。调用方持有 `active` 锁。部分窗口失败时其余窗口照常对齐，返回第一个错误。
    fn align(
        &self,
        layout: &Layout,
        #[cfg(target_os = "linux")] session_gen: u64,
    ) -> Result<(), String> {
        let mut plans = plan_windows(layout);
        if plans.len() > WALLPAPER_LABELS.len() {
            tracing::warn!(
                "在线显示器 {} 块，超过壁纸窗口上限 {}：只给前 {} 块开窗口",
                plans.len(),
                WALLPAPER_LABELS.len(),
                WALLPAPER_LABELS.len()
            );
            plans.truncate(WALLPAPER_LABELS.len());
        }

        // 第一步（持表锁）：摘掉屏已不在的窗口，更新留下的窗口的屏与布置。
        let mut removed = Vec::new();
        let mut moved: Vec<(String, ScreenInfo)> = Vec::new();
        let mut reassigned: Vec<(String, WindowAssignment)> = Vec::new();
        let create: Vec<WindowPlan> = {
            let mut slots = self.lock_slots();
            let current: Vec<(String, Option<String>)> = slots
                .iter()
                .map(|(label, slot)| {
                    (
                        label.clone(),
                        slot.screen.as_ref().map(|screen| screen.id.clone()),
                    )
                })
                .collect();
            let diff = diff_windows(&current, &plans);
            for label in diff.remove {
                if let Some(slot) = slots.remove(&label) {
                    removed.push((label, slot));
                }
            }
            for (label, index) in diff.keep {
                let plan = &plans[index];
                let Some(slot) = slots.get_mut(&label) else {
                    continue;
                };
                if slot.screen != plan.screen {
                    slot.screen = plan.screen.clone();
                    if let Some(screen) = &plan.screen {
                        moved.push((label.clone(), screen.clone()));
                    }
                }
                if slot.assignment != plan.assignment {
                    slot.assignment = plan.assignment.clone();
                    reassigned.push((label, plan.assignment.clone()));
                }
            }
            diff.create
                .into_iter()
                .map(|index| plans[index].clone())
                .collect()
        };

        // 第二步（不持表锁，下面的窗口接口会同步等主线程）：销毁、重铺、推新布置。
        let mut first_error: Option<String> = None;
        for (label, slot) in removed {
            tracing::info!("壁纸窗口 {label} 的显示器已不在线，销毁");
            // 丢弃 WallpaperWindow：ping 看门狗随之停止
            drop(slot);
            if let Err(e) = self.destroy_window(&label) {
                tracing::warn!("{e}");
                first_error.get_or_insert(e);
            }
        }
        for (label, screen) in moved {
            // Windows 目前没有显示器枚举，窗口不绑定屏，走不到这里；有了枚举之后在这里按新矩形重挂
            #[cfg(target_os = "windows")]
            let _ = (label, screen);
            // Linux：离屏视图换尺寸，PipeWire 流在下一帧按新尺寸重新协商；普通窗口由 Shell 扩展跟着屏铺
            #[cfg(target_os = "linux")]
            if !self.is_offscreen() {
                let _ = (label, screen);
            } else if let Err(e) = tauri_runtime_kbcef::resize_offscreen(
                &label,
                tauri_runtime_kbcef::OffscreenGeometry {
                    width: screen.width,
                    height: screen.height,
                    scale_factor: screen.scale,
                },
            ) {
                tracing::warn!("壁纸窗口 {label} 换尺寸失败: {e}");
                first_error.get_or_insert(e);
            }
            #[cfg(target_os = "macos")]
            if let Some(window) = self.app.get_webview_window(&label) {
                tracing::debug!(
                    "壁纸窗口 {label} 的显示器矩形变了，重新铺放到 {}x{}@({},{})",
                    screen.width,
                    screen.height,
                    screen.x,
                    screen.y
                );
                if let Err(e) = WallpaperWindow::place(&window, &screen) {
                    tracing::warn!("重新铺放壁纸窗口 {label} 失败: {e}");
                    first_error.get_or_insert(e);
                }
            }
        }
        for (label, assignment) in reassigned {
            tracing::debug!(
                "壁纸窗口 {label} 的布置变为 {}（出声 {}）",
                assignment.target_id,
                assignment.audible
            );
            if let Err(e) = self
                .app
                .emit_to(label.as_str(), ASSIGNMENT_EVENT, &assignment)
            {
                tracing::warn!("向壁纸窗口 {label} 推送布置失败: {e}");
            }
        }

        // 第三步：缺的窗口先全部建出来（各自的页面并行加载），再逐个等就绪、挂载。
        let mut built: Vec<(&'static str, WindowPlan, WebviewWindow<R>)> = Vec::new();
        for plan in create {
            // 先登记布置再建窗：页面初始化时就来取布置，早于它报告就绪。
            // 正在销毁、还没从 Tauri 的窗口表里消失的 label 也算占用。
            let label = {
                let mut slots = self.lock_slots();
                let free = WALLPAPER_LABELS.iter().copied().find(|label| {
                    !slots.contains_key(*label) && self.app.get_webview_window(label).is_none()
                });
                if let Some(label) = free {
                    slots.insert(
                        label.to_string(),
                        Slot {
                            window: None,
                            screen: plan.screen.clone(),
                            assignment: plan.assignment.clone(),
                        },
                    );
                }
                free
            };
            let Some(label) = label else {
                let e = "没有空闲的壁纸窗口 label".to_string();
                tracing::warn!("{e}");
                first_error.get_or_insert(e);
                continue;
            };
            tracing::info!(
                "新建壁纸窗口 {label}: 显示器 {}，目标 {}，出声 {}",
                plan.screen_id().unwrap_or("(未知，铺主屏)"),
                plan.assignment.target_id,
                plan.assignment.audible
            );
            match self.create_window(label, plan.screen.as_ref()) {
                Ok(window) => built.push((label, plan, window)),
                Err(e) => {
                    tracing::warn!("{e}");
                    self.discard(label);
                    first_error.get_or_insert(e);
                }
            }
        }
        for (label, plan, window) in built {
            let mut wallpaper_window = WallpaperWindow::new(window);
            // 挂到桌面层。内部会先等前端 ready 再动窗口句柄，并记下窗口句柄。
            let mount_res = {
                #[cfg(target_os = "linux")]
                {
                    wallpaper_window.mount(plan.screen.as_ref(), self.linux_backend, session_gen)
                }
                #[cfg(not(target_os = "linux"))]
                {
                    wallpaper_window.mount(plan.screen.as_ref())
                }
            };
            match mount_res {
                Ok(()) => {
                    if let Some(slot) = self.lock_slots().get_mut(label) {
                        slot.window = Some(wallpaper_window);
                    }
                }
                Err(e) => {
                    tracing::warn!("挂载壁纸窗口 {label} 失败: {e}");
                    drop(wallpaper_window);
                    self.discard(label);
                    first_error.get_or_insert(e);
                }
            }
        }

        first_error.map_or(Ok(()), Err)
    }
}

#[async_trait]
impl<R: Runtime> WallpaperManager for WindowWallpaperManager<R> {
    fn supported_styles(&self, _display: DisplayMode) -> Vec<WallpaperOption> {
        style_options(&["fill", "fit", "stretch", "center", "tile"])
    }

    fn supported_transitions(&self, _display: DisplayMode) -> Vec<WallpaperOption> {
        transition_options(
            &["none", "fade", "slide", "zoom"],
            "settings.transitionNone",
        )
    }

    fn unavailable_reason(&self, display: DisplayMode) -> Option<&'static str> {
        match display {
            DisplayMode::Multiple => None,
            // 跨屏拼接要每个窗口只露出并集画面的一块，并让视频、场景跨窗口对齐，暂不支持
            DisplayMode::Span => Some("settings.displayModeSpanWindow"),
            // 逐屏独立要知道有哪些屏：目前只有 macOS 有显示器枚举
            DisplayMode::Single => {
                (!cfg!(target_os = "macos")).then_some("settings.displayModeLater")
            }
        }
    }

    async fn set_wallpaper(
        &self,
        _file_path: &str,
        _style: &str,
        _transition: &str,
        _placement: &Placement,
    ) -> Result<(), String> {
        // 窗口在 init() / reconcile() 时已挂载且常显。图片 / 视频 / 网页 / 场景壁纸都由壁纸页面按自己的布置
        // 监听 setting-change 自驱动渲染（样式由页面铺放，场景交给宿主，对网页壁纸不生效；过渡同样由页面做），
        // 桌面鼠标由 iframe 自己登记，后端没有要做的事。
        self.warn_if_window_missing("set_wallpaper");
        Ok(())
    }

    fn reconcile(&self) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        let mut active = self.lock_active();
        #[cfg(not(target_os = "linux"))]
        let active = self.lock_active();
        if !active.enabled {
            // 不在窗口模式（或壁纸关着）：窗口不该存在，屏幕变化与本后端无关
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            if self.lock_slots().is_empty() {
                // 例如此前连续断连停机后由布局重排重新拉起，重置断连计数。
                active.consecutive_disconnect_recoveries = 0;
            }
        }
        #[cfg(target_os = "linux")]
        let session_gen = active.generation;
        self.align(
            &self.current_layout(),
            #[cfg(target_os = "linux")]
            session_gen,
        )
    }

    fn window_assignment(&self, label: &str) -> Option<WindowAssignment> {
        self.lock_slots()
            .get(label)
            .map(|slot| slot.assignment.clone())
    }

    fn cleanup(&self) -> Result<(), String> {
        // 离开 window 模式：销毁窗口，而不是藏起来。窗口挂载时被改成了 WorkerW 的
        // 子窗口（WS_CHILD + 改过的扩展样式），留着它下次只会在一个已被改过的窗口上
        // 再挂一次。
        let mut active = self.lock_active();
        active.enabled = false;
        active.generation = active.generation.wrapping_add(1).max(1);
        #[cfg(target_os = "linux")]
        {
            active.consecutive_disconnect_recoveries = 0;
        }
        // 丢弃全部 WallpaperWindow：ping 看门狗随之停止（`Pinger` 的 Drop）。
        let slots = std::mem::take(&mut *self.lock_slots());
        drop(slots);
        // 池里每个 label 都查一遍，而不只是在册的：异常路径留下的窗口也一并销毁，不留孤儿。
        let mut first_error = None;
        for label in WALLPAPER_LABELS {
            if let Err(e) = self.destroy_window(label) {
                tracing::warn!("{e}");
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn init(&self) -> Result<(), String> {
        let mut active = self.lock_active();
        if !active.enabled {
            tracing::debug!("初始化窗口模式壁纸管理器");
            active.enabled = true;
            active.generation = active.generation.wrapping_add(1).max(1);
            #[cfg(target_os = "linux")]
            {
                active.consecutive_disconnect_recoveries = 0;
            }
        }
        #[cfg(target_os = "linux")]
        let session_gen = active.generation;
        // 已在窗口模式时等同于一次对齐（幂等）：窗口都在就什么都不做。
        self.align(
            &self.current_layout(),
            #[cfg(target_os = "linux")]
            session_gen,
        )
    }

    #[cfg(target_os = "linux")]
    fn restart_if_active(&self) -> Result<(), String> {
        WindowWallpaperManager::restart_if_active(self)
    }

    #[cfg(target_os = "linux")]
    fn recover_layer_shell(
        &self,
        expected_gen: u64,
        label: &str,
        health: &crate::wallpaper::manager::layer_shell::surface::SinkHealth,
        disable_dmabuf: bool,
        reason: Option<&str>,
    ) -> Result<(), String> {
        WindowWallpaperManager::recover_layer_shell(
            self,
            expected_gen,
            label,
            health,
            disable_dmabuf,
            reason,
        )
    }
}

#[cfg(target_os = "linux")]
impl<R: Runtime> WindowWallpaperManager<R> {
    /// 若窗口管理器仍处于激活态，销毁全部现有壁纸窗口并按当前布局原地重建。
    pub fn restart_if_active(&self) -> Result<(), String> {
        let mut active = self.lock_active();
        if !active.enabled {
            return Ok(());
        }
        active.generation = active.generation.wrapping_add(1).max(1);
        let session_gen = active.generation;
        let slots = std::mem::take(&mut *self.lock_slots());
        drop(slots);
        for label in WALLPAPER_LABELS {
            if let Err(e) = self.destroy_window(label) {
                tracing::warn!("{e}");
            }
        }
        self.align(&self.current_layout(), session_gen)
    }

    /// 插件模式（PipeWire 推流）的零帧看门狗到点：壁纸窗口 `label` 开始推流后一帧都没收到（CEF 的共享纹理采集第一帧就分配
    /// 不到缓冲、永久停止）。关掉本会话的共享纹理采集，按当前布局原地重建全部壁纸窗口（离屏 browser 改走 `OnPaint` 共享内存）。
    /// 代数不符（窗口已重建过）、壁纸已关、不是 PipeWire 后端、共享纹理已被关掉过时什么都不做。
    pub fn recover_offscreen_dmabuf(&self, expected_gen: u64, label: &str) -> Result<(), String> {
        let mut active = self.lock_active();
        if self.linux_backend != LinuxBackend::PipeWire
            || !active.enabled
            || active.generation != expected_gen
        {
            tracing::debug!(
                "忽略过期的离屏零帧恢复请求（label={label}, expected_gen={expected_gen}, current_gen={}, enabled={}）",
                active.generation,
                active.enabled
            );
            return Ok(());
        }
        if !super::plasma::pipewire::disable_dmabuf_for_session() {
            return Ok(());
        }
        tracing::warn!(
            "壁纸窗口 {label} 开始推流后 {} s 内没有收到一帧（共享纹理离屏采集没有出帧），本会话改走共享内存并重建壁纸窗口",
            wallpaper_window::FIRST_FRAME_TIMEOUT.as_secs()
        );
        active.generation = active.generation.wrapping_add(1).max(1);
        let session_gen = active.generation;
        let slots = std::mem::take(&mut *self.lock_slots());
        drop(slots);
        for slot_label in WALLPAPER_LABELS {
            if let Err(e) = self.destroy_window(slot_label) {
                tracing::warn!("{e}");
            }
        }
        self.align(&self.current_layout(), session_gen)
    }

    /// 持有管理器生命周期锁后实时重检 sink 身份与健康状态，再决定是否禁用 dmabuf、重建或拆除死连接窗口。
    pub fn recover_layer_shell(
        &self,
        expected_gen: u64,
        label: &str,
        health: &crate::wallpaper::manager::layer_shell::surface::SinkHealth,
        disable_dmabuf: bool,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let mut active = self.lock_active();
        let is_current_sink = self
            .lock_slots()
            .get(label)
            .and_then(|slot| slot.window.as_ref())
            .and_then(|w| w.layer_shell_sink_id())
            == Some(health.sink_id());
        if !evaluate_recovery_under_active_lock(
            &active,
            expected_gen,
            is_current_sink,
            health,
            disable_dmabuf,
        ) {
            tracing::debug!(
                "忽略过期或已恢复的 layer-shell 恢复请求（label={}, sink_id={}, is_current={}, expected_gen={}, current_gen={}, enabled={}, cancelled={}, disable_dmabuf={}, frames_published={}, unrecoverable={}）",
                label,
                health.sink_id(),
                is_current_sink,
                expected_gen,
                active.generation,
                active.enabled,
                health.is_cancelled(),
                disable_dmabuf,
                health.frames_published(),
                health.dmabuf_unrecoverable()
            );
            return Ok(());
        }

        if disable_dmabuf {
            if !super::plasma::pipewire::disable_dmabuf_for_session() {
                return Ok(());
            }
            active.consecutive_disconnect_recoveries = 0;
        } else {
            let reason_text = reason.unwrap_or("未知 Wayland 错误");
            let healthy_dur = health.healthy_duration(std::time::Instant::now());
            let (allow, next_count) =
                decide_disconnect_recovery(active.consecutive_disconnect_recoveries, healthy_dur);
            if !allow {
                active.generation = active.generation.wrapping_add(1).max(1);
                let slots = std::mem::take(&mut *self.lock_slots());
                drop(slots);
                for slot_label in WALLPAPER_LABELS {
                    if let Err(e) = self.destroy_window(slot_label) {
                        tracing::warn!("{e}");
                    }
                }
                let err_msg = format!(
                    "layer-shell 连接连续异常，已停止自动重建（可在设置中关闭再开启壁纸重新启用）: {reason_text}"
                );
                tracing::error!("{err_msg}");
                return Err(err_msg);
            }
            active.consecutive_disconnect_recoveries = next_count;
            tracing::warn!("layer-shell 意外断开，尝试原地重建一次: {reason_text}");
        }

        active.generation = active.generation.wrapping_add(1).max(1);
        let session_gen = active.generation;
        let slots = std::mem::take(&mut *self.lock_slots());
        drop(slots);
        for slot_label in WALLPAPER_LABELS {
            if let Err(e) = self.destroy_window(slot_label) {
                tracing::warn!("{e}");
            }
        }
        self.align(&self.current_layout(), session_gen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wallpaper::manager::compute_layout;

    fn screen(id: &str, primary: bool, x: i32, y: i32) -> ScreenInfo {
        ScreenInfo {
            id: id.to_string(),
            name: None,
            x,
            y,
            width: 1920,
            height: 1080,
            pixel_width: 1920,
            pixel_height: 1080,
            scale: 1.0,
            primary,
        }
    }

    /// (屏 id, 目标 id, 是否出声)
    fn summary(plans: &[WindowPlan]) -> Vec<(Option<&str>, &str, bool)> {
        plans
            .iter()
            .map(|plan| {
                (
                    plan.screen_id(),
                    plan.assignment.target_id.as_str(),
                    plan.assignment.audible,
                )
            })
            .collect()
    }

    fn current(windows: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        windows
            .iter()
            .map(|(label, screen)| (label.to_string(), screen.map(str::to_string)))
            .collect()
    }

    #[test]
    fn multiple_gives_every_screen_the_same_target_and_only_primary_is_audible() {
        // 主屏不在列表第一位也照样只有它出声，且排到最前
        let screens = [screen("side", false, -1920, 0), screen("main", true, 0, 0)];
        let layout = compute_layout(DisplayMode::Multiple, &screens, None);
        assert_eq!(
            summary(&plan_windows(&layout)),
            vec![
                (Some("main"), "multiple", true),
                (Some("side"), "multiple", false)
            ]
        );
    }

    #[test]
    fn multiple_without_a_primary_flag_lets_the_first_screen_speak() {
        let screens = [screen("a", false, 0, 0), screen("b", false, 1920, 0)];
        let layout = compute_layout(DisplayMode::Multiple, &screens, None);
        assert_eq!(
            summary(&plan_windows(&layout)),
            vec![
                (Some("a"), "multiple", true),
                (Some("b"), "multiple", false)
            ]
        );
    }

    #[test]
    fn single_gives_each_screen_its_own_audible_target() {
        let screens = [
            screen("main", true, 0, 0),
            screen("right", false, 1920, 0),
            screen("left", false, -1920, 0),
        ];
        // 默认屏是 right：布局里它排第一，窗口表仍按屏的顺序（主屏第一，其余 (y, x)）
        let layout = compute_layout(DisplayMode::Single, &screens, Some("right"));
        assert_eq!(layout.default_target, "screen:right");
        assert_eq!(
            summary(&plan_windows(&layout)),
            vec![
                (Some("main"), "screen:main", true),
                (Some("left"), "screen:left", true),
                (Some("right"), "screen:right", true),
            ]
        );
    }

    #[test]
    fn no_screen_info_degrades_to_one_unbound_window() {
        // 没有显示器枚举的平台：multiple 与（回落后的）single 都是一个不绑定屏的窗口
        for mode in [DisplayMode::Multiple, DisplayMode::Single] {
            let layout = compute_layout(mode, &[], None);
            assert_eq!(
                summary(&plan_windows(&layout)),
                vec![(None, "multiple", true)]
            );
        }
    }

    #[test]
    fn span_has_no_windows() {
        let layout = compute_layout(DisplayMode::Span, &[screen("main", true, 0, 0)], None);
        assert!(plan_windows(&layout).is_empty());
    }

    #[test]
    fn more_screens_than_labels_are_all_planned() {
        // 截到 label 池大小并告警是对齐时做的，窗口表本身不截
        let screens: Vec<ScreenInfo> = (0..10)
            .map(|index| screen(&format!("s{index}"), index == 0, index * 1920, 0))
            .collect();
        let layout = compute_layout(DisplayMode::Single, &screens, None);
        let plans = plan_windows(&layout);
        assert_eq!(plans.len(), 10);
        assert!(plans.len() > WALLPAPER_LABELS.len());
        assert_eq!(plans[0].screen_id(), Some("s0"));
    }

    #[test]
    fn same_screens_keep_their_windows_whatever_the_assignment() {
        let screens = [screen("main", true, 0, 0), screen("side", false, 1920, 0)];
        let existing = current(&[("wallpaper", Some("main")), ("wallpaper-1", Some("side"))]);
        // multiple → single：屏没变，窗口一个都不动
        for mode in [DisplayMode::Multiple, DisplayMode::Single] {
            let plans = plan_windows(&compute_layout(mode, &screens, None));
            let diff = diff_windows(&existing, &plans);
            assert_eq!(diff.remove, Vec::<String>::new());
            assert_eq!(diff.create, Vec::<usize>::new());
            assert_eq!(
                diff.keep,
                vec![("wallpaper".to_string(), 0), ("wallpaper-1".to_string(), 1)]
            );
        }
    }

    #[test]
    fn windows_follow_screens_by_id_not_by_position() {
        // 副屏挪到了主屏左边（窗口表里顺序不变，矩形变了）：按屏 id 仍对上原窗口
        let screens = [screen("main", true, 0, 0), screen("side", false, -1920, 0)];
        let plans = plan_windows(&compute_layout(DisplayMode::Multiple, &screens, None));
        // label 与屏的对应故意是反的：对齐不按序号重新分配
        let existing = current(&[("wallpaper", Some("side")), ("wallpaper-1", Some("main"))]);
        let diff = diff_windows(&existing, &plans);
        assert_eq!(
            diff.keep,
            vec![("wallpaper".to_string(), 1), ("wallpaper-1".to_string(), 0)]
        );
        assert!(diff.remove.is_empty() && diff.create.is_empty());
    }

    #[test]
    fn unplugged_screen_loses_its_window_and_a_new_screen_gets_one() {
        let existing = current(&[("wallpaper", Some("main")), ("wallpaper-1", Some("side"))]);
        // 拔掉 side
        let plans = plan_windows(&compute_layout(
            DisplayMode::Single,
            &[screen("main", true, 0, 0)],
            None,
        ));
        let diff = diff_windows(&existing, &plans);
        assert_eq!(diff.remove, vec!["wallpaper-1".to_string()]);
        assert_eq!(diff.keep, vec![("wallpaper".to_string(), 0)]);
        assert!(diff.create.is_empty());

        // 再接上另一块屏 other：主屏窗口保留，other 新建
        let plans = plan_windows(&compute_layout(
            DisplayMode::Single,
            &[screen("main", true, 0, 0), screen("other", false, 1920, 0)],
            None,
        ));
        let diff = diff_windows(&current(&[("wallpaper", Some("main"))]), &plans);
        assert!(diff.remove.is_empty());
        assert_eq!(diff.keep, vec![("wallpaper".to_string(), 0)]);
        assert_eq!(diff.create, vec![1]);
    }

    #[test]
    fn empty_table_creates_every_window_and_empty_plan_removes_all() {
        let screens = [screen("main", true, 0, 0), screen("side", false, 1920, 0)];
        let plans = plan_windows(&compute_layout(DisplayMode::Multiple, &screens, None));
        assert_eq!(diff_windows(&[], &plans).create, vec![0, 1]);

        let existing = current(&[("wallpaper", Some("main")), ("wallpaper-1", Some("side"))]);
        let diff = diff_windows(&existing, &[]);
        assert_eq!(
            diff.remove,
            vec!["wallpaper".to_string(), "wallpaper-1".to_string()]
        );
        assert!(diff.keep.is_empty() && diff.create.is_empty());
    }

    #[test]
    fn unbound_window_matches_only_the_unbound_plan() {
        // 没有屏幕信息时的那一个窗口：布局不变就保留
        let plans = plan_windows(&compute_layout(DisplayMode::Multiple, &[], None));
        let diff = diff_windows(&current(&[("wallpaper", None)]), &plans);
        assert_eq!(diff.keep, vec![("wallpaper".to_string(), 0)]);
        assert!(diff.remove.is_empty() && diff.create.is_empty());
        // 之后有了屏幕信息：不绑定屏的窗口换成按屏的窗口
        let plans = plan_windows(&compute_layout(
            DisplayMode::Multiple,
            &[screen("main", true, 0, 0)],
            None,
        ));
        let diff = diff_windows(&current(&[("wallpaper", None)]), &plans);
        assert_eq!(diff.remove, vec!["wallpaper".to_string()]);
        assert_eq!(diff.create, vec![0]);
    }

    #[test]
    fn assignment_serializes_as_camel_case() {
        let value = serde_json::to_value(WindowAssignment {
            target_id: "screen:a".into(),
            audible: false,
        })
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "targetId": "screen:a", "audible": false })
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn layer_shell_recovery_rejects_stale_cancelled_or_healthy_instances() {
        // 正常活跃同代际且尚未发布任何帧：允许降级重建
        assert!(should_apply_layer_shell_recovery(
            true, 2, 2, true, false, true, 0, false
        ));
        // 已停用、代际不匹配或当前槽位已换新 sink：拒绝旧回调误伤新窗口
        assert!(!should_apply_layer_shell_recovery(
            false, 2, 2, true, false, true, 0, false
        ));
        assert!(!should_apply_layer_shell_recovery(
            true, 3, 2, true, false, true, 0, false
        ));
        assert!(!should_apply_layer_shell_recovery(
            true, 2, 2, false, false, true, 0, false
        ));
        // Sink 已被 shutdown 取消：拒绝
        assert!(!should_apply_layer_shell_recovery(
            true, 2, 2, true, true, true, 0, false
        ));
        // 在迟到窗口内首帧已健康发布：拒绝误禁用 dmabuf
        assert!(!should_apply_layer_shell_recovery(
            true, 2, 2, true, false, true, 1, false
        ));
        // 连续 EGL 导入/读回不可恢复失败时，即使曾发过帧也允许降级
        assert!(should_apply_layer_shell_recovery(
            true, 2, 2, true, false, true, 1, true
        ));
        // Wayland 连接意外断开：活跃同代际允许恢复处理
        assert!(should_apply_layer_shell_recovery(
            true, 2, 2, true, false, false, 5, false
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn layer_shell_recovery_blocks_on_active_lock_and_observes_late_first_frame() {
        let active = std::sync::Arc::new(Mutex::new(ActiveState {
            enabled: true,
            generation: 1,
            consecutive_disconnect_recoveries: 0,
        }));
        let health = crate::wallpaper::manager::layer_shell::surface::SinkHealth::new_for_test();
        let entered_lock_wait = std::sync::Arc::new(std::sync::Barrier::new(2));

        let active_guard = active.lock().unwrap();
        assert_eq!(health.frames_published(), 0);

        let worker = {
            let active = active.clone();
            let health = health.clone();
            let entered = entered_lock_wait.clone();
            std::thread::spawn(move || {
                entered.wait();
                let guard = active.lock().unwrap();
                evaluate_recovery_under_active_lock(&guard, 1, true, &health, true)
            })
        };

        entered_lock_wait.wait();
        // 线程正在阻塞等 active 锁时，模拟首帧迟到发布成功；随后放锁应由锁内实时校验拒绝降级。
        health.test_record_published(std::time::Instant::now());
        drop(active_guard);

        let should_recover = worker.join().unwrap();
        assert!(!should_recover);

        // 若随后同一健康对象发生连续不可恢复 readback 失败，锁内重检也仍能放行降级。
        health.test_set_unrecoverable(true);
        let guard = active.lock().unwrap();
        assert!(evaluate_recovery_under_active_lock(
            &guard, 1, true, &health, true
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn disconnect_recovery_resets_after_healthy_run_and_caps_rapid_failures() {
        // 首次断连允许恢复并计 1
        assert_eq!(
            decide_disconnect_recovery(0, std::time::Duration::ZERO),
            (true, 1)
        );
        // 短时间内再次断连（未达健康窗口）直接拦截停止
        assert_eq!(
            decide_disconnect_recovery(1, std::time::Duration::from_secs(10)),
            (false, 1)
        );
        // 持续健康运行达到重置阈值后，新发断连可清零计数并允许再次恢复
        assert_eq!(
            decide_disconnect_recovery(1, DISCONNECT_RECOVERY_RESET_AFTER),
            (true, 1)
        );
    }
}
