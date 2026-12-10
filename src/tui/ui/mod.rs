pub mod board;
pub mod footer;
pub mod gate;
pub mod graph_view;
pub mod header;
pub mod help;
pub mod modal;
pub mod palette;
pub mod pulse;
pub mod radar;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout};

use crate::tui::app::{AppState, Modal, Tab};

pub fn draw(frame: &mut Frame, app: &AppState) {
    let size = frame.area();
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
    }

    footer::render(frame, chunks[2], app);

    match &app.modal {
        Modal::None => {}
        Modal::Palette { query, selected } => palette::render(frame, size, query, *selected),
        Modal::ProjectSwitcher { projects, selected } => {
            modal::render_project_switcher(frame, size, projects, *selected);
        }
        Modal::ConfirmRethink { task_id } => {
            modal::render_confirm_rethink(frame, size, task_id);
        }
        Modal::ConfirmMerge { task_id, branch } => {
            modal::render_confirm_merge(frame, size, task_id, branch);
        }
        Modal::RejectNotes { task_id, input } => {
            modal::render_reject_notes(frame, size, task_id, input);
        }
        Modal::Help => help::render(frame, size),
    }
}
