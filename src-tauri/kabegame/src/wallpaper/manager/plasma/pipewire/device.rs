//! 找合成器的主显示设备（render node）。dmabuf 必须分配在这张卡上：插件的消费端不做设备协商，在别的卡上分配的
//! dmabuf 导入失败（KPipeWire 时代报 `EGL_BAD_ALLOC`），消费端就整路改用共享内存重新连。
//! CEF 的 GPU 进程在 Wayland 下也按合成器的主设备选卡，所以两边自然在同一张卡上。
//!
//! Wayland：`zwp_linux_dmabuf_v1` v4 的默认 feedback 的 `main_device`（Chromium 选卡用的也是它）。探测在 [`crate::linux_gpu`]，
//! 进程内只做一次（启动时对齐 Vulkan 设备也用它）。X11 不找：plasmashell 默认用 GLX，消费端没有 EGL 就只要共享内存。
//!
//! 环境变量 `KABEGAME_PIPEWIRE_RENDER_NODE`：`none` / `off` / `0` 关掉 dmabuf（离屏 browser 走软件绘制、流只给共享内存），
//! 其它值当作 render node 路径直接用（调试多卡用）。

use std::path::PathBuf;

const ENV_OVERRIDE: &str = "KABEGAME_PIPEWIRE_RENDER_NODE";

/// dmabuf 推流用哪张卡；`None` 表示不走 dmabuf（原因已记日志）。
pub fn render_node() -> Option<PathBuf> {
    if let Ok(value) = std::env::var(ENV_OVERRIDE) {
        let value = value.trim();
        if matches!(value, "" | "none" | "off" | "0") {
            tracing::info!("{ENV_OVERRIDE}={value:?}：壁纸推流不用 dmabuf");
            return None;
        }
        return Some(PathBuf::from(value));
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        tracing::info!("不是 Wayland 会话：壁纸推流只用共享内存");
        return None;
    }
    let device = match crate::linux_gpu::compositor_device() {
        Ok(device) => device,
        Err(e) => {
            tracing::warn!("取合成器的主显示设备失败，壁纸推流只用共享内存: {e}");
            return None;
        }
    };
    let dev = device.dev;
    match device.render_node.clone() {
        Some(node) => {
            tracing::info!(
                "合成器的主显示设备 {}:{} → {}",
                libc::major(dev),
                libc::minor(dev),
                node.display()
            );
            Some(node)
        }
        None => {
            tracing::warn!(
                "合成器的主显示设备 {}:{} 找不到对应的 render node，壁纸推流只用共享内存",
                libc::major(dev),
                libc::minor(dev)
            );
            None
        }
    }
}
