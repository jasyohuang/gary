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
    let review_tasks = app.filtered_gate_tasks();

    let items: Vec<ListItem> = if review_tasks.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No tasks currently in 'review'.",
            theme::muted_style(),
        )))]
    } else {
        review_tasks
            .iter()
            .map(|t| {
                let test_hint = app
                    .snapshot
                    .attempts_by_task
                    .get(&t.task_id)
                    .and_then(|list| list.last())
                    .map(|a| a.summary.as_str())
                    .unwrap_or("no checkpoint summary");
                let chev = anim::gate_chevron(app.tick_count);
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("{chev} "),
                        Style::default().fg(theme::ACCENT_CYAN).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{} ", t.task_id),
                        Style::default().fg(theme::ACCENT_BLUE).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("{} ", t.title), Style::default().fg(theme::TEXT_PRIMARY)),
                    Span::styled(format!("- {test_hint}"), theme::muted_style()),
                ]))
            })
            .collect()
    };

    let list_block = Block::default()
        .title(format!(" Review Gate ({}) [M: merge | X: reject] ", review_tasks.len()))
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));
    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !review_tasks.is_empty() {
        state.select(Some(app.selected_gate.min(review_tasks.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        if let Some(t) = review_tasks.get(app.selected_gate) {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} ", t.task_id),
                    Style::default().fg(theme::ACCENT_CYAN).add_modifier(Modifier::BOLD),
                ),
                Span::raw(&t.title),
            ]));
            if let Some(note) = app.snapshot.review_notes.get(&t.task_id) {
                lines.push(Line::from(vec![
                    Span::styled("Mastermind Note: ", Style::default().fg(theme::ACCENT_MAGENTA)),
                    Span::raw(note),
                ]));
            }
            if let Some(attempts) = app.snapshot.attempts_by_task.get(&t.task_id)
                && let Some(last) = attempts.iter().rev().find(|a| a.outcome == "submitted")
            {
                lines.push(Line::from(vec![
                    Span::styled("Submitted Notes: ", Style::default().fg(theme::ACCENT_GREEN)),
                    Span::raw(&last.summary),
                ]));
                if let Some(stat) = &last.diff_summary {
                    lines.push(Line::from(Span::styled(stat, theme::muted_style())));
                }
            }
            lines.push(Line::from(""));

            if let Some(cached) = app.diff_cache.get(&t.task_id) {
                lines.extend(cached.lines.iter().cloned());
            } else {
                lines.push(Line::from(Span::styled(
                    "Loading diff...",
                    theme::muted_style(),
                )));
            }
        } else {
            lines.push(Line::from(Span::styled("No review task selected.", theme::muted_style())));
        }

        let insp_block = Block::default()
            .title(" Diff Preview (PgUp/PgDn) ")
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
