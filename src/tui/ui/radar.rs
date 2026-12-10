use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity, split_main_layout};
use crate::tui::theme;
use crate::tui::ui::graph_view;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let (list_area, insp_area) = split_main_layout(area, app.show_inspector);
    let rows = app.filtered_radar_rows();

    let items: Vec<ListItem> = if rows.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No CodeGraph modules indexed yet. Press `R` to re-index.",
            theme::muted_style(),
        )))]
    } else {
        rows.iter()
            .map(|r| {
                let lock_tag = if r.locked.is_some() { "[L] " } else { "    " };
                let col_tag = match r.collision {
                    Some(CollisionSeverity::Red) => "[!!] ",
                    Some(CollisionSeverity::Amber) => "[!]  ",
                    None => "     ",
                };
                let bar = anim::coupling_bar(r.coupling.fan_in + r.coupling.fan_out);
                let col_style = match r.collision {
                    Some(CollisionSeverity::Red) => Style::default()
                        .fg(theme::ACCENT_RED)
                        .add_modifier(Modifier::BOLD),
                    Some(CollisionSeverity::Amber) => Style::default()
                        .fg(theme::ACCENT_AMBER)
                        .add_modifier(Modifier::BOLD),
                    None => theme::dim_style(),
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        lock_tag,
                        Style::default()
                            .fg(theme::ACCENT_MAGENTA)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(col_tag, col_style),
                    Span::styled(format!("{bar} "), Style::default().fg(theme::ACCENT_MINT)),
                    Span::styled(
                        format!("{:<26} ", r.coupling.file_path),
                        Style::default().fg(theme::TEXT_PRIMARY),
                    ),
                    Span::styled(
                        format!("in:{} out:{} act:{}", r.coupling.fan_in, r.coupling.fan_out, r.active_touches),
                        theme::muted_style(),
                    ),
                ]))
            })
            .collect()
    };

    let sweep = anim::radar_sweep(app.tick_count);
    let list_block = Block::default()
        .title(format!(" {sweep} Radar Modules ({}) ", rows.len()))
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));
    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());

    let mut state = ListState::default();
    if !rows.is_empty() {
        state.select(Some(app.selected_radar.min(rows.len() - 1)));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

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
                    Style::default()
                        .fg(theme::ACCENT_CYAN)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  (fan_in={}, fan_out={})", r.coupling.fan_in, r.coupling.fan_out),
                    theme::muted_style(),
                ),
            ]));
            if let Some(lock) = &r.locked {
                lines.push(Line::from(vec![
                    Span::styled("Locked: ", Style::default().fg(theme::ACCENT_MAGENTA)),
                    Span::raw(format!("by {} ({})", lock.locked_by, lock.reason)),
                ]));
            } else {
                lines.push(Line::from(Span::styled(
                    "Lock: unlocked (`l` to toggle human lock)",
                    theme::dim_style(),
                )));
            }
            if !r.touching_tasks.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Touched by: ", Style::default().fg(theme::ACCENT_GREEN)),
                    Span::raw(r.touching_tasks.join(", ")),
                ]));
            }
            if !app.snapshot.collisions.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Collision Alerts:",
                    Style::default()
                        .fg(theme::ACCENT_RED)
                        .add_modifier(Modifier::BOLD),
                )));
                for c in &app.snapshot.collisions {
                    let sev = if c.severity == CollisionSeverity::Red {
                        "DIRECT"
                    } else {
                        "1-2 HOP"
                    };
                    lines.push(Line::from(Span::styled(
                        format!("  [{sev}] {} <-> {} on {}", c.task_a, c.task_b, c.file),
                        Style::default().fg(theme::ACCENT_AMBER),
                    )));
                }
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No module selected.",
                theme::muted_style(),
            )));
        }

        let insp_block = Block::default()
            .title(" Module Inspector ")
            .borders(Borders::ALL)
            .border_type(theme::BORDER_TYPE)
            .border_style(theme::border_style(app.inspector_focused));
        let para = Paragraph::new(lines)
            .block(insp_block)
            .wrap(Wrap { trim: false })
            .scroll((app.inspector_scroll, 0));
        frame.render_widget(para, right_split[1]);
    }
}
