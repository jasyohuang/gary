use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let (list_area, insp_area) = split_main_layout(area, app.show_inspector);
    let rows = app.filtered_radar_rows();

    let items: Vec<ListItem> = if rows.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No CodeGraph modules indexed. Press R to re-index.",
            theme::muted_style(),
        )))]
    } else {
        rows.iter()
            .map(|r| {
                let lock_span = if r.locked.is_some() {
                    Span::styled(
                        "[L] ",
                        Style::default()
                            .fg(theme::ACCENT_AMBER)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    Span::styled("    ", theme::dim_style())
                };

                let col_span = match r.collision {
                    Some(CollisionSeverity::Red) => {
                        let m = if app.tick_count.is_multiple_of(2) {
                            Modifier::BOLD | Modifier::REVERSED
                        } else {
                            Modifier::BOLD
                        };
                        Span::styled("[!] ", Style::default().fg(theme::ACCENT_RED).add_modifier(m))
                    }
                    Some(CollisionSeverity::Amber) => {
                        let m = if app.tick_count.is_multiple_of(2) {
                            Modifier::BOLD | Modifier::REVERSED
                        } else {
                            Modifier::BOLD
                        };
                        Span::styled("[~] ", Style::default().fg(theme::ACCENT_AMBER).add_modifier(m))
                    }
                    None => Span::raw(""),
                };

                let heat = anim::coupling_bar(r.coupling.fan_in + r.coupling.fan_out);
                ListItem::new(Line::from(vec![
                    lock_span,
                    col_span,
                    Span::styled(
                        format!("{heat} "),
                        Style::default().fg(theme::ACCENT_BLUE),
                    ),
                    Span::styled(
                        format!("{} ", r.coupling.file_path),
                        Style::default().fg(theme::TEXT_PRIMARY),
                    ),
                    Span::styled(
                        format!(
                            "[in:{} out:{} sym:{} act:{}]",
                            r.coupling.fan_in,
                            r.coupling.fan_out,
                            r.coupling.node_count,
                            r.active_touches
                        ),
                        theme::muted_style(),
                    ),
                ]))
            })
            .collect()
    };

    let sweep = anim::radar_sweep(app.tick_count);
    let list_block = Block::default()
        .title(format!(
            " {sweep} CodeGraph Radar ({} modules, {} collisions) ",
            rows.len(),
            app.snapshot.collisions.len()
        ))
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
        let mut lines = Vec::new();
        if let Some(r) = rows.get(app.selected_radar) {
            lines.push(Line::from(vec![
                Span::styled("Module:   ", theme::muted_style()),
                Span::styled(
                    &r.coupling.file_path,
                    Style::default().fg(theme::ACCENT_CYAN).add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Language: ", theme::muted_style()),
                Span::raw(&r.coupling.language),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Coupling: ", theme::muted_style()),
                Span::raw(format!(
                    "fan_in={}, fan_out={}, symbols={}",
                    r.coupling.fan_in, r.coupling.fan_out, r.coupling.node_count
                )),
            ]));

            if let Some(lock) = &r.locked {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!(
                        "[L] Locked by {} ({})",
                        lock.locked_by,
                        lock.task_id.as_deref().unwrap_or("global")
                    ),
                    Style::default().fg(theme::ACCENT_AMBER).add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(format!("  Reason: {}", lock.reason)));
            }

            if !r.touching_tasks.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Active Workers Touching:",
                    Style::default().fg(theme::ACCENT_GREEN),
                )));
                for tid in &r.touching_tasks {
                    lines.push(Line::from(format!("  - {tid}")));
                }
            }

            let related_cols: Vec<_> = app
                .snapshot
                .collisions
                .iter()
                .filter(|c| c.file == r.coupling.file_path)
                .collect();
            if !related_cols.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Collision Alerts:",
                    Style::default().fg(theme::ACCENT_RED).add_modifier(Modifier::BOLD),
                )));
                for c in related_cols {
                    let sev = match c.severity {
                        CollisionSeverity::Red => "RED (direct/1-hop)",
                        CollisionSeverity::Amber => "AMBER (2-hop)",
                    };
                    lines.push(Line::from(format!(
                        "  ! [{sev}] {} <-> {}",
                        c.task_a, c.task_b
                    )));
                }
            }
        } else {
            lines.push(Line::from(Span::styled("No module selected.", theme::muted_style())));
        }

        let insp_block = Block::default()
            .title(" Module Inspector (l: lock/unlock) ")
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
