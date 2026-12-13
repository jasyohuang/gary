use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use crate::tui::theme::{self, TuiConfig};
use crate::tui::ui::modal::centered_rect;

pub fn render(frame: &mut Frame, size: Rect, cfg: &TuiConfig) {
    let pal = cfg.palette();
    let area = centered_rect(80, 84, size);
    frame.render_widget(Clear, area);

    let key = |k: &'static str, desc: &'static str| {
        Line::from(vec![
            Span::styled(
                format!("  {k:<15}"),
                Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
            ),
            Span::styled(desc, Style::default().fg(pal.text_primary)),
        ])
    };

    let lines = vec![
        Line::from(Span::styled(
            "Navigation & Layout",
            Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
        )),
        key("1 - 5 / Tab", "Switch views (Pulse, Board, Radar, Gate, Plan)"),
        key("Up/Dn / j/k", "Move selection (or scroll focused inspector)"),
        key("g/G / Home/End", "Jump to top or bottom of list/inspector"),
        key("Ctrl+U / Ctrl+D", "Scroll half-page up / down"),
        key("Enter / i", "Focus/drill into Inspector drawer / toggle drawer"),
        key("/ / Esc", "Filter list / Esc steps back (never quits at root)"),
        key("Ctrl+P / :", "Open fuzzy Command Palette"),
        key("z / L", "Pause/resume live updates / open Message Log"),
        key("m", "Toggle mouse capture (OFF by default for text copy)"),
        Line::from(""),
        Line::from(Span::styled(
            "Orchestration & Starter Prompts",
            Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
        )),
        key("s", "Copy ready-to-paste Worker Starter Prompt (OSC 52)"),
        key("T", "Copy Mastermind Takeover Prompt (OSC 52)"),
        key("O", "Review pending Mastermind overtake request [y/N]"),
        key("y", "Copy compact Handoff Brief (OSC 52)"),
        key("r", "Rethink stalled task (y confirms; Enter/Esc cancels)"),
        key("l / R", "Lock file or folder in Radar / Re-index CodeGraph"),
        key("Space / h", "Expand/fold folder or jump to parent in Radar tree"),
        key("[ / ]", "Jump to prev / next diff hunk in Gate"),
        key("M / X", "Merge (y confirms) or Reject task in Gate"),
        key("p", "Switch repository in Global mode"),
        Line::from(""),
        Line::from(Span::styled(
            "Gary the Snail Pet",
            Style::default().fg(pal.pink).add_modifier(Modifier::BOLD),
        )),
        key("f / P / H", "Feed Gary (+XP) / Pet Gary / Cycle unlocked hats"),
        Line::from(""),
        Line::from(Span::styled(
            "Flags: --ascii, --reduced-motion, --no-color (or NO_COLOR=1). Press Esc or ? to close.",
            theme::muted_style_cfg(cfg),
        )),
    ];

    let block = theme::modal_block("G.A.R.Y. Keyboard Shortcuts", cfg);
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: false });
    frame.render_widget(para, area);
}
