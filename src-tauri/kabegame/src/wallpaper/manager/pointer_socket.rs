//! 插件模式（Linux）的鼠标回传：Plasma 壁纸插件把落在桌面上的鼠标事件经一个只收不回的 Unix 数据报 socket 发过来，
//! 这里换成离屏壁纸窗口的视图坐标，推给 `tauri-plugin-cursor` 的外部来源（窗口按消息里的 slot 找）。之后的 frame 登记、
//! 点击规则（光标下是桌面）、按下抬起配对、经 CEF 补丁 11 注入 frame，都与 Windows / macOS 的壁纸窗口相同。
//!
//! - 位置：`$XDG_RUNTIME_DIR/kabegame[-dev]/wallpaper-input.sock`（dev 与已安装版各一个，同 CEF profile 的区分），
//!   经 PipeWire 节点属性 `kabegame.wallpaper.input` 告诉插件。`XDG_RUNTIME_DIR` 只有本用户能进，别的用户发不进来。
//! - `SOCK_DGRAM`：一条消息一个包，不用分帧；插件只管 `sendto`（不阻塞），没有连接，Kabegame 重启后不用重连，发不出去就丢。
//! - 消息见 [`Message::parse`]。只收不回；一条线程阻塞读，进程退出时随之结束（socket 文件在下次启动时先删再建）。
//! - 插件只在事件到达 plasmashell 的桌面窗口时才发，事件到了就说明光标下是桌面（图标上也算，同 Windows）。
//! - 主窗口（图库预览里的网页 / 场景壁纸）也跟桌面上的光标，同 Windows 的全局光标：消息带光标的全局逻辑坐标，主窗口在哪由
//!   KWin 给（`kwin_window`，Wayland 下应用自己不知道），扣掉窗口装饰换成主窗口的视图坐标，推给主窗口的外部来源。主窗口的
//!   点击规则是「光标下是本窗口」，桌面上的光标只带移动、不点击。
//! - 光标在主窗口里时，主窗口的页面把自己收到的鼠标经命令 `push_window_pointer` 交给应用，应用也发到这个 socket（[`Kind::Window`]
//!   / [`Kind::WindowLeave`]，与插件的消息在同一条线程里依次处理）：主窗口的外部来源收「窗口」来源的样本（移动与点击，同 Windows 的
//!   预览），桌面壁纸经 KWin 的主窗口几何换回全局坐标、只收移动。桌面与窗口两种来源交接时晚到的离开由 `tauri-plugin-cursor` 忽略。
//! - GNOME：壁纸窗口是普通窗口，但不能指望鼠标直接进窗口：桌面图标（Ubuntu 自带的 DING）是叠在它上面的另一个桌面窗口，
//!   桌面上的输入全被它接走。所以鼠标由 Kabegame 的 GNOME Shell 扩展发过来（`src-tauri/kabegame/packages/kabegame-gnome-shell-extension/core.js`
//!   的 `KabegamePointerReporter`，在 Shell 里轮询全局光标），用的是插件的同一套消息（[`Kind::Move`] / [`Kind::Button`] /
//!   [`Kind::Leave`]，x, y 是光标在壁纸窗口框架里的归一化坐标）。行为同 Windows 上轮询全局光标：光标在哪都发（在别的窗口上
//!   也发），壁纸一直跟着光标；光标下不是桌面时消息带 [`OFF_DESKTOP_BIT`]、不带按键，只有桌面上的才算点击。Plasma 的插件
//!   只在桌面上发，没有这一位。扩展不知道页面的视口有多大，
//!   壁纸页面经 `push_window_pointer` 把视口宽高报上来（[`Kind::WallpaperViewport`]），归一化坐标乘它得到视图坐标。
//!   窗口位置问扩展（`manager::gnome::window_locator`），不问 KWin；主窗口里的光标换到壁纸窗口上也按壁纸窗口的位置换。
//!   socket 的文件名与两个目录名扩展里各写了一份（[`SOCKET_FILE`]、[`SOCKET_DIRS`]，单测核对）。

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tauri::{Manager, Runtime};
use tauri_plugin_cursor::{PointerOrigin, Sample};

use super::gnome::window_locator::GnomeWindowLocator;
use super::plasma::kwin_window::KwinWindowLocator;

/// 输入消息的版本：就是约定版本（节点属性 `kabegame.wallpaper.protocol`、插件的 `PROTOCOL`）。
pub const PROTOCOL_VERSION: u16 = super::plasma::pipewire::PROTOCOL_VERSION as u16;
/// 每条消息的字节数。
const MESSAGE_LEN: usize = 32;
/// `buttons` 里左键的位。
const LEFT_BUTTON_BIT: u32 = 1;
/// `buttons` 里「光标下不是桌面」的位（GNOME Shell 扩展发，`core.js` 的 `POINTER_OFF_DESKTOP`，单测核对）：光标在别的窗口或
/// Shell 的界面上，壁纸只跟着移动、不点击。Plasma 壁纸插件只在桌面上发，从不带这一位。
pub const OFF_DESKTOP_BIT: u32 = 0x100;
/// `buttons` 里「左键按着但不算数」的位（GNOME Shell 扩展发，`core.js` 的 `POINTER_FOREIGN_LEFT`，单测核对）：键是在别处按下的
/// （或光标不在桌面上）。主窗口据此知道「在自己窗口里按下、拖到窗口外」的拖动还在继续，见 [`MainWindow::on_global`]。
pub const FOREIGN_LEFT_BIT: u32 = 0x200;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Move,
    Button,
    /// 光标离开了桌面（进了别的窗口、面板、别的屏）。
    Leave,
    /// 滚轮（预留，收下丢弃）。
    Axis,
    /// 光标在主窗口里（应用自己发）：x, y 是主窗口视图坐标，dx, dy 是视口宽高。
    Window,
    /// 光标离开了主窗口（应用自己发）：dx, dy 是视口宽高。
    WindowLeave,
    /// 普通壁纸窗口（GNOME）的页面视口（应用自己发）：dx, dy 是视口宽高，slot 是窗口在池里的序号。
    WallpaperViewport,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Message {
    kind: Kind,
    slot: u32,
    x: f32,
    y: f32,
    /// 事件之后按着的键：bit0 左、bit1 右、bit2 中；bit8（[`OFF_DESKTOP_BIT`]）光标下不是桌面；
    /// bit9（[`FOREIGN_LEFT_BIT`]）左键按着但不算数。
    buttons: u32,
    /// kind = 1 / 2：光标的全局逻辑坐标；kind = 4：滚轮；kind = 5 / 6 / 8：窗口视口的宽高。
    dx: f32,
    dy: f32,
}

impl Message {
    /// 小端、定长 32 字节：
    ///
    /// ```text
    /// u16 version = 1
    /// u16 kind      // 插件（Plasma 壁纸插件、GNOME Shell 扩展）发：1 move, 2 button, 3 leave, 4 axis（预留）；
    ///               // 应用自己发：5 window, 6 window-leave, 8 wallpaper-viewport（GNOME 的普通壁纸窗口；7 已停用）
    /// u32 slot      // 节点属性 kabegame.wallpaper.slot（GNOME：壁纸窗口标题里的序号）；8 是壁纸窗口在池里的序号；5 / 6 不用
    /// f32 x, y      // 1 / 2：在插件壁纸 item（GNOME：壁纸窗口的框架）里的归一化坐标 0..1（可越界）；5：窗口视图坐标（CSS 像素）；
    ///               // 3 / 6 / 8 不用
    /// u32 button    // kind = 2：变化的那个键（Linux BTN_*），这边只看 buttons
    /// u32 buttons   // 事件之后按着的键：bit0 左、bit1 右、bit2 中；bit8 光标下不是桌面（GNOME Shell 扩展，这时不带按键）；
    ///               // bit9 左键按着但不算数（GNOME Shell 扩展：在别处按下的，或不在桌面上）
    /// f32 dx, dy    // 1 / 2：光标的全局逻辑坐标（屏的左上角 + 桌面窗口里的位置，与 KWin 的窗口几何同一套）；4：滚轮；
    ///               // 5 / 6 / 8：窗口视口的宽高（页面在光标不在窗口里时也以离开报视口）
    /// ```
    ///
    /// 每条消息都带按键全集（而不是只在按键消息里带变化），丢一条按键消息也不会让左键一直按着。
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != MESSAGE_LEN {
            return None;
        }
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let f32_at = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        if u16_at(0) != PROTOCOL_VERSION {
            return None;
        }
        let kind = match u16_at(2) {
            1 => Kind::Move,
            2 => Kind::Button,
            3 => Kind::Leave,
            4 => Kind::Axis,
            5 => Kind::Window,
            6 => Kind::WindowLeave,
            8 => Kind::WallpaperViewport,
            _ => return None,
        };
        Some(Self {
            kind,
            slot: u32_at(4),
            x: f32_at(8),
            y: f32_at(12),
            buttons: u32_at(20),
            dx: f32_at(24),
            dy: f32_at(28),
        })
    }

    /// 光标下是桌面（没有 [`OFF_DESKTOP_BIT`]）。
    fn on_desktop(&self) -> bool {
        self.buttons & OFF_DESKTOP_BIT == 0
    }

    /// 左键按着，并且算数（光标下是桌面）。
    fn left_down(&self) -> bool {
        self.on_desktop() && self.buttons & LEFT_BUTTON_BIT != 0
    }

    /// 左键按着但不算数（[`FOREIGN_LEFT_BIT`]）。
    fn foreign_left(&self) -> bool {
        self.buttons & FOREIGN_LEFT_BIT != 0
    }

    /// 光标的全局逻辑坐标（移动与按键消息）。
    fn global(&self) -> Option<(f64, f64)> {
        let (x, y) = (f64::from(self.dx), f64::from(self.dy));
        (matches!(self.kind, Kind::Move | Kind::Button) && x.is_finite() && y.is_finite()).then_some((x, y))
    }
}

/// 一路（一个 slot）的状态：离开时用最后的位置。
#[derive(Debug, Default)]
struct SlotState {
    last: (f64, f64),
}

/// 消息 → 视图坐标的样本（`size` 是视图的逻辑尺寸：离屏壁纸的离屏视图，普通壁纸窗口的页面视口）。滚轮、坐标不是有限数时 `None`。
fn to_sample(state: &mut SlotState, message: &Message, size: (f64, f64)) -> Option<Sample> {
    let left_down = message.left_down();
    match message.kind {
        Kind::Axis | Kind::Window | Kind::WindowLeave | Kind::WallpaperViewport => None,
        Kind::Leave => Some(Sample {
            view: state.last,
            inside: false,
            left_down,
            present: false,
        }),
        Kind::Move | Kind::Button => {
            let (x, y) = (f64::from(message.x), f64::from(message.y));
            if !(x.is_finite() && y.is_finite()) {
                return None;
            }
            let view = (x * size.0, y * size.1);
            state.last = view;
            Some(Sample {
                view,
                inside: (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y),
                left_down,
                present: true,
            })
        }
    }
}

/// 窗口装饰最多多大（逻辑像素）：框架比主窗口视图大出这么多以内才对得上。宽多出的是两侧边框，高多出的是标题栏加上下边框。
/// 主窗口自绘标题栏之后这个差恒为 0（见 [`window_view_point`]），上界留着是给仍然加装饰的桌面兜底；另一半作用是筛掉对不上的
/// 候选视图尺寸（调用方按候选列表逐个试）。
const MAX_DECORATION: (f64, f64) = (40.0, 80.0);
/// 尺寸取整的误差（CEF 的视图尺寸与 KWin 的几何各自取整）。
const SIZE_SLACK: f64 = 2.0;

/// 全局坐标 `global` 换到主窗口视图里：`frame` 是 KWin（GNOME 下是 Shell 扩展）给的框架几何，`view_size` 是主窗口视图的
/// 逻辑尺寸。两侧边框各占宽度差的一半，下边框同侧边框，其余是标题栏。尺寸对不上（差得比装饰还多）时 `None`，调用方据此从
/// 候选尺寸里挑出对得上的那个。
///
/// **主窗口自绘标题栏（无边框）之后两者的差恒为 0**：两处 `.max(0.0)` 把 `side` / `top` 压成 0，换算退化成纯平移，装饰
/// 分解那条路走不到。实测（回归 TB46，KWin 6 Wayland、缩放 1.45）：KWin 认的 frame = client = 看得见的 1200×800，CEF
/// 补丁 15 的阴影只在 buffer 里（左 16、上 10、右 16、下 32），不进 frame；runtime 报的视图尺寸同样按阴影边距换算过，
/// 两边都是看得见的窗口。分解保留下来是给仍然给无边框窗口加装饰的桌面兜底，代价为零（测试里的 `borderless` 用例覆盖了
/// 差为 0 与取整误差两种）。
fn window_view_point(global: (f64, f64), frame: FrameGeometry, view_size: (f64, f64)) -> Option<(f64, f64)> {
    let (extra_w, extra_h) = (frame.width - view_size.0, frame.height - view_size.1);
    let fits = |extra: f64, max: f64| (-SIZE_SLACK..=max).contains(&extra);
    if !(fits(extra_w, MAX_DECORATION.0) && fits(extra_h, MAX_DECORATION.1)) {
        return None;
    }
    let side = (extra_w / 2.0).max(0.0);
    let top = (extra_h - side).max(0.0);
    Some((global.0 - frame.x - side, global.1 - frame.y - top))
}

/// [`window_view_point`] 的反方向：主窗口视图坐标换回全局坐标。装饰分解同上，无边框时同样退化成纯平移。
fn window_global_point(view: (f64, f64), frame: FrameGeometry, view_size: (f64, f64)) -> (f64, f64) {
    let (extra_w, extra_h) = (frame.width - view_size.0, frame.height - view_size.1);
    let side = (extra_w / 2.0).max(0.0);
    let top = (extra_h - side).max(0.0);
    (view.0 + frame.x + side, view.1 + frame.y + top)
}

/// 窗口的框架几何（全局逻辑坐标，含装饰；KWin 与 GNOME Shell 扩展给的都是它）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 主窗口的 label。
const MAIN_LABEL: &str = "main";

/// 挂载着的普通壁纸窗口（GNOME）的 slot：只给这些窗口查位置（KWin 的定位器只缓存一个窗口，换着标题查会冲掉主窗口的）。
static WINDOWED_WALLPAPERS: std::sync::Mutex<std::collections::BTreeSet<u32>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// 普通壁纸窗口 `label` 挂载（`true`）或丢弃（`false`）。
pub fn set_windowed_wallpaper(label: &str, mounted: bool) {
    let Some(slot) = crate::wallpaper::WALLPAPER_LABELS.iter().position(|pooled| *pooled == label) else {
        return;
    };
    let mut slots = WINDOWED_WALLPAPERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if mounted {
        slots.insert(slot as u32);
    } else {
        slots.remove(&(slot as u32));
    }
}

fn is_windowed_wallpaper(slot: u32) -> bool {
    WINDOWED_WALLPAPERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains(&slot)
}
/// 主窗口的标题与视图尺寸隔多久重新取一次（取它们要经 runtime，不能每个鼠标事件都取）。
const MAIN_INFO_TTL: Duration = Duration::from_millis(500);
/// 窗口几何（KWin / Shell 扩展给的）隔多久重新取一次（光标在桌面上时主窗口很少同时在动）。
const MAIN_FRAME_TTL: Duration = Duration::from_millis(250);

/// 查窗口在全局坐标里的位置：Plasma 问 KWin，GNOME 问 Kabegame 的 Shell 扩展，其它桌面不查。
enum Locator {
    Kwin(KwinWindowLocator),
    Gnome(GnomeWindowLocator),
    None,
}

impl Locator {
    fn new() -> Self {
        use crate::linux_desktop::{linux_desktop, LinuxDesktop};
        match linux_desktop() {
            LinuxDesktop::Plasma => Self::Kwin(KwinWindowLocator::new()),
            LinuxDesktop::Gnome => Self::Gnome(GnomeWindowLocator::new()),
            LinuxDesktop::Unknown => Self::None,
        }
    }

    fn locate(&mut self, title: &str) -> Option<FrameGeometry> {
        match self {
            Self::Kwin(locator) => locator.locate(title),
            Self::Gnome(locator) => locator.locate(title),
            Self::None => None,
        }
    }
}

/// 主窗口的标题（在 KWin 里认窗口）与视图逻辑尺寸的候选（取尺寸的接口单位不确定时给几种读法，取第一个对得上的）。
#[derive(Debug, Clone, PartialEq)]
pub struct MainWindowInfo {
    pub title: String,
    pub view_sizes: Vec<(f64, f64)>,
}

/// 取主窗口的信息；主窗口不在时 `None`。
pub type MainWindowProbe = Box<dyn Fn() -> Option<MainWindowInfo> + Send>;

/// socket 的文件名，以及它在 `XDG_RUNTIME_DIR` 下的目录名（已安装版、dev）。GNOME Shell 扩展按这几个名字找 socket
/// （`core.js` 的 `POINTER_SOCKET_NAME` / `POINTER_SOCKET_DIRS`，单测核对）。
pub const SOCKET_FILE: &str = "wallpaper-input.sock";
pub const SOCKET_DIRS: [&str; 2] = ["kabegame", "kabegame-dev"];

static SOCKET_PATH: OnceLock<Option<String>> = OnceLock::new();

/// 起输入 socket（进程内只起一次），返回它的路径（填进节点属性）；起不来返回 `None`（插件就不发鼠标）。
/// `main_window` 造取主窗口信息的函数，只在第一次起的时候用。主窗口同时登记成外部光标来源。
pub fn ensure_started(main_window: impl FnOnce() -> MainWindowProbe) -> Option<String> {
    SOCKET_PATH
        .get_or_init(|| match bind() {
            Ok((socket, path)) => {
                let path = path.display().to_string();
                let main_window = main_window();
                tauri_plugin_cursor::register_external_pointer(MAIN_LABEL);
                if let Err(error) = std::thread::Builder::new()
                    .name("wallpaper-input".into())
                    .spawn(move || receive(socket, main_window))
                {
                    tracing::warn!("壁纸鼠标回传线程起不来，插件模式的壁纸收不到鼠标: {error}");
                    return None;
                }
                tracing::info!("壁纸鼠标回传 socket: {path}");
                Some(path)
            }
            Err(error) => {
                tracing::warn!("壁纸鼠标回传 socket 起不来，插件模式的壁纸收不到鼠标: {error}");
                None
            }
        })
        .clone()
}

fn bind() -> Result<(UnixDatagram, PathBuf), String> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .ok_or("没有 XDG_RUNTIME_DIR")?;
    let dir = PathBuf::from(runtime).join(SOCKET_DIRS[usize::from(cfg!(debug_assertions))]);
    std::fs::create_dir_all(&dir).map_err(|e| format!("建 {} 失败: {e}", dir.display()))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("设 {} 的权限失败: {e}", dir.display()))?;
    let path = dir.join(SOCKET_FILE);
    // 上次没删掉的（单实例：同一份构建不会有别的进程在用）
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("删旧的 {} 失败: {e}", path.display())),
    }
    let socket = UnixDatagram::bind(&path).map_err(|e| format!("绑定 {} 失败: {e}", path.display()))?;
    Ok((socket, path))
}

fn receive(socket: UnixDatagram, main_window: MainWindowProbe) {
    let mut slots: HashMap<u32, SlotState> = HashMap::new();
    let mut main = MainWindow::new(main_window);
    // 多读一个字节：长度不对的包（版本更高的插件）能认出来
    let mut buffer = [0u8; MESSAGE_LEN + 1];
    let mut rejected = 0u64;
    loop {
        let len = match socket.recv(&mut buffer) {
            Ok(len) => len,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                tracing::warn!("壁纸鼠标回传 socket 读失败，停止接收: {error}");
                return;
            }
        };
        let Some(message) = Message::parse(&buffer[..len]) else {
            rejected += 1;
            if rejected == 1 || rejected % 1000 == 0 {
                tracing::warn!("壁纸鼠标回传收到认不出的消息（{len} 字节，第 {rejected} 条）：插件与应用的协议版本不一致");
            }
            continue;
        };
        match (message.kind, message.global()) {
            // 主窗口自己发的：不经下面按 slot 的桌面路径
            (Kind::Window, _) => {
                main.on_window(&message);
                continue;
            }
            (Kind::WindowLeave, _) => {
                main.on_window_leave(&message);
                continue;
            }
            (Kind::WallpaperViewport, _) => {
                main.on_wallpaper_viewport(&message);
                continue;
            }
            (Kind::Leave, _) => main.on_leave(),
            (_, Some(global)) => {
                main.on_global(global, message.left_down(), message.on_desktop(), message.foreign_left())
            }
            _ => {}
        }
        let Some(label) = crate::wallpaper::WALLPAPER_LABELS.get(message.slot as usize) else {
            continue;
        };
        // 离屏壁纸（Plasma）按离屏视图的尺寸换；普通壁纸窗口（GNOME）按壁纸页面报上来的视口换，还没报就先不注入
        let size = match tauri_runtime_kbcef::offscreen_geometry(label) {
            Some(geometry) => (f64::from(geometry.width), f64::from(geometry.height)),
            None => match main.wallpaper_viewport(message.slot) {
                Some(size) => size,
                None => continue,
            },
        };
        let state = slots.entry(message.slot).or_default();
        if let Some(sample) = to_sample(state, &message, size) {
            tauri_plugin_cursor::push_external_pointer(label, sample, PointerOrigin::Desktop);
        }
    }
}

/// 一个带时间戳的缓存值。
struct Cached<T> {
    value: Option<(Instant, T)>,
    ttl: Duration,
}

impl<T: Clone> Cached<T> {
    fn new(ttl: Duration) -> Self {
        Self { value: None, ttl }
    }

    fn get(&mut self, fetch: impl FnOnce() -> T) -> T {
        match &self.value {
            Some((at, value)) if at.elapsed() < self.ttl => value.clone(),
            _ => {
                let value = fetch();
                self.value = Some((Instant::now(), value.clone()));
                value
            }
        }
    }
}

/// 主窗口这一路：主窗口信息与窗口几何的缓存、最后的位置（离开时用）；GNOME 下还有普通壁纸窗口的几何与页面视口。
struct MainWindow {
    probe: MainWindowProbe,
    info: Cached<Option<MainWindowInfo>>,
    frame: Cached<Option<FrameGeometry>>,
    locator: Locator,
    last: Option<(f64, f64)>,
    /// 主窗口页面报的视口宽高（移动与离开消息都带）。运行时给的窗口尺寸在 Wayland 下客户端自绘标题栏时（GNOME）含标题栏与
    /// 阴影、对不上框架几何，这个是准的，排在候选尺寸最前面
    viewport: Option<(f64, f64)>,
    /// slot → 普通壁纸窗口（GNOME）的几何
    wallpaper_frames: HashMap<u32, Cached<Option<FrameGeometry>>>,
    /// 主窗口的页面最后一次报的左键状态：在主窗口里按下的拖动进行中（可以已经拖到窗口外）
    window_pressed: bool,
    /// slot → 普通壁纸窗口（GNOME）的页面报的视口宽高：扩展发来的归一化坐标乘它得到视图坐标
    wallpaper_viewports: HashMap<u32, (f64, f64)>,
}

impl MainWindow {
    fn new(probe: MainWindowProbe) -> Self {
        Self {
            probe,
            info: Cached::new(MAIN_INFO_TTL),
            frame: Cached::new(MAIN_FRAME_TTL),
            locator: Locator::new(),
            last: None,
            viewport: None,
            wallpaper_frames: HashMap::new(),
            window_pressed: false,
            wallpaper_viewports: HashMap::new(),
        }
    }

    /// 普通壁纸窗口（GNOME）`slot` 的几何（Shell 扩展按标题找，见 `manager::window::WINDOWED_TITLE_PREFIX`）。
    fn wallpaper_frame(&mut self, slot: u32) -> Option<FrameGeometry> {
        let locator = &mut self.locator;
        self.wallpaper_frames
            .entry(slot)
            .or_insert_with(|| Cached::new(MAIN_FRAME_TTL))
            .get(|| locator.locate(&format!("{}{slot}", super::window::WINDOWED_TITLE_PREFIX)))
    }

    /// 普通壁纸窗口（GNOME）的页面报视口宽高（启动与窗口变大小时）。
    fn on_wallpaper_viewport(&mut self, message: &Message) {
        let size = (f64::from(message.dx), f64::from(message.dy));
        if size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0 {
            self.wallpaper_viewports.insert(message.slot, size);
        }
    }

    /// 挂载着的普通壁纸窗口（GNOME）`slot` 的页面视口；窗口没挂载或页面还没报时 `None`。
    fn wallpaper_viewport(&self, slot: u32) -> Option<(f64, f64)> {
        is_windowed_wallpaper(slot)
            .then(|| self.wallpaper_viewports.get(&slot).copied())
            .flatten()
    }

    /// 插件或 Shell 扩展发来的全局光标：换到主窗口的视图里，给主窗口（图库预览跟着桌面上的光标走）。
    /// 主窗口的页面自己也在报（[`Self::on_window`]）的时候这一路要让开，否则两路交替推，「窗口」来源的按键状态会被这边的无按键
    /// 样本打断（拖动被当成松开）：
    /// - `on_desktop` 为假（GNOME Shell 扩展：光标在别的窗口或 Shell 的界面上）而位置落在主窗口里：多半是光标就在主窗口上；
    /// - 在主窗口里按下的拖动还在继续（`window_pressed`）而扩展说左键仍按着、只是不算数（`foreign_left`）：光标已经拖到窗口外，
    ///   页面靠按键期间的指针捕获照样在报。扩展说左键没按着，就是键已经松了而页面没报，拖动状态作废。
    ///   Plasma 的插件在主窗口抓着指针时收不到事件，本来就不会走到这里。
    fn on_global(&mut self, global: (f64, f64), left_down: bool, on_desktop: bool, foreign_left: bool) {
        if self.window_pressed {
            if foreign_left {
                return;
            }
            self.window_pressed = false;
        }
        let probe = &self.probe;
        let Some(info) = self.info.get(|| probe()) else {
            return;
        };
        let locator = &mut self.locator;
        let Some(frame) = self.frame.get(|| locator.locate(&info.title)) else {
            return;
        };
        let Some((view, size)) = self
            .viewport
            .into_iter()
            .chain(info.view_sizes.iter().copied())
            .find_map(|size| window_view_point(global, frame, size).map(|view| (view, size)))
        else {
            return;
        };
        let inside = (0.0..size.0).contains(&view.0) && (0.0..size.1).contains(&view.1);
        if !on_desktop && inside {
            return;
        }
        self.last = Some(view);
        tauri_plugin_cursor::push_external_pointer(
            MAIN_LABEL,
            Sample {
                view,
                inside,
                left_down,
                present: true,
            },
            PointerOrigin::Desktop,
        );
    }

    /// 光标离开了桌面（插件的离开），或会话锁屏了（Shell 扩展的离开）。
    fn on_leave(&mut self) {
        if let Some(view) = self.last {
            tauri_plugin_cursor::push_external_pointer(
                MAIN_LABEL,
                Sample {
                    view,
                    inside: false,
                    left_down: false,
                    present: false,
                },
                PointerOrigin::Desktop,
            );
        }
    }

    /// 光标在主窗口里（主窗口的页面经应用发来）：主窗口收移动与点击；桌面壁纸经 KWin 的主窗口几何换回全局坐标，只收移动
    /// （主窗口里的点击不是点在桌面上）。
    fn on_window(&mut self, message: &Message) {
        let view = (f64::from(message.x), f64::from(message.y));
        let size = (f64::from(message.dx), f64::from(message.dy));
        if ![view.0, view.1, size.0, size.1].iter().all(|v| v.is_finite()) {
            return;
        }
        self.last = Some(view);
        self.viewport = Some(size);
        self.window_pressed = message.buttons & LEFT_BUTTON_BIT != 0;
        tauri_plugin_cursor::push_external_pointer(
            MAIN_LABEL,
            Sample {
                view,
                inside: (0.0..size.0).contains(&view.0) && (0.0..size.1).contains(&view.1),
                left_down: self.window_pressed,
                present: true,
            },
            PointerOrigin::Window,
        );
        let probe = &self.probe;
        let Some(info) = self.info.get(|| probe()) else {
            return;
        };
        let locator = &mut self.locator;
        let Some(frame) = self.frame.get(|| locator.locate(&info.title)) else {
            return;
        };
        let global = window_global_point(view, frame, size);
        for (slot, label) in crate::wallpaper::WALLPAPER_LABELS.iter().enumerate() {
            // 离屏壁纸（Plasma）的视图就是它铺满的那块屏（目前只有一路、屏在全局坐标原点）；普通壁纸窗口（GNOME）按它的位置换
            let (origin, (width, height)) = if let Some(geometry) = tauri_runtime_kbcef::offscreen_geometry(label) {
                ((0.0, 0.0), (f64::from(geometry.width), f64::from(geometry.height)))
            } else if is_windowed_wallpaper(slot as u32) {
                match self.wallpaper_frame(slot as u32) {
                    Some(frame) => ((frame.x, frame.y), (frame.width, frame.height)),
                    None => continue,
                }
            } else {
                continue;
            };
            let wallpaper_view = (global.0 - origin.0, global.1 - origin.1);
            tauri_plugin_cursor::push_external_pointer(
                label,
                Sample {
                    view: wallpaper_view,
                    inside: (0.0..width).contains(&wallpaper_view.0) && (0.0..height).contains(&wallpaper_view.1),
                    left_down: false,
                    present: true,
                },
                PointerOrigin::Desktop,
            );
        }
    }

    /// 光标离开了主窗口（主窗口的页面经应用发来；页面在启动与窗口变大小时也以离开报视口）。桌面壁纸不动：光标若到了桌面上，
    /// 插件接着发。
    fn on_window_leave(&mut self, message: &Message) {
        let size = (f64::from(message.dx), f64::from(message.dy));
        if size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0 {
            self.viewport = Some(size);
        }
        self.window_pressed = false;
        if let Some(view) = self.last {
            tauri_plugin_cursor::push_external_pointer(
                MAIN_LABEL,
                Sample {
                    view,
                    inside: false,
                    left_down: false,
                    present: false,
                },
                PointerOrigin::Window,
            );
        }
    }
}

/// 主窗口的标题与视图尺寸（[`ensure_started`] 用）。
pub fn main_window_probe<R: Runtime>(app: tauri::AppHandle<R>) -> MainWindowProbe {
    Box::new(move || {
        let main = app.get_webview_window(MAIN_LABEL)?;
        let size = main.inner_size().ok()?;
        let scale = main.scale_factor().ok()?.max(0.01);
        // kbcef 的窗口 browser 的 `inner_size` 给的是 CEF Views `GetSize()`（DIP），类型却是 `PhysicalSize`；
        // 两种读法都交出去，由匹配挑（runtime 以后改成真的物理像素也照样认得）
        let raw = (f64::from(size.width), f64::from(size.height));
        Some(MainWindowInfo {
            title: main.title().ok()?,
            view_sizes: vec![raw, (raw.0 / scale, raw.1 / scale)],
        })
    })
}

/// 应用自己往这个 socket 发的发送端（不绑地址，发完就丢）。
static SENDER: OnceLock<Option<UnixDatagram>> = OnceLock::new();

/// 主窗口的页面把自己收到的鼠标交过来：照协议拼成 [`Kind::Window`] / [`Kind::WindowLeave`] 发到 socket，和插件的消息在同一条线程
/// 里依次处理。`view` 是主窗口视图坐标（CSS 像素），`viewport` 是视口宽高。socket 没起来时丢掉。
pub fn send_window_pointer(view: (f64, f64), viewport: (f64, f64), left_down: bool, present: bool) {
    send_page_pointer(if present { 5 } else { 6 }, 0, view, viewport, left_down);
}

/// 普通壁纸窗口（GNOME）的页面报视口宽高：拼成 [`Kind::WallpaperViewport`] 发到 socket，和别的消息在同一条线程里处理。
/// `slot` 是窗口在池里的序号。
pub fn send_wallpaper_viewport(slot: u32, viewport: (f64, f64)) {
    send_page_pointer(8, slot, (0.0, 0.0), viewport, false);
}

fn send_page_pointer(kind: u16, slot: u32, view: (f64, f64), viewport: (f64, f64), left_down: bool) {
    let Some(Some(path)) = SOCKET_PATH.get() else {
        return;
    };
    let Some(sender) = SENDER
        .get_or_init(|| {
            let socket = UnixDatagram::unbound().ok()?;
            socket.set_nonblocking(true).ok()?;
            Some(socket)
        })
        .as_ref()
    else {
        return;
    };
    let message = encode_message(
        kind,
        slot,
        (view.0 as f32, view.1 as f32),
        if left_down { LEFT_BUTTON_BIT } else { 0 },
        (viewport.0 as f32, viewport.1 as f32),
    );
    // 发不出去（缓冲满）就丢，同插件
    let _ = sender.send_to(&message, path);
}

/// 照 [`Message::parse`] 的格式拼一条消息（`button` 字段恒为 0）。
fn encode_message(kind: u16, slot: u32, (x, y): (f32, f32), buttons: u32, (dx, dy): (f32, f32)) -> [u8; MESSAGE_LEN] {
    let mut out = [0u8; MESSAGE_LEN];
    out[0..2].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    out[2..4].copy_from_slice(&kind.to_le_bytes());
    out[4..8].copy_from_slice(&slot.to_le_bytes());
    out[8..12].copy_from_slice(&x.to_le_bytes());
    out[12..16].copy_from_slice(&y.to_le_bytes());
    out[20..24].copy_from_slice(&buttons.to_le_bytes());
    out[24..28].copy_from_slice(&dx.to_le_bytes());
    out[28..32].copy_from_slice(&dy.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(kind: u16, slot: u32, x: f32, y: f32, buttons: u32, delta: (f32, f32)) -> [u8; MESSAGE_LEN] {
        encode_message(kind, slot, (x, y), buttons, delta)
    }

    #[test]
    fn window_messages_parse_and_stay_out_of_the_desktop_path() {
        let message = Message::parse(&encode(5, 0, 120.5, 80.0, 1, (1199.0, 799.0))).unwrap();
        assert_eq!(message.kind, Kind::Window);
        assert_eq!((message.x, message.y, message.dx, message.dy, message.buttons), (120.5, 80.0, 1199.0, 799.0, 1));
        assert_eq!(Message::parse(&encode(6, 0, 0.0, 0.0, 0, (0.0, 0.0))).unwrap().kind, Kind::WindowLeave);
        // 没有全局坐标、也不会被当成桌面壁纸的样本
        assert_eq!(message.global(), None);
        let mut state = SlotState::default();
        assert!(to_sample(&mut state, &message, (2648.0, 1490.0)).is_none());
    }

    #[test]
    fn global_and_view_points_round_trip_through_the_frame() {
        let frame = FrameGeometry {
            x: 187.0,
            y: 292.5,
            width: 1199.25,
            height: 827.5,
        };
        let view = (1199.0, 799.0);
        let global = window_global_point((100.0, 200.0), frame, view);
        let back = window_view_point(global, frame, view).unwrap();
        assert!((back.0 - 100.0).abs() < 1e-9 && (back.1 - 200.0).abs() < 1e-9);
        // 视图左上角在框架里扣掉标题栏（28.375）与一侧边框（0.125）的位置
        assert_eq!(window_global_point((0.0, 0.0), frame, view), (187.125, 320.875));
    }

    #[test]
    fn parses_the_fixed_layout() {
        let message = Message::parse(&encode(2, 3, 0.25, 0.5, 1, (700.0, 300.0))).unwrap();
        assert_eq!(
            message,
            Message {
                kind: Kind::Button,
                slot: 3,
                x: 0.25,
                y: 0.5,
                buttons: 1,
                dx: 700.0,
                dy: 300.0,
            }
        );
        assert_eq!(message.global(), Some((700.0, 300.0)));
        // 离开、滚轮没有全局坐标
        assert_eq!(Message::parse(&encode(3, 0, 0.0, 0.0, 0, (1.0, 2.0))).unwrap().global(), None);
        assert_eq!(Message::parse(&encode(4, 0, 0.0, 0.0, 0, (1.0, 2.0))).unwrap().global(), None);
    }

    #[test]
    fn gnome_client_side_title_bar_fits_with_the_page_viewport() {
        // 实测（GNOME 50 嵌套会话，缩放 1.45）：mutter 的框架含 Chromium 自绘的标题栏，页面视口 1122x674
        let frame = FrameGeometry {
            x: 2592.0,
            y: 147.0,
            width: 1122.0,
            height: 722.0,
        };
        assert_eq!(
            window_view_point((2600.0, 200.0), frame, (1122.0, 674.0)),
            Some((8.0, 5.0))
        );
        // 运行时给的窗口尺寸含标题栏与阴影（1200x800），比框架还大，对不上
        assert_eq!(window_view_point((2600.0, 200.0), frame, (1200.0, 800.0)), None);
    }

    #[test]
    fn rejects_wrong_length_version_and_kind() {
        let good = encode(1, 0, 0.0, 0.0, 0, (0.0, 0.0));
        assert!(Message::parse(&good[..31]).is_none());
        let mut longer = [0u8; MESSAGE_LEN + 1];
        longer[..MESSAGE_LEN].copy_from_slice(&good);
        assert!(Message::parse(&longer).is_none());
        let mut version = good;
        version[0] = 2;
        assert!(Message::parse(&version).is_none());
        assert!(Message::parse(&encode(9, 0, 0.0, 0.0, 0, (0.0, 0.0))).is_none());
    }

    #[test]
    fn wallpaper_viewport_messages_carry_the_slot_and_stay_out_of_the_desktop_path() {
        let message = Message::parse(&encode(8, 1, 0.0, 0.0, 0, (1850.0, 1053.0))).unwrap();
        assert_eq!((message.kind, message.slot, message.dx, message.dy), (Kind::WallpaperViewport, 1, 1850.0, 1053.0));
        // dx / dy 是视口宽高，不是全局坐标：不能被当成插件发来的桌面光标
        assert_eq!(message.global(), None);
        assert_eq!(to_sample(&mut SlotState::default(), &message, (1.0, 1.0)), None);
        // 7（壁纸页面自己报位置）已停用：桌面上的鼠标改由 Shell 扩展发 1 / 2 / 3
        assert!(Message::parse(&encode(7, 1, 300.5, 20.0, 1, (1280.0, 800.0))).is_none());
    }

    #[test]
    fn shell_extension_samples_scale_to_the_page_viewport() {
        // 实测（GNOME 42.9 Xorg）：壁纸窗口框架 (70, 27) 1850×1053，页面视口同尺寸；光标在全局 (1760, 700)
        let frame = (70.0_f32, 27.0_f32, 1850.0_f32, 1053.0_f32);
        let global = (1760.0_f32, 700.0_f32);
        let normalized = ((global.0 - frame.0) / frame.2, (global.1 - frame.1) / frame.3);
        let message = Message::parse(&encode(1, 0, normalized.0, normalized.1, 0, global)).unwrap();
        assert_eq!(message.global(), Some((1760.0, 700.0)));
        let sample = to_sample(&mut SlotState::default(), &message, (1850.0, 1053.0)).unwrap();
        assert!((sample.view.0 - 1690.0).abs() < 0.01 && (sample.view.1 - 673.0).abs() < 0.01, "{:?}", sample.view);
        assert!(sample.inside && sample.present);
        // 光标在顶栏那一条（壁纸窗口上方）：越界的归一化坐标不算在窗口里
        let above = Message::parse(&encode(1, 0, 0.5, -0.01, OFF_DESKTOP_BIT, (995.0, 16.0))).unwrap();
        assert!(!to_sample(&mut SlotState::default(), &above, (1850.0, 1053.0)).unwrap().inside);
    }

    #[test]
    fn a_drag_begun_in_the_main_window_is_not_interrupted_by_the_shell_extension() {
        // 主窗口里按下后拖到窗口外：页面靠指针捕获继续报（左键按着），扩展同时报全局光标（左键按着但不算数）。
        // 扩展这一路要让开，否则主窗口的 frame 收到「没按着」的样本，拖动被当成松开
        let mut main = MainWindow::new(Box::new(|| None));
        let window = |x: f32, buttons| Message::parse(&encode(5, 0, x, 300.0, buttons, (1200.0, 800.0))).unwrap();
        main.on_window(&window(600.0, LEFT_BUTTON_BIT));
        assert!(main.window_pressed);
        // 光标到了桌面上（扩展：在桌面上、左键是别处按下的）与别的窗口上（不在桌面上），拖动都还在
        main.on_global((1700.0, 700.0), false, true, true);
        main.on_global((1700.0, 300.0), false, false, true);
        assert!(main.window_pressed);
        // 页面报松开：之后扩展这一路照常
        main.on_window(&window(1300.0, 0));
        assert!(!main.window_pressed);

        // 键在窗口外松开而页面没报：扩展说左键没按着，拖动状态作废
        main.on_window(&window(600.0, LEFT_BUTTON_BIT));
        main.on_global((1700.0, 700.0), false, true, false);
        assert!(!main.window_pressed);

        // 光标离开主窗口（页面的离开）同样结束
        main.on_window(&window(600.0, LEFT_BUTTON_BIT));
        main.on_window_leave(&Message::parse(&encode(6, 0, 0.0, 0.0, 0, (1200.0, 800.0))).unwrap());
        assert!(!main.window_pressed);
    }

    #[test]
    fn foreign_left_is_flagged_without_counting_as_a_press() {
        let on_desktop = Message::parse(&encode(1, 0, 0.5, 0.5, FOREIGN_LEFT_BIT, (960.0, 540.0))).unwrap();
        assert!(on_desktop.on_desktop() && on_desktop.foreign_left() && !on_desktop.left_down());
        let off = Message::parse(&encode(1, 0, 0.5, 0.5, OFF_DESKTOP_BIT | FOREIGN_LEFT_BIT, (960.0, 540.0))).unwrap();
        assert!(!off.on_desktop() && off.foreign_left() && !off.left_down());
        // 在桌面上按下的：算数，不带这一位
        let pressed = Message::parse(&encode(2, 0, 0.5, 0.5, LEFT_BUTTON_BIT, (960.0, 540.0))).unwrap();
        assert!(pressed.left_down() && !pressed.foreign_left());
    }

    #[test]
    fn off_desktop_samples_move_the_wallpaper_without_clicking() {
        // 同 Windows：光标在别的窗口上时壁纸照样跟着动，只有桌面上的按键才算
        let mut state = SlotState::default();
        let size = (1920.0, 1080.0);
        let sample = |state: &mut SlotState, buttons| {
            let message = Message::parse(&encode(1, 0, 0.5, 0.5, buttons, (960.0, 540.0))).unwrap();
            (message.on_desktop(), to_sample(state, &message, size).unwrap())
        };
        let (on_desktop, moved) = sample(&mut state, OFF_DESKTOP_BIT);
        assert!(!on_desktop && moved.present && moved.inside && !moved.left_down);
        assert_eq!(moved.view, (960.0, 540.0));
        // 扩展在桌面之外不带按键；万一带了也不算
        assert!(!sample(&mut state, OFF_DESKTOP_BIT | LEFT_BUTTON_BIT).1.left_down);
        // 回到桌面上：按键照常
        let (on_desktop, pressed) = sample(&mut state, LEFT_BUTTON_BIT);
        assert!(on_desktop && pressed.left_down);
        // Plasma 插件的消息从不带这一位
        assert!(Message::parse(&encode(2, 0, 0.5, 0.5, 7, (0.0, 0.0))).unwrap().on_desktop());
    }

    #[test]
    fn normalized_coordinates_scale_to_the_view_and_leave_keeps_the_last_position() {
        let mut state = SlotState::default();
        let size = (2648.0, 1490.0);
        let sample = |state: &mut SlotState, kind, x, y, buttons| {
            to_sample(state, &Message::parse(&encode(kind, 0, x, y, buttons, (0.0, 0.0))).unwrap(), size)
        };
        let moved = sample(&mut state, 1, 0.5, 0.25, 0).unwrap();
        assert_eq!(moved.view, (1324.0, 372.5));
        assert!(moved.inside && moved.present && !moved.left_down);
        let pressed = sample(&mut state, 2, 0.5, 0.25, 1).unwrap();
        assert!(pressed.left_down);
        // 只按右键不算左键
        assert!(!sample(&mut state, 2, 0.5, 0.25, 2).unwrap().left_down);
        // 拖出范围：照给位置，不在范围内
        let outside = sample(&mut state, 1, 1.2, 0.25, 1).unwrap();
        assert!(!outside.inside && outside.present);
        let left = sample(&mut state, 3, 0.0, 0.0, 0).unwrap();
        assert_eq!(left.view, outside.view);
        assert!(!left.present && !left.inside);
        assert!(sample(&mut state, 4, 0.0, 0.0, 0).is_none(), "滚轮先丢弃");
        assert!(sample(&mut state, 1, f32::NAN, 0.0, 0).is_none());
    }

    #[test]
    fn global_points_map_into_the_main_window_without_the_decoration() {
        // 实测（KWin 6.6.4，缩放 1.45）：主窗口视图 1199×799，框架 (776.38, 470.72) 1199.31×827.59（标题栏约 28.6）
        let frame = FrameGeometry {
            x: 776.375,
            y: 470.75,
            width: 1199.25,
            height: 827.5,
        };
        let view = (1199.0, 799.0);
        let (x, y) = window_view_point((876.5, 699.25), frame, view).unwrap();
        assert!((x - 99.999).abs() < 0.01 && (y - 200.125).abs() < 0.01, "{x}, {y}");
        // 光标在窗口外（桌面上）：照给，可为负
        let (x, y) = window_view_point((100.0, 300.0), frame, view).unwrap();
        assert!(x < 0.0 && y < 0.0);
        // 尺寸对不上（拿错了窗口、或尺寸读法不对）不认
        assert!(window_view_point((0.0, 0.0), frame, (826.9, 551.0)).is_none());
        assert!(window_view_point((0.0, 0.0), frame, (1300.0, 799.0)).is_none());
        // 没有装饰（无边框窗口）与取整误差
        let borderless = FrameGeometry {
            x: 10.0,
            y: 20.0,
            width: 1198.0,
            height: 799.0,
        };
        assert_eq!(window_view_point((15.0, 25.0), borderless, view), Some((5.0, 5.0)));
    }

    #[test]
    fn cached_values_refresh_after_the_ttl() {
        let mut cached = Cached::new(Duration::from_millis(30));
        let mut calls = 0;
        assert_eq!(cached.get(|| { calls += 1; calls }), 1);
        assert_eq!(cached.get(|| { calls += 1; calls }), 1);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(cached.get(|| { calls += 1; calls }), 2);
    }
}
