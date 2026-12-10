use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::tui::theme;
use crate::tui::ui::modal::centered_rect;

pub fn render(frame: &mut Frame, size: Rect) {
    let area = centered_rect(76, 80, size);
    frame.render_widget(Clear, area);

    let key = |k: &'static str, desc: &'static str| {
        Line::from(vec![
            Span::styled(
                format!("  {k:<14}"),
                Style::default()
                    .fg(theme::ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(desc, Style::default().fg(theme::TEXT_PRIMARY)),
        ])
    };

    let lines = vec![
        Line::from(Span::styled(
            "Navigation & Layout",
            Style::default()
                .fg(theme::ACCENT_MINT)
                .add_modifier(Modifier::BOLD),
        )),
        key("1 - 4 / Tab", "Switch views (Pulse · Board · Radar · Gate)"),
        key("Up/Dn / j/k", "Move selection (or scroll inspector when focused)"),
        key("Enter / i", "Focus/toggle Inspector drawer"),
        key("/ / Esc", "Filter list / clear filter"),
        key("Ctrl+P / :", "Open fuzzy Command Palette"),
        key("m", "Toggle mouse capture (OFF by default for text selection)"),
        Line::from(""),
        Line::from(Span::styled(
            "Orchestration & Starter Prompts",
            Style::default()
                .fg(theme::ACCENT_BLUE)
                .add_modifier(Modifier::BOLD),
        )),
        key("s", "Copy ready-to-paste Worker Starter Prompt (OSC 52)"),
        key("y", "Copy compact Handoff Brief (OSC 52)"),
        key("r", "Rethink stalled task (capture attempt + reset worktree)"),
        key("l", "Toggle human module lock in [3 Radar]"),
        key("R", "Re-index CodeGraph AST"),
        key("M / X", "Approve/Merge or Reject task in [4 Gate]"),
        key("p", "Switch repository in Global mode"),
        Line::from(""),
        Line::from(Span::styled(
            "Gary the Snail Pet",
            Style::default()
                .fg(theme::ACCENT_PINK)
                .add_modifier(Modifier::BOLD),
        )),
        key("f / P / H", "Feed Gary (+XP) / Pet Gary / Cycle unlocked hats"),
        Line::from(""),
        Line::from(Span::styled(
            "Press Esc or ? to close.",
            theme::muted_style(),
        )),
    ];

    let block = Block::default()
        .title(" G.A.R.Y. Keyboard Shortcuts ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: false });
    frame.render_widget(para, area);
}
