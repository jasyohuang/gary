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
    let cfg = &app.config;
    let pal = cfg.palette();
    let g = cfg.glyphs();

    let repo_name = app
        .store
        .paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo");
    let repo_short = theme::truncate_end(repo_name, (area.width / 3).max(12) as usize, cfg.ascii);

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
    let snail = anim::snail_header_frame_cfg(app.tick_count, has_active, col_count > 0, cfg);

    let watch_label = if app.snapshot.workflow_config.review_mode == "auto_watch" {
        if area.width < 90 {
            ("watch", pal.magenta)
        } else {
            ("auto-watch", pal.magenta)
        }
    } else {
        ("manual", pal.mint)
    };

    let mut top_spans = vec![
        Span::styled(
            format!(" {snail} "),
            Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "G.A.R.Y. ",
            Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{repo_short} ({}) ", app.store.paths.mode),
            theme::muted_style_cfg(cfg),
        ),
    ];

    if area.width >= 76 {
        let wave = if cfg.ascii || cfg.reduced_motion {
            String::new()
        } else {
            format!(
                "{} ",
                anim::heartbeat_wave(anim::effective_tick(app.tick_count, cfg), active_workers)
            )
        };
        if !wave.is_empty() {
            top_spans.push(Span::styled(
                wave,
                Style::default().fg(if has_active { pal.green } else { pal.text_muted }),
            ));
        }
        top_spans.push(Span::styled(
            format!("{} ", watch_label.0),
            Style::default().fg(watch_label.1).add_modifier(Modifier::BOLD),
        ));
    }

    if app.paused {
        let pend = if app.pending_updates > 0 {
            format!("PAUSED(+{}) ", app.pending_updates)
        } else {
            "PAUSED ".to_string()
        };
        top_spans.push(Span::styled(
            pend,
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        ));
    }

    if app.snapshot.pending_takeover.is_some() {
        top_spans.push(Span::styled(
            format!("{} TAKEOVER(O) ", g.warn),
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        ));
    }

    if col_count > 0 {
        top_spans.push(Span::styled(
            format!("{} {col_count} col ", g.warn),
            Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
        ));
    } else {
        top_spans.push(Span::styled(
            format!("{} clear ", g.ok),
            Style::default().fg(pal.green),
        ));
    }

    if area.width >= 96 {
        top_spans.push(Span::styled(
            format!("Gary Lv.{} ", app.snapshot.pet.level),
            Style::default().fg(pal.pink),
        ));
    }

    let tab_line = if area.width < 64 {
        let active_idx = Tab::ALL.iter().position(|t| *t == app.tab).unwrap_or(0) + 1;
        Line::from(vec![
            Span::raw(" "),
            Span::styled(
                format!("{} {} {}", g.chev_l, app.tab.title(), g.chev_r),
                theme::tab_active_style(cfg),
            ),
            Span::styled(
                format!(" ({active_idx}/{})  Tab:next", Tab::ALL.len()),
                theme::muted_style_cfg(cfg),
            ),
        ])
    } else {
        let mut tab_spans = vec![Span::raw(" ")];
        for (idx, t) in Tab::ALL.iter().enumerate() {
            if idx > 0 {
                tab_spans.push(Span::styled(g.sep, theme::muted_style_cfg(cfg)));
            }
            if *t == app.tab {
                tab_spans.push(Span::styled(
                    format!(" {} ", t.title()),
                    theme::tab_active_style(cfg),
                ));
            } else {
                tab_spans.push(Span::styled(format!(" {} ", t.title()), theme::muted_style_cfg(cfg)));
            }
        }
        Line::from(tab_spans)
    };

    let mut lines = vec![Line::from(top_spans), tab_line];
    if app.filter_active || !app.filter_text.is_empty() {
        let shown = app.current_list_len();
        lines.push(Line::from(vec![
            Span::styled(
                " /filter: ",
                Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
            ),
            Span::styled(&app.filter_text, Style::default().fg(pal.text_primary)),
            Span::styled(
                if app.filter_active {
                    format!("  ({shown} shown, Enter/Esc)")
                } else {
                    format!("  ({shown} shown, Esc clear)")
                },
                theme::muted_style_cfg(cfg),
            ),
        ]));
    }

    let para = Paragraph::new(lines).style(theme::header_style());
    frame.render_widget(para, area);

    if app.filter_active && area.height >= 3 {
        let prefix_w = " /filter: ".len() as u16;
        let text_w = theme::cell_width(&app.filter_text) as u16;
        let max_x = area.right().saturating_sub(1);
        frame.set_cursor_position((area.x.saturating_add(prefix_w + text_w).min(max_x), area.y + 2));
    }
}
