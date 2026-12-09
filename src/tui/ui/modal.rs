use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::store::registry::RegistryEntry;
use crate::tui::theme;

pub fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

pub fn render_confirm_rethink(frame: &mut Frame, area: Rect, task_id: &str) {
    let popup = centered_rect(60, 28, area);
    frame.render_widget(Clear, popup);
    let text = vec![
        Line::from(Span::styled(
            format!("Rethink task {task_id}?"),
            Style::default()
                .fg(theme::ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Captures worktree diff + error log into the forensic ledger,"),
        Line::from("stashes dirty edits cleanly, and resets the task to 'ready'."),
        Line::from(""),
        Line::from(Span::styled(
            "Press [y / Enter] to confirm, [n / Esc] to cancel.",
            theme::muted_style(),
        )),
    ];
    let block = Block::default()
        .title(" Confirm Rethink ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

pub fn render_confirm_merge(frame: &mut Frame, area: Rect, task_id: &str, branch: &str) {
    let popup = centered_rect(60, 26, area);
    frame.render_widget(Clear, popup);
    let text = vec![
        Line::from(Span::styled(
            format!("Merge {task_id} ({branch}) into main?"),
            Style::default()
                .fg(theme::ACCENT_GREEN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Runs `git merge --no-ff` in the main repo and marks task done."),
        Line::from(""),
        Line::from(Span::styled(
            "Press [y / Enter] to merge, [n / Esc] to cancel.",
            theme::muted_style(),
        )),
    ];
    let block = Block::default()
        .title(" Gate Merge ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

pub fn render_reject_notes(frame: &mut Frame, area: Rect, task_id: &str, input: &str) {
    let popup = centered_rect(65, 28, area);
    frame.render_widget(Clear, popup);
    let text = vec![
        Line::from(Span::styled(
            format!("Reject task {task_id} - enter guidance notes:"),
            Style::default()
                .fg(theme::ACCENT_RED)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("> ", Style::default().fg(theme::ACCENT_CYAN)),
            Span::raw(input),
            Span::styled("_", Style::default().fg(theme::ACCENT_CYAN)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Press [Enter] to reject, [Esc] to cancel.",
            theme::muted_style(),
        )),
    ];
    let block = Block::default()
        .title(" Gate Reject ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

pub fn render_project_switcher(
    frame: &mut Frame,
    area: Rect,
    projects: &[(String, RegistryEntry)],
    selected: usize,
) {
    let popup = centered_rect(70, 55, area);
    frame.render_widget(Clear, popup);

    let items: Vec<ListItem> = if projects.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No registered repositories.",
            theme::muted_style(),
        )))]
    } else {
        projects
            .iter()
            .map(|(hash, entry)| {
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("[{}] ", entry.mode),
                        Style::default().fg(theme::ACCENT_CYAN),
                    ),
                    Span::styled(
                        format!("{} ", entry.name),
                        Style::default()
                            .fg(theme::TEXT_PRIMARY)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{} ({})", entry.path.display(), &hash[..8.min(hash.len())]),
                        theme::muted_style(),
                    ),
                ]))
            })
            .collect()
    };

    let block = Block::default()
        .title(" Project Switcher (Enter: switch | Esc: close) ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    let list = List::new(items)
        .block(block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !projects.is_empty() {
        state.select(Some(selected.min(projects.len() - 1)));
    }
    frame.render_stateful_widget(list, popup, &mut state);
}
