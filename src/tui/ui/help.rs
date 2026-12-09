use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::tui::theme;
use crate::tui::ui::modal::centered_rect;

pub fn render(frame: &mut Frame, area: Rect) {
    let popup = centered_rect(72, 72, area);
    frame.render_widget(Clear, popup);

    let rows = [
        ("1..4 / Tab / <- ->", "Switch between Pulse, Board, Radar, and Gate tabs"),
        ("j/k or Up/Down", "Move list selection (or scroll inspector when focused)"),
        ("PgUp / PgDn", "Scroll inspector or Gate diff preview"),
        ("Enter / Esc", "Focus inspector drawer / close modal or focus"),
        ("i", "Toggle inspector drawer"),
        ("/", "Filter current list"),
        ("Ctrl+P or :", "Open fuzzy Command Palette"),
        ("p", "Open repository Project Switcher (global/local registry)"),
        ("y", "Copy Markdown handoff brief for selected task (OSC 52)"),
        ("r", "Rethink selected task (capture diff/error, stash, reset to ready)"),
        ("l", "Toggle human module lock in Radar"),
        ("R", "Refresh & re-index CodeGraph"),
        ("M / X", "In Gate: Merge to main / Reject review task"),
        ("m", "Toggle mouse capture (OFF by default for native selection)"),
        ("? / q", "Toggle help / Quit"),
    ];

    let mut lines = vec![
        Line::from(Span::styled(
            "G.A.R.Y. Keyboard Shortcuts",
            Style::default()
                .fg(theme::ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];

    for (k, desc) in rows {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{k:<20} "),
                Style::default().fg(theme::ACCENT_AMBER).add_modifier(Modifier::BOLD),
            ),
            Span::styled(desc, Style::default().fg(theme::TEXT_PRIMARY)),
        ]));
    }

    let block = Block::default()
        .title(" Help (Esc / ? to close) ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    frame.render_widget(para, popup);
}
