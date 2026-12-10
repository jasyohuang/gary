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
    let tasks = app.filtered_gate_tasks();
    let chev = anim::gate_chevron(app.tick_count);

    let items: Vec<ListItem> = if tasks.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No tasks awaiting review. Workers submit via submit_or_review(submit).",
            theme::muted_style(),
        )))]
    } else {
        tasks
            .iter()
            .map(|t| {
                let branch = t.branch_name.as_deref().unwrap_or("-");
                ListItem::new(Line::from(vec![
                    Span::styled(format!("{chev} "), Style::default().fg(theme::ACCENT_MINT)),
                    Span::styled(
                        format!("{:<6} ", t.task_id),
                        Style::default()
                            .fg(theme::ACCENT_BLUE)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("{} ", t.title), Style::default().fg(theme::TEXT_PRIMARY)),
                    Span::styled(format!("({branch})"), theme::muted_style()),
                ]))
            })
            .collect()
    };

    let list_block = Block::default()
        .title(format!(" Gate Review Queue ({}) ", tasks.len()))
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));
    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !tasks.is_empty() {
        state.select(Some(app.selected_gate.min(tasks.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        if let Some(t) = tasks.get(app.selected_gate) {
            lines.push(Line::from(vec![
                Span::styled("Review: ", theme::muted_style()),
                Span::styled(
                    format!("{} — {}", t.task_id, t.title),
                    Style::default()
                        .fg(theme::ACCENT_CYAN)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Actions: ", theme::muted_style()),
                Span::styled("M", Style::default().fg(theme::ACCENT_GREEN).add_modifier(Modifier::BOLD)),
                Span::styled(" merge to main   ", theme::muted_style()),
                Span::styled("X", Style::default().fg(theme::ACCENT_RED).add_modifier(Modifier::BOLD)),
                Span::styled(" reject with notes", theme::muted_style()),
            ]));
            if let Some(note) = app.snapshot.review_notes.get(&t.task_id) {
                lines.push(Line::from(vec![
                    Span::styled("Last Note: ", theme::muted_style()),
                    Span::styled(note, Style::default().fg(theme::ACCENT_AMBER)),
                ]));
            }
            lines.push(Line::from(""));
            if let Some(cached) = app.diff_cache.get(&t.task_id) {
                if cached.lines.is_empty() {
                    lines.push(Line::from(Span::styled(
                        "(No diff changes between main and branch yet)",
                        theme::muted_style(),
                    )));
                } else {
                    lines.extend(cached.lines.iter().cloned());
                }
            } else {
                lines.push(Line::from(Span::styled(
                    "Loading syntax-highlighted diff...",
                    theme::muted_style(),
                )));
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No review task selected.",
                theme::muted_style(),
            )));
        }

        let insp_block = Block::default()
            .title(" Diff & Approval Gate ")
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
