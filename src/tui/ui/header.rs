use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::core::sessions::Role;
use crate::tui::anim;
use crate::tui::app::{AppState, Tab};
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
        .filter(|s| s.role == Role::Worker && matches!(s.status.as_str(), "coding" | "testing"))
        .count();
    let has_active = active_workers > 0
        || app
            .snapshot
            .sessions
            .iter()
            .any(|s| matches!(s.status.as_str(), "coding" | "testing"));
    let col_count = app.snapshot.collisions.len();
    let snail = anim::snail_header_frame(app.tick_count, has_active, col_count > 0);
    let wave = anim::heartbeat_wave(app.tick_count, active_workers);

    let (_, hat_icon) = app.snapshot.pet.current_hat();
    let hat_str = if hat_icon.is_empty() {
        String::new()
    } else {
        format!("{hat_icon} ")
    };
    let watch_pill = if app.snapshot.workflow_config.review_mode == "auto_watch" {
        (" WATCH ", theme::ACCENT_MAGENTA)
    } else {
        (" HIL ", theme::ACCENT_MINT)
    };

    let mut top_spans = vec![
        Span::styled(
            format!(" {snail} "),
            Style::default()
                .fg(theme::ACCENT_MINT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "G.A.R.Y. ",
            Style::default()
                .fg(theme::ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("({} · {}) ", app.store.paths.mode, repo_name),
            theme::muted_style(),
        ),
        Span::styled(
            format!("{wave} "),
            Style::default().fg(if has_active {
                theme::ACCENT_GREEN
            } else {
                theme::TEXT_DIM
            }),
        ),
        Span::styled(
            format!(" {hat_str}Gary Lv.{} ", app.snapshot.pet.level),
            Style::default().fg(theme::ACCENT_PINK),
        ),
        Span::styled(
            watch_pill.0,
            Style::default()
                .fg(watch_pill.1)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    if col_count > 0 {
        top_spans.push(Span::styled(
            format!(" ⚠ {col_count} collision(s) "),
            Style::default()
                .fg(theme::ACCENT_RED)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        top_spans.push(Span::styled(
            " ✓ clear ",
            Style::default().fg(theme::ACCENT_GREEN),
        ));
    }

    let mut tab_spans = vec![Span::raw(" ")];
    for (idx, t) in Tab::ALL.iter().enumerate() {
        if idx > 0 {
            tab_spans.push(Span::styled("  ", theme::dim_style()));
        }
        if *t == app.tab {
            tab_spans.push(Span::styled(
                format!(" {} ", t.title()),
                theme::active_tab_style(),
            ));
        } else {
            tab_spans.push(Span::styled(format!(" {} ", t.title()), theme::muted_style()));
        }
    }

    let mut lines = vec![Line::from(top_spans), Line::from(tab_spans)];
    if app.filter_active || !app.filter_text.is_empty() {
        lines.push(Line::from(vec![
            Span::styled(
                " /filter: ",
                Style::default()
                    .fg(theme::ACCENT_AMBER)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(&app.filter_text, Style::default().fg(theme::TEXT_PRIMARY)),
            if app.filter_active {
                Span::styled("█", Style::default().fg(theme::ACCENT_CYAN))
            } else {
                Span::styled(" (Esc to clear)", theme::dim_style())
            },
        ]));
    }

    let para = Paragraph::new(lines).style(theme::header_style());
    frame.render_widget(para, area);
}
