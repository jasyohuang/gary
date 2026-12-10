use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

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
            .constraints([Constraint::Percentage(54), Constraint::Percentage(46)])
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
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area);
        graph_view::render_atc_airspace(frame, left_rows[0], app);
        render_session_list(frame, left_rows[1], app, &sessions);
    } else {
        // Narrow pane: stack Pet + ATC Map + Session List vertically without overflowing.
        let mut constraints = Vec::new();
        if area.height >= 22 {
            constraints.push(Constraint::Length(10));
        }
        constraints.push(Constraint::Length(10));
        constraints.push(Constraint::Min(4));
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area);
        let mut idx = 0;
        if area.height >= 22 {
            render_pet_terrarium(frame, stack[idx], app);
            idx += 1;
        }
        graph_view::render_atc_airspace(frame, stack[idx], app);
        idx += 1;
        render_session_list(frame, stack[idx], app, &sessions);
    }
}

fn render_pet_terrarium(frame: &mut Frame, area: Rect, app: &AppState) {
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
    let mood = anim::derive_pet_mood(
        &app.snapshot.pet,
        active_workers,
        review_count,
        app.is_celebrating(),
    );
    let lines = anim::pet_terrarium_lines(&app.snapshot.pet, mood, app.tick_count);
    let (hat_name, _) = app.snapshot.pet.current_hat();
    let title = format!(" 🐌 {}'s Terrarium (hat: {hat_name}) ", app.snapshot.pet.name);
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::pet_border_style());
    let para = Paragraph::new(lines).block(block);
    frame.render_widget(para, area);
}

fn render_session_list(
    frame: &mut Frame,
    area: Rect,
    app: &AppState,
    sessions: &[&crate::core::sessions::SessionRecord],
) {
    let list_block = Block::default()
        .title(format!(" Live Sessions ({}) ", sessions.len()))
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(!app.inspector_focused));

    if sessions.is_empty() {
        let snail_lines: Vec<Line> = anim::empty_pulse_snail(app.tick_count)
            .into_iter()
            .map(|l| Line::from(Span::styled(l, Style::default().fg(theme::ACCENT_CYAN))))
            .collect();
        let para = Paragraph::new(snail_lines).block(list_block);
        frame.render_widget(para, area);
        return;
    }

    let items: Vec<ListItem> = sessions
        .iter()
        .map(|s| {
            let spinner = anim::status_spinner(&s.status, app.tick_count);
            let role_tag = match s.role {
                Role::Mastermind => "TOWER ",
                Role::Worker => "WORKER",
                Role::Unassigned => "WAIT  ",
            };
            let task_lbl = s.current_task_id.as_deref().unwrap_or("-");
            let model_lbl = s.model.as_deref().unwrap_or("unknown");
            ListItem::new(Line::from(vec![
                Span::styled(format!("{spinner} "), theme::status_pill_style(&s.status)),
                Span::styled(format!("[{role_tag}] "), theme::role_badge_style(s.role.as_str())),
                Span::styled(
                    format!("{} · {} ", s.client_name, model_lbl),
                    Style::default().fg(theme::TEXT_PRIMARY),
                ),
                Span::styled(
                    format!("({}) ", s.status.to_uppercase()),
                    theme::status_pill_style(&s.status),
                ),
                Span::styled(format!("task:{task_lbl}"), theme::muted_style()),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(list_block)
        .highlight_style(theme::selected_row_style());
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
    let mut lines = Vec::new();
    let cfg = &app.snapshot.workflow_config;
    lines.push(Line::from(vec![
        Span::styled("Workflow: ", theme::muted_style()),
        Span::styled(&cfg.review_mode, Style::default().fg(theme::ACCENT_MINT)),
        Span::styled(
            format!(" · max_parallel={} · {}", cfg.max_parallel_workers, cfg.merge_policy),
            theme::muted_style(),
        ),
    ]));
    if !cfg.preferred_llms.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Agents:   ", theme::muted_style()),
            Span::styled(cfg.preferred_llms.join(", "), Style::default().fg(theme::ACCENT_CYAN)),
        ]));
    }
    lines.push(Line::from(""));

    if let Some(s) = sessions.get(app.selected_pulse) {
        lines.push(Line::from(vec![
            Span::styled("Session:  ", theme::muted_style()),
            Span::styled(
                &s.session_id,
                Style::default()
                    .fg(theme::TEXT_PRIMARY)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Client:   ", theme::muted_style()),
            Span::raw(format!("{} {}", s.client_name, s.client_version)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("PID/PPID: ", theme::muted_style()),
            Span::raw(format!("{} / {}", s.pid, s.ppid)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Task:     ", theme::muted_style()),
            Span::styled(
                s.current_task_id.as_deref().unwrap_or("none"),
                Style::default().fg(theme::ACCENT_CYAN),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Select a session to inspect PID, model, and active task.",
            theme::muted_style(),
        )));
    }

    let orphan_count = tasks.iter().filter(|t| t.status == "orphaned").count();
    if orphan_count > 0 {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("⚠ {orphan_count} orphaned task(s) available in [2] Board (press `s` for Starter Prompt)."),
            Style::default()
                .fg(theme::ACCENT_RED)
                .add_modifier(Modifier::BOLD),
        )));
    }

    let insp_block = Block::default()
        .title(" Session & Workflow Inspector ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(app.inspector_focused));
    let para = Paragraph::new(lines)
        .block(insp_block)
        .wrap(Wrap { trim: false })
        .scroll((app.inspector_scroll, 0));
    frame.render_widget(para, area);
}
