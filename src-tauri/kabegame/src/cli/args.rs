//! 命令行参数（clap 定义）。

use super::backend::Via;
use super::log_tail::LogTailArgs;
use clap::{Args, Parser, Subcommand, ValueEnum};
use kabegame_core::plugin as core_plugin;
use std::path::PathBuf;

#[derive(Parser, Debug)]
// 帮助里的用法写成 `kabegame --cli …`；`--version` 打印的名字取 `name`。
#[command(name = "kabegame", bin_name = "kabegame --cli")]
#[command(version)]
#[command(about = "Kabegame 命令行工具", long_about = None)]
pub(super) struct Cli {
    /// 数据类操作的执行方式：自动优先主程序，或强制主程序/本地。
    #[arg(long, global = true, value_enum, default_value_t = Via::Auto)]
    pub(super) via: Via,
    #[command(subcommand)]
    pub(super) command: Commands,
}

#[derive(Subcommand, Debug)]
pub(super) enum Commands {
    /// 插件相关命令
    #[command(subcommand)]
    Plugin(PluginCommands),
    /// 管理数据库
    #[command(subcommand)]
    Data(DataCommands),
    /// PathQL 相关命令
    #[command(subcommand)]
    Pathql(PathqlCommands),
    /// 运行中任务控制
    #[command(subcommand)]
    Task(TaskCommands),
    /// 主程序应用日志
    #[command(subcommand)]
    Log(LogCommands),
}

#[derive(Subcommand, Debug)]
pub(super) enum LogCommands {
    /// 输出最近的日志并持续跟随（需要主程序在运行）
    Tail(LogTailArgs),
}

#[derive(Subcommand, Debug)]
pub(super) enum TaskCommands {
    /// 调整运行中任务的下载并发上限
    Concurrency(TaskConcurrencyArgs),
}

#[derive(Args, Debug)]
pub(super) struct TaskConcurrencyArgs {
    /// 运行中任务 id
    pub(super) task_id: String,
    /// 正整数，或 global（跟随应用全局设置）
    pub(super) value: TaskConcurrencyValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TaskConcurrencyValue {
    Global,
    Limit(u32),
}

impl std::str::FromStr for TaskConcurrencyValue {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        if raw.eq_ignore_ascii_case("global") {
            return Ok(Self::Global);
        }
        let value = raw
            .parse::<u32>()
            .map_err(|_| "并发数必须是正整数或 global".to_string())?;
        if value == 0 {
            return Err("并发数必须大于等于 1".to_string());
        }
        Ok(Self::Limit(value))
    }
}

#[derive(Subcommand, Debug)]
pub(super) enum PluginCommands {
    /// 创建插件模板目录
    New(NewPluginArgs),
    /// 打包单个插件目录为 `.kgpg`（KGPG v3：固定头部 + ZIP，ZIP 内不含 icon.png）
    Pack(PackPluginArgs),
    /// 导入本地 `.kgpg` 插件文件（复制到 plugins_directory）
    Import(ImportPluginArgs),
    /// 运行插件：已安装的 id，或直接给 `.kgpg` 路径临时运行（不安装）
    Run(RunPluginArgs),
}

#[derive(Subcommand, Debug)]
pub(super) enum DataCommands {
    /// 通过 local-import 任务导入单个本地文件（图片或视频）
    ImportImage(ImportImageArgs),
}

#[derive(Subcommand, Debug)]
pub(super) enum PathqlCommands {
    /// 生成 PathQL 客户端
    Generate(GenerateArgs),
    /// 查询 PathQL 结果；始终在 CLI 本进程只读执行，忽略全局 --via
    Query(DataQueryArgs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(super) enum GenerateTarget {
    #[value(name = "typescript")]
    TypeScript,
}

#[derive(Args, Debug)]
pub(super) struct GenerateArgs {
    /// 生成目标
    #[arg(long, value_enum, default_value = "typescript")]
    pub(super) target: GenerateTarget,
    /// 输出文件路径；传 `-` 时写入标准输出
    #[arg(long)]
    pub(super) out: PathBuf,
}

#[derive(Args, Debug)]
pub(super) struct PackPluginArgs {
    /// 插件目录（包含 package.json/crawl.js 等）
    #[arg(long = "plugin-dir")]
    pub(super) plugin_dir: PathBuf,

    /// 输出 `.kgpg` 文件路径
    #[arg(long = "output")]
    pub(super) output: PathBuf,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(super) enum PluginBackend {
    Webview,
    V8,
}

impl PluginBackend {
    pub(super) fn kb_backend_str(self) -> &'static str {
        match self {
            Self::Webview => "webview",
            Self::V8 => "v8",
        }
    }
}

impl From<PluginBackend> for core_plugin::PluginBackend {
    fn from(b: PluginBackend) -> Self {
        match b {
            PluginBackend::Webview => core_plugin::PluginBackend::Webview,
            PluginBackend::V8 => core_plugin::PluginBackend::V8,
        }
    }
}

#[derive(Args, Debug)]
pub(super) struct NewPluginArgs {
    /// 插件 id：仅允许 kebab-case（全小写）。目录与 package.json 的 name 自动加
    /// `kabegame-plugin-` 前缀；传入的名字已带该前缀时不重复添加。
    pub(super) name: String,
    /// 插件后端（默认 v8）
    #[arg(long, value_enum, default_value_t = PluginBackend::V8)]
    pub(super) backend: PluginBackend,
}

#[derive(Args, Debug)]
pub(super) struct ImportPluginArgs {
    /// 本地插件文件路径（.kgpg）
    pub(super) path: PathBuf,
}

#[derive(Args, Debug)]
pub(super) struct RunPluginArgs {
    /// 已安装插件的 id（如 kemono），或一个 `.kgpg` 文件路径——后者临时运行，
    /// 不写进 plugins_directory。
    pub(super) plugin: String,
    /// 仅 `.kgpg` 路径模式：指定本次运行用的插件 id，顶掉包内 package.json 的 `name`
    /// 与文件名。影响 provider namespace、插件数据目录与 `default-configs/<id>.json`
    /// 的取用——想让同一个包跑成另一份互不干扰的数据时用它。
    #[arg(long = "id", value_name = "PLUGIN_ID")]
    pub(super) id: Option<String>,
    /// 覆盖单个配置项，形如 `--var key=value`，可重复。
    /// 值按插件 kbConfig 里该 key 的类型自动转换（int/float/boolean 等）。
    #[arg(long = "var", value_name = "KEY=VALUE")]
    pub(super) vars: Vec<String>,
    /// 图片输出目录；不传则用应用默认的爬取输出目录
    #[arg(long = "output-dir")]
    pub(super) output_dir: Option<String>,
    /// 目标画册 id；不传则不加入画册
    #[arg(long = "album-id")]
    pub(super) album_id: Option<String>,
    /// 本任务最大并发下载数（≥1，超过全局设置时按全局生效）；不传则跟随应用全局设置
    #[arg(long = "max-downloads", value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub(super) max_downloads: Option<u32>,
    /// 只解析并打印最终配置，不真正运行任务
    #[arg(long = "print-config")]
    pub(super) print_config: bool,
    /// 空跑任务：执行插件逻辑，但不下载或入库
    #[arg(long = "dry-run")]
    pub(super) dry_run: bool,
    /// 把本次运行插件的 description.ejs 冻结进每行 metadata：详情面板优先用它渲染，
    /// 测试 id 未安装也能看模板。只影响本次任务，不入任务记录；插件升级后冻结模板也不更新。
    #[arg(long = "freeze-template")]
    pub(super) freeze_template: bool,
    /// 不渲染进度条，日志逐行直出（适合 CI / 重定向到文件）
    #[arg(long = "plain")]
    pub(super) plain: bool,
}

#[derive(Args, Debug)]
pub(super) struct ImportImageArgs {
    /// 本地文件路径（图片或视频；不支持 URL / 文件夹）
    pub(super) path: PathBuf,
    /// 目标画册树路径；前缀斜线可选，不传则不加入任何画册
    #[arg(long = "album")]
    pub(super) album: Option<String>,
}

#[derive(Args, Debug)]
/// PathQL 只读查询参数；该子命令忽略全局 `--via`。
pub(super) struct DataQueryArgs {
    /// PathQL 查询路径，如 images://gallery/all/_kb_x10x/1
    pub(super) path: String,
    /// 列举子项；可搭配 --with-count
    #[arg(long, group = "query_mode")]
    pub(super) list: bool,
    /// 查询节点自身 entry
    #[arg(long, group = "query_mode")]
    pub(super) entry: bool,
    /// 拉取数据行（默认模式）
    #[arg(long, group = "query_mode")]
    pub(super) fetch: bool,
    /// 仅 --list 可用：为每个子项附带 total 计数
    #[arg(long = "with-count", requires = "list")]
    pub(super) with_count: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_data_import_image_parse_defaults() {
        let cli = Cli::try_parse_from(["kabegame", "data", "import-image", "./a.png"]).unwrap();
        let Commands::Data(DataCommands::ImportImage(args)) = cli.command else {
            panic!("expected data import-image");
        };
        assert_eq!(args.path, PathBuf::from("./a.png"));
        assert!(args.album.is_none());
    }

    #[test]
    fn test_data_import_image_parse_options() {
        let cli = Cli::try_parse_from([
            "kabegame",
            "data",
            "import-image",
            "./a.png",
            "--album",
            "/星穹铁道/萤",
        ])
        .unwrap();
        let Commands::Data(DataCommands::ImportImage(args)) = cli.command else {
            panic!("expected data import-image");
        };
        assert_eq!(args.album.as_deref(), Some("/星穹铁道/萤"));
        assert!(Cli::try_parse_from([
            "kabegame",
            "data",
            "import-image",
            "./a.png",
            "--metadata",
            "{}",
        ])
        .is_err());
    }

    #[test]
    fn test_via_is_global() {
        let cli = Cli::try_parse_from([
            "kabegame",
            "data",
            "import-image",
            "./a.png",
            "--via",
            "local",
        ])
        .unwrap();
        assert_eq!(cli.via, Via::Local);
    }

    #[test]
    fn test_pathql_query_parse_modes() {
        for args in [
            vec!["kabegame", "pathql", "query", "images://gallery/all"],
            vec!["kabegame", "pathql", "query", "p", "--list"],
            vec!["kabegame", "pathql", "query", "p", "--list", "--with-count"],
            vec!["kabegame", "pathql", "query", "p", "--entry"],
            vec!["kabegame", "pathql", "query", "p", "--fetch"],
        ] {
            assert!(Cli::try_parse_from(args).is_ok());
        }

        let cli =
            Cli::try_parse_from(["kabegame", "pathql", "query", "images://gallery/all"]).unwrap();
        let Commands::Pathql(PathqlCommands::Query(args)) = cli.command else {
            panic!("expected pathql query");
        };
        assert!(!args.list && !args.entry && !args.fetch && !args.with_count);
    }

    #[test]
    fn test_pathql_generate_parse_defaults() {
        let cli =
            Cli::try_parse_from(["kabegame", "pathql", "generate", "--out", "client.ts"]).unwrap();
        let Commands::Pathql(PathqlCommands::Generate(args)) = cli.command else {
            panic!("expected pathql generate");
        };
        assert_eq!(args.target, GenerateTarget::TypeScript);
        assert_eq!(args.out, PathBuf::from("client.ts"));
    }

    #[test]
    fn test_plugin_commands_still_parse() {
        assert!(Cli::try_parse_from(["kabegame", "plugin", "new", "foo"]).is_ok());
        assert!(Cli::try_parse_from([
            "kabegame",
            "plugin",
            "pack",
            "--plugin-dir",
            "d",
            "--output",
            "o.kgpg",
        ])
        .is_ok());
        assert!(Cli::try_parse_from(["kabegame", "plugin", "import", "x.kgpg"]).is_ok());
        let cli = Cli::try_parse_from(["kabegame", "plugin", "run", "x", "--max-downloads", "2"])
            .unwrap();
        let Commands::Plugin(PluginCommands::Run(args)) = cli.command else {
            panic!("expected plugin run");
        };
        assert_eq!(args.max_downloads, Some(2));
        assert!(
            Cli::try_parse_from(["kabegame", "plugin", "run", "x", "--max-downloads", "0",])
                .is_err()
        );
    }

    #[test]
    fn test_task_concurrency_parse() {
        for (raw, expected) in [
            ("global", TaskConcurrencyValue::Global),
            ("3", TaskConcurrencyValue::Limit(3)),
        ] {
            let cli =
                Cli::try_parse_from(["kabegame", "task", "concurrency", "task-id", raw]).unwrap();
            let Commands::Task(TaskCommands::Concurrency(args)) = cli.command else {
                panic!("expected task concurrency");
            };
            assert_eq!(args.task_id, "task-id");
            assert_eq!(args.value, expected);
        }
        assert!(Cli::try_parse_from(["kabegame", "task", "concurrency", "task-id", "0",]).is_err());
    }

    #[test]
    fn test_removed_and_invalid_commands_fail_to_parse() {
        for args in [
            vec!["kabegame", "pathql", "query", "p", "--list", "--entry"],
            vec!["kabegame", "pathql", "query", "p", "--fetch", "--list"],
            vec!["kabegame", "pathql", "query", "p", "--with-count"],
            vec!["kabegame", "data", "query", "p"],
            vec!["kabegame", "pathql", "generate"],
            vec!["kabegame", "data", "import-image"],
            vec!["kabegame", "plugin", "pack"],
            vec!["kabegame", "plugin", "run", "--plugin", "x"],
            vec!["kabegame", "ipc-status"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }
}
