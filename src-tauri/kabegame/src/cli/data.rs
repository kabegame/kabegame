//! `data import-image`：经内建的 local-import 任务导入单个本地文件。

use super::args::ImportImageArgs;
use super::backend::{choose_backend, Backend, LocalNeeds, Via};
use super::task::{render_task, TaskOutcome};
use crate::core_init::init_headless_paths;

pub(super) async fn data_import_image(args: ImportImageArgs, via: Via) -> Result<(), String> {
    if !args.path.is_file() {
        return Err(format!("文件不存在或不是普通文件: {}", args.path.display()));
    }

    let path = std::fs::canonicalize(&args.path)
        .map_err(|error| format!("解析文件路径失败 {}: {error}", args.path.display()))?;
    init_headless_paths()?;
    let backend = choose_backend(via, LocalNeeds::TASKS).await?;
    let album_id = match args.album.as_deref() {
        Some(tree_path) => Some(resolve_album_tree_path(&backend, tree_path).await?),
        None => None,
    };
    let mut events = backend.subscribe_task_events().await?;
    let task_id = backend
        .start_task(serde_json::json!({
            "pluginId": "local-import",
            "userConfig": {
                "paths": [path.to_string_lossy().into_owned()],
                "recursive": false,
            },
            "outputAlbumId": album_id.clone(),
            "triggerSource": "cli",
        }))
        .await?;
    let cancel_backend = backend.clone();
    let outcome = render_task(
        &task_id,
        "local-import",
        &mut events,
        !console::user_attended(),
        false,
        move |task_id| async move { cancel_backend.cancel_task(&task_id).await },
    )
    .await;

    match outcome {
        TaskOutcome::Completed {
            downloaded,
            dedup,
            failed,
        } => {
            let album = album_id
                .as_deref()
                .map(|id| format!("画册={id}"))
                .unwrap_or_else(|| "（未加入画册）".to_string());
            println!("导入完成：成功 {downloaded}，去重 {dedup}，失败 {failed}；{album}");
            Ok(())
        }
        TaskOutcome::Canceled => Err("任务已取消".to_string()),
        TaskOutcome::Failed(error) => Err(format!("任务失败：{error}")),
    }
}

/// 画册树路径转换为 albums provider 路径；前缀斜线可选。
#[cfg(test)]
fn album_tree_path_to_pathql(tree_path: &str) -> String {
    format!("albums://by_sub_tree/{}", tree_path.trim_start_matches('/'))
}

/// 查询目标画册的父路径，并从父画册返回的直接子画册中按名称查找目标 id。
async fn resolve_album_tree_path(backend: &Backend, tree_path: &str) -> Result<String, String> {
    use kabegame_core::providers::decode_provider_path_segments;

    let relative_path = tree_path.trim_start_matches('/').trim_end_matches('/');
    if relative_path.is_empty() {
        return Err("画册树路径不能为空".to_string());
    }

    let (parent_path, target_name_raw) = relative_path
        .rsplit_once('/')
        .map_or(("", relative_path), |(parent, name)| (parent, name));
    if target_name_raw.is_empty() {
        return Err(format!("无效的画册树路径: {tree_path}"));
    }
    let target_name = decode_provider_path_segments(target_name_raw);
    let query_path = if parent_path.is_empty() {
        "albums://by_sub_tree".to_string()
    } else {
        format!("albums://by_sub_tree/{parent_path}")
    };
    let rows = backend.pathql_fetch(&query_path).await?;
    let rows = rows
        .as_array()
        .ok_or_else(|| format!("画册查询返回了非数组数据: {query_path}"))?;
    album_id_from_children(rows, &target_name, tree_path)
}

fn album_id_from_children(
    rows: &[serde_json::Value],
    target_name: &str,
    tree_path: &str,
) -> Result<String, String> {
    rows.iter()
        .find(|row| row.get("name").and_then(|value| value.as_str()) == Some(target_name))
        .and_then(|row| row.get("id"))
        .and_then(|value| value.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("未找到画册树路径: {tree_path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_album_tree_path_to_pathql() {
        assert_eq!(
            album_tree_path_to_pathql("星穹铁道/萤"),
            "albums://by_sub_tree/星穹铁道/萤"
        );
        assert_eq!(
            album_tree_path_to_pathql("/星穹铁道/萤"),
            "albums://by_sub_tree/星穹铁道/萤"
        );
        assert_eq!(
            album_tree_path_to_pathql("id_00000000-0000-0000-0000-000000000001"),
            "albums://by_sub_tree/id_00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(album_tree_path_to_pathql(""), "albums://by_sub_tree/");
    }

    #[test]
    fn test_album_id_from_parent_children() {
        let rows = vec![
            serde_json::json!({"id": "march-id", "name": "三月七"}),
            serde_json::json!({"id": "firefly-id", "name": "萤"}),
        ];
        assert_eq!(
            album_id_from_children(&rows, "萤", "/星穹铁道/萤").unwrap(),
            "firefly-id"
        );
        let error = album_id_from_children(&rows, "流萤", "/星穹铁道/流萤").unwrap_err();
        assert!(error.contains("未找到画册树路径"));
    }
}
