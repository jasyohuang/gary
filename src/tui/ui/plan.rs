use std::collections::HashMap;
use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::core::plan::{percent, progress_bar, resolve_task_worker};
use crate::core::sessions::SessionRecord;
use crate::tui::anim;
use crate::tui::app::{AppState, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();

    let banner_h = if area.height >= 18 && !app.snapshot.plans.is_empty() {
        6
    } else if area.height >= 16 {
        5
    } else {
        2
    };
    let vchunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(banner_h), Constraint::Min(3)])
        .split(area);

    render_progress_banner(frame, vchunks[0], app);

    let tasks = app.ordered_plan_tasks();
    let (list_area, insp_area) = if vchunks[1].width >= 80 {
        split_main_layout(vchunks[1], app.show_inspector)
    } else if app.inspector_focused && app.show_inspector {
        (Rect::default(), Some(vchunks[1]))
    } else {
        (vchunks[1], None)
    };

    let sess_map: HashMap<&str, &SessionRecord> = app
        .snapshot
        .sessions
        .iter()
        .map(|s| (s.session_id.as_str(), s))
        .collect();

    if list_area.width > 0 && list_area.height > 0 {
        let focused = !app.inspector_focused;
        let inner_w = list_area.width.saturating_sub(4) as usize;
        let pos_lbl = if tasks.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_plan + 1, tasks.len())
        };
        let list_block = theme::panel_block(
            &format!(
                "Plan ({pos_lbl} {} {} steps)",
                g.sep.trim(),
                app.snapshot.waves.len()
            ),
            focused,
            cfg,
        );

        if tasks.is_empty() {
            let mut empty_lines = Vec::new();
            if list_area.height >= 10 {
                empty_lines.push(Line::from(""));
            }
            empty_lines.push(blueprint_status_line(cfg, &app.store.paths.root, true));
            empty_lines.push(Line::from(""));
            empty_lines.extend(empty_tasks_hint_lines(cfg, true));
            let para = Paragraph::new(empty_lines)
                .block(list_block)
                .wrap(Wrap { trim: false });
            frame.render_widget(para, list_area);
        } else {
            let items: Vec<ListItem> = tasks
                .iter()
                .map(|t| {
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
                    let wave_fg = if is_parallel { pal.mint } else { pal.amber };

                    let attempts = app
                        .snapshot
                        .attempts_by_task
                        .get(&t.task_id)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let worker_ref = resolve_task_worker(t, &sess_map, attempts);
                    let worker_tag = match &worker_ref {
                        Some(w) => {
                            let model = w.model.as_deref().unwrap_or("worker");
                            if w.is_active {
                                let spin = anim::status_spinner_cfg(&w.status, app.tick_count, cfg);
                                format!(" {spin}{model}")
                            } else {
                                format!(" by:{model}")
                            }
                        }
                        None => " unassigned".to_string(),
                    };
                    let worker_short = theme::truncate_end(&worker_tag, 18, cfg.ascii);
                    let worker_fg = match &worker_ref {
                        Some(w) if w.is_active => pal.cyan,
                        Some(_) => pal.text_muted,
                        None => pal.text_muted,
                    };

                    let reserved = 15 + worker_short.chars().count();
                    let title_budget = inner_w.saturating_sub(reserved).max(8);
                    let title_trunc = theme::truncate_end(&t.title, title_budget, cfg.ascii);

                    ListItem::new(Line::from(vec![
                        Span::styled(wave_badge, Style::default().fg(wave_fg)),
                        Span::styled(
                            format!("{:<8} ", app.task_stage(t).label()),
                            theme::task_stage_style(app.task_stage(t), cfg),
                        ),
                        Span::styled(
                            format!("{:<5} ", t.task_id),
                            Style::default()
                                .fg(pal.text_primary)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(title_trunc, Style::default().fg(pal.text_primary)),
                        Span::styled(worker_short, Style::default().fg(worker_fg)),
                    ]))
                })
                .collect();

            let list = List::new(items)
                .block(list_block)
                .highlight_style(theme::selection_style(focused, cfg));
            let mut state = ListState::default();
            state.select(Some(app.selected_plan.min(tasks.len() - 1)));
            frame.render_stateful_widget(list, list_area, &mut state);
        }
    }

    if let Some(insp) = insp_area {
        let mut lines = Vec::new();
        let doc = &app.snapshot.mastermind_doc;

        if let Some(t) = tasks.get(app.selected_plan) {
            let wave_num = app.snapshot.task_wave.get(&t.task_id).copied().unwrap_or(1);
            let wave_info = app
                .snapshot
                .waves
                .iter()
                .find(|w| w.wave_number == wave_num);
            let mode_str = wave_info.map_or("one at a time", |w| theme::wave_mode_label(&w.mode));
            let attempts = app
                .snapshot
                .attempts_by_task
                .get(&t.task_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let worker = resolve_task_worker(t, &sess_map, attempts);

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
            let tier_lbl = crate::core::brief::model_tier_hint(
                t.complexity.as_deref(),
                t.recommended_model.as_deref(),
            )
            .map(|h| format!("  [{h}]"))
            .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled("Status: ", theme::muted_style_cfg(cfg)),
                Span::styled(
                    app.task_stage(t).label(),
                    theme::task_stage_style(app.task_stage(t), cfg),
                ),
                Span::styled(
                    format!("  Step {wave_num} ({mode_str})  P{}{tier_lbl}", t.priority),
                    theme::muted_style_cfg(cfg),
                ),
            ]));

            match &worker {
                Some(w) => {
                    let client = w.client_name.as_deref().unwrap_or("unknown");
                    let model = w.model.as_deref().unwrap_or("unknown");
                    let role_txt = if w.is_active {
                        format!("{client} · {model} [{}]", w.status.to_ascii_uppercase())
                    } else {
                        format!("last: {client} · {model} ({})", w.status)
                    };
                    lines.push(Line::from(vec![
                        Span::styled("Worker: ", theme::muted_style_cfg(cfg)),
                        Span::styled(
                            role_txt,
                            Style::default().fg(if w.is_active { pal.mint } else { pal.text_muted }),
                        ),
                    ]));
                }
                None => {
                    lines.push(Line::from(vec![
                        Span::styled("Worker: ", theme::muted_style_cfg(cfg)),
                        Span::styled("unassigned", theme::muted_style_cfg(cfg)),
                    ]));
                }
            }
            if let Some(br) = &t.branch_name {
                lines.push(Line::from(vec![
                    Span::styled("Branch: ", theme::muted_style_cfg(cfg)),
                    Span::styled(br, Style::default().fg(pal.cyan)),
                ]));
            }
            if !t.depends_on.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("After:  ", theme::muted_style_cfg(cfg)),
                    Span::raw(t.depends_on.join(", ")),
                ]));
            }
            if !t.modules.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Modules:", theme::muted_style_cfg(cfg)),
                    Span::raw(format!(" {}", t.modules.join(", "))),
                ]));
            }
            if !t.spec.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "What We're Building (Spec):",
                    Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
                )));
                for l in t.spec.lines() {
                    lines.push(Line::from(l.to_string()));
                }
            }
            if !t.acceptance_criteria.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Acceptance Criteria:",
                    Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
                )));
                for l in t.acceptance_criteria.lines() {
                    lines.push(Line::from(l.to_string()));
                }
            }
        } else if tasks.is_empty() {
            lines.push(blueprint_status_line(cfg, &app.store.paths.root, false));
            lines.push(Line::from(""));
            lines.extend(empty_tasks_hint_lines(cfg, false));
        } else {
            lines.push(Line::from(Span::styled(
                "Select a task to inspect spec, criteria, and assigned worker.",
                theme::muted_style_cfg(cfg),
            )));
        }

        if !doc.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!("Mastermind Architecture & Next Steps (rev #{})", doc.revision),
                Style::default().fg(pal.magenta).add_modifier(Modifier::BOLD),
            )));
            if !doc.architecture_overview.trim().is_empty() {
                lines.push(Line::from(format!("Arch: {}", doc.architecture_overview.trim())));
            }
            for step in &doc.next_steps {
                lines.push(Line::from(format!("  -> {step}")));
            }
        }

        let total_lines = lines.len();
        let insp_block = theme::panel_block("Plan Item & Worker Inspector", app.inspector_focused, cfg);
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

fn render_progress_banner(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let scoped = app.plan_scoped_tasks();
    let total = scoped.len();
    let done = scoped.iter().filter(|t| t.status == "done").count();
    let active = scoped.iter().filter(|t| t.status == "in_progress").count();
    let review = scoped.iter().filter(|t| t.status == "review").count();
    let ready = scoped.iter().filter(|t| t.status == "ready").count();
    let blocked = scoped
        .iter()
        .filter(|t| matches!(t.status.as_str(), "blocked" | "orphaned"))
        .count();
    let pct = percent(done, total);
    let bar = progress_bar(done, total, 18);

    let active_workers = app
        .snapshot
        .sessions
        .iter()
        .filter(|s| s.status != "disconnected" && s.current_task_id.is_some())
        .count();

    let selected_plan_rec = app
        .effective_plan_id()
        .and_then(|pid| app.snapshot.plans.iter().find(|p| p.plan_id == pid));

    let doc = &app.snapshot.mastermind_doc;
    let goal = if let Some(sp) = selected_plan_rec
        && !sp.goal.trim().is_empty()
    {
        sp.goal.trim()
    } else if !doc.project_goal.trim().is_empty() {
        doc.project_goal.trim()
    } else if !doc.current_phase.trim().is_empty() {
        doc.current_phase.trim()
    } else {
        "Track roadmap progress, the order of work, and who is on each task."
    };

    let progress_line = Line::from(vec![
        Span::styled(
            format!(" {bar} "),
            Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{done}/{total} done ({pct}%) "),
            Style::default()
                .fg(pal.text_primary)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("| {active} active · {review} review · {ready} ready · {blocked} blk/orph · {active_workers} busy workers"),
            theme::muted_style_cfg(cfg),
        ),
    ]);

    let bp_line = blueprint_status_line(cfg, &app.store.paths.root, true);

    if area.height <= 2 {
        let lines = vec![progress_line, bp_line];
        frame.render_widget(Paragraph::new(lines), area);
        return;
    }

    let mut banner_lines = Vec::new();
    if let Some(sp) = selected_plan_rec {
        let st_color = if sp.status == "completed" {
            pal.green
        } else {
            pal.cyan
        };
        let switch_hint = if app.snapshot.plans.len() > 1 {
            format!("  ({} plans · [/] switch)", app.snapshot.plans.len())
        } else {
            String::new()
        };
        banner_lines.push(Line::from(vec![
            Span::styled(" Plan: ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!("{} ", sp.plan_id),
                Style::default().fg(pal.text_primary).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("[{}] ", sp.status.to_ascii_uppercase()),
                Style::default().fg(st_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                theme::truncate_end(&sp.title, area.width.saturating_sub(36) as usize, cfg.ascii),
                Style::default().fg(pal.text_primary),
            ),
            Span::styled(switch_hint, theme::muted_style_cfg(cfg)),
        ]));
    } else if !app.snapshot.plans.is_empty() {
        banner_lines.push(Line::from(vec![
            Span::styled(" Plan: ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!("All Plans ({} total · [/] switch)", app.snapshot.plans.len()),
                Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let goal_line = Line::from(vec![
        Span::styled(" Goal: ", theme::muted_style_cfg(cfg)),
        Span::styled(
            theme::truncate_end(goal, area.width.saturating_sub(12) as usize, cfg.ascii),
            Style::default().fg(pal.cyan),
        ),
    ]);
    banner_lines.push(progress_line);
    if area.height >= 6 || banner_lines.len() < 3 {
        banner_lines.push(goal_line);
    }
    if area.height >= 6 || banner_lines.len() < 3 {
        banner_lines.push(bp_line);
    }
    let block = theme::panel_block("Overall Build Progress", false, cfg);
    frame.render_widget(Paragraph::new(banner_lines).block(block), area);
}

/// Detect `<repo_root>/docs/BLUEPRINT.md` (with fallback to `BLUEPRINT.md`).
pub(crate) fn detect_blueprint_path(root: &Path) -> Option<&'static str> {
    if root.join("docs").join("BLUEPRINT.md").exists() {
        Some("docs/BLUEPRINT.md")
    } else if root.join("BLUEPRINT.md").exists() {
        Some("BLUEPRINT.md")
    } else {
        None
    }
}

/// Render a compact Blueprint status line shared by the Home and Plan views.
pub(crate) fn blueprint_status_line(
    cfg: &theme::TuiConfig,
    root: &Path,
    leading_space: bool,
) -> Line<'static> {
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let prefix = if leading_space { " " } else { "" };
    match detect_blueprint_path(root) {
        Some(rel) => Line::from(vec![
            Span::styled(format!("{prefix}Blueprint: "), theme::muted_style_cfg(cfg)),
            Span::styled(
                format!("{} {rel}", g.ok),
                Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
            ),
        ]),
        None => {
            let dash = if cfg.ascii { "-" } else { "—" };
            Line::from(vec![
                Span::styled(format!("{prefix}Blueprint: "), theme::muted_style_cfg(cfg)),
                Span::styled(
                    format!("No blueprint yet {dash} run gary-brainstorm"),
                    Style::default().fg(pal.amber),
                ),
            ])
        }
    }
}

/// Helpful onboarding lines shown when zero tasks exist yet.
pub(crate) fn empty_tasks_hint_lines(
    cfg: &theme::TuiConfig,
    leading_space: bool,
) -> Vec<Line<'static>> {
    let pal = cfg.palette();
    let p = if leading_space { " " } else { "" };
    let dash = if cfg.ascii { "-" } else { "—" };
    vec![
        Line::from(Span::styled(
            format!("{p}No tasks planned yet."),
            Style::default()
                .fg(pal.text_primary)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(format!("{p}1. "), theme::muted_style_cfg(cfg)),
            Span::styled(
                "gary-brainstorm",
                Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {dash} shape blueprint"), theme::muted_style_cfg(cfg)),
        ]),
        Line::from(vec![
            Span::styled(format!("{p}2. "), theme::muted_style_cfg(cfg)),
            Span::styled(
                "gary-mastermind",
                Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {dash} plan the tasks"),
                theme::muted_style_cfg(cfg),
            ),
        ]),
    ]
}
