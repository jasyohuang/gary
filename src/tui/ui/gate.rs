use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::tui::app::{AppState, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let tasks = app.filtered_gate_tasks();

    let (list_area, insp_area) = if area.width >= 80 {
        split_main_layout(area, app.show_inspector)
    } else if app.inspector_focused && app.show_inspector {
        (Rect::default(), Some(area))
    } else {
        (area, None)
    };

    if list_area.width > 0 && list_area.height > 0 {
        let focused = !app.inspector_focused;
        let inner_w = list_area.width.saturating_sub(4) as usize;
        let items: Vec<ListItem> = if tasks.is_empty() {
            vec![ListItem::new(Line::from(Span::styled(
                "Nothing to review. Finished tasks appear here before they are merged.",
                theme::muted_style_cfg(cfg),
            )))]
        } else {
            tasks
                .iter()
                .map(|t| {
                    let branch = t.branch_name.as_deref().unwrap_or("-");
                    let title_budget = inner_w.saturating_sub(branch.len() + 10).max(8);
                    let title_trunc = theme::truncate_end(&t.title, title_budget, cfg.ascii);
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            format!("{:<6} ", t.task_id),
                            Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(format!("{title_trunc} "), Style::default().fg(pal.text_primary)),
                        Span::styled(branch, theme::muted_style_cfg(cfg)),
                    ]))
                })
                .collect()
        };

        let pos_lbl = if tasks.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_gate + 1, tasks.len())
        };
        let list_block = theme::panel_block(&format!("Waiting for you ({pos_lbl})"), focused, cfg);
        let list = List::new(items)
            .block(list_block)
            .highlight_style(theme::selection_style(focused, cfg));

        let mut state = ListState::default();
        if !tasks.is_empty() {
            state.select(Some(app.selected_gate.min(tasks.len() - 1)));
        }
        frame.render_stateful_widget(list, list_area, &mut state);
    }

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        if let Some(t) = tasks.get(app.selected_gate) {
            lines.push(Line::from(vec![
                Span::styled("Review: ", theme::muted_style_cfg(cfg)),
                Span::styled(
                    format!("{} -- {}", t.task_id, t.title),
                    Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Actions: ", theme::muted_style_cfg(cfg)),
                Span::styled("M", Style::default().fg(pal.green).add_modifier(Modifier::BOLD)),
                Span::styled(" merge   ", theme::muted_style_cfg(cfg)),
                Span::styled("X", Style::default().fg(pal.red).add_modifier(Modifier::BOLD)),
                Span::styled(" send back   ", theme::muted_style_cfg(cfg)),
                Span::styled("[/]", Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD)),
                Span::styled(" next change", theme::muted_style_cfg(cfg)),
            ]));
            if let Some(note) = app.snapshot.review_notes.get(&t.task_id) {
                lines.push(Line::from(vec![
                    Span::styled("Note: ", theme::muted_style_cfg(cfg)),
                    Span::styled(note, Style::default().fg(pal.amber)),
                ]));
            }
            if !t.acceptance_criteria.trim().is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Done when: ", theme::muted_style_cfg(cfg)),
                    Span::raw(t.acceptance_criteria.trim().replace('\n', "; ")),
                ]));
            }
            let submitted = app
                .snapshot
                .attempts_by_task
                .get(&t.task_id)
                .and_then(|a| a.iter().rev().find(|a| a.outcome == "submitted"));
            if let Some(attempt) = submitted {
                lines.push(Line::from(vec![
                    Span::styled("Agent's notes: ", theme::muted_style_cfg(cfg)),
                    Span::raw(attempt.summary.trim().replace('\n', " ")),
                ]));
            }
            for f in app.snapshot.task_security.get(&t.task_id).into_iter().flatten() {
                if f.ignored_reason.is_none() {
                    let color = if f.is_blocking() { pal.red } else { pal.amber };
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("{}: ", f.severity.label()),
                            Style::default().fg(color).add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!("{} in {}", f.title, f.place())),
                    ]));
                }
            }
            lines.push(Line::from(""));
            if let Some(cached) = app.diff_cache.get(&t.task_id) {
                if cached.lines.is_empty() {
                    lines.push(Line::from(Span::styled(
                        "(This task has no code changes)",
                        theme::muted_style_cfg(cfg),
                    )));
                } else {
                    lines.extend(cached.lines.iter().cloned());
                }
            } else {
                lines.push(Line::from(Span::styled(
                    "Loading changes...",
                    theme::muted_style_cfg(cfg),
                )));
            }
        } else {
            lines.push(Line::from(Span::styled(
                "Nothing to review right now.",
                theme::muted_style_cfg(cfg),
            )));
        }

        let total_lines = lines.len();
        let insp_block = theme::panel_block("Changes", app.inspector_focused, cfg);
        let para = Paragraph::new(lines)
            .block(insp_block)
            .wrap(Wrap { trim: false })
            .scroll((app.inspector_scroll, 0));
        frame.render_widget(para, insp);

        if total_lines > insp.height.saturating_sub(2) as usize {
            let mut sb_state = ScrollbarState::new(total_lines).position(app.inspector_scroll as usize);
            frame.render_stateful_widget(
                Scrollbar::default().orientation(ScrollbarOrientation::VerticalRight),
                insp.inner(Margin {
                    vertical: 1,
                    horizontal: 0,
                }),
                &mut sb_state,
            );
        }
    }
}
