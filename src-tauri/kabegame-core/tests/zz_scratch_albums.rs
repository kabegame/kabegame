//! 手动探针：在真实库的快照上给一条 PathQL 路径计时，打出每条 SQL 与耗时（超过 8 s 中断）。
//!
//! 默认忽略。用法（`PQ_FETCH` 不设时列举子项并计数，设了取行）：
//!
//! ```text
//! SNAP_DB=<库快照> PQ_PATH=<PathQL 路径> [PQ_FETCH=1] \
//!   .claude/skills/test-kabegame/driver.sh kabegame-core --test zz_scratch_albums -- --ignored --nocapture
//! ```
//!
//! 宿主 SQL 函数用测试内的替身（`register_fixture_functions`），与应用里注册的不完全相同。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kabegame_core::providers::dsl_loader::{register_embedded_dsl, validate_dsl};
use kabegame_core::providers::programmatic::plugin_resource::register_plugin_resource_provider;
use pathql_rs::provider::{ClosureExecutor, EngineError, SqlDialect};
use pathql_rs::template::eval::TemplateValue;
use pathql_rs::ProviderRuntime;
use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;

const FAVORITE_ALBUM_ID: &str = kabegame_core::storage::FAVORITE_ALBUM_ID;
const HIDDEN_ALBUM_ID: &str = kabegame_core::storage::HIDDEN_ALBUM_ID;

fn local_params_for(values: &[TemplateValue]) -> Vec<rusqlite::types::Value> {
    use rusqlite::types::Value;
    values
        .iter()
        .map(|v| match v {
            TemplateValue::Null => Value::Null,
            TemplateValue::Bool(b) => Value::Integer(if *b { 1 } else { 0 }),
            TemplateValue::Int(i) => Value::Integer(*i),
            TemplateValue::Real(r) => Value::Real(*r),
            TemplateValue::Text(s) => Value::Text(s.clone()),
            TemplateValue::Json(v) => Value::Text(v.to_string()),
        })
        .collect()
}

fn fixture_kb_rand_arg(
    ctx: &rusqlite::functions::Context<'_>,
    idx: usize,
) -> rusqlite::Result<i64> {
    match ctx.get_raw(idx) {
        rusqlite::types::ValueRef::Integer(value) => Ok(value),
        rusqlite::types::ValueRef::Text(value) => std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| {
                rusqlite::Error::UserFunctionError(
                    format!("kb_rand: argument {} must be an integer", idx + 1).into(),
                )
            }),
        _ => Err(rusqlite::Error::UserFunctionError(
            format!("kb_rand: argument {} must be an integer", idx + 1).into(),
        )),
    }
}

fn register_fixture_functions(conn: &Connection) {
    conn.create_scalar_function(
        "is_search_dummy_url",
        1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| -> rusqlite::Result<i64> {
            let rusqlite::types::ValueRef::Text(bytes) = ctx.get_raw(0) else {
                return Ok(1);
            };
            let url = String::from_utf8_lossy(bytes);
            Ok(kabegame_core::crawler::downloader::is_search_dummy_url(url.trim()) as i64)
        },
    )
    .unwrap();

    conn.create_scalar_function(
        "kb_rand",
        2,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| -> rusqlite::Result<i64> {
            let seed = fixture_kb_rand_arg(ctx, 0)?;
            let id = fixture_kb_rand_arg(ctx, 1)?;
            Ok(kabegame_core::storage::dsl_funcs::kb_rand_value(seed, id))
        },
    )
    .unwrap();

    conn.create_scalar_function(
        "crawled_at_seconds",
        1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| -> rusqlite::Result<i64> {
            let v: i64 = ctx.get(0)?;
            Ok(if v > 253_402_300_799 { v / 1000 } else { v })
        },
    )
    .unwrap();

    conn.create_scalar_function(
        "get_plugin",
        -1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_UTF8,
        |ctx| -> rusqlite::Result<String> {
            let plugin_id: String = ctx.get(0)?;
            let locale = if ctx.len() >= 2 {
                let raw: rusqlite::types::Value = ctx.get(1)?;
                match raw {
                    rusqlite::types::Value::Text(s) => s,
                    _ => kabegame_i18n::current_display_locale().to_string(),
                }
            } else {
                kabegame_i18n::current_display_locale().to_string()
            };
            let name = if locale.starts_with("zh") {
                "像素插件"
            } else {
                "Pixel Plugin"
            };
            Ok(serde_json::json!({
                "id": plugin_id,
                "name": name,
                "displayName": name,
                "description": format!("{name} fixture"),
                "baseUrl": "https://example.test"
            })
            .to_string())
        },
    )
    .unwrap();

    conn.create_scalar_function(
        "name_language_bucket",
        1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| -> rusqlite::Result<String> {
            let value: String = ctx.get(0)?;
            let bucket = value
                .chars()
                .find_map(|ch| {
                    let code = ch as u32;
                    if (0x4E00..=0x9FFF).contains(&code) || (0x3400..=0x4DBF).contains(&code) {
                        Some("chinese")
                    } else if (0x3040..=0x30FF).contains(&code) {
                        Some("japanese")
                    } else if (0xAC00..=0xD7AF).contains(&code) || (0x1100..=0x11FF).contains(&code)
                    {
                        Some("korean")
                    } else if ch.is_ascii_alphabetic() {
                        Some("english")
                    } else {
                        None
                    }
                })
                .unwrap_or("other");
            Ok(bucket.to_string())
        },
    )
    .unwrap();

    conn.create_scalar_function(
        "name_language_rank",
        1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| -> rusqlite::Result<i64> {
            let bucket: String = ctx.get(0)?;
            Ok(match bucket.as_str() {
                "english" => 0,
                "chinese" => 1,
                "japanese" => 2,
                "korean" => 3,
                _ => 4,
            })
        },
    )
    .unwrap();

    for fn_name in ["get_album", "get_task", "get_surf_record"] {
        conn.create_scalar_function(
            fn_name,
            1,
            FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_UTF8,
            |ctx| -> rusqlite::Result<String> {
                let id: String = ctx.get(0)?;
                Ok(serde_json::json!({ "kind": "fixture", "data": { "id": id } }).to_string())
            },
        )
        .unwrap();
    }
}

fn make_executor(conn: Arc<Mutex<Connection>>) -> Arc<dyn pathql_rs::SqlExecutor> {
    Arc::new(ClosureExecutor::new(
        SqlDialect::Sqlite,
        move |sql: &str, params: &[TemplateValue]| {
            let conn = conn.lock().unwrap();
            let t0 = std::time::Instant::now();
            eprintln!("\n[SQL start] params={:?}\n{}", params, sql);
            conn.progress_handler(100000, Some(move || t0.elapsed().as_secs() > 8))
                .unwrap();
            struct Log<'a>(&'a str, std::time::Instant, String);
            impl Drop for Log<'_> {
                fn drop(&mut self) {
                    eprintln!(
                        "\n[SQL {:?}] params={} \n{}\n",
                        self.1.elapsed(),
                        self.2,
                        self.0
                    );
                }
            }
            let _log = Log(sql, t0, format!("{:?}", params));
            let mut stmt = conn.prepare(sql).map_err(|e| {
                EngineError::FactoryFailed("sqlite".into(), "prepare".into(), e.to_string())
            })?;
            let rusq_params = local_params_for(params);
            let col_names: Vec<String> = stmt
                .column_names()
                .into_iter()
                .map(|s| s.to_string())
                .collect();
            let rows = stmt
                .query_map(rusqlite::params_from_iter(rusq_params.iter()), |row| {
                    let mut obj = serde_json::Map::new();
                    for (i, name) in col_names.iter().enumerate() {
                        let value = match row.get_ref_unwrap(i) {
                            rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                            rusqlite::types::ValueRef::Integer(i) => serde_json::Value::from(i),
                            rusqlite::types::ValueRef::Real(f) => serde_json::json!(f),
                            rusqlite::types::ValueRef::Text(t) => {
                                serde_json::Value::String(String::from_utf8_lossy(t).into_owned())
                            }
                            rusqlite::types::ValueRef::Blob(_) => serde_json::Value::Null,
                        };
                        obj.insert(name.clone(), value);
                    }
                    Ok(serde_json::Value::Object(obj))
                })
                .map_err(|e| {
                    EngineError::FactoryFailed("sqlite".into(), "query".into(), e.to_string())
                })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| {
                EngineError::FactoryFailed("sqlite".into(), "collect".into(), e.to_string())
            })
        },
    ))
}

fn build_runtime() -> Arc<ProviderRuntime> {
    let globals = HashMap::from([
        (
            "favorite_album_id".to_string(),
            TemplateValue::Text(FAVORITE_ALBUM_ID.to_string()),
        ),
        (
            "hidden_album_id".to_string(),
            TemplateValue::Text(HIDDEN_ALBUM_ID.to_string()),
        ),
    ]);
    let runtime = ProviderRuntime::new(make_executor(snap_db()), globals);
    register_embedded_dsl(&runtime);
    validate_dsl(&runtime);
    runtime
        .register_schema("images", "images", "kabegame", "images_root_provider")
        .unwrap();
    runtime
        .register_schema("albums", "albums", "kabegame", "albums_root_provider")
        .unwrap();
    runtime
        .register_schema("tasks", "tasks", "kabegame", "tasks_root_provider")
        .unwrap();
    runtime
        .register_schema(
            "fail-images",
            "task_failed_images",
            "kabegame",
            "fail_images_root_provider",
        )
        .unwrap();
    runtime
        .register_schema(
            "surf_records",
            "surf_records",
            "kabegame",
            "surf_records_root_provider",
        )
        .unwrap();
    register_plugin_resource_provider(&runtime).unwrap();
    runtime
        .register_programmatic_schema("plugin", "kabegame", "plugin_resource_root_provider")
        .unwrap();
    runtime
}

fn snap_db() -> Arc<Mutex<Connection>> {
    let conn = Connection::open(std::env::var("SNAP_DB").unwrap()).unwrap();
    register_fixture_functions(&conn);
    Arc::new(Mutex::new(conn))
}

#[test]
#[ignore = "手动探针：需要 SNAP_DB（库快照）与 PQ_PATH，用法见文件头"]
fn scratch_albums_page() {
    let rt = build_runtime();
    let path = std::env::var("PQ_PATH").unwrap();
    let t = std::time::Instant::now();
    if std::env::var("PQ_FETCH").is_ok() {
        let r = rt.fetch(&path);
        eprintln!(
            "FETCH {path} -> {:?} in {:?}",
            r.map(|v| v.len()),
            t.elapsed()
        );
    } else {
        let r = rt.list_with_count(&path);
        eprintln!(
            "LIST {path} -> {:?} in {:?}",
            r.map(|v| v
                .iter()
                .map(|c| (c.name.clone(), c.total))
                .collect::<Vec<_>>()),
            t.elapsed()
        );
    }
}
