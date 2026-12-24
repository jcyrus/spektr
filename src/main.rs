mod analyze;
mod disk;
mod format;
mod scanner;
mod theme;
mod tui;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use format::format_size;
use scanner::strategy::default_strategies;
use scanner::{ScanEvent, Scanner};
use std::env;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

#[derive(Parser)]
#[command(name = "spektr")]
#[command(about = "A blazing-fast TUI utility for cleaning development artifacts", long_about = None)]
#[command(args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Directory to scan (defaults to current directory)
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Run mode: scan output or interactive TUI
    #[arg(short, long, value_enum, default_value = "tui")]
    mode: Mode,

    /// Preview cleanup without deleting any files
    #[arg(long)]
    dry_run: bool,

    /// Show version information
    #[arg(short = 'v', long)]
    version: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Explore storage interactively, largest directories first
    Analyze {
        /// Directory to explore (defaults to current directory)
        #[arg(value_name = "PATH")]
        path: Option<PathBuf>,
    },
}

#[derive(Clone, ValueEnum)]
enum Mode {
    /// Simple scan mode (prints to stdout)
    Scan,
    /// Interactive TUI mode
    Tui,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Show version and exit
    if cli.version {
        println!("spektr {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if let Some(Commands::Analyze { path }) = cli.command {
        let path = match path {
            Some(path) => path,
            None => env::current_dir().context("Failed to get current directory")?,
        };
        return analyze::ui::run(&path);
    }

    let scan_path = match cli.path {
        Some(path) => path,
        None => env::current_dir().context("Failed to get current directory")?,
    };

    match cli.mode {
        Mode::Scan => run_scan_mode(&scan_path),
        Mode::Tui => run_tui_mode(&scan_path, cli.dry_run),
    }
}

fn run_scan_mode(scan_path: &std::path::Path) -> Result<()> {
    println!("🔍 SPEKTR - Scanning: {}", scan_path.display());
    println!();

    let (tx, rx) = mpsc::channel();
    let tx_clone = tx.clone();
    let scan_path_clone = scan_path.to_path_buf();

    let handle = thread::spawn(move || {
        let scanner = Scanner::new(default_strategies());
        scanner.scan(&scan_path_clone, tx_clone)
    });

    let mut total_size = 0u64;
    let mut project_count = 0;

    for event in rx {
        match event {
            ScanEvent::ProjectFound(project) => {
                project_count += 1;
                total_size += project.total_size;

                let emoji = match project.strategy_name.as_str() {
                    "Rust" => "🦀",
                    "Node.js" => "📦",
                    "Flutter" => "💙",
                    "Android" => "🤖",
                    _ => "📁",
                };

                println!(
                    "{} {} | {} | {}",
                    emoji,
                    project.strategy_name,
                    project.root_path.display(),
                    format_size(project.total_size)
                );
            }
            ScanEvent::Scanning(_) => {} // Ignore progress in simple scan mode
            ScanEvent::Complete => break,
        }
    }

    // Handle thread panic safely
    handle
        .join()
        .map_err(|_| anyhow::anyhow!("Scanner thread panicked"))?
        .context("Scanning failed")?;

    println!();
    println!("✅ Scan Complete!");
    println!("   Projects Found: {}", project_count);
    println!("   Total Reclaimable: {}", format_size(total_size));

    Ok(())
}

fn run_tui_mode(scan_path: &std::path::Path, dry_run: bool) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let scan_path_clone = scan_path.to_path_buf();

    // Spawn scanner in background thread
    thread::spawn(move || {
        let scanner = Scanner::new(default_strategies());
        let _ = scanner.scan(&scan_path_clone, tx);
    });

    // Run TUI (blocks until user quits; cleanup runs inside the TUI)
    let final_state = tui::run_tui(rx, scan_path.to_path_buf(), dry_run)?;
    format_exit_summary(
        final_state.last_cleanup_summary.as_ref(),
        &mut std::io::stdout(),
    )?;

    Ok(())
}

fn target_noun(count: usize) -> &'static str {
    if count == 1 {
        "target"
    } else {
        "targets"
    }
}

fn format_exit_summary(
    summary: Option<&tui::CleanupSummary>,
    out: &mut impl std::io::Write,
) -> Result<()> {
    let Some(summary) = summary else {
        writeln!(out, "\n👋 Exited without making changes.")?;
        return Ok(());
    };

    let noun = target_noun(summary.removed_count);
    let size = format_size(summary.reclaimed_bytes);
    if summary.dry_run {
        writeln!(
            out,
            "\n✅ Dry run complete — would remove {} {noun} ({size}); no files were deleted.",
            summary.removed_count
        )?;
        return Ok(());
    }

    let mut line = format!(
        "\n✅ Cleanup complete — removed {} {noun} ({size})",
        summary.removed_count
    );
    if summary.failed_count > 0 {
        line.push_str(&format!(", {} failed", summary.failed_count));
    }
    if summary.cancelled {
        line.push_str(" (stopped early)");
    }
    line.push('.');
    writeln!(out, "{line}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_summary_prints_calm_one_line_messages() {
        let mut out = Vec::new();
        format_exit_summary(None, &mut out).unwrap();
        assert!(String::from_utf8(out)
            .unwrap()
            .contains("Exited without making changes."));

        let mut out = Vec::new();
        format_exit_summary(
            Some(&tui::CleanupSummary {
                dry_run: true,
                removed_count: 1,
                failed_count: 0,
                reclaimed_bytes: 2_000_000,
                cancelled: false,
            }),
            &mut out,
        )
        .unwrap();
        let dry = String::from_utf8(out).unwrap();
        assert!(
            dry.contains("would remove 1 target (2.0 MB)"),
            "dry:\n{dry}"
        );
        assert!(dry.contains("no files were deleted"), "dry:\n{dry}");

        let mut out = Vec::new();
        format_exit_summary(
            Some(&tui::CleanupSummary {
                dry_run: false,
                removed_count: 3,
                failed_count: 1,
                reclaimed_bytes: 5_000_000,
                cancelled: true,
            }),
            &mut out,
        )
        .unwrap();
        let real = String::from_utf8(out).unwrap();
        assert!(real.contains("removed 3 targets (5.0 MB)"), "real:\n{real}");
        assert!(real.contains("1 failed"), "real:\n{real}");
        assert!(real.contains("stopped early"), "real:\n{real}");
    }

    #[test]
    fn cli_dry_run_flag_defaults_false_and_parses_true() {
        let default_cli = Cli::try_parse_from(["spektr"]).unwrap();
        assert!(!default_cli.dry_run);

        let dry_cli = Cli::try_parse_from(["spektr", "--dry-run", "/tmp"]).unwrap();
        assert!(dry_cli.dry_run);
        assert_eq!(dry_cli.path, Some(PathBuf::from("/tmp")));
    }
}
