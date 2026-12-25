use std::collections::{BTreeMap, BTreeSet};

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::core::sessions::Role;
use crate::graph::query::EdgeNodeRef;
use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity, RadarTreeEntry};
use crate::tui::theme::{self, TuiConfig};

fn short_name(path: &str, max_len: usize, ascii: bool) -> String {
    let parts = path.rsplit('/').take(2).collect::<Vec<_>>();
    let joined = if parts.len() == 2 {
        format!("{}/{}", parts[1], parts[0])
    } else {
        path.to_string()
    };
    theme::truncate_start(&joined, max_len, ascii)
}

/// Crisp box-drawn Watchtower topology for the Home view:
/// `[MASTERMIND] ──▶ [WORKERS] ──▶ [REVIEW]` (never blurry Braille circles).
pub fn render_watchtower(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let block = theme::panel_block("Watchtower", false, cfg);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 20 || inner.height < 3 {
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
    let colliding_tasks: BTreeSet<String> = app
        .snapshot
        .collisions
        .iter()
        .flat_map(|c| [c.task_a.clone(), c.task_b.clone()])
        .collect();

    // Compact 3-line summary when narrow or short
    if inner.width < 58 || inner.height < 6 {
        let (mm_lbl, mm_col) = match &mastermind {
            Some(m) if m.status != "disconnected" => {
                (format!("{} (LIVE)", short_name(&m.client_name, 12, cfg.ascii)), pal.cyan)
            }
            Some(_) => ("offline".to_string(), pal.amber),
            None => ("standby".to_string(), pal.text_muted),
        };
        let active_w = workers.iter().filter(|w| w.status != "disconnected").count();
        let worker_tasks: Vec<String> = workers
            .iter()
            .filter(|w| w.status != "disconnected")
            .filter_map(|w| w.current_task_id.clone())
            .take(3)
            .collect();
        let w_summary = if worker_tasks.is_empty() {
            format!("{active_w} docked")
        } else {
            format!("{active_w} active ({})", worker_tasks.join(", "))
        };
        let arrow = if cfg.ascii { "-->" } else { "──▶" };
        let lines = vec![
            Line::from(vec![
                Span::styled("MASTER:  ", Style::default().fg(mm_col).add_modifier(Modifier::BOLD)),
                Span::raw(mm_lbl),
            ]),
            Line::from(vec![
                Span::styled("WORKERS: ", Style::default().fg(pal.mint).add_modifier(Modifier::BOLD)),
                Span::raw(format!("{w_summary}  {arrow}  ")),
                Span::styled(
                    format!("REVIEW: {review_count}r / {done_count}d"),
                    Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
                ),
            ]),
        ];
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1)])
        .split(inner);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(17),
            Constraint::Length(4),
            Constraint::Fill(1),
            Constraint::Length(4),
            Constraint::Length(16),
        ])
        .split(rows[0]);

    let sub_bt = if cfg.ascii {
        ratatui::widgets::BorderType::Plain
    } else {
        ratatui::widgets::BorderType::Rounded
    };

    // 1. TOWER Card
    let (tower_col, tower_client, tower_state) = match &mastermind {
        Some(m) if m.status != "disconnected" => (
            pal.cyan,
            short_name(&m.client_name, 13, cfg.ascii),
            format!("{} LIVE", g.active),
        ),
        Some(m) => (
            pal.amber,
            short_name(&m.client_name, 13, cfg.ascii),
            format!("{} OFFLINE", g.idle),
        ),
        None => (pal.border_muted, "none".to_string(), format!("{} STANDBY", g.idle)),
    };
    let tower_card = Paragraph::new(vec![
        Line::from(Span::styled(
            tower_client,
            Style::default()
                .fg(pal.text_primary)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(tower_state, Style::default().fg(tower_col))),
    ])
    .block(
        Block::default()
            .title(" MASTERMIND ")
            .borders(Borders::ALL)
            .border_type(sub_bt)
            .border_style(Style::default().fg(tower_col)),
    );
    frame.render_widget(tower_card, cols[0]);

    // Arrow 1: TOWER -> WORKERS
    let any_live_w = workers.iter().any(|w| w.status != "disconnected");
    let any_busy_w = workers
        .iter()
        .any(|w| matches!(w.status.as_str(), "coding" | "testing"));
    let arrow1_col = if collision_count > 0 {
        pal.red
    } else if any_busy_w {
        pal.mint
    } else if any_live_w {
        pal.blue
    } else {
        pal.border_muted
    };
    render_connector_arrow(frame, cols[1], arrow1_col, cfg.ascii);

    // 2. WORKERS Card
    let workers_cap = rows[0].height.saturating_sub(2).max(1) as usize;
    let mut w_lines = Vec::new();
    if workers.is_empty() {
        w_lines.push(Line::from(Span::styled(
            "No workers yet (s: prompt)",
            theme::muted_style_cfg(cfg),
        )));
    } else {
        let w_budget = cols[2].width.saturating_sub(4) as usize;
        for w in workers.iter().take(workers_cap) {
            let is_done_worker = w.is_completed_worker();
            let sp = if is_done_worker {
                g.ok
            } else {
                anim::status_spinner_cfg(&w.status, app.tick_count, cfg)
            };
            let task_lbl = if is_done_worker {
                w.last_completed_task_id
                    .as_deref()
                    .unwrap_or("done")
                    .to_string()
            } else {
                w.current_task_id
                    .as_deref()
                    .unwrap_or("unclaimed")
                    .to_string()
            };
            let status_word = if is_done_worker {
                if app.awaits_review(w) { "SUBMITTED" } else { "DONE" }.to_string()
            } else {
                w.status.to_uppercase()
            };
            let has_col = w
                .current_task_id
                .as_ref()
                .is_some_and(|tid| colliding_tasks.contains(tid));
            let col = if has_col {
                pal.red
            } else if is_done_worker {
                pal.green
            } else {
                match w.status.as_str() {
                    "coding" => pal.green,
                    "testing" => pal.cyan,
                    "connected" | "idle" => pal.blue,
                    _ => pal.text_muted,
                }
            };
            let model = w.model.as_deref().unwrap_or(&w.client_name);
            let txt = theme::truncate_end(
                &format!("{task_lbl} {status_word} ({model})"),
                w_budget.saturating_sub(4),
                cfg.ascii,
            );
            let warn = if has_col { " !" } else { "" };
            w_lines.push(Line::from(vec![
                Span::styled(format!("{sp} "), Style::default().fg(col)),
                Span::styled(txt, Style::default().fg(col).add_modifier(Modifier::BOLD)),
                Span::styled(warn, Style::default().fg(pal.red).add_modifier(Modifier::BOLD)),
            ]));
        }
        if workers.len() > workers_cap {
            w_lines.push(Line::from(Span::styled(
                format!("+{} more", workers.len() - workers_cap),
                theme::muted_style_cfg(cfg),
            )));
        }
    }
    let w_border_col = if collision_count > 0 {
        pal.red
    } else if any_busy_w {
        pal.green
    } else {
        pal.border_muted
    };
    let workers_card = Paragraph::new(w_lines).block(
        Block::default()
            .title(format!(" WORKERS ({}) ", workers.len()))
            .borders(Borders::ALL)
            .border_type(sub_bt)
            .border_style(Style::default().fg(w_border_col)),
    );
    frame.render_widget(workers_card, cols[2]);

    // Arrow 2: WORKERS -> GATE
    let arrow2_col = if collision_count > 0 {
        pal.amber
    } else if review_count > 0 {
        pal.green
    } else {
        pal.border_muted
    };
    render_connector_arrow(frame, cols[3], arrow2_col, cfg.ascii);

    // 3. GATE Card
    let gate_col = if collision_count > 0 {
        pal.amber
    } else if review_count > 0 {
        pal.green
    } else {
        pal.blue
    };
    let gate_card = Paragraph::new(vec![
        Line::from(Span::styled(
            format!("{review_count} review"),
            Style::default().fg(gate_col).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("{done_count} done"),
            theme::muted_style_cfg(cfg),
        )),
    ])
    .block(
        Block::default()
            .title(" REVIEW ")
            .borders(Borders::ALL)
            .border_type(sub_bt)
            .border_style(Style::default().fg(gate_col)),
    );
    frame.render_widget(gate_card, cols[4]);

    // Legend row
    let col_badge = if collision_count > 0 {
        Span::styled(
            format!("{} {collision_count} collision(s)", g.warn),
            Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!("{} no collisions", g.ok),
            Style::default().fg(pal.green),
        )
    };
    let legend = Line::from(vec![
        Span::styled(
            format!("{} active  {} idle   ", g.active, g.idle),
            theme::muted_style_cfg(cfg),
        ),
        col_badge,
    ]);
    frame.render_widget(Paragraph::new(legend), rows[1]);
}

fn render_connector_arrow(frame: &mut Frame, area: Rect, color: ratatui::style::Color, ascii: bool) {
    let mid_y = area.y + area.height / 2;
    let sym = if ascii { "--> " } else { "──▶ " };
    let rect = Rect::new(area.x, mid_y, area.width, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            sym,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )),
        rect,
    );
}

/// Crisp Box-Drawn Dependency Flow panel for the Files view:
/// `CALLERS / IMPORTED BY` -> Selected Module/Dir Hero Box -> `CALLEES / IMPORTS` + Collision Alerts.
pub fn render_radar_flow(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let block = theme::panel_block("Dependency Flow", app.inspector_focused, cfg);

    if area.width < 24 || area.height < 6 {
        let fallback = Paragraph::new("Area too small for Dependency Flow").block(block);
        frame.render_widget(fallback, area);
        return;
    }

    let entries = app.radar_tree_entries();
    let Some(selected) = entries.get(app.selected_radar) else {
        let empty = Paragraph::new(Line::from(Span::styled(
            "No CodeGraph files indexed yet. Press `R` to index.",
            theme::muted_style_cfg(cfg),
        )))
        .block(block);
        frame.render_widget(empty, area);
        return;
    };

    let inner_w = area.width.saturating_sub(4) as usize;
    let lines = if selected.is_dir {
        build_dir_flow_lines(app, selected, &entries, inner_w, cfg)
    } else {
        build_file_flow_lines(app, selected, inner_w, cfg)
    };

    let total_lines = lines.len();
    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((app.inspector_scroll, 0));
    frame.render_widget(para, area);

    if total_lines > area.height.saturating_sub(2) as usize {
        let mut sb_state = ScrollbarState::new(total_lines).position(app.inspector_scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::default().orientation(ScrollbarOrientation::VerticalRight),
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut sb_state,
        );
    }

    let _ = (pal, g); // keep imports cleanly satisfied across targets
}

fn build_file_flow_lines(
    app: &AppState,
    entry: &RadarTreeEntry,
    inner_w: usize,
    cfg: &TuiConfig,
) -> Vec<Line<'static>> {
    let pal = cfg.palette();
    let row = match &entry.file_row {
        Some(r) => r,
        None => return vec![Line::from("No file metadata")],
    };
    let file_path = &row.coupling.file_path;
    let mut lines = Vec::new();

    // Lookup touching tasks by file for badges on callers/callees
    let mut tasks_by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &app.snapshot.radar_rows {
        if !r.touching_tasks.is_empty() {
            tasks_by_file.insert(r.coupling.file_path.clone(), r.touching_tasks.clone());
        }
    }
    let locked_files: BTreeSet<String> = app
        .snapshot
        .radar_rows
        .iter()
        .filter(|r| r.locked.is_some())
        .map(|r| r.coupling.file_path.clone())
        .collect();

    // 1. Incoming Callers / Imported By
    let mut incoming: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(slice) = &app.snapshot.selected_module_graph {
        for e in slice.callers.iter().chain(slice.imported_by.iter()) {
            if &e.file != file_path {
                add_edge_symbol(&mut incoming, e);
            }
        }
    }

    lines.push(Line::from(Span::styled(
        format!("CALLERS / IMPORTED BY ({})", incoming.len()),
        Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
    )));
    if incoming.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (none -- entry point or unreferenced)",
            theme::muted_style_cfg(cfg),
        )));
    } else {
        push_edge_group_lines(
            &mut lines,
            &incoming,
            &tasks_by_file,
            &locked_files,
            &app.snapshot.collision_by_file,
            inner_w,
            pal.blue,
            cfg,
        );
    }

    // 2. Stem down into Hero Box
    let (vbar, arrow_dn) = if cfg.ascii { ("|", "v") } else { ("│", "▼") };
    lines.push(Line::from(Span::styled(
        format!("      {vbar}"),
        Style::default().fg(pal.border_muted),
    )));
    lines.push(Line::from(Span::styled(
        format!("      {arrow_dn}"),
        Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
    )));

    // 3. Selected Module Hero Box
    let hero_col = match row.collision {
        Some(CollisionSeverity::Red) => pal.red,
        Some(CollisionSeverity::Amber) => pal.amber,
        None if row.locked.is_some() => pal.magenta,
        None => pal.cyan,
    };
    let box_w = inner_w.clamp(24, 62);
    let inner_box_w = box_w.saturating_sub(4);

    let mut badges = Vec::new();
    if row.locked.is_some() {
        badges.push("[LOCKED]".to_string());
    }
    match row.collision {
        Some(CollisionSeverity::Red) => badges.push("[COLLISION!!]".to_string()),
        Some(CollisionSeverity::Amber) => badges.push("[HOP WARN!]".to_string()),
        None => {}
    }
    if !row.touching_tasks.is_empty() {
        badges.push(format!("@{}", row.touching_tasks.join(",")));
    }
    let badge_str = badges.join(" ");
    let name_line = if badge_str.is_empty() {
        theme::truncate_start(file_path, inner_box_w, cfg.ascii)
    } else {
        let name_budget = inner_box_w.saturating_sub(badge_str.len() + 2).max(10);
        format!(
            "{}  {}",
            theme::truncate_start(file_path, name_budget, cfg.ascii),
            badge_str
        )
    };
    let detail_line = if let Some(lock) = &row.locked {
        theme::truncate_end(
            &format!(
                "in:{} out:{}  Lock: {} ({})",
                row.coupling.fan_in, row.coupling.fan_out, lock.locked_by, lock.reason
            ),
            inner_box_w,
            cfg.ascii,
        )
    } else {
        format!(
            "in:{}  out:{}  (l: toggle lock)",
            row.coupling.fan_in, row.coupling.fan_out
        )
    };

    push_hero_box(&mut lines, box_w, &name_line, &detail_line, hero_col, cfg);

    // 4. Stem down to Callees
    lines.push(Line::from(Span::styled(
        format!("      {vbar}"),
        Style::default().fg(pal.border_muted),
    )));
    lines.push(Line::from(Span::styled(
        format!("      {arrow_dn}"),
        Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
    )));

    // 5. Outgoing Callees / Imports
    let mut outgoing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(slice) = &app.snapshot.selected_module_graph {
        for e in slice.callees.iter().chain(slice.imports.iter()) {
            if &e.file != file_path {
                add_edge_symbol(&mut outgoing, e);
            }
        }
    }

    lines.push(Line::from(Span::styled(
        format!("CALLEES / IMPORTS ({})", outgoing.len()),
        Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
    )));
    if outgoing.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (none -- leaf module)",
            theme::muted_style_cfg(cfg),
        )));
    } else {
        push_edge_group_lines(
            &mut lines,
            &outgoing,
            &tasks_by_file,
            &locked_files,
            &app.snapshot.collision_by_file,
            inner_w,
            pal.mint,
            cfg,
        );
    }

    // 6. Active Collision Alerts section
    if !app.snapshot.collisions.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("ACTIVE COLLISIONS ({})", app.snapshot.collisions.len()),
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

    lines
}

fn build_dir_flow_lines(
    app: &AppState,
    dir: &RadarTreeEntry,
    _entries: &[RadarTreeEntry],
    inner_w: usize,
    cfg: &TuiConfig,
) -> Vec<Line<'static>> {
    let pal = cfg.palette();
    let dir_prefix = dir.key.strip_prefix("dir:").unwrap_or(&dir.key);
    let mut lines = Vec::new();

    let col = match dir.collision {
        Some(CollisionSeverity::Red) => pal.red,
        Some(CollisionSeverity::Amber) => pal.amber,
        None if dir.has_lock => pal.magenta,
        None => pal.cyan,
    };

    let box_w = inner_w.clamp(24, 62);
    let inner_box_w = box_w.saturating_sub(4);
    let lock_tag = if dir.has_lock { " [CONTAINS LOCK]" } else { "" };
    let title = theme::truncate_end(&format!("{dir_prefix}/{lock_tag}"), inner_box_w, cfg.ascii);
    let tasks_str = if dir.touching_tasks.is_empty() {
        "no active workers".to_string()
    } else {
        format!("active: {}", dir.touching_tasks.join(", "))
    };
    let sub = theme::truncate_end(
        &format!("{} indexed files · {}", dir.file_count, tasks_str),
        inner_box_w,
        cfg.ascii,
    );
    push_hero_box(&mut lines, box_w, &title, &sub, col, cfg);

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "FILES IN THIS FOLDER",
        Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
    )));

    let prefix_slash = format!("{dir_prefix}/");
    let matching: Vec<_> = app
        .filtered_radar_rows()
        .into_iter()
        .filter(|r| r.coupling.file_path.starts_with(&prefix_slash))
        .collect();
    for (idx, r) in matching.iter().take(20).enumerate() {
        let is_last = idx + 1 == matching.len().min(20);
        let conn = if cfg.ascii {
            if is_last { "`- " } else { "|- " }
        } else if is_last {
            "└─ "
        } else {
            "├─ "
        };
        let rel = r
            .coupling
            .file_path
            .strip_prefix(&prefix_slash)
            .unwrap_or(&r.coupling.file_path);
        let flag = if r.locked.is_some() { " L" } else { "" };
        lines.push(Line::from(vec![
            Span::styled(format!("  {conn}"), theme::muted_style_cfg(cfg)),
            Span::styled(
                theme::truncate_end(rel, inner_w.saturating_sub(22).max(10), cfg.ascii),
                Style::default().fg(pal.text_primary),
            ),
            Span::styled(
                format!("  ({}/{}){flag}", r.coupling.fan_in, r.coupling.fan_out),
                theme::muted_style_cfg(cfg),
            ),
        ]));
    }
    if matching.len() > 20 {
        lines.push(Line::from(Span::styled(
            format!("  ... and {} more", matching.len() - 20),
            theme::muted_style_cfg(cfg),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Enter / Space: expand or fold  ·  l: lock entire folder prefix",
        theme::muted_style_cfg(cfg),
    )));
    lines
}

fn add_edge_symbol(map: &mut BTreeMap<String, BTreeSet<String>>, edge: &EdgeNodeRef) {
    let syms = map.entry(edge.file.clone()).or_default();
    if !edge.symbol.trim().is_empty() {
        syms.insert(edge.symbol.clone());
    }
}

#[allow(clippy::too_many_arguments)]
fn push_edge_group_lines(
    lines: &mut Vec<Line<'static>>,
    map: &BTreeMap<String, BTreeSet<String>>,
    tasks_by_file: &BTreeMap<String, Vec<String>>,
    locked_files: &BTreeSet<String>,
    collision_by_file: &std::collections::HashMap<String, CollisionSeverity>,
    inner_w: usize,
    default_col: ratatui::style::Color,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let total = map.len();
    for (idx, (file, syms)) in map.iter().take(12).enumerate() {
        let is_last = idx + 1 == total.min(12);
        let conn = if cfg.ascii {
            if is_last { "`- " } else { "|- " }
        } else if is_last {
            "└─ "
        } else {
            "├─ "
        };

        let col = match collision_by_file.get(file) {
            Some(CollisionSeverity::Red) => pal.red,
            Some(CollisionSeverity::Amber) => pal.amber,
            None => default_col,
        };

        let mut tags = Vec::new();
        if locked_files.contains(file) {
            tags.push("[L]".to_string());
        }
        if let Some(tids) = tasks_by_file.get(file) {
            tags.push(format!("@{}", tids.join(",")));
        }
        if let Some(sev) = collision_by_file.get(file) {
            tags.push(if *sev == CollisionSeverity::Red {
                "!!".to_string()
            } else {
                "!".to_string()
            });
        }

        let syms_preview: String = syms.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let sym_str = if syms_preview.is_empty() {
            String::new()
        } else if syms.len() > 3 {
            format!(" ({syms_preview}, +{})", syms.len() - 3)
        } else {
            format!(" ({syms_preview})")
        };
        let tag_str = if tags.is_empty() {
            String::new()
        } else {
            format!(" {}", tags.join(" "))
        };

        let path_budget = inner_w
            .saturating_sub(sym_str.len().min(20) + tag_str.len() + 8)
            .max(12);
        let path_short = theme::truncate_start(file, path_budget, cfg.ascii);

        let mut spans = vec![
            Span::styled(format!("  {conn}"), theme::muted_style_cfg(cfg)),
            Span::styled(path_short, Style::default().fg(col).add_modifier(Modifier::BOLD)),
        ];
        if !sym_str.is_empty() {
            spans.push(Span::styled(
                theme::truncate_end(&sym_str, 24, cfg.ascii),
                theme::muted_style_cfg(cfg),
            ));
        }
        if !tag_str.is_empty() {
            spans.push(Span::styled(
                tag_str,
                Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
            ));
        }
        lines.push(Line::from(spans));
    }
    if total > 12 {
        lines.push(Line::from(Span::styled(
            format!("  ... and {} more files", total - 12),
            theme::muted_style_cfg(cfg),
        )));
    }
}

fn push_hero_box(
    lines: &mut Vec<Line<'static>>,
    box_w: usize,
    top_text: &str,
    sub_text: &str,
    color: ratatui::style::Color,
    cfg: &TuiConfig,
) {
    let inner_w = box_w.saturating_sub(4);
    let (tl, tr, bl, br, hz, vt) = if cfg.ascii {
        ("+", "+", "+", "+", "=", "|")
    } else {
        ("┏", "┓", "┗", "┛", "━", "┃")
    };
    let bar = hz.repeat(box_w.saturating_sub(2));
    lines.push(Line::from(Span::styled(
        format!(" {tl}{bar}{tr}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
    let pad1 = inner_w.saturating_sub(theme::cell_width(top_text));
    lines.push(Line::from(vec![
        Span::styled(
            format!(" {vt} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{top_text}{}", " ".repeat(pad1)),
            Style::default()
                .fg(color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {vt}"),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
    ]));
    let pad2 = inner_w.saturating_sub(theme::cell_width(sub_text));
    lines.push(Line::from(vec![
        Span::styled(
            format!(" {vt} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{sub_text}{}", " ".repeat(pad2)),
            theme::muted_style_cfg(cfg),
        ),
        Span::styled(
            format!(" {vt}"),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        format!(" {bl}{bar}{br}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
}
