pub mod board;
pub mod footer;
pub mod gate;
pub mod graph_view;
pub mod header;
pub mod help;
pub mod modal;
pub mod palette;
pub mod plan;
pub mod pulse;
pub mod radar;
pub mod security;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::tui::app::{AppState, Modal, Tab};
use crate::tui::theme;

pub const MIN_WIDTH: u16 = 46;
pub const MIN_HEIGHT: u16 = 14;

pub fn draw(frame: &mut Frame, app: &AppState) {
    let size = frame.area();
    if size.width < MIN_WIDTH || size.height < MIN_HEIGHT {
        render_too_small(frame, size, app);
        return;
    }

    let header_height = if app.filter_active || !app.filter_text.is_empty() {
        3
    } else {
        2
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(size);

    header::render(frame, chunks[0], app);

    match app.tab {
        Tab::Pulse => pulse::render(frame, chunks[1], app),
        Tab::Board => board::render(frame, chunks[1], app),
        Tab::Radar => radar::render(frame, chunks[1], app),
        Tab::Gate => gate::render(frame, chunks[1], app),
        Tab::Plan => plan::render(frame, chunks[1], app),
        Tab::Security => security::render(frame, chunks[1], app),
    }

    footer::render(frame, chunks[2], app);

    match &app.modal {
        Modal::None => {}
        Modal::Palette { query, selected } => {
            palette::render(frame, size, query, *selected, &app.config);
        }
        Modal::ProjectSwitcher { projects, selected } => {
            modal::render_project_switcher(frame, size, projects, *selected, &app.config);
        }
        Modal::ConfirmRethink { task_id } => {
            modal::render_confirm_rethink(frame, size, task_id, &app.config);
        }
        Modal::ConfirmMerge { task_id, branch } => {
            let target = app.merge_target(task_id);
            modal::render_confirm_merge(frame, size, task_id, branch, &target, &app.config);
        }
        Modal::ConfirmUnlock { path, locks } => {
            modal::render_confirm_unlock(frame, size, path, locks, &app.config);
        }
        Modal::ConfirmTakeover { request } => {
            modal::render_confirm_takeover(frame, size, request, &app.config);
        }
        Modal::RejectNotes { task_id, input } => {
            modal::render_reject_notes(frame, size, task_id, input, &app.config);
        }
        Modal::MergeAnyway { task_id, finding_ids, input } => {
            let found = app.blocking_findings(task_id);
            let shown = found.iter().filter(|f| finding_ids.contains(&f.finding_id));
            let mut text = vec![format!("{task_id} has serious security problems:")];
            text.extend(shown.map(|f| format!("- {} in {}", f.title, f.place())));
            text.push("Press Esc, then X to send it back. To merge anyway, say why:".to_string());
            modal::render_reason(frame, size, "Merge anyway", &text, input, "merge", &app.config);
        }
        Modal::IgnoreFinding { title, input, .. } => {
            let text = [
                format!("Ignore \"{title}\"?"),
                "It stays listed with your reason, and no longer stops merging. Why is it safe?".to_string(),
            ];
            modal::render_reason(frame, size, "Ignore finding", &text, input, "ignore", &app.config);
        }
        Modal::Messages { scroll } => {
            modal::render_message_log(frame, size, &app.message_log, *scroll, &app.config);
        }
        Modal::Help { scroll } => {
            let last = help::render(frame, size, *scroll, &app.config);
            app.help_max_scroll.set(last);
        },
    }
}

fn render_too_small(frame: &mut Frame, size: Rect, app: &AppState) {
    let pal = app.config.palette();
    let msg_area = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(4.min(size.height)),
            Constraint::Fill(1),
        ])
        .split(size)[1];
    let lines = vec![
        Line::from(Span::styled(
            format!(
                "Terminal too small ({}x{}): need {}x{}",
                size.width, size.height, MIN_WIDTH, MIN_HEIGHT
            ),
            Style::default()
                .fg(pal.amber)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Resize window, or press q to quit",
            theme::muted_style_cfg(&app.config),
        )),
    ];
    let para = Paragraph::new(lines)
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(Wrap { trim: true });
    frame.render_widget(para, msg_area);
}
