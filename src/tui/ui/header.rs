use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::tui::anim;
use crate::tui::app::{AppState, CollisionSeverity, Tab};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let repo_name = app
        .store
        .paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo");

    let active_workers = app
        .snapshot
        .sessions
        .iter()
        .filter(|s| matches!(s.status.as_str(), "coding" | "testing"))
        .count();
    let collision_count = app.snapshot.collisions.len();
    let snail = anim::snail_header_frame(app.tick_count, active_workers > 0, collision_count > 0);
    let wave = anim::heartbeat_wave(app.tick_count, active_workers);

    let mut spans = vec![
        Span::styled(
            snail,
            Style::default().fg(theme::ACCENT_CYAN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " G.A.R.Y. ",
            Style::default().fg(theme::TEXT_PRIMARY).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("[{}] ", app.store.paths.mode),
            Style::default().fg(theme::TEXT_MUTED),
        ),
        Span::styled(
            format!("{repo_name}  "),
            Style::default().fg(theme::ACCENT_BLUE),
        ),
    ];

    for (idx, t) in Tab::ALL.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(" · ", theme::dim_style()));
        }
        if *t == app.tab {
            spans.push(Span::styled(
                t.title(),
                Style::default()
                    .fg(theme::ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else {
            spans.push(Span::styled(t.title(), theme::muted_style()));
        }
    }

    spans.push(Span::raw("  "));
    spans.push(Span::styled(
        wave,
        Style::default().fg(if active_workers > 0 {
            theme::ACCENT_GREEN
        } else {
            theme::TEXT_DIM
        }),
    ));

    if collision_count > 0 {
        let has_red = app
            .snapshot
            .collisions
            .iter()
            .any(|c| c.severity == CollisionSeverity::Red);
        let color = if has_red {
            theme::ACCENT_RED
        } else {
            theme::ACCENT_AMBER
        };
        let flash = if app.tick_count.is_multiple_of(2) {
            Modifier::BOLD | Modifier::REVERSED
        } else {
            Modifier::BOLD
        };
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            format!(" ! {collision_count} "),
            Style::default().fg(color).add_modifier(flash),
        ));
    }

    let mut lines = vec![Line::from(spans)];
    if app.filter_active || !app.filter_text.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("filter: ", theme::muted_style()),
            Span::styled(&app.filter_text, Style::default().fg(theme::ACCENT_CYAN)),
            if app.filter_active {
                Span::styled("_", Style::default().fg(theme::ACCENT_CYAN))
            } else {
                Span::raw("")
            },
        ]));
    }

    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(false));
    let para = Paragraph::new(lines).block(block);
    frame.render_widget(para, area);
}
