//! 命令行（`kabegame --cli …`）：第一个参数是 `--cli` 时，主程序只当命令行用，不开界面。
//!
//! - `plugin new`：创建爬虫插件模板
//! - `plugin pack`：打包单个插件目录为 `.kgpg`（package.json v3）
//! - `plugin import`：导入本地 `.kgpg` 插件文件（复制到 plugins_directory）
//! - `plugin run`：运行已安装插件或临时 `.kgpg`，实时渲染日志与进度
//! - `data import-image`：通过内建 local-import 任务导入单个本地图片或视频
//! - `pathql generate`：生成 PathQL 客户端
//! - `pathql query`：查询 PathQL 数据
//! - `task concurrency`：调整运行中任务的下载并发
//! - `log tail`：读取并跟随运行中主程序的应用日志

mod args;
mod backend;
/// 只有 Windows 的发布版是图形程序，要自己接上终端。
#[cfg(all(windows, not(debug_assertions)))]
mod console;
mod data;
mod log_tail;
mod pack;
mod pathql;
mod plugin;
mod runtime;
mod scaffold;
mod task;
mod task_log;

use args::{
    Cli, Commands, DataCommands, LogCommands, PathqlCommands, PluginCommands, TaskCommands,
};
use clap::Parser;
use std::ffi::OsString;

/// 命令行入口，返回进程退出码。
pub fn main() -> i32 {
    // 要早于任何输出。
    #[cfg(all(windows, not(debug_assertions)))]
    console::attach_parent();

    // core 的日志打到 stderr；命令行面向用户的输出仍走 stdout。不用 `logging_setup`：命令行不写日志文件。
    kabegame_core::logging::init(kabegame_core::logging::LoggingOptions {
        console: true,
        extra: None,
    });
    if let Some(note) = kabegame_core::crawler::proxy::desktop_proxy_note() {
        tracing::debug!("没有代理环境变量，按桌面的代理设置走代理（{note}）");
    }

    // 去掉程序名与 `--cli`，程序名那一项换成固定值（clap 会跳过它，帮助里的用法取 `name`）。
    let argv = std::iter::once(OsString::from("kabegame-cli")).chain(std::env::args_os().skip(2));
    let cli = Cli::parse_from(argv);

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("创建异步运行时失败: {e}");
            return 1;
        }
    };
    match runtime.block_on(run(cli)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

async fn run(Cli { via, command }: Cli) -> Result<(), String> {
    match command {
        Commands::Plugin(cmd) => match cmd {
            PluginCommands::New(args) => scaffold::new_plugin(args),
            PluginCommands::Pack(args) => pack::pack_plugin(args),
            PluginCommands::Import(args) => plugin::import_plugin(args, via).await,
            PluginCommands::Run(args) => plugin::run_plugin(args, via).await,
        },
        Commands::Data(cmd) => match cmd {
            DataCommands::ImportImage(args) => data::data_import_image(args, via).await,
        },
        Commands::Pathql(cmd) => match cmd {
            PathqlCommands::Generate(args) => pathql::pathql_generate(args),
            PathqlCommands::Query(args) => pathql::data_query(args).await,
        },
        Commands::Task(cmd) => match cmd {
            TaskCommands::Concurrency(args) => task::task_concurrency(args, via).await,
        },
        Commands::Log(cmd) => match cmd {
            LogCommands::Tail(args) => log_tail::log_tail(args, via).await,
        },
    }
}
