//! 自绘标题栏的窗口登记：只有登记过的 webview 才把页面的拖动区（CSS `app-region`）交给窗口，
//! macOS 上登记过的无边框窗口保留红绿灯并按登记的高度摆放。
//!
//! 页面里声明了 `app-region: drag / no-drag` 的元素由 Blink 汇总成拖动区列表报给浏览器进程
//! （`CefDragHandler::OnDraggableRegionsChanged`）；CEF 不会自己把它交给 Views 窗口，要客户端调
//! `CefWindow::SetDraggableRegions`。有边框窗口的框架视图同样会把拖动区答成标题栏，所以不能对所有
//! webview 转发：畅游、爬虫窗口里的外部网页可以写 `app-region: drag`，不能让它们决定窗口哪里可拖。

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

#[cfg(test)]
mod tests {
    use super::{height, register};

    #[test]
    fn only_registered_labels_have_a_titlebar() {
        register("titlebar-test-main", 36.0);
        assert_eq!(height("titlebar-test-main"), Some(36.0));
        assert_eq!(height("titlebar-test-surf"), None);
    }
}
