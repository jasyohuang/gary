use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::app::{AppState, NoticeKind, Tab};
use crate::tui::theme;

/// Render the 1-line status / hint bar, prioritizing sticky errors and fitting
/// context-sensitive key hints inside `area.width` with `? help` always preserved.
pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();

    if let Some(notice) = app.active_notice_display() {
        let (prefix, fg, suffix) = match notice.kind {
            NoticeKind::Success => (g.ok, pal.green, ""),
            NoticeKind::Warning => (g.warn, pal.amber, "  [Esc dismiss]"),
            NoticeKind::Error => (g.err, pal.red, "  [Esc dismiss]"),
            NoticeKind::Info => (g.active, pal.cyan, ""),
        };
        let suffix_w = theme::cell_width(suffix);
        let prefix_w = theme::cell_width(prefix) + 2;
        let msg_budget = (area.width as usize).saturating_sub(prefix_w + suffix_w + 1);
        let text = theme::truncate_end(&notice.text, msg_budget, cfg.ascii);
        let line = Line::from(vec![
            Span::styled(
                format!(" {prefix} "),
                Style::default().fg(fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(text, Style::default().fg(pal.text_primary)),
            Span::styled(suffix, theme::muted_style_cfg(cfg)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    let pairs = footer_pairs(app);
    let line = fit_footer_line(&pairs, area.width as usize, cfg);
    frame.render_widget(Paragraph::new(line), area);
}

pub fn footer_pairs(app: &AppState) -> Vec<(&'static str, &'static str)> {
    let mut pairs: Vec<(&'static str, &'static str)> = vec![("q", "quit")];
    if app.inspector_focused {
        pairs.push(("Esc", "list"));
        pairs.push(("j/k", "scroll"));
        if app.tab == Tab::Gate {
            pairs.push(("[/]", "hunk"));
        }
    } else {
        match app.tab {
            Tab::Pulse => {
                pairs.push(("f/P/H", "pet"));
                pairs.push(("T", "takeover"));
                pairs.push(("z", if app.paused { "resume" } else { "pause" }));
                pairs.push(("p", "repo"));
                pairs.push(("Enter", "inspect"));
            }
            Tab::Board => {
                pairs.push(("s", "prompt"));
                pairs.push(("y", "brief"));
                pairs.push(("r", "rethink"));
                pairs.push(("Enter", "inspect"));
            }
            Tab::Radar => {
                pairs.push(("Space/h", "fold"));
                pairs.push(("l", "lock"));
                pairs.push(("R", "reindex"));
                pairs.push(("Enter", "open"));
            }
            Tab::Gate => {
                pairs.push(("M", "merge"));
                pairs.push(("X", "reject"));
                pairs.push(("[/]", "hunk"));
                pairs.push(("Enter", "diff"));
            }
            Tab::Plan => {
                pairs.push(("s", "prompt"));
                pairs.push(("y", "brief"));
                pairs.push(("r", "rethink"));
                pairs.push(("Enter", "inspect"));
            }
        }
        pairs.push(("/", "filter"));
    }
    pairs.push(("Ctrl+P", "cmd"));
    pairs.push(("L", "log"));
    pairs.push(("?", "help"));
    pairs
}

/// Drop lower-priority middle hints from the right until the rendered width
/// fits `max_width`, always keeping the first item (`q quit`) and last (`? help`).
pub fn fit_footer_line(
    pairs: &[(&'static str, &'static str)],
    max_width: usize,
    cfg: &theme::TuiConfig,
) -> Line<'static> {
    let pal = cfg.palette();
    let g = cfg.glyphs();

    let mut active: Vec<(&str, &str)> = pairs.to_vec();
    let measure = |items: &[(&str, &str)]| -> usize {
        if items.is_empty() {
            return 0;
        }
        let sep_w = theme::cell_width(g.sep);
        let mut total = 1usize; // leading space
        for (i, (k, d)) in items.iter().enumerate() {
            if i > 0 {
                total += sep_w;
            }
            total += theme::cell_width(k) + 1 + theme::cell_width(d);
        }
        total
    };

    while active.len() > 2 && measure(&active) > max_width {
        let drop_idx = active.len() - 2; // preserve final `(? help)`
        active.remove(drop_idx);
    }

    let mut spans = vec![Span::raw(" ")];
    for (i, (k, desc)) in active.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(g.sep, theme::muted_style_cfg(cfg)));
        }
        spans.push(Span::styled(
            (*k).to_string(),
            Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!(" {desc}"),
            theme::muted_style_cfg(cfg),
        ));
    }
    Line::from(spans)
}
