use std::collections::BTreeSet;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Circle, Line as CanvasLine};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::core::sessions::Role;
use crate::tui::app::{AppState, CollisionSeverity};
use crate::tui::theme;

fn short_name(path: &str, max_len: usize) -> String {
    let trimmed = path.rsplit('/').take(2).collect::<Vec<_>>();
    let joined = if trimmed.len() == 2 {
        format!("{}/{}", trimmed[1], trimmed[0])
    } else {
        path.to_string()
    };
    let count = joined.chars().count();
    if count <= max_len {
        joined
    } else {
        let tail: String = joined
            .chars()
            .skip(count.saturating_sub(max_len.saturating_sub(1)))
            .collect();
        format!("…{tail}")
    }
}

/// Graphical Air-Traffic Control topology for `[1] Pulse`:
/// Mastermind Tower -> Worker Pods -> Gate Runway with animated telemetry pulses.
pub fn render_atc_airspace(frame: &mut Frame, area: Rect, app: &AppState) {
    let block = Block::default()
        .title(" ATC Airspace Map (Nodes & Live Links) ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));

    if area.width < 24 || area.height < 8 {
        let fallback = Paragraph::new("Terminal too small for ATC graph").block(block);
        frame.render_widget(fallback, area);
        return;
    }

    let mastermind = app
        .snapshot
        .sessions
        .iter()
        .find(|s| s.role == Role::Mastermind && s.status != "disconnected")
        .or_else(|| {
            app.snapshot
                .sessions
                .iter()
                .find(|s| s.role == Role::Mastermind)
        })
        .cloned();

    let mut workers: Vec<_> = app
        .snapshot
        .sessions
        .iter()
        .filter(|s| s.role != Role::Mastermind)
        .cloned()
        .collect();
    workers.sort_by_key(|s| {
        let active_rank = if s.status == "disconnected" { 1 } else { 0 };
        (active_rank, s.session_id.clone())
    });
    workers.truncate(4);

    let review_count = app
        .snapshot
        .tasks
        .iter()
        .filter(|t| t.status == "review")
        .count();
    let done_count = app
        .snapshot
        .tasks
        .iter()
        .filter(|t| t.status == "done")
        .count();
    let collision_count = app.snapshot.collisions.len();
    let tick = app.tick_count;
    let colliding_tasks: BTreeSet<String> = app
        .snapshot
        .collisions
        .iter()
        .flat_map(|c| [c.task_a.clone(), c.task_b.clone()])
        .collect();

    let canvas = Canvas::default()
        .block(block)
        .marker(Marker::Braille)
        .x_bounds([0.0, 100.0])
        .y_bounds([0.0, 100.0])
        .paint(move |ctx| {
            let tower_x = 15.0;
            let tower_y = 52.0;
            let runway_x = 85.0;
            let runway_y = 52.0;

            // Compute worker coordinates in the middle airspace column.
            let worker_ys: Vec<f64> = match workers.len() {
                0 => vec![52.0],
                1 => vec![52.0],
                2 => vec![70.0, 34.0],
                3 => vec![78.0, 52.0, 26.0],
                _ => vec![82.0, 62.0, 42.0, 22.0],
            };

            // Draw Tower -> Worker -> Runway flight corridors first so nodes sit cleanly on top.
            if workers.is_empty() {
                ctx.draw(&CanvasLine {
                    x1: tower_x + 5.0,
                    y1: tower_y,
                    x2: runway_x - 5.0,
                    y2: runway_y,
                    color: theme::TEXT_MUTED,
                });
                ctx.print(
                    50.0,
                    58.0,
                    Line::from(Span::styled(
                        "No workers docked yet — paste a Starter Prompt!",
                        theme::muted_style(),
                    )),
                );
            } else {
                for (idx, w) in workers.iter().enumerate() {
                    let wy = worker_ys[idx];
                    let wx = 50.0;
                    let is_live = w.status != "disconnected";
                    let is_busy = matches!(w.status.as_str(), "coding" | "testing");
                    let has_collision = w
                        .current_task_id
                        .as_ref()
                        .is_some_and(|tid| colliding_tasks.contains(tid));

                    let link_color = if has_collision {
                        theme::ACCENT_RED
                    } else if is_busy {
                        theme::ACCENT_MINT
                    } else if is_live {
                        theme::ACCENT_BLUE
                    } else {
                        theme::TEXT_MUTED
                    };

                    // Tower -> Worker link
                    ctx.draw(&CanvasLine {
                        x1: tower_x + 4.5,
                        y1: tower_y,
                        x2: wx - 4.5,
                        y2: wy,
                        color: link_color,
                    });

                    // Worker -> Runway link (highlighted when task active or in review)
                    let runway_link_color = if has_collision {
                        theme::ACCENT_AMBER
                    } else if w.status == "testing" || review_count > 0 {
                        theme::ACCENT_GREEN
                    } else if is_live {
                        theme::BORDER_MUTED
                    } else {
                        theme::TEXT_MUTED
                    };
                    ctx.draw(&CanvasLine {
                        x1: wx + 4.5,
                        y1: wy,
                        x2: runway_x - 4.5,
                        y2: runway_y,
                        color: runway_link_color,
                    });

                    // Animated telemetry pulse packet along active links
                    if is_live {
                        let phase = ((tick as f64 * 0.08 + idx as f64 * 0.27) % 1.0).clamp(0.0, 1.0);
                        let px = (tower_x + 4.5) + ((wx - 4.5) - (tower_x + 4.5)) * phase;
                        let py = tower_y + (wy - tower_y) * phase;
                        ctx.draw(&Circle {
                            x: px,
                            y: py,
                            radius: 1.4,
                            color: if has_collision {
                                theme::ACCENT_RED
                            } else {
                                theme::ACCENT_CYAN
                            },
                        });
                        if is_busy {
                            let rx = (wx + 4.5) + ((runway_x - 4.5) - (wx + 4.5)) * phase;
                            let ry = wy + (runway_y - wy) * phase;
                            ctx.draw(&Circle {
                                x: rx,
                                y: ry,
                                radius: 1.4,
                                color: theme::ACCENT_GREEN,
                            });
                        }
                    }

                    // Worker Node
                    let node_color = if has_collision {
                        theme::ACCENT_RED
                    } else {
                        match w.status.as_str() {
                            "coding" => theme::ACCENT_GREEN,
                            "testing" => theme::ACCENT_CYAN,
                            "connected" | "idle" => theme::ACCENT_BLUE,
                            _ => theme::TEXT_MUTED,
                        }
                    };
                    ctx.draw(&Circle {
                        x: wx,
                        y: wy,
                        radius: 4.2,
                        color: node_color,
                    });
                    if is_busy && (tick + idx as u64).is_multiple_of(8) {
                        ctx.draw(&Circle {
                            x: wx,
                            y: wy,
                            radius: 6.2,
                            color: theme::ACCENT_MINT,
                        });
                    }

                    let task_lbl = w
                        .current_task_id
                        .as_deref()
                        .unwrap_or("unclaimed");
                    let warn = if has_collision { " [!]" } else { "" };
                    let label = format!("{} [{}]{}", task_lbl, w.status.to_uppercase(), warn);
                    ctx.print(
                        wx - 10.0,
                        (wy - 9.0).max(2.0),
                        Line::from(Span::styled(
                            label,
                            Style::default()
                                .fg(node_color)
                                .add_modifier(Modifier::BOLD),
                        )),
                    );
                }
            }

            // Draw Tower (Mastermind) Node
            let (tower_color, tower_sub) = match &mastermind {
                Some(m) if m.status != "disconnected" => {
                    (theme::ACCENT_CYAN, format!("TOWER · {}", short_name(&m.client_name, 12)))
                }
                Some(m) => (
                    theme::ACCENT_AMBER,
                    format!("TOWER (off) · {}", short_name(&m.client_name, 10)),
                ),
                None => (theme::TEXT_MUTED, "TOWER (standby)".to_string()),
            };
            ctx.draw(&Circle {
                x: tower_x,
                y: tower_y,
                radius: 5.5,
                color: tower_color,
            });
            if mastermind.as_ref().is_some_and(|m| m.status != "disconnected")
                && tick % 10 < 5
            {
                ctx.draw(&Circle {
                    x: tower_x,
                    y: tower_y,
                    radius: 8.0,
                    color: theme::ACCENT_MINT,
                });
            }
            ctx.print(
                2.0,
                tower_y - 12.0,
                Line::from(Span::styled(
                    tower_sub,
                    Style::default()
                        .fg(tower_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );

            // Draw Runway (Gate) Node
            let runway_color = if collision_count > 0 {
                theme::ACCENT_AMBER
            } else if review_count > 0 {
                theme::ACCENT_GREEN
            } else {
                theme::ACCENT_BLUE
            };
            ctx.draw(&Circle {
                x: runway_x,
                y: runway_y,
                radius: 5.5,
                color: runway_color,
            });
            ctx.print(
                runway_x - 12.0,
                runway_y - 12.0,
                Line::from(Span::styled(
                    format!("GATE: {review_count} rev · {done_count} done"),
                    Style::default()
                        .fg(runway_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );
        });

    frame.render_widget(canvas, area);
}

/// Graphical 1-hop CodeGraph Hub & Spoke visualization for `[3] Radar`.
pub fn render_radar_graph(frame: &mut Frame, area: Rect, app: &AppState) {
    let block = Block::default()
        .title(" CodeGraph Node Map (Callers -> Module -> Callees) ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));

    if area.width < 24 || area.height < 8 {
        let fallback = Paragraph::new("Terminal too small for CodeGraph canvas").block(block);
        frame.render_widget(fallback, area);
        return;
    }

    let rows = app.filtered_radar_rows();
    let Some(selected_row) = rows.get(app.selected_radar) else {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No modules indexed yet. Press `R` to index repository.",
            theme::muted_style(),
        )))
        .block(block);
        frame.render_widget(empty, area);
        return;
    };

    let center_file = selected_row.coupling.file_path.clone();
    let is_locked = selected_row.locked.is_some();
    let center_collision = selected_row.collision;
    let tick = app.tick_count;

    let mut incoming: Vec<String> = Vec::new();
    let mut outgoing: Vec<String> = Vec::new();
    if let Some(slice) = &app.snapshot.selected_module_graph {
        let mut seen_in = BTreeSet::new();
        for edge in slice.callers.iter().chain(slice.imported_by.iter()) {
            if edge.file != center_file && seen_in.insert(edge.file.clone()) {
                incoming.push(edge.file.clone());
                if incoming.len() >= 4 {
                    break;
                }
            }
        }
        let mut seen_out = BTreeSet::new();
        for edge in slice.callees.iter().chain(slice.imports.iter()) {
            if edge.file != center_file && seen_out.insert(edge.file.clone()) {
                outgoing.push(edge.file.clone());
                if outgoing.len() >= 4 {
                    break;
                }
            }
        }
    }

    let collision_map = app.snapshot.collision_by_file.clone();

    let canvas = Canvas::default()
        .block(block)
        .marker(Marker::Braille)
        .x_bounds([0.0, 100.0])
        .y_bounds([0.0, 100.0])
        .paint(move |ctx| {
            let cx = 50.0;
            let cy = 50.0;

            let center_color = match center_collision {
                Some(CollisionSeverity::Red) => theme::ACCENT_RED,
                Some(CollisionSeverity::Amber) => theme::ACCENT_AMBER,
                None if is_locked => theme::ACCENT_MAGENTA,
                None => theme::ACCENT_CYAN,
            };

            let spread_ys = |n: usize| -> Vec<f64> {
                match n {
                    0 => vec![],
                    1 => vec![50.0],
                    2 => vec![70.0, 30.0],
                    3 => vec![78.0, 50.0, 22.0],
                    _ => vec![84.0, 62.0, 38.0, 16.0],
                }
            };

            // Incoming callers/importers (left)
            let in_ys = spread_ys(incoming.len());
            for (i, path) in incoming.iter().enumerate() {
                let y = in_ys[i];
                let x = 16.0;
                let col = match collision_map.get(path) {
                    Some(CollisionSeverity::Red) => theme::ACCENT_RED,
                    Some(CollisionSeverity::Amber) => theme::ACCENT_AMBER,
                    None => theme::ACCENT_BLUE,
                };
                ctx.draw(&CanvasLine {
                    x1: x + 4.0,
                    y1: y,
                    x2: cx - 6.0,
                    y2: cy,
                    color: col,
                });
                let phase = ((tick as f64 * 0.07 + i as f64 * 0.25) % 1.0).clamp(0.0, 1.0);
                ctx.draw(&Circle {
                    x: (x + 4.0) + ((cx - 6.0) - (x + 4.0)) * phase,
                    y: y + (cy - y) * phase,
                    radius: 1.2,
                    color: col,
                });
                ctx.draw(&Circle {
                    x,
                    y,
                    radius: 3.6,
                    color: col,
                });
                ctx.print(
                    2.0,
                    (y - 8.0).max(2.0),
                    Line::from(Span::styled(
                        format!("<- {}", short_name(path, 16)),
                        Style::default().fg(col),
                    )),
                );
            }

            // Outgoing callees/imports (right)
            let out_ys = spread_ys(outgoing.len());
            for (i, path) in outgoing.iter().enumerate() {
                let y = out_ys[i];
                let x = 84.0;
                let col = match collision_map.get(path) {
                    Some(CollisionSeverity::Red) => theme::ACCENT_RED,
                    Some(CollisionSeverity::Amber) => theme::ACCENT_AMBER,
                    None => theme::ACCENT_MINT,
                };
                ctx.draw(&CanvasLine {
                    x1: cx + 6.0,
                    y1: cy,
                    x2: x - 4.0,
                    y2: y,
                    color: col,
                });
                let phase = ((tick as f64 * 0.07 + i as f64 * 0.25) % 1.0).clamp(0.0, 1.0);
                ctx.draw(&Circle {
                    x: (cx + 6.0) + ((x - 4.0) - (cx + 6.0)) * phase,
                    y: cy + (y - cy) * phase,
                    radius: 1.2,
                    color: col,
                });
                ctx.draw(&Circle {
                    x,
                    y,
                    radius: 3.6,
                    color: col,
                });
                ctx.print(
                    x - 12.0,
                    (y - 8.0).max(2.0),
                    Line::from(Span::styled(
                        format!("{} ->", short_name(path, 16)),
                        Style::default().fg(col),
                    )),
                );
            }

            if incoming.is_empty() && outgoing.is_empty() {
                ctx.print(
                    30.0,
                    74.0,
                    Line::from(Span::styled(
                        "Isolated node (0 cross-file edges)",
                        theme::muted_style(),
                    )),
                );
            }

            // Center selected module hub
            ctx.draw(&Circle {
                x: cx,
                y: cy,
                radius: 6.2,
                color: center_color,
            });
            if (is_locked || center_collision.is_some()) && tick % 8 < 4 {
                ctx.draw(&Circle {
                    x: cx,
                    y: cy,
                    radius: 8.8,
                    color: center_color,
                });
            }
            let lock_tag = if is_locked { " [L]" } else { "" };
            ctx.print(
                cx - 12.0,
                cy - 12.0,
                Line::from(Span::styled(
                    format!("{}{}", short_name(&center_file, 20), lock_tag),
                    Style::default()
                        .fg(center_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );
        });

    frame.render_widget(canvas, area);
}
