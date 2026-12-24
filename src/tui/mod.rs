mod app_state;
mod cleanup;
mod events;
mod layout;
mod tree;
mod widgets;

use crate::scanner::ScanEvent;
use anyhow::Result;
pub use app_state::AppState;
use app_state::Drill;
pub use cleanup::CleanupSummary;
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use events::{poll_event, AppEvent};
use layout::AppLayout;
use ratatui::{backend::CrosstermBackend, layout::Rect, Terminal};
use std::{io, sync::mpsc::Receiver, time::Duration};

use std::path::PathBuf;

pub fn run_tui(rx: Receiver<ScanEvent>, scan_path: PathBuf, dry_run: bool) -> Result<AppState> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = AppState::new(scan_path, dry_run);
    state.disk_usage = crate::disk::root_usage();
    let mut should_quit = false;

    // Main event loop
    while !should_quit {
        // Check for scan events (non-blocking) - Drain all pending events to avoid lag
        while let Ok(scan_event) = rx.try_recv() {
            match scan_event {
                ScanEvent::ProjectFound(project) => {
                    state.add_project(project);
                }
                ScanEvent::Scanning(path) => {
                    state.scanning_path = path;
                }
                ScanEvent::Complete => {
                    state.finish_scan();
                }
            }
        }

        state.poll_drill();
        state.poll_cleanup();

        // The drill pane owns the left column; size its viewport before
        // drawing so the "Other" aggregation threshold matches what
        // render_drill_pane actually fits: 2 border rows + 3 header lines
        // (name, stats, separator) before the first data row.
        let size = terminal.size()?;
        let preview_layout = AppLayout::new(
            Rect::new(0, 0, size.width, size.height),
            state.disk_usage.is_some(),
        );
        state.set_drill_viewport(
            usize::from(preview_layout.project_tree.height)
                .saturating_sub(5)
                .max(1),
        );
        let cleanup_log_rows = usize::from(preview_layout.body.height)
            .saturating_sub(7)
            .max(1);
        if let Some(session) = &mut state.cleanup {
            if !session.done {
                session.snap_to_bottom(cleanup_log_rows);
            }
        }

        // Render UI
        terminal.draw(|f| {
            let app_layout = AppLayout::new(f.area(), state.disk_usage.is_some());

            if app_layout.disk_bar.height > 0 {
                widgets::render_disk_bar(f, app_layout.disk_bar, &state);
            }
            if state.cleanup_active() {
                widgets::render_cleanup_pane(f, app_layout.body, &state);
            } else {
                if state.drill_active() {
                    widgets::render_drill_pane(f, app_layout.project_tree, &state);
                } else {
                    widgets::render_project_tree(f, app_layout.project_tree, &state);
                }
                widgets::render_details_pane(f, app_layout.details_pane, &state);
                widgets::render_action_pane(f, app_layout.action_pane, &state);

                if state.show_confirmation {
                    widgets::render_confirmation_modal(f, &state);
                }
            }
        })?;

        // Update spinner (simple ticker)
        state.spinner_index = state.spinner_index.wrapping_add(1);

        // Handle input
        if let Some(app_event) = poll_event(Duration::from_millis(100))? {
            if state.show_confirmation {
                // In confirmation modal
                match app_event {
                    AppEvent::ConfirmAction => {
                        // User pressed 'y' or Enter - start cleanup (or dry-run preview) in TUI
                        if state.selected_count() > 0 {
                            state.start_cleanup();
                        } else {
                            state.show_confirmation = false;
                        }
                    }
                    AppEvent::CloseModal | AppEvent::Quit => {
                        state.show_confirmation = false;
                    }
                    _ => {}
                }
            } else if state.cleanup_active() {
                let done = state.cleanup.as_ref().is_some_and(|s| s.done);
                if !done {
                    match app_event {
                        AppEvent::Quit | AppEvent::CloseModal => {
                            if let Some(session) = &mut state.cleanup {
                                session.request_cancel();
                            }
                        }
                        _ => {}
                    }
                } else {
                    match app_event {
                        AppEvent::MoveUp => {
                            if let Some(session) = &mut state.cleanup {
                                session.scroll_up();
                            }
                        }
                        AppEvent::MoveDown => {
                            if let Some(session) = &mut state.cleanup {
                                session.scroll_down(cleanup_log_rows);
                            }
                        }
                        AppEvent::ConfirmAction => state.exit_cleanup(),
                        AppEvent::Quit => {
                            state.exit_cleanup();
                            should_quit = true;
                        }
                        _ => {}
                    }
                }
            } else if state.drill_active() {
                // Inside a project. Quit backs out to the list rather than
                // leaving the app, matching how the confirmation modal behaves.
                match app_event {
                    AppEvent::Quit => state.exit_drill(),
                    AppEvent::MoveLeft => match &mut state.drill {
                        Some(Drill::Ready { browser, .. }) if !browser.at_root() => {
                            browser.ascend()
                        }
                        _ => state.exit_drill(),
                    },
                    AppEvent::MoveRight => {
                        if let Some(Drill::Ready { browser, .. }) = &mut state.drill {
                            browser.descend();
                        }
                    }
                    AppEvent::MoveUp => {
                        if let Some(Drill::Ready { browser, .. }) = &mut state.drill {
                            browser.move_up();
                        }
                    }
                    AppEvent::MoveDown => {
                        if let Some(Drill::Ready { browser, .. }) = &mut state.drill {
                            browser.move_down();
                        }
                    }
                    _ => {}
                }
            } else {
                // Normal navigation
                match app_event {
                    AppEvent::Quit => should_quit = true,
                    AppEvent::MoveUp => state.move_up(),
                    AppEvent::MoveDown => state.move_down(),
                    AppEvent::ToggleSelection => state.toggle_selection(),
                    AppEvent::ConfirmAction => {
                        state.show_confirmation = true;
                    }
                    AppEvent::ToggleSort => state.toggle_sort(),
                    AppEvent::CycleFilter => state.cycle_filter(),
                    AppEvent::ToggleViewMode => state.toggle_view_mode(),
                    AppEvent::MoveRight => match state.view_mode {
                        app_state::ViewMode::Tree => state.toggle_expand(),
                        app_state::ViewMode::List => state.enter_drill(),
                    },
                    _ => {}
                }
            }
        }
    }

    // Cleanup
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(state)
}
