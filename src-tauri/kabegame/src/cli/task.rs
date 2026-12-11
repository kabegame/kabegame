//! `task concurrency`，以及运行任务时的终端渲染（`plugin run` 与 `data import-image` 共用）。

use super::args::{TaskConcurrencyArgs, TaskConcurrencyValue};
use super::backend::{choose_backend, LocalNeeds, Via};
use super::task_log;
use crate::core_init::init_headless_paths;

pub(super) async fn task_concurrency(args: TaskConcurrencyArgs, via: Via) -> Result<(), String> {
    if via == Via::Local {
        return Err(
            "task concurrency 只能调整主程序中运行的任务，不能使用 --via local".to_string(),
        );
    }
    init_headless_paths()?;
    let backend = choose_backend(Via::App, LocalNeeds::DATA).await?;
    let value = match args.value {
        TaskConcurrencyValue::Global => None,
        TaskConcurrencyValue::Limit(value) => Some(value),
    };
    backend
        .set_task_max_concurrent_downloads(&args.task_id, value)
        .await?;
    println!(
        "任务 {} 的下载并发已设为 {}",
        args.task_id,
        value.map_or_else(|| "跟随全局".to_string(), |value| value.to_string())
    );
    Ok(())
}

pub(super) enum TaskOutcome {
    Completed {
        downloaded: u64,
        dedup: u64,
        failed: u64,
    },
    Canceled,
    Failed(String),
}

/// 事件循环 + 终端渲染。
///
/// 形态：进度条常驻最后一行，日志由 `ProgressBar::println` 从进度条**上方**滚出，
/// 与 cargo / apt 一致。非 TTY（管道、CI）自动降级成逐行直出。
pub(super) async fn render_task<C, Fut>(
    task_id: &str,
    plugin_id: &str,
    events: &mut tokio::sync::mpsc::UnboundedReceiver<
        std::sync::Arc<kabegame_core::ipc::events::AppEvent>,
    >,
    plain: bool,
    dry_run: bool,
    cancel: C,
) -> TaskOutcome
where
    C: FnOnce(String) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    use indicatif::{ProgressBar, ProgressStyle};
    use kabegame_core::ipc::events::AppEvent;

    let bar = if plain {
        ProgressBar::hidden()
    } else {
        let pb = ProgressBar::new(10_000);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{elapsed_precise}] [{bar:28.cyan/blue}] {percent:>3}% {msg}",
            )
            .unwrap()
            .progress_chars("=> "),
        );
        pb.enable_steady_tick(std::time::Duration::from_millis(120));
        pb
    };

    let mut downloaded: u64 = 0;
    let mut failed: u64 = 0;
    let mut dedup: u64 = 0;
    let mut progress: f64 = 0.0;

    let refresh = |bar: &ProgressBar, progress: f64, downloaded: u64, failed: u64, dedup: u64| {
        bar.set_position((progress * 100.0) as u64);
        if dry_run {
            // 空跑复用去重计数表示「跳过」，其余计数恒为 0
            bar.set_message(format!("{plugin_id} · 空跑跳过 {dedup}"));
            return;
        }
        let mut msg = format!("{plugin_id} · ↓{downloaded}");
        if failed > 0 {
            msg.push_str(&format!(
                " · {}",
                console::style(format!("✗{failed}")).red()
            ));
        }
        if dedup > 0 {
            msg.push_str(&format!(" · {}", console::style(format!("⊘{dedup}")).dim()));
        }
        bar.set_message(msg);
    };
    refresh(&bar, progress, downloaded, failed, dedup);

    // Ctrl-C：取消任务而不是硬退出，避免 DB 里留下永远 Running 的任务。
    let cancel_task_id = task_id.to_string();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel(cancel_task_id).await;
        }
    });

    while let Some(ev) = events.recv().await {
        match &*ev {
            AppEvent::TaskLog {
                task_id: tid,
                level,
                message,
            } if tid == task_id => {
                let line = format_log_line(level, message);
                if plain {
                    println!("{line}");
                } else {
                    // 用 suspend 而不是 ProgressBar::println：后者在 indicatif 0.18 下实测
                    // 不输出任何内容。suspend 会先擦掉进度条、执行闭包、再重绘，
                    // 日志因此和 plain 模式一样走 stdout。
                    bar.suspend(|| println!("{line}"));
                }
            }
            AppEvent::TaskChanged { task_id: tid, diff } if tid == task_id => {
                if let Some(p) = diff.get("progress").and_then(|v| v.as_f64()) {
                    progress = p;
                }
                // 计数只认这个快照：downloader 每次落库/去重后都会
                // `emit_task_image_counts_snapshot` 发一份读自 DB 的全量计数。
                // 曾经这里还按 `images-added` 自行累加，但那两类事件走的是
                // 各自的 broadcast channel、再由独立 task 汇进同一个 mpsc，
                // 相互之间没有顺序保证：快照先到就会被随后的累加又叠一次，
                // 于是每张图都多计一次（实测稳定 +1）。
                if let Some(v) = diff.get("successCount").and_then(|v| v.as_u64()) {
                    downloaded = v;
                }
                if let Some(v) = diff.get("failedCount").and_then(|v| v.as_u64()) {
                    failed = v;
                }
                if let Some(v) = diff.get("dedupCount").and_then(|v| v.as_u64()) {
                    dedup = v;
                }
                refresh(&bar, progress, downloaded, failed, dedup);

                if let Some(status) = diff.get("status").and_then(|v| v.as_str()) {
                    let outcome = match status {
                        "completed" => Some(TaskOutcome::Completed {
                            downloaded,
                            dedup,
                            failed,
                        }),
                        "canceled" | "cancelled" => Some(TaskOutcome::Canceled),
                        "failed" => Some(TaskOutcome::Failed(
                            diff.get("error")
                                .and_then(|v| v.as_str())
                                .unwrap_or("未知错误")
                                .to_string(),
                        )),
                        _ => None,
                    };
                    if let Some(outcome) = outcome {
                        bar.finish_and_clear();
                        return outcome;
                    }
                }
            }
            _ => {}
        }
    }

    bar.finish_and_clear();
    TaskOutcome::Failed("事件流意外结束".to_string())
}

fn format_log_line(level: &str, message: &str) -> String {
    // core 的非插件日志是 i18n 载荷，先按应用设置的语言渲染成文本；插件日志原样保留。
    let message = task_log::render(message);
    let message = message.as_str();
    let tag = match level {
        "error" => console::style(" ERROR ").red().bold().to_string(),
        "warn" => console::style("  WARN ").yellow().bold().to_string(),
        "info" => console::style("  INFO ").cyan().to_string(),
        _ => console::style("   LOG ").dim().to_string(),
    };
    let body = match level {
        "error" => console::style(message).red().to_string(),
        "warn" => console::style(message).yellow().to_string(),
        _ => message.to_string(),
    };
    format!("{tag} {body}")
}
