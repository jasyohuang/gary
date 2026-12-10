use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::anim;
use crate::tui::app::{AppState, Tab};
use crate::tui::theme;

pub fn render(frame: &mut Frame, area: Rect, app: &AppState) {
    if let Some(toast) = app.active_toast() {
        let sparkle = anim::toast_sparkle(app.tick_count);
        let line = Line::from(vec![
            Span::styled(
                format!(" {sparkle} "),
                Style::default()
                    .fg(theme::ACCENT_MINT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(toast, Style::default().fg(theme::TEXT_PRIMARY)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    let extra = match app.tab {
        Tab::Pulse => "f:feed  P:pet  H:hat  p:project  ",
        Tab::Board => "s:starter-prompt  y:brief  r:rethink  ",
        Tab::Radar => "l:lock  R:reindex  ",
        Tab::Gate => "M:merge  X:reject  ",
    };

    let line = Line::from(vec![
        Span::styled(
            " 1-4",
            Style::default()
                .fg(theme::ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(":tabs  ", theme::muted_style()),
        Span::styled(extra, Style::default().fg(theme::ACCENT_MINT)),
        Span::styled("Ctrl+P:cmd  /:filter  ?:help  q:quit", theme::dim_style()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}
