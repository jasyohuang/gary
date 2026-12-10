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
                    .fg(theme::ACCENT_GREEN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(toast, Style::default().fg(theme::TEXT_PRIMARY)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    let tab_hints = match app.tab {
        Tab::Pulse => "p:projects  y:copy brief  r:rethink",
        Tab::Board => "y:copy brief  r:rethink  Enter:inspect",
        Tab::Radar => "l:lock/unlock  R:reindex  /:filter",
        Tab::Gate => "M:merge  X:reject  PgUp/Dn:scroll diff",
    };
    let mouse_label = if app.mouse_enabled { "m:mouse(on)" } else { "m:mouse(off)" };
    let text = format!(
        "1-4/Tab:tabs  j/k:move  /:filter  Ctrl+P:palette  {tab_hints}  {mouse_label}  ?:help  q:quit"
    );
    let line = Line::from(Span::styled(text, theme::muted_style()));
    frame.render_widget(Paragraph::new(line), area);
}
