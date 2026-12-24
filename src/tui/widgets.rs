use crate::analyze::Row;
use crate::format::{display_width, format_size, pad_to_width, truncate};
use crate::theme;
use crate::tui::app_state::{AppState, Drill, SortMode, ViewMode};
use ratatui::{
    layout::{Alignment, Constraint, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

/// Every pane shares one frame treatment, so the UI reads as a single surface.
fn panel(title: &str) -> Block<'_> {
    Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(theme::BRAND)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::CHROME))
}

fn strategy_icon(name: &str) -> &'static str {
    match name {
        "Rust" => "🦀",
        "Node.js" => "📦",
        "Flutter" => "💙",
        "Android" => "🤖",
        _ => "📁",
    }
}

fn dim(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::default().fg(theme::DIM))
}

fn project_noun(count: usize) -> &'static str {
    if count == 1 {
        "project"
    } else {
        "projects"
    }
}

/// Top full-width bar showing remaining capacity on the root device, with the
/// currently selected reclaimable slice highlighted in `theme::OK`.
pub fn render_disk_bar(f: &mut Frame, area: Rect, state: &AppState) {
    let Some(usage) = &state.disk_usage else {
        return;
    };
    if area.height < 3 {
        return;
    }

    let title = format!("Device Storage ({})", usage.mount);
    let block = panel(&title);
    let inner = block.inner(area);
    let inner_width = inner.width as usize;

    let used_pct = usage.used_percent();
    let selected_size = state.total_selected_size();
    let reclaimable_pct = usage.reclaimable_percent(selected_size);
    let avail_color = if used_pct >= 90.0 {
        theme::HUGE
    } else {
        theme::OK
    };

    let mut base_spans = vec![
        Span::styled(
            format!(" {used_pct:>5.1}%"),
            Style::default()
                .fg(theme::disk_usage_color(used_pct))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" │ ", Style::default().fg(theme::CHROME)),
        Span::styled(
            format!("{} free", format_size(usage.available)),
            Style::default()
                .fg(avail_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if selected_size > 0 {
        base_spans.push(Span::styled(
            format!(" (+{})", format_size(selected_size)),
            Style::default().fg(theme::OK),
        ));
    }

    let spans_width =
        |spans: &[Span<'_>]| -> usize { spans.iter().map(|s| display_width(&s.content)).sum() };

    let mut full_spans = base_spans.clone();
    full_spans.push(dim(format!(
        " · {} used · {} total",
        format_size(usage.used),
        format_size(usage.total)
    )));
    let mut compact_spans = base_spans.clone();
    compact_spans.push(dim(format!(" / {}", format_size(usage.total))));

    let full_width = spans_width(&full_spans);
    let compact_width = spans_width(&compact_spans);
    let base_width = spans_width(&base_spans);

    let (stats_spans, stats_width) = if inner_width >= full_width + 8 {
        (full_spans, full_width)
    } else if inner_width >= compact_width + 8 {
        (compact_spans, compact_width)
    } else {
        (base_spans, base_width)
    };

    let bar_width = inner_width.saturating_sub(stats_width).min(36);
    let mut line_spans = theme::disk_bar_spans(used_pct, reclaimable_pct, bar_width);
    line_spans.extend(stats_spans);

    f.render_widget(Paragraph::new(Line::from(line_spans)).block(block), area);
}

pub fn render_project_tree(f: &mut Frame, area: Rect, state: &AppState) {
    let inner_width = area.width.saturating_sub(2) as usize;
    let total = state.visible_total_size();

    let items: Vec<ListItem> = match state.view_mode {
        ViewMode::List => {
            // Columns: checkbox, icon, name, size, share, bar, open affordance.
            let bar_width = (inner_width / 5).clamp(6, 20);
            let name_width = inner_width
                .saturating_sub(2 + 4 + 3 + 10 + 3 + 6 + 1 + bar_width + 2)
                .max(8);

            state
                .visible_projects()
                .iter()
                .enumerate()
                .map(|(idx, project)| {
                    let focused = idx == state.selected_index;
                    let checked = state.is_selected(idx);
                    let share = if total == 0 {
                        0.0
                    } else {
                        project.total_size as f64 / total as f64 * 100.0
                    };
                    let name = project
                        .root_path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();

                    let name_style = if focused {
                        Style::default()
                            .fg(theme::BRIGHT)
                            .add_modifier(Modifier::BOLD)
                    } else if checked {
                        Style::default().fg(theme::OK)
                    } else {
                        Style::default().fg(theme::BODY)
                    };

                    let (filled, empty) = theme::bar_spans(share, bar_width);
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            if focused { "▸ " } else { "  " },
                            Style::default().fg(theme::ACCENT),
                        ),
                        Span::styled(
                            if checked { "[▣] " } else { "[ ] " },
                            Style::default().fg(if checked {
                                theme::ACCENT
                            } else {
                                theme::CHROME
                            }),
                        ),
                        Span::raw(format!("{} ", strategy_icon(&project.strategy_name))),
                        Span::styled(
                            pad_to_width(&truncate(&name, name_width), name_width),
                            name_style,
                        ),
                        Span::styled(
                            format!("{:>10}", format_size(project.total_size)),
                            Style::default().fg(theme::size_color(project.total_size)),
                        ),
                        Span::styled(" │ ", Style::default().fg(theme::CHROME)),
                        dim(format!("{share:>5.1}%")),
                        Span::raw(" "),
                        filled,
                        empty,
                        Span::styled(" →", Style::default().fg(theme::CHROME)),
                    ]))
                })
                .collect()
        }
        ViewMode::Tree => state
            .get_flat_tree()
            .iter()
            .enumerate()
            .map(|(idx, flat_node)| {
                let node = flat_node.node;
                let focused = idx == state.selected_index;
                let fold_marker = if node.children.is_empty() {
                    " "
                } else if node.collapsed {
                    "▶"
                } else {
                    "▼"
                };
                let icon = node
                    .project
                    .as_ref()
                    .map(|p| strategy_icon(&p.strategy_name))
                    .unwrap_or("📁");

                let name_style = if focused {
                    Style::default()
                        .fg(theme::BRIGHT)
                        .add_modifier(Modifier::BOLD)
                } else if node.checked {
                    Style::default().fg(theme::OK)
                } else {
                    Style::default().fg(theme::BODY)
                };

                ListItem::new(Line::from(vec![
                    Span::styled(
                        flat_node.guide_prefix.clone(),
                        Style::default().fg(theme::CHROME),
                    ),
                    Span::styled(
                        format!("{fold_marker} "),
                        Style::default().fg(theme::ACCENT),
                    ),
                    Span::styled(
                        if node.checked { "[▣] " } else { "[ ] " },
                        Style::default().fg(if node.checked {
                            theme::ACCENT
                        } else {
                            theme::CHROME
                        }),
                    ),
                    Span::raw(format!("{icon} ")),
                    Span::styled(node.label().to_string(), name_style),
                    dim(" — "),
                    Span::styled(
                        format_size(node.total_size()),
                        Style::default().fg(theme::size_color(node.total_size())),
                    ),
                ]))
            })
            .collect(),
    };

    let sort_label = match state.sort_mode {
        SortMode::SizeDesc => "Size ↓",
        SortMode::SizeAsc => "Size ↑",
        SortMode::NameAsc => "Name ↑",
        SortMode::NameDesc => "Name ↓",
    };
    let view_label = match state.view_mode {
        ViewMode::List => "List",
        ViewMode::Tree => "Tree",
    };
    let count = if state.scanning {
        "scanning…".to_string()
    } else {
        state.visible_count().to_string()
    };

    let mut block = panel("Projects").title(Line::from(vec![
        dim(format!(" {count} · {view_label} · sort ")),
        Span::styled(sort_label, Style::default().fg(theme::ACCENT)),
        dim(" · filter "),
        Span::styled(
            state.filter_mode.label().to_string(),
            Style::default().fg(theme::ACCENT),
        ),
        Span::raw(" "),
    ]));

    if state.dry_run {
        block = block.title_bottom(
            Line::from(Span::styled(
                " DRY RUN ",
                Style::default()
                    .fg(theme::BRAND)
                    .add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Left),
        );
    }

    if state.scanning {
        const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let frame = SPINNER[state.spinner_index % SPINNER.len()];
        let max_len = area
            .width
            .saturating_sub(if state.dry_run { 24 } else { 20 }) as usize;
        block = block.title_bottom(
            Line::from(vec![
                Span::styled(format!(" {frame} "), Style::default().fg(theme::ACCENT)),
                dim(truncate(&state.scanning_path, max_len)),
                Span::raw(" "),
            ])
            .alignment(Alignment::Right),
        );
    }

    // A fresh ListState each frame keeps the cursor scrolled into view; without
    // it a list longer than the pane simply never scrolls.
    let mut list_state = ListState::default().with_selected(Some(state.selected_index));
    f.render_stateful_widget(List::new(items).block(block), area, &mut list_state);
}

/// The project drill-down: where one project's bytes actually sit.
pub fn render_drill_pane(f: &mut Frame, area: Rect, state: &AppState) {
    let block = panel("Storage");
    let inner = block.inner(area);
    f.render_widget(block, area);

    match &state.drill {
        Some(Drill::Scanning { name, progress, .. }) => {
            const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let frame = SPINNER[state.spinner_index % SPINNER.len()];
            let dirs = progress.dirs.load(std::sync::atomic::Ordering::Relaxed);
            let bytes = progress.bytes.load(std::sync::atomic::Ordering::Relaxed);
            let lines = vec![
                Line::from(vec![Span::styled(
                    name.clone(),
                    Style::default()
                        .fg(theme::BRIGHT)
                        .add_modifier(Modifier::BOLD),
                )]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(format!("{frame} "), Style::default().fg(theme::ACCENT)),
                    Span::styled("sizing  ", Style::default().fg(theme::BODY)),
                    Span::styled(format_size(bytes), Style::default().fg(theme::OK)),
                    dim(format!("  ·  {dirs} directories")),
                ]),
            ];
            f.render_widget(Paragraph::new(lines), inner);
        }
        Some(Drill::Ready { name, browser }) => {
            let rows = browser.rows();
            let total = browser.total();
            let width = inner.width as usize;
            let bar_width = (width / 5).clamp(6, 20);
            let name_width = width
                .saturating_sub(2 + 10 + 3 + 6 + 1 + bar_width + 2)
                .max(8);

            let mut lines = vec![
                Line::from(vec![
                    Span::styled(
                        name.clone(),
                        Style::default()
                            .fg(theme::BRAND)
                            .add_modifier(Modifier::BOLD),
                    ),
                    dim("  ▸  "),
                    Span::styled(
                        truncate(&browser.cwd.display().to_string(), width.saturating_sub(4)),
                        Style::default().fg(theme::BRIGHT),
                    ),
                ]),
                Line::from(vec![
                    Span::styled(format_size(total), Style::default().fg(theme::OK)),
                    dim(format!("  ·  {} items", browser.entries.len())),
                    if browser.at_root() {
                        dim("  ·  ← back to projects")
                    } else {
                        dim("  ·  ← parent")
                    },
                ]),
                Line::from(Span::styled(
                    "─".repeat(width),
                    Style::default().fg(theme::CHROME),
                )),
            ];

            let body_height = inner.height.saturating_sub(3) as usize;
            let offset = browser.cursor.saturating_sub(body_height.saturating_sub(1));
            for (index, row) in rows.iter().enumerate().skip(offset).take(body_height) {
                let focused = index == browser.cursor;
                let (label, size, is_dir, aggregate) = match row {
                    Row::Item(entry) => (entry.name.clone(), entry.size, entry.is_dir, false),
                    Row::Other { count, size } => {
                        (format!("Other ({count} items)"), *size, true, true)
                    }
                };
                let share = if total == 0 {
                    0.0
                } else {
                    size as f64 / total as f64 * 100.0
                };
                let name_style = if aggregate {
                    Style::default().fg(theme::DIM)
                } else if focused {
                    Style::default()
                        .fg(theme::BRIGHT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme::BODY)
                };
                let (filled, empty) = theme::bar_spans(share, bar_width);
                lines.push(Line::from(vec![
                    Span::styled(
                        if focused { "▸ " } else { "  " },
                        Style::default().fg(theme::ACCENT),
                    ),
                    Span::styled(
                        pad_to_width(&truncate(&label, name_width), name_width),
                        name_style,
                    ),
                    Span::styled(
                        format!("{:>10}", format_size(size)),
                        Style::default().fg(theme::size_color(size)),
                    ),
                    Span::styled(" │ ", Style::default().fg(theme::CHROME)),
                    dim(format!("{share:>5.1}%")),
                    Span::raw(" "),
                    filled,
                    empty,
                    Span::styled(
                        if is_dir { " →" } else { "  " },
                        Style::default().fg(theme::CHROME),
                    ),
                ]));
            }
            f.render_widget(Paragraph::new(lines), inner);
        }
        None => {}
    }
}

pub fn render_details_pane(f: &mut Frame, area: Rect, state: &AppState) {
    let bold = Style::default()
        .fg(theme::BODY)
        .add_modifier(Modifier::BOLD);

    let text = if let Some(Drill::Ready { browser, .. }) = &state.drill {
        let mut lines = vec![
            Line::from(vec![
                Span::styled("Folder: ", bold),
                Span::styled(
                    browser.cwd.display().to_string(),
                    Style::default().fg(theme::BRIGHT),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Size: ", bold),
                Span::styled(
                    format_size(browser.total()),
                    Style::default().fg(theme::size_color(browser.total())),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Contains: ", bold),
                dim(format!("{} items", browser.entries.len())),
            ]),
            Line::from(""),
        ];
        if let Some(Row::Item(entry)) = browser.rows().get(browser.cursor) {
            lines.push(Line::from(vec![
                Span::styled("Selected: ", bold),
                Span::styled(entry.name.clone(), Style::default().fg(theme::ACCENT)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("  ", bold),
                Span::styled(
                    format_size(entry.size),
                    Style::default().fg(theme::size_color(entry.size)),
                ),
            ]));
        }
        lines
    } else if let Some(project) = state.current_project() {
        let mut lines = vec![
            Line::from(vec![
                Span::styled("Path: ", bold),
                Span::styled(
                    project.root_path.display().to_string(),
                    Style::default().fg(theme::BRIGHT),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Type: ", bold),
                Span::styled(
                    project.strategy_name.clone(),
                    Style::default().fg(theme::ACCENT),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Targets: ", bold),
                if state.dry_run {
                    Span::styled(
                        "(dry run — would delete)",
                        Style::default().fg(theme::BRAND),
                    )
                } else {
                    Span::styled("(will be deleted)", Style::default().fg(theme::DANGER))
                },
            ]),
        ];

        let target_color = if state.dry_run {
            theme::BRAND
        } else {
            theme::DANGER
        };
        for target in &project.targets {
            let display_text = target
                .strip_prefix(&project.root_path)
                .unwrap_or(target)
                .display()
                .to_string();
            lines.push(Line::from(vec![
                Span::styled("  • ", Style::default().fg(theme::CHROME)),
                Span::styled(display_text, Style::default().fg(target_color)),
            ]));
        }

        lines.extend([
            Line::from(""),
            Line::from(vec![
                Span::styled("Size: ", bold),
                Span::styled(
                    format_size(project.total_size),
                    Style::default().fg(theme::size_color(project.total_size)),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Rebuild cost: ", bold),
                dim(match project.strategy_name.as_str() {
                    "Rust" => "~2-5 mins (cargo build)",
                    "Node.js" => "~1-2 mins (npm install)",
                    "Flutter" => "~1-3 mins (flutter pub get)",
                    "Android" => "~3-10 mins (gradle build)",
                    _ => "~1-3 mins",
                }),
            ]),
        ]);
        lines
    } else {
        vec![Line::from(dim("No project selected"))]
    };

    f.render_widget(
        Paragraph::new(text)
            .block(panel("Details"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

pub fn render_action_pane(f: &mut Frame, area: Rect, state: &AppState) {
    let key = |k: &str, label: &str| {
        Line::from(vec![
            Span::styled(format!("{k:>10}"), Style::default().fg(theme::ACCENT)),
            dim(format!("  {label}")),
        ])
    };

    let text = if state.drill_active() {
        vec![
            Line::from(""),
            Line::from(Span::styled(
                "Exploring storage",
                Style::default()
                    .fg(theme::BRAND)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            key("↑/↓", "navigate"),
            key("→", "open folder"),
            key("←", "back"),
            key("q/Esc", "back to projects"),
        ]
    } else {
        let total_size = state.total_selected_size();
        let selected_count = state.selected_count();
        let header = if state.dry_run {
            Line::from(Span::styled(
                "DRY RUN (no deletion)",
                Style::default()
                    .fg(theme::BRAND)
                    .add_modifier(Modifier::BOLD),
            ))
        } else {
            Line::from("")
        };
        let enter_label = if state.dry_run {
            "preview cleanup"
        } else {
            "clean selected"
        };
        vec![
            header,
            Line::from(Span::styled(
                "Total reclaimable",
                Style::default()
                    .fg(theme::BODY)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                format_size(total_size),
                Style::default().fg(theme::OK).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(dim(format!(
                "{selected_count} {} selected",
                project_noun(selected_count)
            ))),
            Line::from(""),
            key("↑/↓", "navigate"),
            key("→", "open project"),
            key("Space", "select"),
            key("Enter", enter_label),
            key("s", "sort"),
            key("f", "filter"),
            key("Tab", "list / tree"),
            key("q/Esc", "quit"),
        ]
    };

    f.render_widget(
        Paragraph::new(text)
            .block(panel("Actions"))
            .alignment(Alignment::Center),
        area,
    );
}

pub fn render_confirmation_modal(f: &mut Frame, state: &AppState) {
    let selected_count = state.selected_count();
    let total_size = state.total_selected_size();

    let (area, title, border, text) = if selected_count == 0 {
        (
            centered_rect(50, 30, 8, f.area()),
            "Nothing selected",
            theme::BRAND,
            vec![
                Line::from(""),
                Line::from(Span::styled(
                    "No projects selected",
                    Style::default()
                        .fg(theme::BRAND)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(dim("Pick at least one with Space.")),
                Line::from(""),
                Line::from(dim("Press Enter or Esc to continue")),
            ],
        )
    } else if state.dry_run {
        (
            centered_rect(60, 40, 10, f.area()),
            "Dry run",
            theme::BRAND,
            vec![
                Line::from(""),
                Line::from(Span::styled(
                    "Dry run preview",
                    Style::default()
                        .fg(theme::BRAND)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(vec![
                    dim("Would delete "),
                    Span::styled(
                        format!("{selected_count} {}", project_noun(selected_count)),
                        Style::default().fg(theme::BRIGHT),
                    ),
                    dim(" totaling "),
                    Span::styled(format_size(total_size), Style::default().fg(theme::OK)),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "No files will be deleted.",
                    Style::default().fg(theme::OK).add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(vec![
                    dim("Press "),
                    Span::styled("y", Style::default().fg(theme::OK)),
                    dim(" to preview, "),
                    Span::styled("n", Style::default().fg(theme::BRAND)),
                    dim(" to cancel"),
                ]),
            ],
        )
    } else {
        (
            centered_rect(60, 40, 10, f.area()),
            "Confirm",
            theme::DANGER,
            vec![
                Line::from(""),
                Line::from(Span::styled(
                    "Confirm deletion",
                    Style::default()
                        .fg(theme::DANGER)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(vec![
                    dim("Delete "),
                    Span::styled(
                        format!("{selected_count} {}", project_noun(selected_count)),
                        Style::default().fg(theme::BRIGHT),
                    ),
                    dim(" totaling "),
                    Span::styled(format_size(total_size), Style::default().fg(theme::OK)),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "This cannot be undone.",
                    Style::default()
                        .fg(theme::DANGER)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(vec![
                    dim("Press "),
                    Span::styled("y", Style::default().fg(theme::OK)),
                    dim(" to confirm, "),
                    Span::styled("n", Style::default().fg(theme::DANGER)),
                    dim(" to cancel"),
                ]),
            ],
        )
    };

    let block = Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(border).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border));

    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(text)
            .block(block)
            .alignment(Alignment::Center),
        area,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, min_height: u16, r: Rect) -> Rect {
    let height = (r.height * percent_y / 100).max(min_height).min(r.height);
    let top_pad = r.height.saturating_sub(height) / 2;
    let popup_layout = ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Vertical)
        .constraints([
            Constraint::Length(top_pad),
            Constraint::Length(height),
            Constraint::Min(0),
        ])
        .split(r);

    ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::{CleanableProject, RiskLevel};
    use crate::tui::layout::AppLayout;
    use ratatui::{backend::TestBackend, Terminal};
    use std::path::PathBuf;

    fn sample_state(dry_run: bool) -> AppState {
        let root = PathBuf::from("/tmp/workspace");
        let project_root = root.join("app");
        let mut state = AppState::new(root, dry_run);
        state.add_project(CleanableProject {
            root_path: project_root.clone(),
            strategy_name: "Node.js".to_string(),
            targets: vec![project_root.join("node_modules")],
            total_size: 2_000_000,
            risk_level: RiskLevel::Low,
        });
        state.finish_scan();
        state.toggle_selection();
        state
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn assert_no_danger_color(terminal: &Terminal<TestBackend>) {
        let buf = terminal.backend().buffer();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                assert_ne!(
                    buf[(x, y)].fg,
                    theme::DANGER,
                    "unexpected DANGER color at ({x}, {y}) for {:?}:\n{}",
                    buf[(x, y)].symbol(),
                    buffer_text(terminal)
                );
            }
        }
    }

    fn sample_disk_usage() -> crate::disk::DiskUsage {
        crate::disk::DiskUsage {
            mount: "/".to_string(),
            total: 494_384_795_648,
            used: 452_195_995_648,
            available: 42_188_800_000,
        }
    }

    #[test]
    fn dry_run_widgets_show_preview_copy_and_no_deletion_warnings() {
        let mut state = sample_state(true);
        state.disk_usage = Some(sample_disk_usage());
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();

        terminal
            .draw(|f| {
                let layout = AppLayout::new(f.area(), true);
                render_disk_bar(f, layout.disk_bar, &state);
                render_project_tree(f, layout.project_tree, &state);
                render_details_pane(f, layout.details_pane, &state);
                render_action_pane(f, layout.action_pane, &state);
            })
            .unwrap();
        let layout_text = buffer_text(&terminal);
        assert!(
            layout_text.contains("Device Storage (/)"),
            "layout:\n{layout_text}"
        );
        assert!(layout_text.contains("91.5%"), "layout:\n{layout_text}");
        assert!(
            layout_text.contains("42.19 GB free"),
            "layout:\n{layout_text}"
        );
        assert!(layout_text.contains("DRY RUN"), "layout:\n{layout_text}");
        assert!(layout_text.contains("dry run"), "layout:\n{layout_text}");
        assert!(
            layout_text.contains("DRY RUN (no deletion)"),
            "layout:\n{layout_text}"
        );
        assert!(
            layout_text.contains("preview cleanup"),
            "layout:\n{layout_text}"
        );
        assert!(
            !layout_text.contains("(will be deleted)"),
            "layout:\n{layout_text}"
        );
        assert_no_danger_color(&terminal);

        let mut modal_terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        modal_terminal
            .draw(|f| {
                render_confirmation_modal(f, &state);
            })
            .unwrap();
        let modal_text = buffer_text(&modal_terminal);
        assert!(
            modal_text.contains("Dry run preview"),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("Would delete 1 project"),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("No files will be deleted."),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("Press y to preview, n to cancel"),
            "modal:\n{modal_text}"
        );
        assert!(
            !modal_text.contains("This cannot be undone."),
            "modal:\n{modal_text}"
        );
        assert_no_danger_color(&modal_terminal);
    }

    #[test]
    fn disk_bar_shows_usage_and_reclaimable_delta_on_80x24() {
        let mut state = sample_state(false);
        state.toggle_selection(); // back to 0 selected
        state.disk_usage = Some(sample_disk_usage());
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();

        terminal
            .draw(|f| {
                let layout = AppLayout::new(f.area(), true);
                render_disk_bar(f, layout.disk_bar, &state);
            })
            .unwrap();
        let unselected = buffer_text(&terminal);
        assert!(unselected.contains("used"), "unselected:\n{unselected}");
        assert!(unselected.contains("total"), "unselected:\n{unselected}");
        assert!(!unselected.contains("(+"), "unselected:\n{unselected}");
        assert_no_danger_color(&terminal);

        state.toggle_selection(); // 2.0 MB selected
        terminal
            .draw(|f| {
                let layout = AppLayout::new(f.area(), true);
                render_disk_bar(f, layout.disk_bar, &state);
            })
            .unwrap();
        let selected = buffer_text(&terminal);
        assert!(selected.contains("(+2.0 MB)"), "selected:\n{selected}");
        assert_no_danger_color(&terminal);
    }

    #[test]
    fn normal_mode_widgets_keep_delete_confirmation() {
        let state = sample_state(false);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();

        terminal
            .draw(|f| {
                let area = f.area();
                render_project_tree(f, area, &state);
            })
            .unwrap();
        let tree_text = buffer_text(&terminal);
        assert!(!tree_text.contains("DRY RUN"), "tree title:\n{tree_text}");

        terminal
            .draw(|f| {
                render_confirmation_modal(f, &state);
            })
            .unwrap();
        let modal_text = buffer_text(&terminal);
        assert!(
            modal_text.contains("Confirm deletion"),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("This cannot be undone."),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("Press y to confirm, n to cancel"),
            "modal:\n{modal_text}"
        );
    }

    #[test]
    fn empty_selection_modal_shows_prompt_on_80x24() {
        let root = PathBuf::from("/tmp/workspace");
        let state = AppState::new(root, false);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();

        terminal
            .draw(|f| {
                render_confirmation_modal(f, &state);
            })
            .unwrap();
        let modal_text = buffer_text(&terminal);
        assert!(
            modal_text.contains("No projects selected"),
            "modal:\n{modal_text}"
        );
        assert!(
            modal_text.contains("Press Enter or Esc to continue"),
            "modal:\n{modal_text}"
        );
    }
}
