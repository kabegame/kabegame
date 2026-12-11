//! `pathql query` 与 `pathql generate`。

use super::args::{DataQueryArgs, GenerateArgs, GenerateTarget};
use super::runtime::init_standalone_globals;
use crate::core_init::init_headless_paths;
use kabegame_core::plugin::PluginManager;
use std::io::Write;
use std::path::Path;

/// PathQL 只读查询：总在本进程执行，不经主程序，不迁移、不写库。
pub(super) async fn data_query(args: DataQueryArgs) -> Result<(), String> {
    init_headless_paths()?;
    kabegame_core::storage::Storage::init_global_read_only()?;
    PluginManager::init_global_without_metadata_migrations()?;
    PluginManager::global()
        .ensure_installed_cache_initialized()
        .await?;
    use kabegame_core::commands::image::{pathql_entry, pathql_fetch, pathql_list};
    let output = if args.list {
        pathql_list(args.path, args.with_count).await?
    } else if args.entry {
        pathql_entry(args.path).await?
    } else {
        pathql_fetch(args.path).await?
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
    );
    Ok(())
}

pub(super) fn pathql_generate(args: GenerateArgs) -> Result<(), String> {
    use kabegame_core::providers::provider_runtime;
    use pathql_rs::client_codegen::CodegenTarget;

    init_standalone_globals()?;
    let target = match args.target {
        GenerateTarget::TypeScript => CodegenTarget::TypeScript,
    };
    let output = provider_runtime()
        .client_codegen(target)
        .map_err(|error| error.to_string())?;
    let byte_count = output.len();

    if args.out == Path::new("-") {
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(output.as_bytes())
            .map_err(|error| format!("写入标准输出失败: {error}"))?;
        stdout
            .flush()
            .map_err(|error| format!("刷新标准输出失败: {error}"))?;
        eprintln!("PathQL 客户端生成成功：{byte_count} 字节；输出=-");
        return Ok(());
    }

    if let Some(parent) = args
        .out
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建输出目录 `{}` 失败: {error}", parent.display()))?;
    }
    std::fs::write(&args.out, output)
        .map_err(|error| format!("写入 `{}` 失败: {error}", args.out.display()))?;
    eprintln!(
        "PathQL 客户端生成成功：{byte_count} 字节；输出={}",
        args.out.display()
    );
    Ok(())
}
