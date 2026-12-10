use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity, split_main_layout};
use crate::tui::theme;
use crate::tui::ui::graph_view;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let rows = app.filtered_radar_rows();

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
        let items: Vec<ListItem> = if rows.is_empty() {
            vec![ListItem::new(Line::from(Span::styled(
                "No CodeGraph modules indexed yet. Press `R` to re-index.",
                theme::muted_style_cfg(cfg),
            )))]
        } else {
            rows.iter()
                .map(|r| {
                    let lock_flag = if r.locked.is_some() { "L" } else { " " };
                    let (col_flag, col_style) = match r.collision {
                        Some(CollisionSeverity::Red) => (
                            "!!",
                            Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
                        ),
                        Some(CollisionSeverity::Amber) => (
                            "! ",
                            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
                        ),
                        None => ("  ", theme::muted_style_cfg(cfg)),
                    };
                    let bar = anim::coupling_bar_cfg(r.coupling.fan_in + r.coupling.fan_out, cfg.ascii);
                    let path_budget = inner_w.saturating_sub(26).max(10);
                    let path_short = theme::truncate_start(&r.coupling.file_path, path_budget, cfg.ascii);
                    let stats = format!(
                        "{:>2}in/{:<2}out",
                        r.coupling.fan_in, r.coupling.fan_out
                    );
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            lock_flag,
                            Style::default()
                                .fg(pal.magenta)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(format!("{col_flag} "), col_style),
                        Span::styled(format!("{bar} "), Style::default().fg(pal.mint)),
                        Span::styled(
                            format!("{path_short:<path_budget$} "),
                            Style::default().fg(pal.text_primary),
                        ),
                        Span::styled(stats, theme::muted_style_cfg(cfg)),
                    ]))
                })
                .collect()
        };

        let sweep = if cfg.reduced_motion || cfg.ascii {
            ""
        } else {
            anim::radar_sweep(app.tick_count)
        };
        let pos_lbl = if rows.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_radar + 1, rows.len())
        };
        let title = if sweep.is_empty() {
            format!("Radar Modules ({pos_lbl})")
        } else {
            format!("{sweep} Radar Modules ({pos_lbl})")
        };
        let list_block = theme::panel_block(&title, focused, cfg);
        let list = List::new(items)
            .block(list_block)
            .highlight_style(theme::selection_style(focused, cfg));

        let mut state = ListState::default();
        if !rows.is_empty() {
            state.select(Some(app.selected_radar.min(rows.len() - 1)));
        }
        frame.render_stateful_widget(list, list_area, &mut state);
    }

    if let Some(insp) = insp_area {
        let right_split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
            .split(insp);

        graph_view::render_radar_graph(frame, right_split[0], app);

        let mut lines = Vec::new();
        if let Some(r) = rows.get(app.selected_radar) {
            lines.push(Line::from(vec![
                Span::styled(
                    &r.coupling.file_path,
                    Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  ({} in, {} out)", r.coupling.fan_in, r.coupling.fan_out),
                    theme::muted_style_cfg(cfg),
                ),
            ]));
            if let Some(lock) = &r.locked {
                lines.push(Line::from(vec![
                    Span::styled("Locked: ", Style::default().fg(pal.magenta)),
                    Span::raw(format!("by {} ({})", lock.locked_by, lock.reason)),
                ]));
            } else {
                lines.push(Line::from(Span::styled(
                    "Lock: unlocked (press l to toggle human lock)",
                    theme::muted_style_cfg(cfg),
                )));
            }
            if !r.touching_tasks.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Active: ", Style::default().fg(pal.green)),
                    Span::raw(r.touching_tasks.join(", ")),
                ]));
            }
            if !app.snapshot.collisions.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Collision Alerts:",
                    Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
                )));
                for c in &app.snapshot.collisions {
                    let sev = if c.severity == CollisionSeverity::Red {
                        "DIRECT"
                    } else {
                        "1-2 HOP"
                    };
                    lines.push(Line::from(Span::styled(
                        format!("  {sev} {} <-> {} on {}", c.task_a, c.task_b, c.file),
                        Style::default().fg(pal.amber),
                    )));
                }
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No module selected.",
                theme::muted_style_cfg(cfg),
            )));
        }

        let total_lines = lines.len();
        let insp_block = theme::panel_block("Module Inspector", app.inspector_focused, cfg);
        let para = Paragraph::new(lines)
            .block(insp_block)
            .wrap(Wrap { trim: false })
            .scroll((app.inspector_scroll, 0));
        frame.render_widget(para, right_split[1]);

        if total_lines > right_split[1].height.saturating_sub(2) as usize {
            let mut sb_state = ScrollbarState::new(total_lines).position(app.inspector_scroll as usize);
            frame.render_stateful_widget(
                Scrollbar::default().orientation(ScrollbarOrientation::VerticalRight),
                right_split[1].inner(Margin {
                    vertical: 1,
                    horizontal: 0,
                }),
                &mut sb_state,
            );
        }
    }
}
