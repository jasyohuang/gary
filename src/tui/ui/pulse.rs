use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::core::sessions::Role;
use crate::tui::anim;
use crate::tui::app::AppState;
use crate::tui::theme;
use crate::tui::ui::graph_view;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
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
        let right_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(10), Constraint::Min(6)])
            .split(cols[1]);

        graph_view::render_atc_airspace(frame, left_rows[0], app);
        render_session_list(frame, left_rows[1], app, &sessions);
        render_pet_terrarium(frame, right_rows[0], app);
        render_session_inspector(frame, right_rows[1], app, &sessions, tasks);
    } else if area.width >= 80 {
        let left_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(54), Constraint::Percentage(46)])
            .split(area);
        graph_view::render_atc_airspace(frame, left_rows[0], app);
        render_session_list(frame, left_rows[1], app, &sessions);
    } else if app.inspector_focused && app.show_inspector {
        // Single-pane drill-in on narrow terminals (<80 cols)
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(10), Constraint::Min(6)])
            .split(area);
        render_pet_terrarium(frame, stack[0], app);
        render_session_inspector(frame, stack[1], app, &sessions, tasks);
    } else {
        // Narrow primary view: compact 1-line Gary strip + optional ATC canvas + Sessions list
        let mut constraints = vec![Constraint::Length(1)];
        if area.height >= 24 {
            constraints.push(Constraint::Length(10));
        }
        constraints.push(Constraint::Min(4));
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area);

        render_pet_compact_strip(frame, stack[0], app);
        let mut idx = 1;
        if area.height >= 24 {
            graph_view::render_atc_airspace(frame, stack[idx], app);
            idx += 1;
        }
        render_session_list(frame, stack[idx], app, &sessions);
    }
}

fn pet_mood_for_app(app: &AppState) -> anim::PetMood {
    let active_workers = app
        .snapshot
        .sessions
        .iter()
        .filter(|s| s.role == Role::Worker && matches!(s.status.as_str(), "coding" | "testing"))
        .count();
    let review_count = app
        .snapshot
        .tasks
        .iter()
        .filter(|t| t.status == "review")
        .count();
    anim::derive_pet_mood(
        &app.snapshot.pet,
        active_workers,
        review_count,
        app.is_celebrating(),
    )
}

fn render_pet_compact_strip(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let pet = &app.snapshot.pet;
    let mood = pet_mood_for_app(app);
    let line = Line::from(vec![
        Span::styled(" _@_o ", Style::default().fg(pal.mint).add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("{} Lv.{} ", pet.name, pet.level),
            Style::default().fg(pal.pink).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("[{}] Happy:{}% Full:{}% ", mood.label(), pet.happiness, pet.hunger),
            theme::muted_style_cfg(cfg),
        ),
        Span::styled("f:feed P:pet H:hat", Style::default().fg(pal.cyan)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_pet_terrarium(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let mood = pet_mood_for_app(app);
    let lines = anim::pet_terrarium_lines_cfg(&app.snapshot.pet, mood, app.tick_count, cfg);
    let (hat_name, _) = app.snapshot.pet.current_hat();
    let title = format!("{}'s Terrarium ({hat_name})", app.snapshot.pet.name);
    let block = theme::pet_block(&title, cfg);
    frame.render_widget(Paragraph::new(lines).block(block), area);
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
    let list_block = theme::panel_block(&format!("Live Sessions ({pos_lbl})"), focused, cfg);

    if sessions.is_empty() {
        let mut empty_lines: Vec<Line> =
            anim::empty_pulse_snail(anim::effective_tick(app.tick_count, cfg))
                .into_iter()
                .map(|l| Line::from(Span::styled(l, Style::default().fg(pal.cyan))))
                .collect();
        if area.height >= 12 {
            empty_lines.push(Line::from(""));
        }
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
    let items: Vec<ListItem> = sessions
        .iter()
        .map(|s| {
            let spinner = anim::status_spinner_cfg(&s.status, app.tick_count, cfg);
            let role_tag = match s.role {
                Role::Mastermind => "TOWER ",
                Role::Worker => "WORKER",
                Role::Unassigned => "WAIT  ",
            };
            let task_lbl = s.current_task_id.as_deref().unwrap_or("-");
            let model_lbl = s.model.as_deref().unwrap_or("unknown");
            let name_model = theme::truncate_end(
                &format!("{} {} {}", s.client_name, g.sep.trim(), model_lbl),
                inner_w.saturating_sub(28).max(12),
                cfg.ascii,
            );
            ListItem::new(Line::from(vec![
                Span::styled(format!("{spinner} "), theme::status_pill_style_cfg(&s.status, cfg)),
                Span::styled(
                    format!("{role_tag} "),
                    theme::role_badge_style_cfg(s.role.as_str(), cfg),
                ),
                Span::styled(
                    format!("{name_model} "),
                    Style::default().fg(pal.text_primary),
                ),
                Span::styled(
                    format!("{} ", s.status.to_uppercase()),
                    theme::status_pill_style_cfg(&s.status, cfg),
                ),
                Span::styled(format!("@{task_lbl}"), theme::muted_style_cfg(cfg)),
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
    let mut lines = Vec::new();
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
            Span::styled(
                s.current_task_id.as_deref().unwrap_or("none"),
                Style::default().fg(pal.cyan),
            ),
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
                "{} Pending Mastermind overtake #{}: {} ({}) — press O [y/N]",
                g.warn, req.request_id, req.challenger_client, req.challenger_model
            ),
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        )));
    }

    let orphan_count = tasks.iter().filter(|t| t.status == "orphaned").count();
    if orphan_count > 0 {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "{} {orphan_count} orphaned task(s) in [2] Board (press s for Starter Prompt).",
                g.warn
            ),
            Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
        )));
    }

    lines.push(Line::from(""));
    let doc = &app.snapshot.mastermind_doc;
    let doc_actor = doc.updated_by_model.as_deref().unwrap_or("not yet documented");
    lines.push(Line::from(vec![
        Span::styled("Continuity: ", theme::muted_style_cfg(cfg)),
        Span::styled(
            format!("rev #{} {} {}", doc.revision, g.sep.trim(), doc_actor),
            Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
        ),
    ]));
    if !doc.current_phase.trim().is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Phase:      ", theme::muted_style_cfg(cfg)),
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
        "Press T (or gary ask \"takeover\" --copy) to hand off Mastermind.",
        theme::muted_style_cfg(cfg),
    )));

    let total_lines = lines.len();
    let insp_block = theme::panel_block("Session Inspector", app.inspector_focused, cfg);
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
