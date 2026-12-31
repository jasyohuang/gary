use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap,
};

use crate::security::Finding;
use crate::tui::app::{AppState, split_main_layout};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    let cfg = &app.config;
    let pal = cfg.palette();
    let found = app.filtered_findings();

    let (list_area, insp_area) = if area.width >= 80 {
        split_main_layout(area, app.show_inspector)
    } else if app.inspector_focused && app.show_inspector {
        (Rect::default(), Some(area))
    } else {
        (area, None)
    };

    if list_area.width > 0 && list_area.height > 0 {
        let focused = !app.inspector_focused;
        let pos = if found.is_empty() {
            "0".to_string()
        } else {
            format!("{}/{}", app.selected_security + 1, found.len())
        };
        let block = theme::panel_block(&format!("Problems ({pos})"), focused, cfg);
        if found.is_empty() {
            let checked = app.snapshot.security.as_ref().is_some_and(|s| s.scanned_at.is_some());
            let text = if checked {
                "No open problems in what Gary can check."
            } else {
                "Not checked yet. Press c to check this project. Nothing leaves your computer."
            };
            let para = Paragraph::new(Span::styled(text, theme::muted_style_cfg(cfg)));
            frame.render_widget(para.block(block).wrap(Wrap { trim: true }), list_area);
        } else {
            let width = list_area.width.saturating_sub(4) as usize;
            let items: Vec<ListItem> = found
                .iter()
                .map(|f| {
                    let (label, style) = mark(f, app);
                    let title = theme::truncate_end(&f.title, width.saturating_sub(12).max(8), cfg.ascii);
                    ListItem::new(Line::from(vec![
                        Span::styled(format!("{label:<11} "), style),
                        Span::styled(title, Style::default().fg(pal.text_primary)),
                    ]))
                })
                .collect();
            let list = List::new(items).block(block).highlight_style(theme::selection_style(focused, cfg));
            let mut state = ListState::default();
            state.select(Some(app.selected_security.min(found.len() - 1)));
            frame.render_stateful_widget(list, list_area, &mut state);
        }
    }

    let Some(insp) = insp_area else { return };
    let mut lines: Vec<Line> = Vec::new();
    if let Some(f) = found.get(app.selected_security) {
        lines.extend(details(f, app));
        lines.push(Line::from(""));
    }
    lines.extend(checked(app));
    let total = lines.len();
    let para = Paragraph::new(lines)
        .block(theme::panel_block("Details", app.inspector_focused, cfg))
        .wrap(Wrap { trim: false })
        .scroll((app.inspector_scroll, 0));
    frame.render_widget(para, insp);
    if total > insp.height.saturating_sub(2) as usize {
        let mut state = ScrollbarState::new(total).position(app.inspector_scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::default().orientation(ScrollbarOrientation::VerticalRight),
            insp.inner(Margin { vertical: 1, horizontal: 0 }),
            &mut state,
        );
    }
}

fn mark(f: &Finding, app: &AppState) -> (&'static str, Style) {
    let pal = app.config.palette();
    if f.ignored_reason.is_some() {
        ("Ignored", theme::muted_style_cfg(&app.config))
    } else {
        let color = if f.is_blocking() { pal.red } else { pal.amber };
        (f.severity.label(), Style::default().fg(color).add_modifier(Modifier::BOLD))
    }
}

fn details(f: &Finding, app: &AppState) -> Vec<Line<'static>> {
    let cfg = &app.config;
    let pal = cfg.palette();
    let muted = theme::muted_style_cfg(cfg);
    let (label, style) = mark(f, app);
    let mut lines = vec![
        Line::from(Span::styled(f.title.clone(), Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD))),
        Line::from(vec![Span::styled(label, style), Span::styled(format!("  {}", f.place()), muted)]),
        Line::from(""),
    ];
    if !f.snippet.is_empty() {
        lines.push(Line::from(Span::styled(f.snippet.clone(), Style::default().fg(pal.text_primary))));
        lines.push(Line::from(""));
    }
    let mut fact = |name: &'static str, text: String| {
        if !text.is_empty() {
            lines.push(Line::from(vec![Span::styled(name, muted), Span::raw(text)]));
        }
    };
    fact("Why: ", f.why.clone());
    fact("Fix: ", f.fix.clone());
    fact("Ignored because: ", f.ignored_reason.clone().unwrap_or_default());
    fact("From: ", match (&f.task_id, f.from_before) {
        (Some(task), _) => format!("task {task}"),
        (None, true) => "before Gary's first check".to_string(),
        (None, false) => String::new(),
    });
    fact("ID: ", f.finding_id.clone());
    lines
}

fn checked(app: &AppState) -> Vec<Line<'static>> {
    let cfg = &app.config;
    let (pal, g) = (cfg.palette(), cfg.glyphs());
    let Some(seen) = &app.snapshot.security else { return Vec::new() };
    let heading = |text: &'static str| {
        Line::from(Span::styled(text, Style::default().fg(pal.mint).add_modifier(Modifier::BOLD)))
    };
    let mut lines = vec![heading("What was checked")];
    for c in &seen.checks {
        let (mark, color) = match c.state.as_str() {
            "ok" => (g.ok, pal.green),
            "partial" => (g.warn, pal.amber),
            _ => ("-", pal.text_muted),
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{mark} "), Style::default().fg(color)),
            Span::styled(format!("{}: ", c.title), Style::default().fg(pal.text_primary)),
            Span::styled(c.detail.clone(), theme::muted_style_cfg(cfg)),
        ]));
    }
    if !seen.needs.is_empty() {
        lines.push(Line::from(""));
        lines.push(heading("What this app must protect"));
        lines.extend(seen.needs.iter().map(|n| Line::from(format!("- {n}"))));
    }
    lines
}
