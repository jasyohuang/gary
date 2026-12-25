use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::core::brief::TaskStage;
use crate::core::sessions::Role;
use crate::tui::anim;
use crate::tui::app::AppState;
use crate::tui::theme;
use crate::tui::ui::graph_view;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let sessions = app.filtered_sessions();
    let tasks = &app.snapshot.tasks;

    if area.width >= 80 && app.show_inspector {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(area);

        let left_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
            .split(cols[0]);

        graph_view::render_watchtower(frame, left_rows[0], app);
        render_session_list(frame, left_rows[1], app, &sessions);
        render_session_inspector(frame, cols[1], app, &sessions, tasks);
    } else if area.width >= 80 {
        let left_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(54), Constraint::Percentage(46)])
            .split(area);
        graph_view::render_watchtower(frame, left_rows[0], app);
        render_session_list(frame, left_rows[1], app, &sessions);
    } else if app.inspector_focused && app.show_inspector {
        // Single-pane drill-in on narrow terminals (<80 cols)
        render_session_inspector(frame, area, app, &sessions, tasks);
    } else {
        // Narrow primary view: 1-line Skills strip + optional Watchtower canvas + Sessions list
        let show_watchtower = area.height >= 18;
        let mut constraints = vec![Constraint::Length(1)];
        if show_watchtower {
            let wt_h = if area.height >= 24 { 9 } else { 5 };
            constraints.push(Constraint::Length(wt_h));
        }
        constraints.push(Constraint::Min(4));
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area);

        frame.render_widget(Paragraph::new(skills_summary_line(cfg, true)), stack[0]);
        let mut idx = 1;
        if show_watchtower {
            graph_view::render_watchtower(frame, stack[idx], app);
            idx += 1;
        }
        render_session_list(frame, stack[idx], app, &sessions);
    }
}

fn skills_summary_line(cfg: &theme::TuiConfig, leading_space: bool) -> Line<'static> {
    let pal = cfg.palette();
    let prefix = if leading_space { " " } else { "" };
    let dot = if cfg.ascii { " | " } else { " · " };
    Line::from(vec![
        Span::styled(format!("{prefix}Skills: "), theme::muted_style_cfg(cfg)),
        Span::styled("gary-brainstorm", Style::default().fg(pal.cyan)),
        Span::styled(dot, theme::muted_style_cfg(cfg)),
        Span::styled("gary-mastermind", Style::default().fg(pal.mint)),
        Span::styled(dot, theme::muted_style_cfg(cfg)),
        Span::styled("gary-worker", Style::default().fg(pal.blue)),
    ])
}

fn render_session_list(
    frame: &mut Frame,
    area: Rect,
    app: &AppState,
    sessions: &[&crate::core::sessions::SessionRecord],
) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let focused = !app.inspector_focused;
    let pos_lbl = if sessions.is_empty() {
        "0".to_string()
    } else {
        format!("{}/{}", app.selected_pulse + 1, sessions.len())
    };
    let list_block = theme::panel_block(&format!("Agents ({pos_lbl})"), focused, cfg);

    if sessions.is_empty() {
        let mut empty_lines: Vec<Line> =
            anim::empty_pulse_snail(anim::effective_tick(app.tick_count, cfg))
                .into_iter()
                .map(|l| Line::from(Span::styled(l, Style::default().fg(pal.cyan))))
                .collect();
        if area.height >= 12 {
            empty_lines.push(Line::from(""));
        }
        empty_lines.push(skills_summary_line(cfg, true));
        empty_lines.push(super::plan::blueprint_status_line(
            cfg,
            &app.store.paths.root,
            true,
        ));
        if app.snapshot.tasks.is_empty() {
            empty_lines.extend(super::plan::empty_tasks_hint_lines(cfg, true));
        }
        frame.render_widget(Paragraph::new(empty_lines).block(list_block), area);
        return;
    }

    let inner_w = area.width.saturating_sub(4) as usize;
    let tasks = &app.snapshot.tasks;
    let items: Vec<ListItem> = sessions
        .iter()
        .map(|s| {
            let is_done_worker = s.is_completed_worker();
            let spinner = if is_done_worker {
                g.ok
            } else {
                anim::status_spinner_cfg(&s.status, app.tick_count, cfg)
            };
            let role_tag = match s.role {
                Role::Mastermind => "MASTER",
                Role::Worker => "WORKER",
                Role::Unassigned => "WAIT  ",
            };
            // A submitted task isn't finished until someone merges it.
            let last_done = s.last_completed_task_id.as_deref();
            let in_review = last_done.is_some_and(|id| {
                tasks.iter().any(|t| t.task_id == id && t.status == "review")
            });
            let status_txt = if is_done_worker {
                if in_review { "SUBMITTED" } else { "DONE" }.to_string()
            } else {
                s.status.to_uppercase()
            };
            let status_style = if is_done_worker {
                Style::default().fg(pal.green).add_modifier(Modifier::BOLD)
            } else {
                theme::status_pill_style_cfg(&s.status, cfg)
            };
            let task_lbl = if is_done_worker {
                last_done
                    .map(|t| if in_review { format!("review:{t}") } else { format!("done:{t}") })
                    .unwrap_or_else(|| "done".to_string())
            } else {
                s.current_task_id
                    .as_deref()
                    .map(|t| format!("@{t}"))
                    .unwrap_or_else(|| "@-".to_string())
            };
            let model_lbl = s.model.as_deref().unwrap_or("unknown");
            let name_model = theme::truncate_end(
                &format!("{} {} {}", s.client_name, g.sep.trim(), model_lbl),
                inner_w.saturating_sub(28).max(12),
                cfg.ascii,
            );
            ListItem::new(Line::from(vec![
                Span::styled(format!("{spinner} "), status_style),
                Span::styled(
                    format!("{role_tag} "),
                    theme::role_badge_style_cfg(s.role.as_str(), cfg),
                ),
                Span::styled(
                    format!("{name_model} "),
                    Style::default().fg(pal.text_primary),
                ),
                Span::styled(format!("{status_txt} "), status_style),
                Span::styled(
                    task_lbl,
                    if is_done_worker {
                        Style::default().fg(pal.green)
                    } else {
                        theme::muted_style_cfg(cfg)
                    },
                ),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selection_style(focused, cfg));
    let mut state = ListState::default();
    state.select(Some(app.selected_pulse.min(sessions.len() - 1)));
    frame.render_stateful_widget(list, area, &mut state);
}

/// The next things a person can do, most urgent first.
fn needs_you_lines(app: &AppState) -> Vec<Line<'static>> {
    let cfg = &app.config;
    let pal = cfg.palette();
    let ids = |stage: TaskStage| -> Vec<&str> {
        app.snapshot
            .tasks
            .iter()
            .filter(|t| app.task_stage(t) == stage)
            .map(|t| t.task_id.as_str())
            .collect()
    };
    let mut lines = Vec::new();
    let mut add = |ids: Vec<&str>, what: &str, fg| {
        if ids.is_empty() {
            return;
        }
        let more = ids.len().saturating_sub(3);
        let shown = ids[..ids.len() - more].join(", ");
        let extra = if more > 0 { format!(" +{more}") } else { String::new() };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{shown}{extra} "),
                Style::default().fg(fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(what.to_string(), Style::default().fg(pal.text_primary)),
        ]));
    };
    add(ids(TaskStage::Review), "to review (press 4)", pal.amber);
    add(ids(TaskStage::Stuck), "stuck (press 2, then s to resume)", pal.red);
    add(ids(TaskStage::Ready), "ready to start (press 2, then s)", pal.cyan);
    if lines.is_empty() {
        let text = if app.snapshot.tasks.is_empty() {
            "Nothing yet. Plan some tasks to get going."
        } else if app.snapshot.tasks.iter().all(|t| t.status == "done") {
            "All tasks are done."
        } else {
            "Nothing right now. Agents are working."
        };
        lines.push(Line::from(Span::styled(text, Style::default().fg(pal.green))));
    }
    lines
}

fn render_session_inspector(
    frame: &mut Frame,
    area: Rect,
    app: &AppState,
    sessions: &[&crate::core::sessions::SessionRecord],
    tasks: &[crate::core::brief::TaskRecord],
) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let mut lines = needs_you_lines(app);
    lines.push(Line::from(""));
    let wf = &app.snapshot.workflow_config;

    lines.push(Line::from(vec![
        Span::styled("Workflow: ", theme::muted_style_cfg(cfg)),
        Span::styled(&wf.review_mode, Style::default().fg(pal.mint)),
        Span::styled(
            format!("{}max={} {}", g.sep, wf.max_parallel_workers, wf.merge_policy),
            theme::muted_style_cfg(cfg),
        ),
    ]));
    if !wf.preferred_llms.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Agents:   ", theme::muted_style_cfg(cfg)),
            Span::styled(wf.preferred_llms.join(", "), Style::default().fg(pal.cyan)),
        ]));
    }
    lines.push(super::plan::blueprint_status_line(
        cfg,
        &app.store.paths.root,
        false,
    ));
    lines.push(skills_summary_line(cfg, false));
    if tasks.is_empty() {
        let dash = if cfg.ascii { "-" } else { "—" };
        lines.push(Line::from(vec![
            Span::styled("Tasks:    ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!(
                    "0 tasks {dash} gary-brainstorm (shape blueprint), gary-mastermind (plan tasks/waves)"
                ),
                Style::default().fg(pal.amber),
            ),
        ]));
    }
    lines.push(Line::from(""));

    if let Some(s) = sessions.get(app.selected_pulse) {
        lines.push(Line::from(vec![
            Span::styled("Session:  ", theme::muted_style_cfg(cfg)),
            Span::styled(
                &s.session_id,
                Style::default()
                    .fg(pal.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Client:   ", theme::muted_style_cfg(cfg)),
            Span::raw(format!("{} {}", s.client_name, s.client_version)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("PID/PPID: ", theme::muted_style_cfg(cfg)),
            Span::raw(format!("{} / {}", s.pid, s.ppid)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Task:     ", theme::muted_style_cfg(cfg)),
            if s.is_completed_worker() {
                Span::styled(
                    format!(
                        "{} finished {} ({} submitted, no need to claim another task)",
                        g.ok,
                        s.last_completed_task_id.as_deref().unwrap_or("task"),
                        s.completed_tasks_count
                    ),
                    Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled(
                    s.current_task_id.as_deref().unwrap_or("none"),
                    Style::default().fg(pal.cyan),
                )
            },
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Select a session to inspect PID, model, and active task.",
            theme::muted_style_cfg(cfg),
        )));
    }

    if let Some(req) = &app.snapshot.pending_takeover {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "{} Request #{} to take over as mastermind: {} ({}), press O to answer",
                g.warn, req.request_id, req.challenger_client, req.challenger_model
            ),
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        )));
    }

    lines.push(Line::from(""));
    let doc = &app.snapshot.mastermind_doc;
    let doc_actor = doc.updated_by_model.as_deref().unwrap_or("not yet documented");
    lines.push(Line::from(vec![
        Span::styled("Notes:      ", theme::muted_style_cfg(cfg)),
        Span::styled(
            format!("rev #{} {} {}", doc.revision, g.sep.trim(), doc_actor),
            Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
        ),
    ]));
    if !doc.current_phase.trim().is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Now:        ", theme::muted_style_cfg(cfg)),
            Span::raw(theme::truncate_end(doc.current_phase.trim(), 48, cfg.ascii)),
        ]));
    }
    if let Some(first_next) = doc.next_steps.first() {
        let extra = if doc.next_steps.len() > 1 {
            format!(" (+{})", doc.next_steps.len() - 1)
        } else {
            String::new()
        };
        lines.push(Line::from(vec![
            Span::styled("Next:       ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!("{}{}", theme::truncate_end(first_next.trim(), 42, cfg.ascii), extra),
                Style::default().fg(pal.mint),
            ),
        ]));
    }
    for entry in app.snapshot.mastermind_log.iter().take(3) {
        let kind_fg = match entry.event_kind.as_str() {
            "takeover" | "handoff" => pal.amber,
            "plan_update" | "checkpoint" => pal.cyan,
            _ => pal.text_muted,
        };
        lines.push(Line::from(vec![
            Span::styled("  ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!("[{}] ", entry.event_kind),
                Style::default().fg(kind_fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                theme::truncate_end(&entry.summary, 44, cfg.ascii),
                theme::muted_style_cfg(cfg),
            ),
        ]));
    }
    lines.push(Line::from(Span::styled(
        "Press T (or gary ask \"takeover\" --copy) to hand over the mastermind role.",
        theme::muted_style_cfg(cfg),
    )));

    let total_lines = lines.len();
    let insp_block = theme::panel_block("What needs you", app.inspector_focused, cfg);
    let para = Paragraph::new(lines)
        .block(insp_block)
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
}
