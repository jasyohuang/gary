use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::tui::app::{AppState, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let (list_area, insp_area) = split_main_layout(area, app.show_inspector);
    let tasks = app.ordered_board_tasks();

    let items: Vec<ListItem> = if tasks.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No tasks planned yet. Mastermind creates waves via plan_tasks.",
            theme::muted_style(),
        )))]
    } else {
        tasks
            .iter()
            .map(|t| {
                let sec = section_tag(&t.status);
                let wave_num = app.snapshot.task_wave.get(&t.task_id).copied().unwrap_or(1);
                let is_parallel = app
                    .snapshot
                    .waves
                    .iter()
                    .find(|w| w.wave_number == wave_num)
                    .is_some_and(|w| w.mode == "parallel");
                let wave_badge = if is_parallel {
                    format!("W{wave_num}∥ ")
                } else {
                    format!("W{wave_num}→ ")
                };
                let owner = t
                    .assigned_session_id
                    .as_deref()
                    .map(|s| &s[..s.len().min(8)])
                    .unwrap_or("-");
                ListItem::new(Line::from(vec![
                    Span::styled(
                        wave_badge,
                        Style::default().fg(if is_parallel {
                            theme::ACCENT_MINT
                        } else {
                            theme::ACCENT_AMBER
                        }),
                    ),
                    Span::styled(format!("[{sec:<10}] "), theme::task_status_style(&t.status)),
                    Span::styled(
                        format!("{:<5} ", t.task_id),
                        Style::default()
                            .fg(theme::TEXT_PRIMARY)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("{} ", t.title), Style::default().fg(theme::TEXT_PRIMARY)),
                    Span::styled(format!("(p={} @{owner})", t.priority), theme::muted_style()),
                ]))
            })
            .collect()
    };

    let list_block = Block::default()
        .title(format!(
            " Board ({} tasks · {} waves) ",
            tasks.len(),
            app.snapshot.waves.len()
        ))
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));
    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !tasks.is_empty() {
        state.select(Some(app.selected_board.min(tasks.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        if let Some(t) = tasks.get(app.selected_board) {
            let wave_num = app.snapshot.task_wave.get(&t.task_id).copied().unwrap_or(1);
            let mode_str = app
                .snapshot
                .waves
                .iter()
                .find(|w| w.wave_number == wave_num)
                .map(|w| w.mode.as_str())
                .unwrap_or("serial");
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} ", t.task_id),
                    Style::default()
                        .fg(theme::ACCENT_CYAN)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    &t.title,
                    Style::default()
                        .fg(theme::TEXT_PRIMARY)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Status: ", theme::muted_style()),
                Span::styled(&t.status, theme::task_status_style(&t.status)),
                Span::styled(
                    format!("  Wave {wave_num} ({mode_str})  Priority: {}", t.priority),
                    theme::muted_style(),
                ),
            ]));
            if !t.depends_on.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Deps:   ", theme::muted_style()),
                    Span::raw(t.depends_on.join(", ")),
                ]));
            }
            if !t.modules.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Modules:", theme::muted_style()),
                    Span::raw(format!(" {}", t.modules.join(", "))),
                ]));
            }
            if let Some(sp) = app.snapshot.starter_prompts.get(&t.task_id) {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::styled(
                        "Starter Prompt ",
                        Style::default()
                            .fg(theme::ACCENT_MINT)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        if sp.can_start_now {
                            "(press `s` to copy · READY TO LAUNCH)"
                        } else {
                            "(press `s` to copy · waiting on deps)"
                        },
                        theme::muted_style(),
                    ),
                ]));
                for l in sp.prompt_text.lines().take(6) {
                    lines.push(Line::from(Span::styled(
                        format!("  {l}"),
                        Style::default().fg(theme::ACCENT_CYAN),
                    )));
                }
            }
            if !t.spec.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Spec:",
                    Style::default().fg(theme::ACCENT_BLUE),
                )));
                for l in t.spec.lines() {
                    lines.push(Line::from(l.to_string()));
                }
            }
            if !t.acceptance_criteria.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Acceptance Criteria:",
                    Style::default().fg(theme::ACCENT_GREEN),
                )));
                for l in t.acceptance_criteria.lines() {
                    lines.push(Line::from(l.to_string()));
                }
            }
            if let Some(attempts) = app.snapshot.attempts_by_task.get(&t.task_id)
                && !attempts.is_empty()
            {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Attempts & Rejected Approaches:",
                    Style::default()
                        .fg(theme::ACCENT_AMBER)
                        .add_modifier(Modifier::BOLD),
                )));
                for a in attempts.iter().rev() {
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("#{} [{}] ", a.attempt_id, a.outcome),
                            if matches!(a.outcome.as_str(), "failed" | "abandoned" | "rejected") {
                                Style::default()
                                    .fg(theme::ACCENT_RED)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(theme::ACCENT_CYAN)
                            },
                        ),
                        Span::raw(a.summary.clone()),
                    ]));
                    if let Some(rej) = &a.rejected_approach
                        && !rej.is_empty()
                    {
                        lines.push(Line::from(Span::styled(
                            "  Rejected Approach:",
                            Style::default().fg(theme::ACCENT_RED),
                        )));
                        for l in rej.lines().take(8) {
                            lines.push(Line::from(Span::styled(
                                format!("    {l}"),
                                Style::default().fg(theme::ACCENT_AMBER),
                            )));
                        }
                    }
                    if let Some(err) = &a.error_log
                        && !err.is_empty()
                    {
                        lines.push(Line::from(Span::styled(
                            "  Error Log:",
                            Style::default().fg(theme::ACCENT_RED),
                        )));
                        for l in err.lines().take(8) {
                            lines.push(Line::from(Span::styled(
                                format!("    {l}"),
                                Style::default().fg(theme::ACCENT_RED),
                            )));
                        }
                    }
                }
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No task selected.",
                theme::muted_style(),
            )));
        }

        let insp_block = Block::default()
            .title(" Task & Starter Prompt Inspector ")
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

fn section_tag(status: &str) -> &'static str {
    match status {
        "ready" => "Ready",
        "in_progress" => "InProgress",
        "blocked" => "Blocked",
        "orphaned" => "Orphaned",
        "review" => "Review",
        "done" => "Done",
        _ => "Other",
    }
}
