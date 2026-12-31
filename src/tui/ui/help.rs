use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use crate::tui::theme::{self, TuiConfig};
use crate::tui::ui::modal::centered_rect;

/// Width of the column that lists the keys.
const KEY_COLUMN: usize = 19;

/// Draw the help window and return how many lines it can scroll at this size.
pub fn render(frame: &mut Frame, size: Rect, scroll: u16, cfg: &TuiConfig) -> u16 {
    let pal = cfg.palette();
    let area = centered_rect(94, 84, size);
    frame.render_widget(Clear, area);

    let width = usize::from(area.width.saturating_sub(2));
    let heading = |text: &'static str, fg| {
        vec![Line::from(Span::styled(
            text,
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ))]
    };
    // Long descriptions continue under themselves instead of under the keys.
    let key = |keys: &'static str, desc: &'static str| -> Vec<Line<'static>> {
        let mut rows = vec![String::new()];
        for word in desc.split_whitespace() {
            let row = rows.last_mut().expect("starts with one row");
            if !row.is_empty() && KEY_COLUMN + row.len() + 1 + word.len() > width {
                rows.push(word.to_string());
            } else {
                if !row.is_empty() {
                    row.push(' ');
                }
                row.push_str(word);
            }
        }
        rows.into_iter()
            .enumerate()
            .map(|(i, row)| {
                let label = if i == 0 { keys } else { "" };
                Line::from(vec![
                    Span::styled(
                        format!("  {label:<w$}", w = KEY_COLUMN - 2),
                        Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(row, Style::default().fg(pal.text_primary)),
                ])
            })
            .collect()
    };

    let lines: Vec<Line> = [
        heading("Moving around", pal.mint),
        key("1 - 6 / Tab", "Switch views (Home, Tasks, Files, Review, Plan, Security)"),
        key("Up/Dn / j/k", "Move selection (or scroll the details panel)"),
        key("g/G / Home/End", "Jump to the top or bottom"),
        key("Ctrl+U / Ctrl+D", "Scroll half-page up / down"),
        key("Enter / i", "Open the details panel / show or hide it"),
        key("/ / Esc", "Filter list / Esc steps back (never quits at root)"),
        key("Ctrl+P / :", "Search every command"),
        key("z / L", "Pause/resume live updates / open Message Log"),
        key("m", "Toggle mouse capture (OFF by default for text copy)"),
        vec![Line::from("")],
        heading("Working with tasks", pal.blue),
        key("s", "Copy the starter prompt to paste into an AI tool"),
        key("T", "Copy the prompt that hands over the mastermind role"),
        key("O", "Answer a request to take over as mastermind"),
        key("y", "Copy a short summary of the task"),
        key("r", "Start a stuck task over (y confirms)"),
        key("l / R", "In Files: lock or unlock / re-index the code"),
        key("Space / h", "In Files: open or close a folder / go to its parent"),
        key("[ / ]", "In Review: previous / next change"),
        key("M / X", "In Review: merge (y confirms) / send back with notes"),
        key("c / e", "In Security: check now / ignore a finding, or stop ignoring it"),
        key("p", "Switch project"),
        vec![Line::from("")],
        heading("Options when starting gary tui", pal.mint),
        key("--ascii", "Plain characters only"),
        key("--reduced-motion", "No animation"),
        key("--no-color", "No colors (or set NO_COLOR=1)"),
    ]
    .concat();

    let last = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_sub(area.height.saturating_sub(2));
    let block = theme::modal_block("Keyboard shortcuts (Up/Dn to scroll, Esc to close)", cfg);
    let para = Paragraph::new(lines).block(block);
    frame.render_widget(para.scroll((scroll.min(last), 0)), area);
    last
}
