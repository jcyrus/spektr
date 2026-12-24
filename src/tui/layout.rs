use ratatui::layout::{Constraint, Direction, Layout, Rect};

pub struct AppLayout {
    pub disk_bar: Rect,
    pub body: Rect,
    pub project_tree: Rect,
    pub details_pane: Rect,
    pub action_pane: Rect,
}

impl AppLayout {
    pub fn new(area: Rect, show_disk_bar: bool) -> Self {
        let disk_height = if show_disk_bar && area.height >= 16 {
            3
        } else {
            0
        };

        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(disk_height), Constraint::Min(0)])
            .split(area);

        // Main horizontal split: 60% left (tree), 40% right (details + action)
        let main_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(vertical[1]);

        // Right side vertical split: slightly taller action pane when the top
        // disk bar is shown so keybinds stay visible on 80x24 terminals.
        let right_constraints = if disk_height > 0 {
            [Constraint::Percentage(42), Constraint::Percentage(58)]
        } else {
            [Constraint::Percentage(50), Constraint::Percentage(50)]
        };
        let right_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints(right_constraints)
            .split(main_chunks[1]);

        Self {
            disk_bar: vertical[0],
            body: vertical[1],
            project_tree: main_chunks[0],
            details_pane: right_chunks[0],
            action_pane: right_chunks[1],
        }
    }
}
