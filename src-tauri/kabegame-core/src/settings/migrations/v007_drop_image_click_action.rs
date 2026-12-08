//! 「图片点击行为」设置下线：删掉 `imageClickAction`。
//!
//! 双击图片（紧凑布局下单击）一律打开应用内预览，用系统程序打开只留右键菜单，
//! 这个键对应的 `SettingKey` 已随设置项一起删除，留在文件里只会被解析时忽略；本迁移把它清掉，
//! 避免用户的 `settings.json` 长期残留已下线的配置。
//!
//! 降级回旧版本时这个键回到默认值 `unconfigured`（双击时先询问），不做保留。

use serde_json::Value;

pub fn up(json: &mut Value) -> Result<(), String> {
    let Value::Object(map) = json else {
        return Ok(());
    };
    map.remove("imageClickAction");
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn drops_the_key_and_keeps_the_rest() {
        for value in ["preview", "open", "none", "unconfigured"] {
            let mut v = json!({ "imageClickAction": value, "wallpaperEnabled": true });
            super::up(&mut v).unwrap();
            assert_eq!(v, json!({ "wallpaperEnabled": true }));
        }
    }

    #[test]
    fn missing_key_changes_nothing() {
        let mut v = json!({ "x": 1 });
        super::up(&mut v).unwrap();
        assert_eq!(v, json!({ "x": 1 }));
    }

    #[test]
    fn idempotent() {
        let mut v = json!({ "imageClickAction": "open", "x": 1 });
        super::up(&mut v).unwrap();
        let once = v.clone();
        super::up(&mut v).unwrap();
        assert_eq!(v, once);
    }

    #[test]
    fn non_object_is_ignored() {
        let mut v = json!("not an object");
        super::up(&mut v).unwrap();
        assert_eq!(v, json!("not an object"));
    }
}
