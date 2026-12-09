// 系统托盘模块（kabegame）
// 仅在非移动端平台编译

use governor::{Quota, RateLimiter};
use kabegame_core::settings::Settings;
use kabegame_i18n::t;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    menu::{
        CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem,
        Submenu,
    },
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Runtime,
};

use crate::startup;
use crate::wallpaper::manager::{
    is_rendered_wallpaper_mode, DisplayMode, WallpaperController, WallpaperOption,
    WALLPAPER_CONTROLLER,
};
use kabegame_core::settings::WallpaperTargetConfig;

type DefaultDirectRateLimiter = RateLimiter<
    governor::state::NotKeyed,
    governor::state::InMemoryState,
    governor::clock::DefaultClock,
    governor::middleware::NoOpMiddleware,
>;

const TRAY_ID: &str = "main";

/// 托盘从无到有、或建托盘失败时发给前端的事件：`{ available }`（前端 `stores/app.ts` 的 `trayAvailable`）
pub const TRAY_AVAILABLE_CHANGE_EVENT: &str = "tray-available-change";
/// 没有托盘时主窗口被关闭（关闭按钮、Alt+F4），发给主窗口页面：由页面问要不要退出（`services/mainWindowClose.ts`）
pub const MAIN_WINDOW_CLOSE_REQUESTED_EVENT: &str = "main-window-close-requested";

/// 这台桌面上托盘有没有地方显示，有才建托盘。
///
/// Windows / macOS 恒有（通知区 / 菜单栏）。Linux 要桌面提供：StatusNotifierItem 的登记服务
/// （`org.kde.StatusNotifierWatcher`：KDE、XFCE、Cinnamon、装了 AppIndicator 扩展的 GNOME），或者 X11 会话里的 XEmbed 托盘
/// （i3bar、tint2 这类只认老协议的面板，libayatana 没找到登记服务时退回它）。原版 GNOME 两样都没有：建了托盘也没人显示，
/// 关闭主窗口后就找不到退出的地方，所以不建，关闭时改由前端问要不要退出。
///
/// 启动一开始（[`detect_tray_host`]）就定下来，托盘本身到 `init_post` 才建：启动页阶段关闭主窗口也按它判断。
/// 之后托盘服务出现了（Linux，[`linux_host::watch_for_host`]）或者托盘没建成，跟着改并发 [`TRAY_AVAILABLE_CHANGE_EVENT`]。
static TRAY_AVAILABLE: AtomicBool = AtomicBool::new(false);

/// 托盘有没有地方显示（见 [`TRAY_AVAILABLE`]）
pub fn tray_available() -> bool {
    TRAY_AVAILABLE.load(Ordering::Acquire)
}

fn set_tray_available<R: Runtime>(app: &AppHandle<R>, available: bool) {
    if TRAY_AVAILABLE.swap(available, Ordering::AcqRel) != available {
        if let Err(e) = app.emit(
            TRAY_AVAILABLE_CHANGE_EVENT,
            serde_json::json!({ "available": available }),
        ) {
            tracing::warn!("发送托盘可用性变化失败: {}", e);
        }
    }
}

/// 启动一开始（`init_pre`，主线程）调一次：桌面有没有地方显示托盘。
/// 在一条普通线程里查（zbus 的阻塞接口不能在带 tokio 运行时的线程上用），最多等 2 s，超时按没有处理
/// （Linux 上随后盯着登记服务，出现了再建）。
pub fn detect_tray_host() {
    #[cfg(target_os = "linux")]
    let available = {
        let (sender, receiver) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("tray-host-detect".into())
            .spawn(move || {
                let _ = sender.send(linux_host::present());
            });
        match spawned {
            Ok(_) => receiver
                .recv_timeout(Duration::from_secs(2))
                .unwrap_or_else(|_| {
                    tracing::warn!("检测托盘环境超时，先按没有托盘处理");
                    false
                }),
            Err(e) => {
                tracing::warn!("起不来检测托盘环境的线程: {}", e);
                false
            }
        }
    };
    #[cfg(not(target_os = "linux"))]
    let available = true;
    TRAY_AVAILABLE.store(available, Ordering::Release);
    if !available {
        tracing::info!("这台桌面没有托盘（没有 StatusNotifier 登记服务，也没有 XEmbed 托盘），不建托盘；关闭主窗口时问要不要退出");
    }
}

/// `init_post`（主线程）调：有托盘环境才建托盘，没建成就改成没有托盘。
/// Linux 上没有托盘环境时盯着登记服务，它后来出现（启用了 AppIndicator 扩展、面板比开机自启的 Kabegame 起得晚）再建。
pub fn setup_tray_if_available<R: Runtime>(app: AppHandle<R>) {
    if tray_available() {
        if !setup_tray(app.clone()) {
            set_tray_available(&app, false);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    linux_host::watch_for_host(app);
}

/// 主窗口要关闭（关闭按钮、Alt+F4、红绿灯）时做什么
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainWindowClose {
    /// 有托盘：只隐藏，应用留在后台，从托盘找回、退出
    Hide,
    /// 没有托盘、主界面已经起来：交给页面问要不要退出（发 [`MAIN_WINDOW_CLOSE_REQUESTED_EVENT`]）
    Ask,
    /// 没有托盘、还在启动页：主界面还没起来、问不了，直接退出
    Exit,
}

/// 主窗口关闭时的去向：有托盘才隐藏；没有托盘时主界面起来了就问，还在启动页就退出
pub fn main_window_close_action(tray_available: bool, startup_ready: bool) -> MainWindowClose {
    if tray_available {
        MainWindowClose::Hide
    } else if startup_ready {
        MainWindowClose::Ask
    } else {
        MainWindowClose::Exit
    }
}
const TRAY_CLICK_DEBOUNCE_MS: u64 = 500; // 500ms 防抖

/// 托盘菜单里会引起壁纸段变化的设置键（`setting-change` 里带到任一个就重排壁纸段）。
/// 显示方式与过渡在 `wallpaperTargets` 里，它每换一张壁纸都会变；没变的项只是原地重写一遍。
pub const WALLPAPER_SECTION_KEYS: [&str; 7] = [
    "wallpaperEnabled",
    "wallpaperMode",
    "wallpaperDisplayMode",
    "wallpaperTargets",
    "wallpaperRotationEnabled",
    "wallpaperPaused",
    "wallpaperMuted",
];

/// 托盘菜单项的句柄（`app.manage`）。菜单只建一次，之后原地改：Linux 的 AppIndicator 后端设了菜单就换不掉，只能改内容。
///
/// 菜单的样子（壁纸段按状态增删，壁纸关着时整段不放）：
/// ```text
/// ✓ 打开壁纸
///   壁纸模式 ▸     ┐
///   显示器模式 ▸   │
///   显示方式 ▸     │ 子菜单少于两个选项时不放
///   过渡效果 ▸     │
///   ──────────     │ 壁纸段
/// ✓ 壁纸轮播       │
///   下一张壁纸     │
/// ✓ 暂停壁纸       │ 这两项只在 Kabegame 自渲染壁纸的模式（`is_rendered_wallpaper_mode`）放
/// ✓ 壁纸静音       ┘
///   ──────────
///   隐藏窗口 / 显示窗口
///   退出
/// ```
struct TrayMenuItems<R: Runtime> {
    menu: Menu<R>,
    wallpaper_enabled: CheckMenuItem<R>,
    wallpaper_mode: Submenu<R>,
    display_mode: Submenu<R>,
    style: Submenu<R>,
    transition: Submenu<R>,
    section_separator: PredefinedMenuItem<R>,
    rotation: CheckMenuItem<R>,
    next_wallpaper: MenuItem<R>,
    paused: CheckMenuItem<R>,
    muted: CheckMenuItem<R>,
    /// 显示方式、过渡效果两个子菜单现在显示的是哪个壁纸目标，点选项时改它。
    /// 逐屏独立下是同步时光标所在那块屏的目标（同「下一张壁纸」），其余显示器模式只有一个目标
    style_target: Mutex<Option<String>>,
    /// 显示 / 隐藏主窗口合成的一项，文字随主窗口当前状态
    toggle_window: MenuItem<R>,
    quit: MenuItem<R>,
    /// 切换项现在显示的是不是「隐藏窗口」；`None` 是还没设过（或语言变了），下次同步必写
    toggle_says_hide: Mutex<Option<bool>>,
}

impl<R: Runtime> TrayMenuItems<R> {
    /// 壁纸段的各项，按在菜单里的顺序
    fn wallpaper_section(&self) -> [&dyn IsMenuItem<R>; 9] {
        [
            &self.wallpaper_mode,
            &self.display_mode,
            &self.style,
            &self.transition,
            &self.section_separator,
            &self.rotation,
            &self.next_wallpaper,
            &self.paused,
            &self.muted,
        ]
    }
}

fn menu_err(e: tauri::Error) -> String {
    format!("托盘菜单操作失败: {}", e)
}

/// 用当前 locale 建托盘菜单，把菜单项句柄交给 `app.manage`，再按当前设置排好壁纸段
fn build_tray_menu<R: Runtime>(app: &AppHandle<R>) -> Result<Menu<R>, String> {
    let shown = main_window_shown(app);
    let wallpaper_enabled = CheckMenuItem::with_id(
        app,
        "wallpaper_enabled",
        t!("tray.wallpaperEnabled"),
        true,
        Settings::global().get_wallpaper_enabled(),
        None::<&str>,
    )
    .map_err(menu_err)?;
    let wallpaper_mode = Submenu::with_id(app, "wallpaper_mode", t!("tray.wallpaperMode"), true)
        .map_err(menu_err)?;
    let display_mode =
        Submenu::with_id(app, "display_mode", t!("tray.displayMode"), true).map_err(menu_err)?;
    let style =
        Submenu::with_id(app, "style", t!("tray.wallpaperStyle"), true).map_err(menu_err)?;
    let transition = Submenu::with_id(app, "transition", t!("tray.wallpaperTransition"), true)
        .map_err(menu_err)?;
    let section_separator = PredefinedMenuItem::separator(app).map_err(menu_err)?;
    // 几个勾选项的勾由 sync_wallpaper_section_now 按设置写
    let rotation = CheckMenuItem::with_id(
        app,
        "wallpaper_rotation",
        t!("tray.wallpaperRotation"),
        true,
        false,
        None::<&str>,
    )
    .map_err(menu_err)?;
    let paused = CheckMenuItem::with_id(
        app,
        "wallpaper_paused",
        t!("tray.wallpaperPaused"),
        true,
        false,
        None::<&str>,
    )
    .map_err(menu_err)?;
    let muted = CheckMenuItem::with_id(
        app,
        "wallpaper_muted",
        t!("tray.wallpaperMuted"),
        true,
        false,
        None::<&str>,
    )
    .map_err(menu_err)?;
    let next_wallpaper = MenuItem::with_id(
        app,
        "next_wallpaper",
        t!("tray.nextWallpaper"),
        true,
        None::<&str>,
    )
    .map_err(menu_err)?;
    let separator = PredefinedMenuItem::separator(app).map_err(menu_err)?;
    let toggle_window = MenuItem::with_id(
        app,
        "toggle_window",
        toggle_window_text(shown),
        true,
        None::<&str>,
    )
    .map_err(menu_err)?;
    let quit =
        MenuItem::with_id(app, "quit", t!("tray.quit"), true, None::<&str>).map_err(menu_err)?;

    // 壁纸段先不放，由 sync_wallpaper_section 按设置插到「打开壁纸」之后
    let menu = Menu::with_items(
        app,
        &[&wallpaper_enabled, &separator, &toggle_window, &quit],
    )
    .map_err(menu_err)?;

    app.manage(TrayMenuItems {
        menu: menu.clone(),
        wallpaper_enabled,
        wallpaper_mode,
        display_mode,
        style,
        transition,
        section_separator,
        rotation,
        next_wallpaper,
        paused,
        muted,
        style_target: Mutex::new(None),
        toggle_window,
        quit,
        toggle_says_hide: Mutex::new(Some(shown)),
    });
    sync_wallpaper_section_now(app)?;
    Ok(menu)
}

fn toggle_window_text(shown: bool) -> String {
    if shown {
        t!("tray.hideWindow").to_string()
    } else {
        t!("tray.showWindow").to_string()
    }
}

/// 主窗口此刻是不是「在显示」：存在、可见且没最小化。切换项按它决定是隐藏还是显示。
fn main_window_shown<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

/// 让切换项的文字跟上主窗口状态。`shown` 为 `Some` 时用调用方刚做完的结果（显示 / 隐藏之后
/// 原生窗口可能还在动画里，现查不准），`None` 时现查。没变就不改。托盘还没建时什么都不做。
pub fn sync_window_item<R: Runtime>(app: &AppHandle<R>, shown: Option<bool>) {
    let Some(items) = app.try_state::<TrayMenuItems<R>>() else {
        return;
    };
    let shown = shown.unwrap_or_else(|| main_window_shown(app));
    let mut says_hide = items
        .toggle_says_hide
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if *says_hide == Some(shown) {
        return;
    }
    if let Err(e) = items.toggle_window.set_text(toggle_window_text(shown)) {
        tracing::warn!("更新托盘「显示 / 隐藏窗口」文字失败: {}", e);
        return;
    }
    *says_hide = Some(shown);
}

/// 子菜单里的一个单选项
struct Choice {
    id: String,
    label: String,
    enabled: bool,
    checked: bool,
}

/// 能力表里的名字（i18n map）取当前语言，没有就取缺省（英文）
fn label_in(map: &serde_json::Value, locale: &str) -> String {
    map.get(locale)
        .or_else(|| map.get("default"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// 显示方式 / 过渡效果子菜单的选项：能力表当前组合列出的全部选项，`current` 打勾
fn option_choices(
    prefix: &str,
    options: &[WallpaperOption],
    current: &str,
    locale: &str,
) -> Vec<Choice> {
    options
        .iter()
        .map(|option| Choice {
            id: format!("{prefix}:{}", option.value),
            label: label_in(&option.label, locale),
            enabled: true,
            checked: option.value == current,
        })
        .collect()
}

/// 把子菜单的选项换成 `choices`：选项（id 与顺序）没变时原地改文字、可用与勾选，变了就清空重建。
/// muda 点勾选项时会自己翻勾，每次同步都要按设置写回去。
fn refill_choices<R: Runtime>(
    app: &AppHandle<R>,
    submenu: &Submenu<R>,
    choices: &[Choice],
) -> Result<(), String> {
    let existing = submenu.items().map_err(menu_err)?;
    let same_ids = existing.len() == choices.len()
        && existing
            .iter()
            .zip(choices)
            .all(|(item, choice)| item.id().0 == choice.id);
    if same_ids {
        for (item, choice) in existing.iter().zip(choices) {
            if let MenuItemKind::Check(check) = item {
                check.set_text(&choice.label).map_err(menu_err)?;
                check.set_enabled(choice.enabled).map_err(menu_err)?;
                check.set_checked(choice.checked).map_err(menu_err)?;
            }
        }
        return Ok(());
    }
    while submenu.remove_at(0).map_err(menu_err)?.is_some() {}
    for choice in choices {
        let item = CheckMenuItem::with_id(
            app,
            choice.id.as_str(),
            &choice.label,
            choice.enabled,
            choice.checked,
            None::<&str>,
        )
        .map_err(menu_err)?;
        submenu.append(&item).map_err(menu_err)?;
    }
    Ok(())
}

/// 按当前设置重排托盘的壁纸段（各勾选项的勾、子菜单的选项、哪几项放进菜单）。
/// 在主线程上做：事件循环、菜单点击、语言切换都会触发。托盘还没建时什么都不做。
pub fn sync_wallpaper_section<R: Runtime>(app: &AppHandle<R>) {
    let runner = app.clone();
    let app = app.clone();
    if let Err(e) = runner.run_on_main_thread(move || {
        if let Err(e) = sync_wallpaper_section_now(&app) {
            tracing::warn!("同步托盘壁纸菜单失败: {}", e);
        }
    }) {
        tracing::warn!("调度托盘壁纸菜单同步失败: {}", e);
    }
}

fn sync_wallpaper_section_now<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let Some(items) = app.try_state::<TrayMenuItems<R>>() else {
        return Ok(());
    };
    let Some(controller) = WALLPAPER_CONTROLLER.get() else {
        return Ok(());
    };
    let settings = Settings::global();
    let enabled = settings.get_wallpaper_enabled();
    items
        .wallpaper_enabled
        .set_checked(enabled)
        .map_err(menu_err)?;

    // 子菜单的选项都取能力表（设置页用的同一份）：名字、显示器模式能不能选
    let capabilities = controller.capabilities();
    let locale = kabegame_i18n::current_display_locale();
    let current_mode = settings.get_wallpaper_mode();
    let mode_choices: Vec<Choice> = capabilities
        .modes
        .iter()
        .map(|mode| Choice {
            id: format!("wallpaper_mode:{}", mode.value),
            label: label_in(&mode.label, locale),
            enabled: true,
            checked: mode.value == current_mode,
        })
        .collect();
    let current_display = controller.display_mode();
    let listed = capabilities
        .display_modes
        .get(&current_mode)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let display_choices: Vec<Choice> = listed
        .iter()
        .map(|display| Choice {
            id: format!("display_mode:{}", display.value.as_str()),
            label: label_in(&display.label, locale),
            // 不可用的置灰（同设置页；原因菜单里放不下）
            enabled: display.unavailable.is_none(),
            checked: display.value == current_display,
        })
        .collect();

    // 显示方式与过渡挂在壁纸目标上、选项取当前「壁纸模式 × 显示器模式」的能力（同设置页）。
    // 壁纸关着时不取目标：取目标会补种缺失的目标，关着时不该写设置；那时这两个子菜单也不放
    let (style_choices, transition_choices) = match listed
        .iter()
        .find(|display| display.value == current_display)
        .filter(|_| enabled)
    {
        Some(combo) => {
            let target_id = controller.target_at_cursor();
            let config = settings
                .get_wallpaper_target(&target_id)
                .unwrap_or_default();
            let choices = (
                option_choices(
                    "style",
                    &combo.styles,
                    &controller.effective_style(&config),
                    locale,
                ),
                option_choices(
                    "transition",
                    &combo.transitions,
                    &controller.effective_transition(&config),
                    locale,
                ),
            );
            *items.style_target.lock().unwrap_or_else(|e| e.into_inner()) = Some(target_id);
            choices
        }
        None => (Vec::new(), Vec::new()),
    };
    refill_choices(app, &items.wallpaper_mode, &mode_choices)?;
    refill_choices(app, &items.display_mode, &display_choices)?;
    refill_choices(app, &items.style, &style_choices)?;
    refill_choices(app, &items.transition, &transition_choices)?;
    items
        .rotation
        .set_checked(settings.get_wallpaper_rotation_enabled())
        .map_err(menu_err)?;
    items
        .paused
        .set_checked(settings.get_wallpaper_paused())
        .map_err(menu_err)?;
    items
        .muted
        .set_checked(settings.get_wallpaper_muted())
        .map_err(menu_err)?;

    // 壁纸关着时整段不放（这几个设置关着时也改不了，后端会拒绝）；只有一个选项的子菜单没得选，也不放。
    // 暂停与静音只对壁纸窗口里在播放的视频、网页与场景生效，只在 Kabegame 自渲染壁纸的模式放（同设置页的 `desktopWallpaperLive`）
    let live = is_rendered_wallpaper_mode(&current_mode);
    let section = items.wallpaper_section();
    let wanted = [
        enabled && mode_choices.len() > 1,
        enabled && display_choices.len() > 1,
        enabled && style_choices.len() > 1,
        enabled && transition_choices.len() > 1,
        enabled,
        enabled,
        enabled,
        enabled && live,
        enabled && live,
    ];
    let present_ids: Vec<String> = items
        .menu
        .items()
        .map_err(menu_err)?
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let present = section.map(|item| present_ids.contains(&item.id().0));
    if present == wanted {
        return Ok(());
    }
    for (item, is_present) in section.iter().zip(present) {
        if is_present {
            items.menu.remove(*item).map_err(menu_err)?;
        }
    }
    let to_insert: Vec<&dyn IsMenuItem<R>> = section
        .iter()
        .zip(wanted)
        .filter_map(|(item, want)| want.then_some(*item))
        .collect();
    // 紧跟在「打开壁纸」（第 0 项）之后
    items.menu.insert_items(&to_insert, 1).map_err(menu_err)?;
    Ok(())
}

/// 刷新托盘菜单文字与 tooltip（语言切换后由 setting-change 回调调用）
pub fn update_tray_menu<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let runner = app.clone();
    let app = app.clone();
    runner
        .run_on_main_thread(move || {
            if let Err(e) = update_tray_menu_on_main_thread(&app) {
                tracing::warn!("语言切换后刷新菜单失败: {}", e);
            }
        })
        .map_err(|e| format!("调度托盘菜单刷新失败: {}", e))
}

fn update_tray_menu_on_main_thread<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(());
    };
    if let Some(items) = app.try_state::<TrayMenuItems<R>>() {
        items
            .wallpaper_enabled
            .set_text(t!("tray.wallpaperEnabled"))
            .map_err(menu_err)?;
        items
            .wallpaper_mode
            .set_text(t!("tray.wallpaperMode"))
            .map_err(menu_err)?;
        items
            .display_mode
            .set_text(t!("tray.displayMode"))
            .map_err(menu_err)?;
        items
            .style
            .set_text(t!("tray.wallpaperStyle"))
            .map_err(menu_err)?;
        items
            .transition
            .set_text(t!("tray.wallpaperTransition"))
            .map_err(menu_err)?;
        items
            .rotation
            .set_text(t!("tray.wallpaperRotation"))
            .map_err(menu_err)?;
        items
            .paused
            .set_text(t!("tray.wallpaperPaused"))
            .map_err(menu_err)?;
        items
            .muted
            .set_text(t!("tray.wallpaperMuted"))
            .map_err(menu_err)?;
        items
            .next_wallpaper
            .set_text(t!("tray.nextWallpaper"))
            .map_err(menu_err)?;
        items.quit.set_text(t!("tray.quit")).map_err(menu_err)?;
        // 切换项按当前状态重写一次
        *items
            .toggle_says_hide
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }
    sync_window_item(app, None);
    // 子菜单选项的名字也跟着语言换
    sync_wallpaper_section_now(app)?;
    tray.set_tooltip(Some(t!("common.appName")))
        .map_err(menu_err)?;
    Ok(())
}

/// 初始化系统托盘，返回建没建成（菜单也设上了才算：没有菜单的托盘退不出去）。只由 [`setup_tray_if_available`] 调。
///
/// Linux 的 tray-icon/AppIndicator 后端会触碰 GTK 对象，必须和 Tauri/WebKitGTK
/// 在同一个 GUI 线程初始化；放到后台线程会导致稍后的 WebView 弹层创建时崩溃。
fn setup_tray<R: Runtime>(app: AppHandle<R>) -> bool {
    // 创建防抖限流器
    let limiter = RateLimiter::direct(
        Quota::with_period(Duration::from_millis(TRAY_CLICK_DEBOUNCE_MS))
            .unwrap()
            .allow_burst(NonZeroU32::new(1).unwrap()),
    );

    let menu = match build_tray_menu(&app) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("{}", e);
            return false;
        }
    };

    // 创建托盘图标
    // macOS：使用乌龟模板图（黑+alpha），随系统深色/浅色菜单栏自适应
    // 其他平台：沿用窗口默认图标
    #[cfg(target_os = "macos")]
    let icon = {
        const TURTLE_PNG: &[u8] = include_bytes!("../icons/tray/turtle-tray@2x.png");
        match tauri::image::Image::from_bytes(TURTLE_PNG) {
            Ok(img) => img,
            Err(e) => {
                tracing::warn!("加载托盘图标失败: {}", e);
                return false;
            }
        }
    };
    #[cfg(not(target_os = "macos"))]
    let icon = match app.default_window_icon() {
        Some(icon) => icon.clone(),
        None => {
            tracing::warn!("无法获取默认图标");
            return false;
        }
    };

    let handle_clone1 = app.clone();
    let handle_clone2 = app.clone();

    // 创建托盘（带 id 以便语言切换后 tray_by_id 刷新菜单），明确禁止左键点击显示菜单
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(t!("common.appName"))
        .show_menu_on_left_click(false); // 关键：禁止左键显示菜单

    // macOS 菜单栏图标使用 template 模式，由系统按主题自动反色
    #[cfg(target_os = "macos")]
    let builder = builder.icon_as_template(true);

    let tray = match builder.build(&app) {
        Ok(tray) => tray,
        Err(e) => {
            tracing::warn!("创建系统托盘失败: {}", e);
            return false;
        }
    };

    // 设置菜单（只在右键时显示）
    if let Err(e) = tray.set_menu(Some(menu)) {
        tracing::warn!("设置托盘菜单失败: {}", e);
        return false;
    }

    // 处理托盘图标事件（带防抖）
    tray.on_tray_icon_event(move |tray, event| {
        handle_tray_icon_event(&handle_clone2, tray, event, &limiter);
    });

    // 处理菜单事件
    tray.on_menu_event(move |_tray, event| {
        handle_menu_event(&handle_clone1, event);
    });
    true
}

/// Linux 的托盘环境：StatusNotifierItem 的登记服务与 X11 的 XEmbed 托盘
#[cfg(target_os = "linux")]
mod linux_host {
    use super::{set_tray_available, setup_tray, tray_available};
    use std::time::Duration;
    use tauri::{AppHandle, Runtime};
    use zbus::names::BusName;

    /// StatusNotifierItem 的登记服务：KDE 的 kded、XFCE / Cinnamon 的面板、GNOME 的 AppIndicator 扩展都提供它，
    /// libayatana 建的托盘图标经它交给面板显示
    const SNI_WATCHER: &str = "org.kde.StatusNotifierWatcher";

    /// 有没有地方显示托盘：登记服务在，或者 X11 会话里有 XEmbed 托盘
    pub(super) fn present() -> bool {
        sni_watcher_present() || xembed_tray_present()
    }

    fn sni_watcher_present() -> bool {
        let query = || -> zbus::Result<bool> {
            let connection = zbus::blocking::Connection::session()?;
            let proxy = zbus::blocking::fdo::DBusProxy::new(&connection)?;
            Ok(proxy.name_has_owner(BusName::try_from(SNI_WATCHER)?)?)
        };
        query().unwrap_or_else(|e| {
            tracing::warn!("查不了会话总线上的托盘登记服务: {}", e);
            false
        })
    }

    /// X11 会话里有没有 XEmbed 托盘（`_NET_SYSTEM_TRAY_S<屏>` 选区有主人）。libayatana 没找到登记服务时退回 GtkStatusIcon，
    /// 走的就是它。GTK 走 Wayland 时（`GDK_BACKEND` 由 runtime 按会话定好）退回的图标显示不出来，不用查。
    fn xembed_tray_present() -> bool {
        if std::env::var("GDK_BACKEND").ok().as_deref() != Some("x11") {
            return false;
        }
        let Ok(xlib) = x11_dl::xlib::Xlib::open() else {
            return false;
        };
        // SAFETY: 都是 Xlib 的普通调用：display 判空后才用、用完关掉；原子名是以 NUL 结尾的 C 字符串
        unsafe {
            let display = (xlib.XOpenDisplay)(std::ptr::null());
            if display.is_null() {
                return false;
            }
            let screen = (xlib.XDefaultScreen)(display);
            let owner = match std::ffi::CString::new(format!("_NET_SYSTEM_TRAY_S{screen}")) {
                Ok(name) => {
                    // only_if_exists：这个原子都没有，就没人占过这个选区
                    let atom = (xlib.XInternAtom)(display, name.as_ptr(), x11_dl::xlib::True);
                    if atom == 0 {
                        0
                    } else {
                        (xlib.XGetSelectionOwner)(display, atom)
                    }
                }
                Err(_) => 0,
            };
            (xlib.XCloseDisplay)(display);
            owner != 0
        }
    }

    /// 启动时没有托盘环境：起一条线程等登记服务出现，出现了回主线程建托盘并通知前端，之后线程退出。
    /// 后来才出现的 XEmbed 托盘不管（那种面板一般比应用先起来）。
    pub(super) fn watch_for_host<R: Runtime>(app: AppHandle<R>) {
        let spawned = std::thread::Builder::new()
            .name("tray-host-watch".into())
            .spawn(move || {
                while let Err(e) = wait_for_watcher() {
                    tracing::debug!("等托盘登记服务失败，10 s 后重试: {}", e);
                    std::thread::sleep(Duration::from_secs(10));
                }
                tracing::info!("托盘登记服务出现了，建托盘");
                let runner = app.clone();
                if let Err(e) = runner.run_on_main_thread(move || {
                    if !tray_available() && setup_tray(app.clone()) {
                        set_tray_available(&app, true);
                    }
                }) {
                    tracing::warn!("调度建托盘失败: {}", e);
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("起不来等托盘登记服务的线程: {}", e);
        }
    }

    /// 阻塞到登记服务有主人为止。先订阅再查一次：订阅之前就出现了的不会漏
    fn wait_for_watcher() -> zbus::Result<()> {
        // 单独一条连接：信号迭代器一直阻塞着收消息
        let connection = zbus::blocking::Connection::session()?;
        let proxy = zbus::blocking::fdo::DBusProxy::new(&connection)?;
        let changes = proxy.receive_name_owner_changed_with_args(&[(0, SNI_WATCHER)])?;
        if proxy.name_has_owner(BusName::try_from(SNI_WATCHER)?)? {
            return Ok(());
        }
        for signal in changes {
            let Ok(args) = signal.args() else { continue };
            if args.new_owner().is_some() {
                return Ok(());
            }
        }
        Err(zbus::Error::Failure("会话总线的信号流断了".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_main_window_hides_only_with_a_tray() {
        // 有托盘：不管启动完没完都只隐藏（启动页阶段托盘还没建，但马上会有）
        assert_eq!(main_window_close_action(true, true), MainWindowClose::Hide);
        assert_eq!(main_window_close_action(true, false), MainWindowClose::Hide);
        // 没有托盘：主界面起来了就问，还在启动页就直接退出
        assert_eq!(main_window_close_action(false, true), MainWindowClose::Ask);
        assert_eq!(
            main_window_close_action(false, false),
            MainWindowClose::Exit
        );
    }
}

/// 托盘里改壁纸设置的动作
enum WallpaperAction {
    Enabled(bool),
    Mode(String),
    Display(DisplayMode),
    Style { style: String, target: String },
    Transition { transition: String, target: String },
    Rotation(bool),
    Paused(bool),
    Muted(bool),
}

/// 一次只跑一个壁纸动作（切壁纸模式要建 / 拆壁纸窗口，可能要几秒），跑着时再点的忽略
static WALLPAPER_ACTION_RUNNING: AtomicBool = AtomicBool::new(false);

/// 在后台执行托盘里的壁纸动作，走设置页用的同一组命令。托盘弹不了确认框：切原生模式不再确认，
/// 切插件模式前的 GNOME 扩展检查不满足时命令报错。失败经 `user-message` 由看板娘提示原因。
fn run_wallpaper_action<R: Runtime>(app: &AppHandle<R>, action: WallpaperAction) {
    // muda 点勾选项时自己翻了勾：先按设置改回来，动作做完、设置变了再跟着变
    sync_wallpaper_section(app);
    if WALLPAPER_ACTION_RUNNING.swap(true, Ordering::AcqRel) {
        tracing::debug!("托盘上一个壁纸动作还没做完，忽略这次点击");
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match action {
            WallpaperAction::Enabled(enabled) => {
                crate::commands::wallpaper::set_wallpaper_enabled(enabled).await
            }
            WallpaperAction::Mode(mode) => {
                crate::commands::wallpaper::set_wallpaper_mode(mode).await
            }
            WallpaperAction::Display(display) => {
                crate::commands::wallpaper::set_wallpaper_display_mode(display).await
            }
            WallpaperAction::Style { style, target } => {
                crate::commands::wallpaper::set_wallpaper_style(style, Some(target)).await
            }
            WallpaperAction::Transition { transition, target } => {
                // 同设置页：轮播关着时过渡要等轮播打开才看得到，提示一下
                if !Settings::global().get_wallpaper_rotation_enabled() {
                    kabegame_core::emitter::GlobalEmitter::global().emit_user_message(
                        kabegame_core::emitter::UserMessageLevel::Info,
                        "settings.transitionRotationRequired",
                        serde_json::json!({}),
                    );
                }
                crate::commands::wallpaper::set_wallpaper_rotation_transition(
                    transition,
                    Some(target),
                )
                .await
            }
            WallpaperAction::Rotation(enabled) => {
                crate::commands::wallpaper::set_wallpaper_rotation_enabled(enabled).await
            }
            WallpaperAction::Paused(paused) => {
                crate::commands::settings::set_wallpaper_paused(paused)
            }
            WallpaperAction::Muted(muted) => crate::commands::settings::set_wallpaper_muted(muted),
        };
        WALLPAPER_ACTION_RUNNING.store(false, Ordering::Release);
        if let Err(reason) = result {
            tracing::warn!("托盘修改壁纸设置失败: {}", reason);
            kabegame_core::emitter::GlobalEmitter::global().emit_user_message(
                kabegame_core::emitter::UserMessageLevel::Error,
                "settings.trayWallpaperActionFailed",
                serde_json::json!({ "reason": reason }),
            );
        }
        sync_wallpaper_section(&app);
    });
}

/// 显示方式 / 过渡效果子菜单现在对应的目标；`differs` 判断点的选项和这个目标的当前值不同时才返回它。
/// 点的是当前值（或托盘还没同步过目标）时返回 `None`，调用方只把被 muda 翻掉的勾改回来
fn changed_target<R: Runtime>(
    app: &AppHandle<R>,
    differs: impl FnOnce(&WallpaperController, &WallpaperTargetConfig) -> bool,
) -> Option<String> {
    let items = app.try_state::<TrayMenuItems<R>>()?;
    let target = items
        .style_target
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()?;
    let controller = WALLPAPER_CONTROLLER.get()?;
    let config = Settings::global()
        .get_wallpaper_target(&target)
        .unwrap_or_default();
    differs(controller, &config).then_some(target)
}

/// 处理菜单事件
fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id.as_ref();
    if id == "wallpaper_enabled" {
        let enabled = Settings::global().get_wallpaper_enabled();
        run_wallpaper_action(app, WallpaperAction::Enabled(!enabled));
        return;
    }
    if let Some(mode) = id.strip_prefix("wallpaper_mode:") {
        if mode == Settings::global().get_wallpaper_mode() {
            // 点的是当前模式：只把被 muda 翻掉的勾改回来
            sync_wallpaper_section(app);
        } else {
            run_wallpaper_action(app, WallpaperAction::Mode(mode.to_string()));
        }
        return;
    }
    if let Some(display) = id
        .strip_prefix("display_mode:")
        .and_then(DisplayMode::parse)
    {
        let current = WALLPAPER_CONTROLLER.get().map(|c| c.display_mode());
        if Some(display) == current {
            sync_wallpaper_section(app);
        } else {
            run_wallpaper_action(app, WallpaperAction::Display(display));
        }
        return;
    }
    if let Some(style) = id.strip_prefix("style:") {
        match changed_target(app, |controller, config| {
            controller.effective_style(config) != style
        }) {
            Some(target) => run_wallpaper_action(
                app,
                WallpaperAction::Style {
                    style: style.to_string(),
                    target,
                },
            ),
            None => sync_wallpaper_section(app),
        }
        return;
    }
    if let Some(transition) = id.strip_prefix("transition:") {
        match changed_target(app, |controller, config| {
            controller.effective_transition(config) != transition
        }) {
            Some(target) => run_wallpaper_action(
                app,
                WallpaperAction::Transition {
                    transition: transition.to_string(),
                    target,
                },
            ),
            None => sync_wallpaper_section(app),
        }
        return;
    }
    match id {
        "wallpaper_rotation" => {
            let enabled = Settings::global().get_wallpaper_rotation_enabled();
            run_wallpaper_action(app, WallpaperAction::Rotation(!enabled));
        }
        "wallpaper_paused" => {
            let paused = Settings::global().get_wallpaper_paused();
            run_wallpaper_action(app, WallpaperAction::Paused(!paused));
        }
        "wallpaper_muted" => {
            // 只翻静音开关、不动音量：取消静音就回到原来的音量
            let muted = Settings::global().get_wallpaper_muted();
            run_wallpaper_action(app, WallpaperAction::Muted(!muted));
        }
        "toggle_window" => {
            // 按点下时的真实状态决定，不看菜单上的文字（文字可能还没跟上）。
            // 两条路径都会同步切换项的文字。
            if main_window_shown(app) {
                // 与关闭按钮共用同一条隐藏路径（只隐藏 label 为 "main" 的主窗口，排除壁纸窗口）
                if let Err(e) = crate::commands::window::hide_main_window(app.clone()) {
                    tracing::warn!("隐藏窗口失败: {}", e);
                }
            } else if let Err(e) = startup::ensure_main_window(app.clone()) {
                tracing::warn!("显示窗口失败: {}", e);
            }
        }
        "quit" => {
            // 优雅地退出应用
            app.exit(0);
        }
        "next_wallpaper" => {
            // 只切光标所在那块屏的目标：光标位置在菜单事件到达时读（逐屏独立以外的模式只有一个目标）
            let target_id = crate::wallpaper::WallpaperController::global().target_at_cursor();
            // 后台切换下一张壁纸，避免阻塞托盘事件线程
            tauri::async_runtime::spawn(async move {
                // 使用全局单例（不再使用 state）
                let rotator = crate::wallpaper::WallpaperRotator::global();
                if let Err(e) = rotator.rotate(Some(&target_id)).await {
                    tracing::warn!("托盘切换下一张壁纸失败: {}", e);
                }
            });
        }
        _ => {}
    }
}

/// 处理托盘图标事件
fn handle_tray_icon_event<R: Runtime>(
    app: &AppHandle<R>,
    _tray: &tauri::tray::TrayIcon<R>,
    event: TrayIconEvent,
    limiter: &DefaultDirectRateLimiter,
) {
    // 鼠标移到图标上（Windows / macOS）时先把菜单对一遍，右键弹菜单之前总会先经过这里：
    // 最小化等状态变化没有可靠的事件；逐屏独立下显示方式 / 过渡效果要换成光标所在屏（点的是哪块屏菜单栏上的图标）的目标。
    // Linux 的 AppIndicator 后端不发任何托盘事件（Linux 也只有一个壁纸目标）。
    if matches!(event, TrayIconEvent::Enter { .. }) {
        sync_window_item(app, None);
        sync_wallpaper_section(app);
        return;
    }
    // 只处理左键按下事件（不处理释放事件，避免重复）
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Down,
        ..
    } = event
    {
        // 防抖检查：防止快速连击导致窗口状态混乱
        if limiter.check().is_err() {
            tracing::debug!("点击过快，已忽略（防抖）");
            return;
        }

        // 左键点击托盘总是显示并激活主窗口，不再切换隐藏。
        if startup::ensure_main_window(app.clone()).is_err() {
            tracing::warn!("创建并显示窗口失败");
        }
    }
    // 右键点击会自动显示菜单（通过 set_menu 设置）
}
