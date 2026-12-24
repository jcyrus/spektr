//! In-TUI background cleanup worker and progress state.

use crate::scanner::CleanableProject;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

#[derive(Debug, Clone)]
pub struct CleanupTarget {
    pub target_path: PathBuf,
    pub project_label: String,
    pub artifact_label: String,
    pub estimated_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetOutcome {
    Removed,
    WouldRemove,
    SkippedMissing,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct CleanupEntry {
    pub target_path: PathBuf,
    pub project_label: String,
    pub artifact_label: String,
    pub outcome: TargetOutcome,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub enum CleanupEvent {
    Starting {
        project_label: String,
        artifact_label: String,
    },
    Finished(CleanupEntry),
    Complete {
        cancelled: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupSummary {
    pub dry_run: bool,
    pub removed_count: usize,
    pub failed_count: usize,
    pub reclaimed_bytes: u64,
    pub cancelled: bool,
}

pub struct CleanupSession {
    pub dry_run: bool,
    pub total_targets: usize,
    pub current: Option<(String, String)>,
    pub entries: Vec<CleanupEntry>,
    pub removed_count: usize,
    pub failed_count: usize,
    pub reclaimed_bytes: u64,
    pub done: bool,
    pub cancelled: bool,
    pub cancel_requested: bool,
    pub scroll: usize,
    pub applied_to_state: bool,
    cancel: Arc<AtomicBool>,
    rx: Receiver<CleanupEvent>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for CleanupSession {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl CleanupSession {
    pub fn start(selected: &[CleanableProject], scan_path: &Path, dry_run: bool) -> Self {
        let targets = build_targets(selected, scan_path);
        let total_targets = targets.len();

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);

        let handle = thread::spawn(move || {
            run_cleanup_worker(&targets, dry_run, &worker_cancel, &tx);
        });

        Self {
            dry_run,
            total_targets,
            current: None,
            entries: Vec::new(),
            removed_count: 0,
            failed_count: 0,
            reclaimed_bytes: 0,
            done: false,
            cancelled: false,
            cancel_requested: false,
            scroll: 0,
            applied_to_state: false,
            cancel,
            rx,
            handle: Some(handle),
        }
    }

    #[cfg(test)]
    pub fn from_entries(dry_run: bool, total_targets: usize, entries: Vec<CleanupEntry>) -> Self {
        let (_tx, rx) = mpsc::channel();
        let removed_count = entries
            .iter()
            .filter(|e| {
                matches!(
                    e.outcome,
                    TargetOutcome::Removed | TargetOutcome::WouldRemove
                )
            })
            .count();
        let failed_count = entries
            .iter()
            .filter(|e| matches!(e.outcome, TargetOutcome::Failed(_)))
            .count();
        let reclaimed_bytes: u64 = entries
            .iter()
            .filter(|e| {
                matches!(
                    e.outcome,
                    TargetOutcome::Removed | TargetOutcome::WouldRemove
                )
            })
            .map(|e| e.bytes)
            .sum();

        Self {
            dry_run,
            total_targets,
            current: None,
            entries,
            removed_count,
            failed_count,
            reclaimed_bytes,
            done: false,
            cancelled: false,
            cancel_requested: false,
            scroll: 0,
            applied_to_state: false,
            cancel: Arc::new(AtomicBool::new(false)),
            rx,
            handle: None,
        }
    }

    /// Drains pending events from the worker thread. Returns `true` if any
    /// target finished or the worker completed during this poll.
    pub fn poll(&mut self) -> bool {
        let mut progressed = false;
        while let Ok(event) = self.rx.try_recv() {
            match event {
                CleanupEvent::Starting {
                    project_label,
                    artifact_label,
                } => {
                    self.current = Some((project_label, artifact_label));
                }
                CleanupEvent::Finished(entry) => {
                    self.current = None;
                    match &entry.outcome {
                        TargetOutcome::Removed | TargetOutcome::WouldRemove => {
                            self.removed_count += 1;
                            self.reclaimed_bytes = self.reclaimed_bytes.saturating_add(entry.bytes);
                        }
                        TargetOutcome::Failed(_) => {
                            self.failed_count += 1;
                        }
                        TargetOutcome::SkippedMissing => {}
                    }
                    self.entries.push(entry);
                    progressed = true;
                }
                CleanupEvent::Complete { cancelled } => {
                    self.current = None;
                    self.done = true;
                    self.cancelled = cancelled;
                    if let Some(handle) = self.handle.take() {
                        let _ = handle.join();
                    }
                    progressed = true;
                }
            }
        }
        progressed
    }

    pub fn request_cancel(&mut self) {
        self.cancel_requested = true;
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn processed_count(&self) -> usize {
        self.entries.len()
    }

    pub fn progress_percent(&self) -> f64 {
        if self.total_targets == 0 {
            100.0
        } else {
            (self.entries.len() as f64 / self.total_targets as f64 * 100.0).clamp(0.0, 100.0)
        }
    }

    pub fn summary(&self) -> CleanupSummary {
        CleanupSummary {
            dry_run: self.dry_run,
            removed_count: self.removed_count,
            failed_count: self.failed_count,
            reclaimed_bytes: self.reclaimed_bytes,
            cancelled: self.cancelled,
        }
    }

    pub fn scroll_up(&mut self) {
        self.scroll = self.scroll.saturating_sub(1);
    }

    pub fn scroll_down(&mut self, visible_rows: usize) {
        let max_scroll = self.entries.len().saturating_sub(visible_rows);
        if self.scroll < max_scroll {
            self.scroll += 1;
        }
    }

    /// Snaps `scroll` so the newest entries are visible when auto-following.
    pub fn snap_to_bottom(&mut self, visible_rows: usize) {
        self.scroll = self.entries.len().saturating_sub(visible_rows);
    }
}

pub fn build_targets(selected: &[CleanableProject], scan_path: &Path) -> Vec<CleanupTarget> {
    let mut out = Vec::new();
    for project in selected {
        if project.targets.is_empty() {
            continue;
        }
        let project_label = project
            .root_path
            .strip_prefix(scan_path)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.display().to_string())
            .or_else(|| {
                project
                    .root_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| project.root_path.display().to_string());

        let count = project.targets.len() as u64;
        let base = project.total_size / count;
        let rem = project.total_size % count;

        for (idx, target_path) in project.targets.iter().enumerate() {
            let artifact_label = target_path
                .strip_prefix(&project.root_path)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| target_path.display().to_string());
            let estimated_bytes = if idx == 0 { base + rem } else { base };

            out.push(CleanupTarget {
                target_path: target_path.clone(),
                project_label: project_label.clone(),
                artifact_label,
                estimated_bytes,
            });
        }
    }
    out
}

pub fn run_cleanup_worker(
    targets: &[CleanupTarget],
    dry_run: bool,
    cancel: &AtomicBool,
    tx: &Sender<CleanupEvent>,
) {
    for target in targets {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(CleanupEvent::Complete { cancelled: true });
            return;
        }

        let _ = tx.send(CleanupEvent::Starting {
            project_label: target.project_label.clone(),
            artifact_label: target.artifact_label.clone(),
        });

        let outcome = if dry_run {
            if target.target_path.exists() {
                TargetOutcome::WouldRemove
            } else {
                TargetOutcome::SkippedMissing
            }
        } else if !target.target_path.exists() {
            TargetOutcome::SkippedMissing
        } else {
            match std::fs::remove_dir_all(&target.target_path) {
                Ok(()) => TargetOutcome::Removed,
                Err(err) => TargetOutcome::Failed(err.to_string()),
            }
        };

        let _ = tx.send(CleanupEvent::Finished(CleanupEntry {
            target_path: target.target_path.clone(),
            project_label: target.project_label.clone(),
            artifact_label: target.artifact_label.clone(),
            outcome,
            bytes: target.estimated_bytes,
        }));
    }

    let _ = tx.send(CleanupEvent::Complete { cancelled: false });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::RiskLevel;
    use std::fs;

    fn make_project(
        root: &Path,
        name: &str,
        targets: &[&str],
        total_size: u64,
    ) -> CleanableProject {
        let project_root = root.join(name);
        fs::create_dir_all(&project_root).unwrap();
        fs::write(project_root.join("package.json"), "{}").unwrap();
        let mut target_paths = Vec::new();
        for t in targets {
            let path = project_root.join(t);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("blob.bin"), b"artifact").unwrap();
            target_paths.push(path);
        }
        CleanableProject {
            root_path: project_root,
            strategy_name: "Node.js".to_string(),
            targets: target_paths,
            total_size,
            risk_level: RiskLevel::Low,
        }
    }

    #[test]
    fn dry_run_worker_preserves_targets_and_reports_would_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let project = make_project(tmp.path(), "app", &["node_modules"], 2048);
        let target = project.targets[0].clone();
        let targets = build_targets(&[project], tmp.path());
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);

        run_cleanup_worker(&targets, true, &cancel, &tx);

        assert!(target.exists(), "dry run must keep target directory");
        assert!(
            target.join("blob.bin").exists(),
            "dry run must keep files inside target"
        );
        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            CleanupEvent::Finished(entry)
                if entry.outcome == TargetOutcome::WouldRemove
                    && entry.project_label == "app"
                    && entry.artifact_label == "node_modules"
        )));
        assert!(events
            .iter()
            .any(|e| matches!(e, CleanupEvent::Complete { cancelled: false })));
    }

    #[test]
    fn real_worker_deletes_only_targets_and_keeps_source_files() {
        let tmp = tempfile::tempdir().unwrap();
        let project = make_project(tmp.path(), "web", &["node_modules", ".next"], 4096);
        let manifest = project.root_path.join("package.json");
        let nm = project.targets[0].clone();
        let next = project.targets[1].clone();
        let targets = build_targets(&[project], tmp.path());
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);

        run_cleanup_worker(&targets, false, &cancel, &tx);

        assert!(!nm.exists(), "node_modules should be removed");
        assert!(!next.exists(), ".next should be removed");
        assert!(manifest.exists(), "source manifest must stay intact");
        let removed = rx
            .try_iter()
            .filter(|e| {
                matches!(
                    e,
                    CleanupEvent::Finished(entry) if entry.outcome == TargetOutcome::Removed
                )
            })
            .count();
        assert_eq!(removed, 2);
    }

    #[test]
    fn worker_respects_cancellation_between_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let project = make_project(tmp.path(), "app", &["node_modules", "dist"], 2048);
        let nm = project.targets[0].clone();
        let dist = project.targets[1].clone();
        let targets = build_targets(&[project], tmp.path());
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(true);

        run_cleanup_worker(&targets, false, &cancel, &tx);

        assert!(nm.exists(), "cancelled worker must not remove targets");
        assert!(dist.exists(), "cancelled worker must not remove targets");
        let events: Vec<_> = rx.try_iter().collect();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            CleanupEvent::Complete { cancelled: true }
        ));
    }

    #[test]
    fn build_targets_distributes_bytes_exactly_across_multiple_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let project = make_project(
            tmp.path(),
            "nested/web",
            &["node_modules", ".next", "dist"],
            1000,
        );
        let targets = build_targets(&[project], tmp.path());
        assert_eq!(targets.len(), 3);
        let sum: u64 = targets.iter().map(|t| t.estimated_bytes).sum();
        assert_eq!(sum, 1000);
        assert_eq!(targets[0].project_label, "nested/web");
        assert_eq!(targets[0].artifact_label, "node_modules");
        assert_eq!(targets[1].artifact_label, ".next");
        assert_eq!(targets[2].artifact_label, "dist");
    }
}
