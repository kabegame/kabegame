//! `plugin pack`：校验插件目录并打成 `.kgpg`。

use super::args::PackPluginArgs;
use kabegame_core::kgpg;
use kabegame_core::plugin as core_plugin;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn read_optional_package_json(plugin_dir: &Path) -> Result<Option<serde_json::Value>, String> {
    let pkg_path = plugin_dir.join("package.json");
    if !pkg_path.is_file() {
        return Ok(None);
    }
    let raw =
        std::fs::read_to_string(&pkg_path).map_err(|e| format!("读取 package.json 失败: {}", e))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("解析 package.json 失败: {}", e))?;
    Ok(Some(val))
}

pub(super) fn pack_plugin(args: PackPluginArgs) -> Result<(), String> {
    let plugin_dir = args.plugin_dir;
    if !plugin_dir.is_dir() {
        return Err(format!("插件目录不存在: {}", plugin_dir.display()));
    }

    // 只支持 kbPackageVersion >= 3 的 package.json 插件格式。
    let pkg = read_optional_package_json(&plugin_dir)?
        .filter(|v| core_plugin::package_json_is_v3(v))
        .ok_or_else(|| "只支持 kbPackageVersion >= 3 的 package.json 插件".to_string())?;
    pack_plugin_v3(&plugin_dir, &args.output, &pkg)
}

fn pack_plugin_v3(plugin_dir: &Path, output: &Path, pkg: &serde_json::Value) -> Result<(), String> {
    let pkg_obj = pkg
        .as_object()
        .ok_or_else(|| "package.json 必须是 JSON 对象".to_string())?;

    // ── 校验 ──
    let pkg_name = pkg_obj
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "package.json 缺少 \"name\" 字段".to_string())?;
    // 包名可带 `kabegame-plugin-` 前缀，插件 id 是剥离后的值（与应用加载时一致）
    let plugin_id = core_plugin::plugin_id_from_package_name(pkg_name);
    kabegame_core::app_paths::validate_plugin_id(plugin_id)
        .map_err(|reason| format!("插件 ID \"{plugin_id}\" 不合规: {reason}"))?;
    // canonicalize 后再取目录名：`--plugin-dir .` 的 file_name() 是 None
    let dir_name = std::fs::canonicalize(plugin_dir)
        .ok()
        .and_then(|p| p.file_name().and_then(|s| s.to_str()).map(str::to_string))
        .unwrap_or_default();
    let output_stem = output.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if pkg_name != dir_name || plugin_id != output_stem {
        return Err(format!(
            "package.json name \"{pkg_name}\" 必须等于目录名 \"{dir_name}\"，\
             输出文件名 stem \"{output_stem}\" 必须等于插件 ID \"{plugin_id}\"（P3-7）"
        ));
    }

    let version = pkg_obj
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "package.json 缺少 \"version\" 字段".to_string())?;
    // 版本必须可 packed 编码（metadata 写入盖章与迁移门控依赖），否则拒绝打包
    core_plugin::pack_plugin_version(version)?;

    let kb_pkg_ver = pkg_obj
        .get("kbPackageVersion")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if kb_pkg_ver != 3 {
        if kb_pkg_ver > 3 {
            return Err(format!(
                "kbPackageVersion {} 超过 CLI 支持的版本 3，请升级 CLI",
                kb_pkg_ver
            ));
        }
        return Err(format!(
            "v3 打包要求 kbPackageVersion == 3，当前: {}",
            kb_pkg_ver
        ));
    }

    let engines_ver = pkg_obj
        .get("engines")
        .and_then(|eng| eng.get("kabegame"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "v3 插件缺少 engines.kabegame 字段".to_string())?;
    let min_ver = core_plugin::normalize_engines_kabegame(engines_ver)?;
    core_plugin::check_min_app_version(env!("CARGO_PKG_VERSION"), &min_ver)
        .map_err(|e| format!("engines.kabegame 要求不满足: {}", e))?;

    // warn about stale manifest.json / config.json
    if plugin_dir.join("manifest.json").is_file() {
        eprintln!(
            "[WARN] v3 目录 {} 含 manifest.json，zip 内不会包含此文件",
            plugin_dir.display()
        );
    }
    if plugin_dir.join("config.json").is_file() {
        eprintln!(
            "[WARN] v3 目录 {} 含 config.json，zip 内不会包含此文件；请将配置移入 package.json kbConfig",
            plugin_dir.display()
        );
    }

    // 不在这里跑插件构建：pack 只负责打包「已构建好」的目录。构建由上层
    // package-plugin.ts 负责（见下方 main 脚本存在性检查——目录没构建过会在那里报错）。
    let kb_backend_str = pkg_obj
        .get("kbBackend")
        .and_then(|v| v.as_str())
        .unwrap_or("v8");
    // Rhai 已停止支持：from_str 对 "rhai" 会返回可读错误。
    let _core_backend: core_plugin::PluginBackend = std::str::FromStr::from_str(kb_backend_str)?;

    let main_path = pkg_obj
        .get("main")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "v3 插件缺少 \"main\" 字段".to_string())?;
    core_plugin::validate_kb_rel_path(main_path)?;
    let main_file = plugin_dir.join(main_path);
    if !main_file.is_file() {
        return Err(format!("main 脚本不存在: {}", main_file.display()));
    }
    let main_content =
        std::fs::read_to_string(&main_file).map_err(|e| format!("读取 main 脚本失败: {}", e))?;
    if main_content.trim().is_empty() {
        return Err(format!("main 脚本不能为空: {}", main_file.display()));
    }

    // kb* 路径字段校验
    for key in &["kbIcon", "kbDescriptionTemplate"] {
        if let Some(val) = pkg_obj.get(*key).and_then(|v| v.as_str()) {
            core_plugin::validate_kb_rel_path(val)?;
            if !plugin_dir.join(val).is_file() {
                return Err(format!("{} 引用的文件不存在: {}", key, val));
            }
        }
    }
    for field in ["kbDoc", "kbChangelog"] {
        if let Some(doc_map) = pkg_obj.get(field).and_then(|v| v.as_object()) {
            for (lang, v) in doc_map {
                if let Some(path) = v.as_str() {
                    core_plugin::validate_kb_rel_path(path)?;
                    if !plugin_dir.join(path).is_file() {
                        return Err(format!("{field}[\"{lang}\"] 引用的文件不存在: {path}"));
                    }
                }
            }
        }
    }

    let mut assets: HashMap<String, String> = HashMap::new();
    let mut total_size = 0_u64;
    if pkg_obj.contains_key("kbDocAssets") {
        return Err(
            "kbDocAssets 已被 kbAssets 取代：改为插件根相对路径数组，例如 \
             \"kbAssets\": [\"images/a.png\"]"
                .to_string(),
        );
    }
    if let Some(items) = pkg_obj.get("kbAssets") {
        let items = items
            .as_array()
            .ok_or_else(|| "kbAssets 必须是数组".to_string())?;
        for item in items {
            let raw = item
                .as_str()
                .ok_or_else(|| "kbAssets 每一项必须是字符串".to_string())?;
            let path = core_plugin::assets::normalize_asset_path(raw)
                .ok_or_else(|| format!("kbAssets 含非法资源路径: {raw:?}"))?;
            if let Some(prev) = assets.get(&path) {
                return Err(format!(
                    "kbAssets 归一化后冲突: {raw:?} 与 {prev:?} 都归一化为 {path:?}"
                ));
            }
            core_plugin::validate_kb_rel_path(&path)?;
            let file = plugin_dir.join(&path);
            if !file.is_file() {
                return Err(format!("kbAssets 项引用的文件不存在: {raw:?} → {path}"));
            }
            let mime = core_plugin::assets::mime_for_asset(&path);
            if !mime.starts_with("image/") || mime == "image/svg+xml" {
                return Err(format!(
                    "kbAssets 项扩展名不受支持: {path}（仅 jpg/jpeg/png/gif/webp/bmp）"
                ));
            }
            let size = std::fs::metadata(&file)
                .map_err(|e| format!("读取资源文件大小失败 {path}: {e}"))?
                .len();
            if size > core_plugin::assets::ASSET_MAX_FILE_SIZE as u64 {
                return Err(format!(
                    "kbAssets 项超过 2 MB 硬上限: {path} ({size} bytes)"
                ));
            }
            total_size = total_size.saturating_add(size);
            assets.insert(path, raw.to_string());
        }
    }

    let mut referenced = HashSet::new();
    for field in ["kbDoc", "kbChangelog"] {
        let Some(doc_map) = pkg_obj.get(field).and_then(|v| v.as_object()) else {
            continue;
        };
        for (lang, path_value) in doc_map {
            let Some(md_path) = path_value.as_str() else {
                continue;
            };
            let md = std::fs::read_to_string(plugin_dir.join(md_path))
                .map_err(|e| format!("读取 {field}[{lang:?}] {md_path:?} 失败: {e}"))?;
            for raw_ref in core_plugin::extract_local_refs(&md) {
                let Some(path) = core_plugin::assets::normalize_asset_path(&raw_ref) else {
                    continue;
                };
                referenced.insert(path.clone());
                if !assets.contains_key(&path) {
                    let json = serde_json::to_string(&path).unwrap_or_else(|_| "\"\"".into());
                    return Err(format!(
                        "{field}[{lang:?}] 引用了未在 kbAssets 声明的本地资源 {raw_ref:?}\
                         （插件根相对路径 {path:?}）。建议补充：\n\"kbAssets\": [{json}]"
                    ));
                }
            }
        }
    }

    // HashMap 迭代顺序每次都不同，排序后再报，日志才能逐行对得上。
    let mut assets_sorted: Vec<(&String, &String)> = assets.iter().collect();
    assets_sorted.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (path, raw) in assets_sorted {
        // banner 图是走马灯橱窗图，本就不进 md，别为它报「未被引用」的噪音
        if !referenced.contains(path) && !core_plugin::assets::is_banner_asset(path) {
            eprintln!(
                "[WARN] kbAssets 声明但未被任何 kbDoc / kbChangelog 引用（允许预留）: \
                 {raw:?} → {path:?}"
            );
        }
    }
    if total_size > core_plugin::assets::ASSET_MAX_TOTAL_SIZE as u64 {
        eprintln!("[WARN] kbAssets 总体积超过 10 MB，加载期将跳过超出部分: {total_size} bytes");
    }

    if let Some(cfgs) = pkg_obj
        .get("kbRecommendedConfigs")
        .and_then(|v| v.as_array())
    {
        for (i, v) in cfgs.iter().enumerate() {
            if let Some(path) = v.as_str() {
                core_plugin::validate_kb_rel_path(path)?;
                if !plugin_dir.join(path).is_file() {
                    return Err(format!(
                        "kbRecommendedConfigs[{}] 引用的文件不存在: {}",
                        i, path
                    ));
                }
            }
        }
    }
    if let Some(provs) = pkg_obj.get("kbPathQLProviders").and_then(|v| v.as_array()) {
        for (i, v) in provs.iter().enumerate() {
            if let Some(path) = v.as_str() {
                core_plugin::validate_kb_rel_path(path)?;
                if !plugin_dir.join(path).is_file() {
                    return Err(format!(
                        "kbPathQLProviders[{}] 引用的文件不存在: {}",
                        i, path
                    ));
                }
            }
        }
    }
    if pkg_obj.contains_key("kbMetadataMigrations") {
        return Err(
            "kbMetadataMigrations 已停止支持，请合并为单一迁移脚本并改用 kbMetadataMigration 字段"
                .to_string(),
        );
    }
    if let Some(mig_val) = pkg_obj.get("kbMetadataMigration") {
        let path = mig_val
            .as_str()
            .ok_or_else(|| "kbMetadataMigration 必须是字符串".to_string())?;
        core_plugin::validate_kb_rel_path(path)?;
        if !path.ends_with(".js") {
            return Err(format!(
                "kbMetadataMigration \"{}\" 必须是 .js 脚本（ES module，export migrate）",
                path
            ));
        }
        if !plugin_dir.join(path).is_file() {
            return Err(format!("kbMetadataMigration 引用的文件不存在: {}", path));
        }
    }

    // kbConfig 序列化校验
    if let Some(kb_config) = pkg_obj.get("kbConfig") {
        let arr = kb_config
            .as_array()
            .ok_or_else(|| "kbConfig 必须是数组".to_string())?;
        for (i, item) in arr.iter().enumerate() {
            serde_json::from_value::<kabegame_core::plugin::VarDefinition>(item.clone())
                .map_err(|e| format!("kbConfig[{}] 解析失败: {}", i, e))?;
        }
    }

    let icon_rgb = if let Some(icon_rel) = pkg_obj.get("kbIcon").and_then(|v| v.as_str()) {
        let icon_path = plugin_dir.join(icon_rel);
        match kgpg::icon_png_to_rgb24_fixed(&icon_path) {
            Ok(rgb) => Some(rgb),
            Err(e) => {
                eprintln!("[WARN] 读取 kbIcon 失败，将忽略图标: {e}");
                None
            }
        }
    } else {
        None
    };
    let header = kgpg::build_kgpg3_header(icon_rgb.as_deref())?;

    // ── ZIP ──
    let zip_bytes = collect_v3_entries(plugin_dir, pkg)?;
    kgpg::write_kgpg3_from_zip_bytes(output, &header, &zip_bytes)?;
    Ok(())
}

fn collect_v3_entries(plugin_dir: &Path, pkg: &serde_json::Value) -> Result<Vec<u8>, String> {
    use std::io::Write;

    let pkg_obj = pkg
        .as_object()
        .ok_or_else(|| "package.json 必须是 JSON 对象".to_string())?;

    // v3 打包是全量白名单：只收 package.json 显式字段引用到的文件，没有额外的排除机制。
    let mut entries: Vec<(String, PathBuf)> = Vec::new();

    // package.json
    entries.push(("package.json".to_string(), plugin_dir.join("package.json")));

    // main script
    let main_path = pkg_obj
        .get("main")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "缺少 main".to_string())?;
    entries.push((main_path.to_string(), plugin_dir.join(main_path)));

    // kbIcon
    if let Some(icon) = pkg_obj.get("kbIcon").and_then(|v| v.as_str()) {
        entries.push((icon.to_string(), plugin_dir.join(icon)));
    }

    // kbDescriptionTemplate
    if let Some(tpl) = pkg_obj
        .get("kbDescriptionTemplate")
        .and_then(|v| v.as_str())
    {
        entries.push((tpl.to_string(), plugin_dir.join(tpl)));
    }

    // kbDoc / kbChangelog md 本体
    for field in ["kbDoc", "kbChangelog"] {
        if let Some(doc_map) = pkg_obj.get(field).and_then(|v| v.as_object()) {
            for (_lang, value) in doc_map {
                if let Some(path) = value.as_str() {
                    entries.push((path.to_string(), plugin_dir.join(path)));
                }
            }
        }
    }

    // kbAssets 资源路径归一化后直接作为 ZIP 内路径。
    if let Some(items) = pkg_obj.get("kbAssets").and_then(|v| v.as_array()) {
        for raw in items.iter().filter_map(|v| v.as_str()) {
            if let Some(path) = core_plugin::assets::normalize_asset_path(raw) {
                entries.push((path.clone(), plugin_dir.join(path)));
            }
        }
    }

    // kbRecommendedConfigs
    if let Some(configs) = pkg_obj
        .get("kbRecommendedConfigs")
        .and_then(|v| v.as_array())
    {
        for cfg_val in configs {
            if let Some(cfg_path) = cfg_val.as_str() {
                entries.push((cfg_path.to_string(), plugin_dir.join(cfg_path)));
            }
        }
    }

    // kbPathQLProviders
    if let Some(provs) = pkg_obj.get("kbPathQLProviders").and_then(|v| v.as_array()) {
        for prov_val in provs {
            if let Some(prov_path) = prov_val.as_str() {
                entries.push((prov_path.to_string(), plugin_dir.join(prov_path)));
            }
        }
    }

    // kbMetadataMigration（单一迁移脚本）
    if let Some(mig_path) = pkg_obj.get("kbMetadataMigration").and_then(|v| v.as_str()) {
        entries.push((mig_path.to_string(), plugin_dir.join(mig_path)));
    }

    // 按 ZIP 内路径排序后去重。
    //
    // 排序：条目顺序不再取决于 package.json 的字段 / kbDoc 语言键的书写顺序（serde_json 开了
    // preserve_order，map 是按文件顺序迭代的），包内布局固定、`unzip -l` 好读。顺序对读取端
    // 没有影响——加载一律走中央目录按名查找。
    //
    // 去重：多语言 kbDoc 会让同一张插图被每个语言的 doc 各收集一次（6 个语言 = 6 份），
    // 图标 / 模板等也可能被多个字段同时引用。重复条目在 zip 0.6 下只是白白撑大包体，
    // 到了 zip 8 会直接报 `Duplicate filename` 让打包失败。
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    entries.dedup_by(|(a, _), (b, _)| a == b);

    // write ZIP
    let mut buf: Vec<u8> = Vec::new();
    {
        let cursor = std::io::Cursor::new(&mut buf);
        let mut zip = zip::ZipWriter::new(cursor);
        // mtime 必须显式钉成 1980-01-01（`DateTime::DEFAULT`），别用 `default()` 带来的那个：
        // zip 的 `default()` 走 `default_for_write()`，一旦依赖图里有人打开 zip 的 `time`
        // feature（feature 是叠加的，不需要我们自己开）就变成写入当前挂钟时间，同一份源码
        // 每次打出来的包就都不一样了。配合上面的排序，pack 的输出只由内容决定。
        let opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::DEFAULT)
            .unix_permissions(0o644);

        for (name, path) in entries {
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("读取文件失败 {}: {}", path.display(), e))?;
            zip.start_file(name, opt)
                .map_err(|e| format!("写入 ZIP 失败: {}", e))?;
            zip.write_all(&bytes)
                .map_err(|e| format!("写入 ZIP 失败: {}", e))?;
        }

        zip.finish().map_err(|e| format!("完成 ZIP 失败: {}", e))?;
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造一个最小可打包的 v3 插件目录：name 必须等于目录名与输出 stem（pack 的 P3-7 校验）。
    fn write_minimal_plugin(dir: &Path, name: &str) {
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        // 字段故意不按字母序写，且 kbDoc 的语言键也乱序：验证包内顺序不随书写顺序漂移。
        std::fs::write(
            dir.join("package.json"),
            format!(
                r#"{{
  "name": "{name}",
  "version": "1.0.0",
  "engines": {{ "kabegame": ">=4.3.0" }},
  "kbPackageVersion": 3,
  "kbBackend": "v8",
  "main": "dist/main.js",
  "kbDoc": {{ "zhtw": "docs/zhtw.md", "default": "docs/doc.md", "en": "docs/en.md" }}
}}"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("dist/main.js"),
            "export async function crawl() {}\n",
        )
        .unwrap();
        for f in ["doc.md", "en.md", "zhtw.md"] {
            std::fs::write(dir.join("docs").join(f), format!("# {f}\n")).unwrap();
        }
    }

    fn zip_entry_names(kgpg: &Path) -> Vec<String> {
        let bytes = std::fs::read(kgpg).unwrap();
        let offset = bytes
            .windows(4)
            .position(|w| w == [0x50, 0x4B, 0x03, 0x04])
            .expect("kgpg 里应当有 ZIP 段");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes[offset..])).unwrap();
        (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_string())
            .collect()
    }

    /// 同一份源码打两次必须字节一致，且条目按字母序。
    ///
    /// 两个前提都靠 `collect_v3_entries` 自己保证：条目显式排序，mtime 显式钉成 1980-01-01。
    /// 后者尤其容易被破——zip 的 `FileOptions::default()` 在 `time` feature 打开时会写当前
    /// 挂钟时间，而 feature 是整个依赖图叠加的。
    #[test]
    fn test_pack_v3_is_byte_reproducible_and_sorted() {
        let base = std::env::temp_dir().join(format!("kabegame-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plugin_dir = base.join("repro-plugin");
        write_minimal_plugin(&plugin_dir, "repro-plugin");

        let pkg = read_optional_package_json(&plugin_dir).unwrap().unwrap();
        let out_a = base.join("a/repro-plugin.kgpg");
        let out_b = base.join("b/repro-plugin.kgpg");
        pack_plugin_v3(&plugin_dir, &out_a, &pkg).unwrap();
        pack_plugin_v3(&plugin_dir, &out_b, &pkg).unwrap();

        assert_eq!(
            zip_entry_names(&out_a),
            vec![
                "dist/main.js",
                "docs/doc.md",
                "docs/en.md",
                "docs/zhtw.md",
                "package.json",
            ],
            "条目应按 ZIP 内路径字母序，而不是 package.json 的书写顺序"
        );
        assert_eq!(
            std::fs::read(&out_a).unwrap(),
            std::fs::read(&out_b).unwrap(),
            "同一份源码打两次应当字节一致"
        );

        std::fs::remove_dir_all(&base).unwrap();
    }

    /// 包名带 `kabegame-plugin-` 前缀：目录名 = 包名，输出 stem 必须是剥离后的插件 id。
    #[test]
    fn test_pack_v3_prefixed_package_name_outputs_plugin_id() {
        let base =
            std::env::temp_dir().join(format!("kabegame-pack-prefix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plugin_dir = base.join("kabegame-plugin-demo");
        write_minimal_plugin(&plugin_dir, "kabegame-plugin-demo");
        let pkg = read_optional_package_json(&plugin_dir).unwrap().unwrap();

        pack_plugin_v3(&plugin_dir, &base.join("demo.kgpg"), &pkg).unwrap();
        let err =
            pack_plugin_v3(&plugin_dir, &base.join("kabegame-plugin-demo.kgpg"), &pkg).unwrap_err();
        assert!(err.contains("P3-7"), "{err}");

        // `--plugin-dir .` 形式的相对路径也能取到目录名
        let rel = plugin_dir.join(".");
        pack_plugin_v3(&rel, &base.join("demo.kgpg"), &pkg).unwrap();

        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn test_package_json_is_v3_from_core() {
        assert!(kabegame_core::plugin::package_json_is_v3(
            &serde_json::json!({"kbPackageVersion": 3})
        ));
        assert!(!kabegame_core::plugin::package_json_is_v3(
            &serde_json::json!({"kbPackageVersion": 2})
        ));
    }
}
