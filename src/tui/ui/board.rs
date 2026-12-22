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
    let g = cfg.glyphs();
    let tasks = app.ordered_board_tasks();

    // Responsive rule: >= 80 cols -> side-by-side list + inspector; < 80 cols -> single-pane drill-down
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
                "No tasks planned yet. Mastermind creates waves via plan_tasks.",
                theme::muted_style_cfg(cfg),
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
                        format!("W{wave_num}{} ", g.par)
                    } else {
                        format!("W{wave_num}{} ", g.ser)
                    };
                    let title_budget = inner_w.saturating_sub(24).max(8);
                    let title_trunc = theme::truncate_end(&t.title, title_budget, cfg.ascii);
                    let wave_fg = if is_parallel { pal.mint } else { pal.amber };
                    ListItem::new(Line::from(vec![
                        Span::styled(wave_badge, Style::default().fg(wave_fg)),
                        Span::styled(
                            format!("{sec:<8} "),
                            theme::task_status_style_cfg(&t.status, cfg),
                        ),
                        Span::styled(
                            format!("{:<5} ", t.task_id),
                            Style::default()
                                .fg(pal.text_primary)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(title_trunc, Style::default().fg(pal.text_primary)),
                    ]))
                })
                .collect()
        };

        let pos_lbl = if tasks.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_board + 1, tasks.len())
        };
        let list_block = theme::panel_block(
            &format!("Board ({pos_lbl} {} {}w)", g.sep.trim(), app.snapshot.waves.len()),
            focused,
            cfg,
        );
        let list = List::new(items)
            .block(list_block)
            .highlight_style(theme::selection_style(focused, cfg));

        let mut state = ListState::default();
        if !tasks.is_empty() {
            state.select(Some(app.selected_board.min(tasks.len() - 1)));
        }
        frame.render_stateful_widget(list, list_area, &mut state);
    }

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
                    Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    &t.title,
                    Style::default()
                        .fg(pal.text_primary)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            let tier_lbl = gary_tier_badge(t.complexity.as_deref(), t.recommended_model.as_deref());
            lines.push(Line::from(vec![
                Span::styled("Status: ", theme::muted_style_cfg(cfg)),
                Span::styled(&t.status, theme::task_status_style_cfg(&t.status, cfg)),
                Span::styled(
                    format!("  Wave {wave_num} ({mode_str})  P{}{tier_lbl}", t.priority),
                    theme::muted_style_cfg(cfg),
                ),
            ]));
            if let Some(owner) = &t.assigned_session_id {
                lines.push(Line::from(vec![
                    Span::styled("Owner:  ", theme::muted_style_cfg(cfg)),
                    Span::raw(theme::truncate_end(owner, 20, cfg.ascii)),
                ]));
            }
            if !t.depends_on.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Deps:   ", theme::muted_style_cfg(cfg)),
                    Span::raw(t.depends_on.join(", ")),
                ]));
            }
            if !t.modules.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Modules:", theme::muted_style_cfg(cfg)),
                    Span::raw(format!(" {}", t.modules.join(", "))),
                ]));
            }
            if let Some(sp) = app.snapshot.starter_prompts.get(&t.task_id) {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::styled(
                        "Starter Prompt ",
                        Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        if sp.can_start_now {
                            "(s: copy · READY TO LAUNCH)"
                        } else {
                            "(s: copy · waiting on deps)"
                        },
                        theme::muted_style_cfg(cfg),
                    ),
                ]));
                for l in sp.prompt_text.lines().take(6) {
                    lines.push(Line::from(Span::styled(
                        format!("  {l}"),
                        Style::default().fg(pal.cyan),
                    )));
                }
            }
            if !t.spec.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled("Spec:", Style::default().fg(pal.blue))));
                for l in t.spec.lines() {
                    lines.push(Line::from(l.to_string()));
                }
            }
            if !t.acceptance_criteria.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Acceptance Criteria:",
                    Style::default().fg(pal.green),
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
                    Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
                )));
                for a in attempts.iter().rev() {
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("#{} {} ", a.attempt_id, a.outcome.to_uppercase()),
                            if matches!(a.outcome.as_str(), "failed" | "abandoned" | "rejected") {
                                Style::default().fg(pal.red).add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(pal.cyan)
                            },
                        ),
                        Span::raw(a.summary.clone()),
                    ]));
                    if let Some(rej) = &a.rejected_approach
                        && !rej.is_empty()
                    {
                        lines.push(Line::from(Span::styled(
                            "  Rejected:",
                            Style::default().fg(pal.red),
                        )));
                        for l in rej.lines().take(8) {
                            lines.push(Line::from(Span::styled(
                                format!("    {l}"),
                                Style::default().fg(pal.amber),
                            )));
                        }
                    }
                    if let Some(err) = &a.error_log
                        && !err.is_empty()
                    {
                        lines.push(Line::from(Span::styled(
                            "  Error:",
                            Style::default().fg(pal.red),
                        )));
                        for l in err.lines().take(8) {
                            lines.push(Line::from(Span::styled(
                                format!("    {l}"),
                                Style::default().fg(pal.red),
                            )));
                        }
                    }
                }
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No task selected.",
                theme::muted_style_cfg(cfg),
            )));
        }

        let total_lines = lines.len();
        let insp_block = theme::panel_block("Task Inspector", app.inspector_focused, cfg);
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

fn gary_tier_badge(complexity: Option<&str>, model: Option<&str>) -> String {
    match crate::core::brief::model_tier_hint(complexity, model) {
        Some(h) => format!("  [{h}]"),
        None => String::new(),
    }
}

fn section_tag(status: &str) -> &'static str {
    match status {
        "ready" => "READY",
        "in_progress" => "ACTIVE",
        "blocked" => "BLOCKED",
        "orphaned" => "ORPHAN",
        "review" => "REVIEW",
        "done" => "DONE",
        _ => "OTHER",
    }
}
