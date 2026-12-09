//! 自绘标题栏的窗口登记：只有登记过的 webview 才把页面的拖动区（CSS `app-region`）交给窗口，
//! macOS 上登记过的无边框窗口保留红绿灯并按登记的高度摆放。
//!
//! 页面里声明了 `app-region: drag / no-drag` 的元素由 Blink 汇总成拖动区列表报给浏览器进程
//! （`CefDragHandler::OnDraggableRegionsChanged`）；CEF 不会自己把它交给 Views 窗口，要客户端调
//! `CefWindow::SetDraggableRegions`。有边框窗口的框架视图同样会把拖动区答成标题栏，所以不能对所有
//! webview 转发：畅游、爬虫窗口里的外部网页可以写 `app-region: drag`，不能让它们决定窗口哪里可拖。
//!
//! 登记过的无边框窗口还把标题栏高度报给 CEF（窗口 delegate 的 `titlebar_height`）：
//! - Linux：CEF 补丁 15 据此给它换上客户端装饰的窗口框架（阴影、圆角、窗口外的缩放带）。有阴影时窗口 bounds
//!   比看得见的窗口大一圈，[`FrameInsets`] 是这圈边距，`runtime.rs` 用它把尺寸换算成看得见的窗口。
//! - macOS：CEF 拿它当系统标题栏的高度，窗口保留红绿灯（`with_standard_window_buttons`），红绿灯垂直居中在
//!   这么高的一条里。阴影、圆角、窗口边线都是系统的，窗口 bounds 就是看得见的窗口。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn table() -> &'static Mutex<HashMap<String, f32>> {
    static TABLE: OnceLock<Mutex<HashMap<String, f32>>> = OnceLock::new();
    TABLE.get_or_init(Default::default)
}

/// 建窗前登记：`label` 的窗口由应用页自己画标题栏，高 `height_dip`（DIP）。
pub(crate) fn register(label: &str, height_dip: f32) {
    if let Ok(mut table) = table().lock() {
        table.insert(label.to_string(), height_dip);
    }
}

/// 登记过就返回标题栏高度（DIP）。
pub(crate) fn height(label: &str) -> Option<f32> {
    table()
        .lock()
        .ok()
        .and_then(|table| table.get(label).copied())
}

/// 客户端装饰的边距（DIP）：窗口 bounds 比客户区每一边多出的部分。
///
/// Linux 上登记了标题栏的无边框窗口由 CEF 画阴影（CEF 补丁 15），阴影和窗口外面的缩放带都算在
/// 窗口 bounds 里，客户区才是看得见的窗口。边距不为 0 就表示此刻有阴影和圆角；最大化、全屏、
/// 平铺、没有混成器时四边都是 0。其它窗口恒为 0（Linux 上系统边框不在 bounds 里）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FrameInsets {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

impl FrameInsets {
    pub(crate) fn width(&self) -> i32 {
        self.left + self.right
    }

    pub(crate) fn height(&self) -> i32 {
        self.top + self.bottom
    }

    /// `bounds` 是窗口 bounds，`client` 是客户区，都是屏幕坐标里的 `[x, y, 宽, 高]`。
    /// 客户区还没排过版（宽或高为 0）或越出窗口时当作没有边距。
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn between(bounds: [i32; 4], client: [i32; 4]) -> Self {
        let [bx, by, bw, bh] = bounds;
        let [cx, cy, cw, ch] = client;
        if cw <= 0 || ch <= 0 {
            return Self::default();
        }
        let insets = Self {
            left: cx - bx,
            top: cy - by,
            right: (bx + bw) - (cx + cw),
            bottom: (by + bh) - (cy + ch),
        };
        if insets.left < 0 || insets.top < 0 || insets.right < 0 || insets.bottom < 0 {
            return Self::default();
        }
        insets
    }
}

#[cfg(test)]
mod tests {
    use super::{height, register, FrameInsets};

    #[test]
    fn frame_insets_are_the_shadow_margins() {
        // KDE Wayland 实测：请求 1200×800 的窗口，bounds 每边多出阴影边距
        let insets = FrameInsets::between([708, 335, 1232, 842], [724, 345, 1200, 800]);
        assert_eq!(
            insets,
            FrameInsets {
                left: 16,
                top: 10,
                right: 16,
                bottom: 32
            }
        );
        assert_eq!((insets.width(), insets.height()), (32, 42));
    }

    #[test]
    fn no_frame_insets_without_a_shadow() {
        // 最大化、全屏、平铺与其它窗口：客户区就是整个窗口
        assert_eq!(
            FrameInsets::between([0, 0, 2648, 1420], [0, 0, 2648, 1420]),
            FrameInsets::default()
        );
        // 客户区还没排过版
        assert_eq!(
            FrameInsets::between([708, 335, 1232, 842], [708, 335, 0, 0]),
            FrameInsets::default()
        );
        // 客户区越出窗口（两次读取之间窗口变了）
        assert_eq!(
            FrameInsets::between([0, 0, 800, 600], [16, 10, 1200, 800]),
            FrameInsets::default()
        );
    }

    #[test]
    fn only_registered_labels_have_a_titlebar() {
        register("titlebar-test-main", 36.0);
        assert_eq!(height("titlebar-test-main"), Some(36.0));
        assert_eq!(height("titlebar-test-surf"), None);
    }
}
