use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState};

use crate::tui::app::{AppState, CollisionSeverity, split_main_layout};
use crate::tui::theme;
use crate::tui::ui::graph_view;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let entries = app.radar_tree_entries();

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
        let items: Vec<ListItem> = if entries.is_empty() {
            vec![ListItem::new(Line::from(Span::styled(
                "No CodeGraph files indexed yet. Press `R` to re-index.",
                theme::muted_style_cfg(cfg),
            )))]
        } else {
            entries
                .iter()
                .map(|entry| {
                    let mut prefix = String::new();
                    for &cont in &entry.guides {
                        if cfg.ascii {
                            prefix.push_str(if cont { "| " } else { "  " });
                        } else {
                            prefix.push_str(if cont { "│ " } else { "  " });
                        }
                    }
                    if entry.depth > 0 {
                        if cfg.ascii {
                            prefix.push_str(if entry.is_last { "`- " } else { "|- " });
                        } else {
                            prefix.push_str(if entry.is_last { "└─ " } else { "├─ " });
                        }
                    }

                    let discl = if entry.is_dir {
                        if entry.collapsed {
                            if cfg.ascii { "> " } else { "▸ " }
                        } else if cfg.ascii {
                            "v "
                        } else {
                            "▾ "
                        }
                    } else {
                        ""
                    };

                    let mut badges = String::new();
                    if entry.has_lock {
                        badges.push_str(" L");
                    }
                    match entry.collision {
                        Some(CollisionSeverity::Red) => badges.push_str(" !!"),
                        Some(CollisionSeverity::Amber) => badges.push_str(" !"),
                        None => {}
                    }
                    if !entry.touching_tasks.is_empty() {
                        badges.push_str(&format!(" @{}", entry.touching_tasks.join(",")));
                    }
                    let stat = if entry.is_dir {
                        format!(" ({})", entry.file_count)
                    } else if let Some(row) = &entry.file_row {
                        format!(" {}/{}", row.coupling.fan_in, row.coupling.fan_out)
                    } else {
                        String::new()
                    };

                    let right_meta = format!("{stat}{badges}");
                    let prefix_w = theme::cell_width(&prefix) + theme::cell_width(discl);
                    let meta_w = theme::cell_width(&right_meta);
                    let name_budget = inner_w.saturating_sub(prefix_w + meta_w + 1).max(6);
                    let label = if entry.is_dir {
                        format!("{}/", entry.name)
                    } else {
                        entry.name.clone()
                    };
                    let label_short = theme::truncate_end(&label, name_budget, cfg.ascii);

                    let name_style = if entry.is_dir {
                        Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(pal.text_primary)
                    };

                    let mut spans = vec![
                        Span::styled(prefix, theme::muted_style_cfg(cfg)),
                        Span::styled(
                            discl,
                            Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(label_short, name_style),
                        Span::styled(stat, theme::muted_style_cfg(cfg)),
                    ];
                    if !badges.is_empty() {
                        let b_col = match entry.collision {
                            Some(CollisionSeverity::Red) => pal.red,
                            Some(CollisionSeverity::Amber) => pal.amber,
                            None if entry.has_lock => pal.magenta,
                            None => pal.green,
                        };
                        spans.push(Span::styled(
                            badges,
                            Style::default().fg(b_col).add_modifier(Modifier::BOLD),
                        ));
                    }
                    ListItem::new(Line::from(spans))
                })
                .collect()
        };

        let pos_lbl = if entries.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_radar + 1, entries.len())
        };
        let list_block = theme::panel_block(&format!("Code Tree ({pos_lbl})"), focused, cfg);
        let list = List::new(items)
            .block(list_block)
            .highlight_style(theme::selection_style(focused, cfg));

        let mut state = ListState::default();
        if !entries.is_empty() {
            state.select(Some(app.selected_radar.min(entries.len() - 1)));
        }
        frame.render_stateful_widget(list, list_area, &mut state);
    }

    if let Some(insp) = insp_area {
        graph_view::render_radar_flow(frame, insp, app);
    }
}
