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

    // Run TUI (blocks until user quits)
    let final_state = tui::run_tui(rx, scan_path.to_path_buf(), dry_run)?;

    // Handle cleanup (or dry-run preview) if user confirmed
    if final_state.deletion_confirmed {
        let selected = final_state.get_selected_projects();
        execute_cleanup(&selected, dry_run, &mut std::io::stdout())?;
    } else {
        println!("\n👋 Exited without making changes.");
    }

    Ok(())
}

fn project_noun(count: usize) -> &'static str {
    if count == 1 {
        "project"
    } else {
        "projects"
    }
}

fn execute_cleanup(
    selected: &[scanner::CleanableProject],
    dry_run: bool,
    out: &mut impl std::io::Write,
) -> Result<()> {
    let noun = project_noun(selected.len());
    if dry_run {
        let total_size: u64 = selected.iter().map(|p| p.total_size).sum();
        writeln!(
            out,
            "\n🔍 Dry run — would delete {} {} ({}):",
            selected.len(),
            noun,
            format_size(total_size)
        )?;
        for project in selected {
            writeln!(
                out,
                "   Would delete: {} ({})",
                project.root_path.display(),
                format_size(project.total_size)
            )?;
            for target in &project.targets {
                if target.exists() {
                    writeln!(out, "      - {}", target.display())?;
                }
            }
        }
        writeln!(out, "✅ Dry run complete — no files were deleted.")?;
        return Ok(());
    }

    writeln!(out, "\n🗑️  Deleting {} {}...", selected.len(), noun)?;

    for project in selected {
        writeln!(out, "   Deleting: {}", project.root_path.display())?;
        for target in &project.targets {
            if target.exists() {
                std::fs::remove_dir_all(target)?;
            }
        }
    }

    writeln!(out, "✅ Cleanup complete!")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner::{CleanableProject, RiskLevel};
    use std::fs;

    fn make_node_project(root: &std::path::Path) -> (CleanableProject, PathBuf, PathBuf) {
        let project_root = root.join("app");
        let target = project_root.join("node_modules");
        let manifest = project_root.join("package.json");
        fs::create_dir_all(&target).unwrap();
        fs::write(&manifest, "{}").unwrap();
        fs::write(target.join("blob.bin"), vec![b'x'; 2048]).unwrap();

        let project = CleanableProject {
            root_path: project_root,
            strategy_name: "Node.js".to_string(),
            targets: vec![target.clone()],
            total_size: 2048,
            risk_level: RiskLevel::Low,
        };
        (project, target, manifest)
    }

    #[test]
    fn dry_run_does_not_delete_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let (project, target, _manifest) = make_node_project(tmp.path());
        let blob = target.join("blob.bin");
        let mut out = Vec::new();

        execute_cleanup(&[project], true, &mut out).unwrap();

        assert!(target.exists(), "dry run must keep target directory");
        assert!(blob.exists(), "dry run must keep files inside target");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Dry run"), "output:\n{text}");
        assert!(text.contains("1 project ("), "output:\n{text}");
        assert!(text.contains("no files were deleted"), "output:\n{text}");
        assert!(
            text.contains(&target.display().to_string()),
            "output:\n{text}"
        );
    }

    #[test]
    fn cleanup_deletes_targets_when_not_dry_run() {
        let tmp = tempfile::tempdir().unwrap();
        let (project, target, manifest) = make_node_project(tmp.path());
        let mut out = Vec::new();

        execute_cleanup(&[project], false, &mut out).unwrap();

        assert!(!target.exists(), "cleanup should delete target directory");
        assert!(manifest.exists(), "cleanup should keep project manifest");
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
