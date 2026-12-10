use std::collections::BTreeSet;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::widgets::canvas::{Canvas, Circle, Line as CanvasLine};

use crate::core::sessions::Role;
use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity};
use crate::tui::theme;

fn short_name(path: &str, max_len: usize, ascii: bool) -> String {
    let parts = path.rsplit('/').take(2).collect::<Vec<_>>();
    let joined = if parts.len() == 2 {
        format!("{}/{}", parts[1], parts[0])
    } else {
        path.to_string()
    };
    theme::truncate_start(&joined, max_len, ascii)
}

/// Graphical Air-Traffic Control topology for `[1] Pulse`:
/// Mastermind Tower -> Worker Pods -> Gate Runway with animated telemetry pulses.
pub fn render_atc_airspace(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let block = theme::panel_block("ATC Airspace Map", false, cfg);

    if area.width < 28 || area.height < 8 {
        let fallback = Paragraph::new("Area too narrow for ATC canvas").block(block);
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
    let tick = anim::effective_tick(app.tick_count, cfg);
    let animate = !cfg.reduced_motion && !app.paused;
    let ascii = cfg.ascii;
    let colliding_tasks: BTreeSet<String> = app
        .snapshot
        .collisions
        .iter()
        .flat_map(|c| [c.task_a.clone(), c.task_b.clone()])
        .collect();

    let marker = if ascii { Marker::Dot } else { Marker::Braille };

    let canvas = Canvas::default()
        .block(block)
        .marker(marker)
        .x_bounds([0.0, 100.0])
        .y_bounds([0.0, 100.0])
        .paint(move |ctx| {
            let tower_x = 15.0;
            let tower_y = 54.0;
            let runway_x = 85.0;
            let runway_y = 54.0;

            let worker_ys: Vec<f64> = match workers.len() {
                0 => vec![54.0],
                1 => vec![54.0],
                2 => vec![72.0, 36.0],
                3 => vec![80.0, 54.0, 28.0],
                _ => vec![84.0, 64.0, 44.0, 24.0],
            };

            if workers.is_empty() {
                ctx.draw(&CanvasLine {
                    x1: tower_x + 5.0,
                    y1: tower_y,
                    x2: runway_x - 5.0,
                    y2: runway_y,
                    color: pal.border_muted,
                });
                ctx.print(
                    32.0,
                    62.0,
                    Line::from(Span::styled(
                        "No workers docked yet",
                        theme::muted_style_cfg(cfg),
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
                        pal.red
                    } else if is_busy {
                        pal.mint
                    } else if is_live {
                        pal.blue
                    } else {
                        pal.border_muted
                    };

                    ctx.draw(&CanvasLine {
                        x1: tower_x + 4.5,
                        y1: tower_y,
                        x2: wx - 4.5,
                        y2: wy,
                        color: link_color,
                    });

                    let runway_link_color = if has_collision {
                        pal.amber
                    } else if w.status == "testing" || review_count > 0 {
                        pal.green
                    } else {
                        pal.border_muted
                    };
                    ctx.draw(&CanvasLine {
                        x1: wx + 4.5,
                        y1: wy,
                        x2: runway_x - 4.5,
                        y2: runway_y,
                        color: runway_link_color,
                    });

                    if is_live && animate {
                        let phase = ((tick as f64 * 0.08 + idx as f64 * 0.27) % 1.0).clamp(0.0, 1.0);
                        let px = (tower_x + 4.5) + ((wx - 4.5) - (tower_x + 4.5)) * phase;
                        let py = tower_y + (wy - tower_y) * phase;
                        ctx.draw(&Circle {
                            x: px,
                            y: py,
                            radius: 1.4,
                            color: if has_collision { pal.red } else { pal.cyan },
                        });
                        if is_busy {
                            let rx = (wx + 4.5) + ((runway_x - 4.5) - (wx + 4.5)) * phase;
                            let ry = wy + (runway_y - wy) * phase;
                            ctx.draw(&Circle {
                                x: rx,
                                y: ry,
                                radius: 1.4,
                                color: pal.green,
                            });
                        }
                    }

                    let node_color = if has_collision {
                        pal.red
                    } else {
                        match w.status.as_str() {
                            "coding" => pal.green,
                            "testing" => pal.cyan,
                            "connected" | "idle" => pal.blue,
                            _ => pal.border_muted,
                        }
                    };
                    ctx.draw(&Circle {
                        x: wx,
                        y: wy,
                        radius: 4.2,
                        color: node_color,
                    });
                    if is_busy && animate && (tick + idx as u64).is_multiple_of(8) {
                        ctx.draw(&Circle {
                            x: wx,
                            y: wy,
                            radius: 6.0,
                            color: pal.mint,
                        });
                    }

                    let task_lbl = w.current_task_id.as_deref().unwrap_or("idle");
                    let warn = if has_collision { " !" } else { "" };
                    let label = theme::truncate_end(
                        &format!("{} {}{}", task_lbl, w.status.to_uppercase(), warn),
                        22,
                        ascii,
                    );
                    ctx.print(
                        (wx - 9.0).clamp(20.0, 68.0),
                        (wy - 9.0).clamp(10.0, 90.0),
                        Line::from(Span::styled(
                            label,
                            Style::default()
                                .fg(node_color)
                                .add_modifier(Modifier::BOLD),
                        )),
                    );
                }
            }

            // Tower (Mastermind) Node
            let (tower_color, tower_sub) = match &mastermind {
                Some(m) if m.status != "disconnected" => (
                    pal.cyan,
                    format!("TOWER {}", short_name(&m.client_name, 10, ascii)),
                ),
                Some(_) => (pal.amber, "TOWER (off)".to_string()),
                None => (pal.border_muted, "TOWER (idle)".to_string()),
            };
            ctx.draw(&Circle {
                x: tower_x,
                y: tower_y,
                radius: 5.2,
                color: tower_color,
            });
            if animate
                && mastermind.as_ref().is_some_and(|m| m.status != "disconnected")
                && tick % 10 < 5
            {
                ctx.draw(&Circle {
                    x: tower_x,
                    y: tower_y,
                    radius: 7.6,
                    color: pal.mint,
                });
            }
            ctx.print(
                2.0,
                (tower_y - 12.0).max(10.0),
                Line::from(Span::styled(
                    tower_sub,
                    Style::default()
                        .fg(tower_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );

            // Runway (Gate) Node
            let runway_color = if collision_count > 0 {
                pal.amber
            } else if review_count > 0 {
                pal.green
            } else {
                pal.blue
            };
            ctx.draw(&Circle {
                x: runway_x,
                y: runway_y,
                radius: 5.2,
                color: runway_color,
            });
            ctx.print(
                (runway_x - 14.0).min(72.0),
                (runway_y - 12.0).max(10.0),
                Line::from(Span::styled(
                    format!("GATE {review_count}r/{done_count}d"),
                    Style::default()
                        .fg(runway_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );

            // Compact legend at bottom
            ctx.print(
                2.0,
                2.0,
                Line::from(Span::styled(
                    format!("{} active  {} idle  ! collision", g.active, g.idle),
                    theme::muted_style_cfg(cfg),
                )),
            );
        });

    frame.render_widget(canvas, area);
}

/// Graphical 1-hop CodeGraph Hub & Spoke visualization for `[3] Radar`.
pub fn render_radar_graph(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let block = theme::panel_block("CodeGraph Node Map (1-Hop)", false, cfg);

    if area.width < 28 || area.height < 8 {
        let fallback = Paragraph::new("Area too narrow for CodeGraph canvas").block(block);
        frame.render_widget(fallback, area);
        return;
    }

    let rows = app.filtered_radar_rows();
    let Some(selected_row) = rows.get(app.selected_radar) else {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No modules indexed yet. Press `R` to index repository.",
            theme::muted_style_cfg(cfg),
        )))
        .block(block);
        frame.render_widget(empty, area);
        return;
    };

    let center_file = selected_row.coupling.file_path.clone();
    let is_locked = selected_row.locked.is_some();
    let center_collision = selected_row.collision;
    let tick = anim::effective_tick(app.tick_count, cfg);
    let animate = !cfg.reduced_motion && !app.paused;
    let ascii = cfg.ascii;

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
    let marker = if ascii { Marker::Dot } else { Marker::Braille };

    let canvas = Canvas::default()
        .block(block)
        .marker(marker)
        .x_bounds([0.0, 100.0])
        .y_bounds([0.0, 100.0])
        .paint(move |ctx| {
            let cx = 50.0;
            let cy = 50.0;

            let center_color = match center_collision {
                Some(CollisionSeverity::Red) => pal.red,
                Some(CollisionSeverity::Amber) => pal.amber,
                None if is_locked => pal.magenta,
                None => pal.cyan,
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

            let in_ys = spread_ys(incoming.len());
            for (i, path) in incoming.iter().enumerate() {
                let y = in_ys[i];
                let x = 16.0;
                let col = match collision_map.get(path) {
                    Some(CollisionSeverity::Red) => pal.red,
                    Some(CollisionSeverity::Amber) => pal.amber,
                    None => pal.blue,
                };
                ctx.draw(&CanvasLine {
                    x1: x + 4.0,
                    y1: y,
                    x2: cx - 6.0,
                    y2: cy,
                    color: col,
                });
                if animate {
                    let phase = ((tick as f64 * 0.07 + i as f64 * 0.25) % 1.0).clamp(0.0, 1.0);
                    ctx.draw(&Circle {
                        x: (x + 4.0) + ((cx - 6.0) - (x + 4.0)) * phase,
                        y: y + (cy - y) * phase,
                        radius: 1.2,
                        color: col,
                    });
                }
                ctx.draw(&Circle {
                    x,
                    y,
                    radius: 3.4,
                    color: col,
                });
                let arrow = if ascii { "<-" } else { "←" };
                ctx.print(
                    2.0,
                    (y - 8.0).max(2.0),
                    Line::from(Span::styled(
                        format!("{arrow} {}", short_name(path, 14, ascii)),
                        Style::default().fg(col),
                    )),
                );
            }

            let out_ys = spread_ys(outgoing.len());
            for (i, path) in outgoing.iter().enumerate() {
                let y = out_ys[i];
                let x = 84.0;
                let col = match collision_map.get(path) {
                    Some(CollisionSeverity::Red) => pal.red,
                    Some(CollisionSeverity::Amber) => pal.amber,
                    None => pal.mint,
                };
                ctx.draw(&CanvasLine {
                    x1: cx + 6.0,
                    y1: cy,
                    x2: x - 4.0,
                    y2: y,
                    color: col,
                });
                if animate {
                    let phase = ((tick as f64 * 0.07 + i as f64 * 0.25) % 1.0).clamp(0.0, 1.0);
                    ctx.draw(&Circle {
                        x: (cx + 6.0) + ((x - 4.0) - (cx + 6.0)) * phase,
                        y: cy + (y - cy) * phase,
                        radius: 1.2,
                        color: col,
                    });
                }
                ctx.draw(&Circle {
                    x,
                    y,
                    radius: 3.4,
                    color: col,
                });
                let arrow = if ascii { "->" } else { "→" };
                ctx.print(
                    (x - 14.0).min(74.0),
                    (y - 8.0).max(2.0),
                    Line::from(Span::styled(
                        format!("{} {arrow}", short_name(path, 14, ascii)),
                        Style::default().fg(col),
                    )),
                );
            }

            if incoming.is_empty() && outgoing.is_empty() {
                ctx.print(
                    28.0,
                    74.0,
                    Line::from(Span::styled(
                        "Isolated node (0 cross-file edges)",
                        theme::muted_style_cfg(cfg),
                    )),
                );
            }

            ctx.draw(&Circle {
                x: cx,
                y: cy,
                radius: 6.0,
                color: center_color,
            });
            if animate && (is_locked || center_collision.is_some()) && tick % 8 < 4 {
                ctx.draw(&Circle {
                    x: cx,
                    y: cy,
                    radius: 8.6,
                    color: center_color,
                });
            }
            let lock_tag = if is_locked { " [L]" } else { "" };
            ctx.print(
                (cx - 12.0).clamp(24.0, 62.0),
                (cy - 12.0).max(4.0),
                Line::from(Span::styled(
                    format!("{}{}", short_name(&center_file, 18, ascii), lock_tag),
                    Style::default()
                        .fg(center_color)
                        .add_modifier(Modifier::BOLD),
                )),
            );
        });

    frame.render_widget(canvas, area);
}
