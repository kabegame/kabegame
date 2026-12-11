//! `plugin import` 与 `plugin run`。

use super::args::{ImportPluginArgs, RunPluginArgs};
use super::backend::{choose_backend, LocalNeeds, Via};
use super::task::{render_task, TaskOutcome};
use crate::core_init::init_headless_paths;
use kabegame_core::plugin::{manifest_value_to_display_string, PluginManager};
use std::path::{Path, PathBuf};

pub(super) async fn import_plugin(args: ImportPluginArgs, via: Via) -> Result<(), String> {
    let p = args.path;
    if !p.is_file() {
        return Err(format!("插件文件不存在: {}", p.display()));
    }
    if p.extension().and_then(|s| s.to_str()) != Some("kgpg") {
        return Err(format!("不是 .kgpg 文件: {}", p.display()));
    }

    let p = std::fs::canonicalize(&p)
        .map_err(|error| format!("解析插件路径失败 {}: {error}", p.display()))?;
    init_headless_paths()?;

    // 包解析是纯文件系统读取：无论最终选哪个后端，都先在 CLI 进程校验。
    let preview = PluginManager::new().preview_import_from_kgpg(&p).await?;
    let backend = choose_backend(via, LocalNeeds::PLUGIN).await?;
    backend.install_plugin(&p).await?;
    let plugins_dir = kabegame_core::app_paths::AppPaths::global().plugins_dir();

    println!(
        "导入成功：id={}; name={}; version={}; 目标目录={}",
        preview.id,
        manifest_value_to_display_string(&preview.name),
        preview.version,
        plugins_dir.display()
    );
    Ok(())
}

/// 运行已安装插件，或直接临时运行 `.kgpg`。
pub(super) async fn run_plugin(args: RunPluginArgs, via: Via) -> Result<(), String> {
    let plugin = if Path::new(&args.plugin)
        .extension()
        .and_then(|extension| extension.to_str())
        == Some("kgpg")
    {
        let path = PathBuf::from(&args.plugin);
        if !path.is_file() {
            return Err(format!("插件文件不存在: {}", path.display()));
        }
        std::fs::canonicalize(&path)
            .map_err(|error| format!("解析插件文件路径失败 {}: {error}", path.display()))?
            .to_string_lossy()
            .into_owned()
    } else {
        args.plugin.clone()
    };

    init_headless_paths()?;
    let backend = choose_backend(via, LocalNeeds::TASKS).await?;
    let mut events = if args.print_config {
        None
    } else {
        Some(backend.subscribe_task_events().await?)
    };
    let output = backend
        .run_plugin(kabegame_core::commands::task::PluginRunParams {
            plugin,
            id_override: args.id,
            args: args.vars,
            output_dir: args.output_dir,
            output_album_id: args.album_id,
            http_headers: None,
            max_concurrent_downloads: args.max_downloads,
            print_config: args.print_config,
            is_dry_run: args.dry_run,
            freeze_template: args.freeze_template,
        })
        .await?;
    let config_json = serde_json::to_string_pretty(&output.config).map_err(|e| e.to_string())?;
    println!(
        "{} {} v{}",
        console::style("插件").dim(),
        console::style(&output.plugin_id).bold(),
        output.plugin_version
    );
    if let Some(path) = output.plugin_file_path.as_ref() {
        println!("{} {}", console::style("临时运行（未安装）：").dim(), path);
    }
    println!("{}", console::style("最终配置：").dim());
    println!("{config_json}");

    if args.print_config {
        return Ok(());
    }
    if args.dry_run {
        println!("{}", console::style("dry-run：不会下载或入库").yellow());
    }
    if args.freeze_template {
        println!(
            "{}",
            console::style("冻结描述模板：写入 metadata.template").dim()
        );
    }
    let task_id = output
        .task_id
        .ok_or_else(|| "插件运行未返回 task_id".to_string())?;
    let mut events = events
        .take()
        .ok_or_else(|| "插件运行未建立事件订阅".to_string())?;
    let plain = args.plain || !console::user_attended();
    let cancel_backend = backend.clone();
    let outcome = render_task(
        &task_id,
        &output.plugin_id,
        &mut events,
        plain,
        args.dry_run,
        move |task_id| async move { cancel_backend.cancel_task(&task_id).await },
    )
    .await;

    match outcome {
        TaskOutcome::Completed { dedup, .. } if args.dry_run => {
            // 空跑复用去重计数表示「跳过」，其余计数恒为 0，不再展示
            println!(
                "{} 空跑跳过 {} 个",
                console::style("完成").green().bold(),
                dedup
            );
            Ok(())
        }
        TaskOutcome::Completed {
            downloaded,
            dedup,
            failed,
        } => {
            println!(
                "{} 下载 {} 张，去重 {}，失败 {}",
                console::style("完成").green().bold(),
                downloaded,
                dedup,
                failed
            );
            Ok(())
        }
        TaskOutcome::Canceled => Err("任务已取消".to_string()),
        TaskOutcome::Failed(err) => Err(format!("任务失败：{err}")),
    }
}
