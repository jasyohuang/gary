use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::tui::anim;
use crate::tui::app::{AppState, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let (list_area, insp_area) = split_main_layout(area, app.show_inspector);

    let sessions = app.filtered_sessions();
    let orphaned_count = app
        .snapshot
        .tasks
        .iter()
        .filter(|t| t.status == "orphaned")
        .count();

    let title = if orphaned_count > 0 {
        format!(" Sessions ({}) | ORPHANED TASKS: {} ", sessions.len(), orphaned_count)
    } else {
        format!(" Sessions ({}) ", sessions.len())
    };

    let items: Vec<ListItem> = if sessions.is_empty() {
        anim::empty_pulse_snail(app.tick_count)
            .into_iter()
            .map(|line| {
                ListItem::new(Line::from(Span::styled(
                    line,
                    Style::default().fg(theme::ACCENT_CYAN),
                )))
            })
            .collect()
    } else {
        sessions
            .iter()
            .map(|s| {
                let role_label = match s.role.as_str() {
                    "mastermind" => "MASTERMIND",
                    "worker" => "WORKER",
                    _ => "UNASSIGNED",
                };
                let model_str = s.model.as_deref().unwrap_or("-");
                let task_str = s.current_task_id.as_deref().unwrap_or("-");
                let status_up = s.status.to_ascii_uppercase();
                let spinner = anim::status_spinner(&s.status, app.tick_count);

                let mut spans = vec![
                    Span::styled(
                        format!("{spinner:<6} "),
                        theme::status_pill_style(&s.status),
                    ),
                    Span::styled(
                        format!("[{role_label}] "),
                        theme::role_badge_style(s.role.as_str()),
                    ),
                    Span::styled(
                        format!("{status_up:<12} "),
                        theme::status_pill_style(&s.status),
                    ),
                    Span::styled(
                        format!("{} · {} ", s.client_name, model_str),
                        Style::default().fg(theme::TEXT_PRIMARY),
                    ),
                    Span::styled(format!("task={task_str}"), theme::muted_style()),
                ];

                let owned_locks: Vec<&str> = app
                    .snapshot
                    .locks
                    .iter()
                    .filter(|l| {
                        l.owner_session_id.as_deref() == Some(s.session_id.as_str())
                            || (s.current_task_id.is_some()
                                && l.task_id == s.current_task_id)
                    })
                    .map(|l| l.module_path.as_str())
                    .collect();
                if !owned_locks.is_empty() {
                    spans.push(Span::styled(
                        format!("  locks:[{}]", owned_locks.join(",")),
                        Style::default().fg(theme::ACCENT_AMBER),
                    ));
                }

                ListItem::new(Line::from(spans))
            })
            .collect()
    };

    let list_block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));

    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !sessions.is_empty() {
        state.select(Some(app.selected_pulse.min(sessions.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        if let Some(s) = sessions.get(app.selected_pulse) {
            lines.push(Line::from(vec![
                Span::styled("Session: ", theme::muted_style()),
                Span::styled(&s.session_id, Style::default().fg(theme::TEXT_PRIMARY)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Client:  ", theme::muted_style()),
                Span::raw(format!("{} v{}", s.client_name, s.client_version)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Model:   ", theme::muted_style()),
                Span::raw(s.model.as_deref().unwrap_or("(unregistered)")),
            ]));
            lines.push(Line::from(vec![
                Span::styled("PID/PPID:", theme::muted_style()),
                Span::raw(format!(" {} / {}", s.pid, s.ppid)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Role:    ", theme::muted_style()),
                Span::styled(s.role.as_str(), theme::role_badge_style(s.role.as_str())),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Status:  ", theme::muted_style()),
                Span::styled(&s.status, theme::status_pill_style(&s.status)),
            ]));
            if let Some(tid) = &s.current_task_id {
                lines.push(Line::from(vec![
                    Span::styled("Task:    ", theme::muted_style()),
                    Span::styled(tid, Style::default().fg(theme::ACCENT_CYAN)),
                ]));
            }
        } else {
            lines.push(Line::from(Span::styled("No session selected.", theme::muted_style())));
        }

        let orphans: Vec<_> = app
            .snapshot
            .tasks
            .iter()
            .filter(|t| t.status == "orphaned")
            .collect();
        if !orphans.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "Orphan Alerts (ready for pickup):",
                Style::default().fg(theme::ACCENT_RED).add_modifier(Modifier::BOLD),
            )));
            for t in orphans {
                lines.push(Line::from(format!("  ! {} - {}", t.task_id, t.title)));
            }
        }

        let insp_block = Block::default()
            .title(" Session Inspector ")
            .borders(Borders::ALL)
            .border_type(theme::BORDER_TYPE)
            .border_style(theme::border_style(app.inspector_focused));
        let para = Paragraph::new(lines)
            .block(insp_block)
            .wrap(Wrap { trim: false })
            .scroll((app.inspector_scroll, 0));
        frame.render_widget(para, insp);
    }
}
