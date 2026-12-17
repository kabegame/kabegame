//! Linux（Wayland）上合成器的主显示设备，以及让 Chromium GPU 进程里的 Vulkan 设备和 GL 落在同一块显卡上。
//!
//! Chromium 在 Linux 上用 GL 合成，Dawn 要拿硬件适配器只能走 Vulkan 并与 GL 共享图像（`webgpu_on_vk_via_gl_interop`）。
//! 三方各自选卡：
//! - GL 跟着合成器的主设备：Chromium 的 Wayland 层按 dmabuf feedback 的 `main_device` 加 `--render-node-override`；
//! - 共享图像的 Vulkan 设备由 Chromium 自己建，Linux 上取枚举出来的第一块（`VulkanDeviceQueue::Initialize`）；
//! - Dawn 自己枚举、按电源偏好挑。
//!
//! Vulkan 的枚举顺序由 Mesa 的 `device_select` 隐式层决定。Chromium 的 Vulkan 实例不开 `VK_KHR_wayland_surface`，
//! 这个层于是按开机主显卡（`boot_vga`）排序，混合显卡笔记本上通常是核显，而 GL 在合成器那块卡上：共享图像跨卡导入失败，
//! 十几秒内设备丢失。这里在 `main` 里、起任何线程之前，查出合成器主设备的 PCI `vendor:device`，写进
//! `MESA_VK_DEVICE_SELECT=<vid>:<did>!`：GPU 进程继承它，`!` 让 `device_select` 只暴露这一块卡，Chromium 与 Dawn
//! 的 Vulkan 实例都只看得到它。
//!
//! 合成器主设备的探测（`zwp_linux_dmabuf_v1` v4 默认 feedback 的 `main_device`）也给插件模式推流用（dmabuf 要分配在这块卡上，
//! 见 `wallpaper::manager::plasma::pipewire::device`），进程内只探测一次。
//!
//! 环境变量：`KABEGAME_VK_ALIGN=0` 关掉对齐；用户已经自己选过卡（[`USER_SELECTION`]）时不动。
//! 见 `cocs/wpe/scene/HOST.md`「Linux 上的 WebGPU 适配器」。

use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use wayland_client::backend::WaylandError;
use wayland_client::protocol::{wl_callback, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_feedback_v1::{
    self, ZwpLinuxDmabufFeedbackV1,
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::{
    self, ZwpLinuxDmabufV1,
};

/// 逃生口：`KABEGAME_VK_ALIGN=0` 不对齐 Vulkan 设备。
const ENV_SWITCH: &str = "KABEGAME_VK_ALIGN";
/// Mesa `device_select` 层读的变量。
const DEVICE_SELECT_ENV: &str = "MESA_VK_DEVICE_SELECT";
/// 用户已经自己选过卡（Mesa / NVIDIA PRIME 渲染卸载 / 只装载指定 ICD）时不动。
const USER_SELECTION: &[&str] = &[
    DEVICE_SELECT_ENV,
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "VK_ICD_FILENAMES",
    "VK_DRIVER_FILES",
];
/// runtime 的后端覆盖（`tauri_runtime_kbcef` 的 `linux_ozone_platform`）：强制 X11 时 Chromium 不按合成器的主设备选 GL。
const OZONE_OVERRIDE_ENV: &str = "KABEGAME_OZONE_PLATFORM";
/// 连合成器读 feedback 的总时限。
const DEVICE_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// 合成器的主显示设备。
pub struct CompositorDevice {
    /// feedback 报的设备号（可能是 card 节点，也可能就是 render node）
    pub dev: libc::dev_t,
    /// 同一块 GPU 的 render node；找不到时 `None`
    pub render_node: Option<PathBuf>,
}

static COMPOSITOR: OnceLock<Result<CompositorDevice, String>> = OnceLock::new();

/// 合成器的主显示设备；进程内只探测一次（第一次调用时连合成器，最长 [`DEVICE_PROBE_TIMEOUT`]）。不是 Wayland 会话、
/// 连不上或合成器不报时返回原因。
pub fn compositor_device() -> Result<&'static CompositorDevice, &'static str> {
    COMPOSITOR
        .get_or_init(probe_compositor_device)
        .as_ref()
        .map_err(String::as_str)
}

/// 合成器主显示设备的 render node。
pub fn compositor_render_node() -> Option<&'static Path> {
    compositor_device().ok()?.render_node.as_deref()
}

fn probe_compositor_device() -> Result<CompositorDevice, String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        return Err("不是 Wayland 会话".to_string());
    }
    let dev = wayland_main_device()?;
    Ok(CompositorDevice {
        dev,
        render_node: render_node_for_dev(dev),
    })
}

/// [`align_vulkan_device_with_compositor`] 的决定，日志系统起来之后由 [`log_alignment`] 打出来。
static DECISION: OnceLock<String> = OnceLock::new();

/// 在 `main` 里、起任何线程之前调用：按合成器的主显示设备写 `MESA_VK_DEVICE_SELECT`。此时日志系统还没起来，
/// 决定先记下，由 [`log_alignment`] 补打。
pub fn align_vulkan_device_with_compositor() {
    let env = |key: &str| std::env::var(key).ok();
    let decision = decide(&env, &pci_render_nodes(), || {
        let device = compositor_device().map_err(str::to_string)?;
        device.render_node.clone().ok_or_else(|| {
            format!(
                "主显示设备 {}:{} 找不到对应的 render node",
                libc::major(device.dev),
                libc::minor(device.dev)
            )
        })
    });
    let note = match decision {
        Decision::Skip(reason) => reason,
        Decision::Select { value, node } => {
            // SAFETY: 在 main 里、起任何线程之前调用（同 export_desktop_proxy_env 与 runtime 写 GDK_BACKEND），
            // 没有别的线程同时读写环境变量。
            unsafe { std::env::set_var(DEVICE_SELECT_ENV, &value) };
            format!(
                "Vulkan 设备对齐合成器的主显示设备 {}：{DEVICE_SELECT_ENV}={value}",
                node.display()
            )
        }
    };
    let _ = DECISION.set(note);
}

/// 日志系统起来之后补打一次对齐的决定。
pub fn log_alignment() {
    if let Some(note) = DECISION.get() {
        tracing::info!("{note}");
    }
}

/// 一块 PCI 显卡的 render node。
#[derive(Debug, Clone, PartialEq, Eq)]
struct PciGpu {
    node: PathBuf,
    vendor: u16,
    device: u16,
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// 不写环境变量（原因）
    Skip(String),
    /// 写 `MESA_VK_DEVICE_SELECT=value`
    Select { value: String, node: PathBuf },
}

/// 对齐的决定（纯函数）。`env` 读环境变量，`gpus` 是全部 PCI 显卡的 render node，`compositor` 取合成器主设备的
/// render node：只在有两块以上的卡时才调（要连一次合成器）。
fn decide(
    env: &dyn Fn(&str) -> Option<String>,
    gpus: &[PciGpu],
    compositor: impl FnOnce() -> Result<PathBuf, String>,
) -> Decision {
    if env(ENV_SWITCH).is_some_and(|value| value.trim() == "0") {
        return Decision::Skip(format!("{ENV_SWITCH}=0，不对齐 Vulkan 设备"));
    }
    if let Some(key) = USER_SELECTION
        .iter()
        .find(|key| env(**key).is_some_and(|value| !value.trim().is_empty()))
    {
        return Decision::Skip(format!("已设 {key}，不对齐 Vulkan 设备"));
    }
    if env(OZONE_OVERRIDE_ENV).is_some_and(|value| value.trim().eq_ignore_ascii_case("x11")) {
        return Decision::Skip(format!(
            "{OZONE_OVERRIDE_ENV}=x11，GL 不跟合成器的主显示设备，不对齐 Vulkan 设备"
        ));
    }
    if gpus.len() < 2 {
        return Decision::Skip(format!(
            "只有 {} 块 PCI 显卡，不对齐 Vulkan 设备",
            gpus.len()
        ));
    }
    let node = match compositor() {
        Ok(node) => node,
        Err(e) => return Decision::Skip(format!("取不到合成器的主显示设备（{e}），不对齐 Vulkan 设备")),
    };
    let Some(gpu) = gpus.iter().find(|gpu| gpu.node == node) else {
        return Decision::Skip(format!(
            "合成器的主显示设备 {} 不是 PCI 显卡，不对齐 Vulkan 设备",
            node.display()
        ));
    };
    let same_model = gpus
        .iter()
        .filter(|other| (other.vendor, other.device) == (gpu.vendor, gpu.device))
        .count();
    if same_model > 1 {
        // device_select 只认 vendor:device，两块同型号的卡分不开
        return Decision::Skip(format!(
            "有 {same_model} 块 {:04x}:{:04x}，无法只选合成器那一块，不对齐 Vulkan 设备",
            gpu.vendor, gpu.device
        ));
    }
    Decision::Select {
        value: format!("{:04x}:{:04x}!", gpu.vendor, gpu.device),
        node,
    }
}

/// `/dev/dri/renderD*` 里是 PCI 设备的那些，按节点名排序。
fn pci_render_nodes() -> Vec<PciGpu> {
    let Ok(entries) = std::fs::read_dir("/dev/dri") else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("renderD"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let sys = Path::new("/sys/class/drm").join(&name).join("device");
            let subsystem = std::fs::canonicalize(sys.join("subsystem")).ok()?;
            if subsystem.file_name()? != "pci" {
                return None;
            }
            let read_id = |file: &str| parse_pci_id(&std::fs::read_to_string(sys.join(file)).ok()?);
            Some(PciGpu {
                node: Path::new("/dev/dri").join(&name),
                vendor: read_id("vendor")?,
                device: read_id("device")?,
            })
        })
        .collect()
}

/// sysfs 的 `vendor` / `device`（`0x10de\n`）。
fn parse_pci_id(text: &str) -> Option<u16> {
    let text = text.trim();
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    u16::from_str_radix(hex, 16).ok()
}

#[derive(Default)]
struct Probe {
    dmabuf: Option<ZwpLinuxDmabufV1>,
    main_device: Option<libc::dev_t>,
    done: bool,
    sync_done: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == ZwpLinuxDmabufV1::interface().name && version >= 4 {
                state.dmabuf = Some(registry.bind::<ZwpLinuxDmabufV1, _, _>(name, 4, qh, ()));
            }
        }
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &ZwpLinuxDmabufV1,
        _: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufFeedbackV1,
        event: zwp_linux_dmabuf_feedback_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_dmabuf_feedback_v1::Event::MainDevice { device } => {
                // 协议：dev_t 按本机字节序原样放进数组
                if let Ok(bytes) = <[u8; std::mem::size_of::<libc::dev_t>()]>::try_from(device.as_slice()) {
                    state.main_device = Some(libc::dev_t::from_ne_bytes(bytes));
                }
            }
            zwp_linux_dmabuf_feedback_v1::Event::Done => state.done = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.sync_done = true;
        }
    }
}

fn is_would_block(err: &WaylandError) -> bool {
    matches!(err, WaylandError::Io(io_err) if io_err.kind() == std::io::ErrorKind::WouldBlock)
}

fn roundtrip_probe(
    conn: &Connection,
    queue: &mut wayland_client::EventQueue<Probe>,
    qh: &QueueHandle<Probe>,
    probe: &mut Probe,
    deadline: Instant,
) -> Result<(), String> {
    probe.sync_done = false;
    conn.display().sync(qh, ());
    let mut need_flush = true;

    while !probe.sync_done {
        queue
            .dispatch_pending(probe)
            .map_err(|e| format!("Wayland 分发失败: {e}"))?;
        if probe.sync_done {
            break;
        }
        if need_flush {
            match conn.flush() {
                Ok(()) => need_flush = false,
                Err(ref e) if is_would_block(e) => need_flush = true,
                Err(e) => return Err(format!("Wayland flush 失败: {e}")),
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return Err("Wayland roundtrip 超时".to_string());
        }
        let timeout_ms = deadline
            .saturating_duration_since(now)
            .as_millis()
            .clamp(1, i32::MAX as u128) as i32;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let mut pfd = libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN | if need_flush { libc::POLLOUT } else { 0 },
            revents: 0,
        };
        // SAFETY: `pfd.fd` 来自本次有效的 `guard`。
        let polled = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if polled < 0 {
            let err = std::io::Error::last_os_error();
            drop(guard);
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("Wayland poll 失败: {err}"));
        }
        if pfd.revents & libc::POLLIN != 0 {
            match guard.read() {
                Ok(_) => {}
                Err(ref e) if is_would_block(e) => {}
                Err(e) => return Err(format!("Wayland 读事件失败: {e}")),
            }
        } else {
            drop(guard);
        }
        if pfd.revents & libc::POLLOUT != 0 {
            need_flush = true;
        }
        if pfd.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
            return Err("Wayland 连接断开".to_string());
        }
    }
    Ok(())
}

/// 单独连一次合成器，读默认 feedback 的 `main_device`，读完就断开。不起线程（`main` 里起任何线程之前也调它）。
fn wayland_main_device() -> Result<libc::dev_t, String> {
    let deadline = Instant::now() + DEVICE_PROBE_TIMEOUT;
    let conn = crate::wallpaper::manager::layer_shell::connect_wayland_with_timeout(deadline, None)?;
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut probe = Probe::default();
    roundtrip_probe(&conn, &mut queue, &qh, &mut probe, deadline)?;
    let Some(dmabuf) = probe.dmabuf.clone() else {
        return Err("合成器没有 zwp_linux_dmabuf_v1 v4".to_string());
    };
    let feedback = dmabuf.get_default_feedback(&qh, ());
    // feedback 的事件在一两轮 roundtrip 内到齐，以 done 收尾
    for _ in 0..4 {
        if probe.done {
            break;
        }
        roundtrip_probe(&conn, &mut queue, &qh, &mut probe, deadline)?;
    }
    feedback.destroy();
    dmabuf.destroy();
    let _ = conn.flush();
    probe
        .main_device
        .ok_or_else(|| "默认 feedback 没有给 main_device".to_string())
}

/// 设备号（可能是 card 节点，也可能就是 render node）→ 同一块 GPU 的 render node：按 sysfs 里的 `device` 链接比对。
fn render_node_for_dev(dev: libc::dev_t) -> Option<PathBuf> {
    let sys_device = std::fs::canonicalize(format!(
        "/sys/dev/char/{}:{}/device",
        libc::major(dev),
        libc::minor(dev)
    ))
    .ok()?;
    let entries = std::fs::read_dir("/dev/dri").ok()?;
    let mut nodes: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("renderD"))
        .collect();
    nodes.sort();
    nodes.into_iter().find_map(|name| {
        let device = std::fs::canonicalize(Path::new("/sys/class/drm").join(&name).join("device")).ok()?;
        (device == sys_device).then(|| Path::new("/dev/dri").join(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn gpu(node: &str, vendor: u16, device: u16) -> PciGpu {
        PciGpu {
            node: PathBuf::from(node),
            vendor,
            device,
        }
    }

    /// 核显 AMD 在前、独显 NVIDIA 在后（报告者的笔记本）
    fn hybrid() -> Vec<PciGpu> {
        vec![
            gpu("/dev/dri/renderD128", 0x1002, 0x164e),
            gpu("/dev/dri/renderD129", 0x10de, 0x2d59),
        ]
    }

    fn run(env: &[(&str, &str)], gpus: &[PciGpu], compositor: Result<&str, &str>) -> Decision {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let lookup = move |key: &str| env.get(key).cloned();
        decide(&lookup, gpus, || {
            compositor.map(PathBuf::from).map_err(str::to_string)
        })
    }

    fn is_skip(decision: &Decision) -> bool {
        matches!(decision, Decision::Skip(_))
    }

    #[test]
    fn two_gpus_align_to_the_compositor_device() {
        assert_eq!(
            run(&[], &hybrid(), Ok("/dev/dri/renderD129")),
            Decision::Select {
                value: "10de:2d59!".to_string(),
                node: PathBuf::from("/dev/dri/renderD129"),
            }
        );
        assert_eq!(
            run(&[], &hybrid(), Ok("/dev/dri/renderD128")),
            Decision::Select {
                value: "1002:164e!".to_string(),
                node: PathBuf::from("/dev/dri/renderD128"),
            }
        );
    }

    #[test]
    fn user_selection_is_left_alone() {
        for key in USER_SELECTION {
            let decision = run(&[(*key, "1")], &hybrid(), Ok("/dev/dri/renderD129"));
            assert!(is_skip(&decision), "{key}: {decision:?}");
        }
        // 空值不算选过卡
        assert!(!is_skip(&run(&[("DRI_PRIME", " ")], &hybrid(), Ok("/dev/dri/renderD129"))));
    }

    #[test]
    fn switch_and_x11_override_turn_it_off() {
        assert!(is_skip(&run(&[(ENV_SWITCH, "0")], &hybrid(), Ok("/dev/dri/renderD129"))));
        assert!(!is_skip(&run(&[(ENV_SWITCH, "1")], &hybrid(), Ok("/dev/dri/renderD129"))));
        assert!(is_skip(&run(&[(OZONE_OVERRIDE_ENV, "X11")], &hybrid(), Ok("/dev/dri/renderD129"))));
        assert!(!is_skip(&run(&[(OZONE_OVERRIDE_ENV, "wayland")], &hybrid(), Ok("/dev/dri/renderD129"))));
    }

    #[test]
    fn single_gpu_does_not_probe_the_compositor() {
        let gpus = vec![gpu("/dev/dri/renderD128", 0x10de, 0x2685)];
        let env = |_: &str| -> Option<String> { None };
        let decision = decide(&env, &gpus, || panic!("单显卡不该连合成器"));
        assert!(is_skip(&decision));
        assert!(is_skip(&decide(&env, &[], || panic!("没有显卡不该连合成器"))));
    }

    #[test]
    fn two_gpus_of_the_same_model_are_not_separable() {
        let gpus = vec![
            gpu("/dev/dri/renderD128", 0x1002, 0x744c),
            gpu("/dev/dri/renderD129", 0x1002, 0x744c),
        ];
        assert!(is_skip(&run(&[], &gpus, Ok("/dev/dri/renderD128"))));
    }

    #[test]
    fn compositor_device_missing_or_not_listed() {
        assert!(is_skip(&run(&[], &hybrid(), Err("不是 Wayland 会话"))));
        // 合成器在非 PCI 设备上（例如虚拟显示设备）
        assert!(is_skip(&run(&[], &hybrid(), Ok("/dev/dri/renderD130"))));
    }

    #[test]
    fn pci_ids_parse_like_sysfs() {
        assert_eq!(parse_pci_id("0x10de\n"), Some(0x10de));
        assert_eq!(parse_pci_id("0x164E"), Some(0x164e));
        assert_eq!(parse_pci_id("1002"), Some(0x1002));
        assert_eq!(parse_pci_id(""), None);
        assert_eq!(parse_pci_id("0x12345"), None);
    }
}
