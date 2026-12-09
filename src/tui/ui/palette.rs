use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};

use crate::tui::app::{PALETTE_ITEMS, PaletteItem, fuzzy_score};
use crate::tui::theme;
use crate::tui::ui::modal::centered_rect;

pub fn filtered_palette_items(query: &str) -> Vec<&'static PaletteItem> {
    let mut scored: Vec<(i64, &'static PaletteItem)> = PALETTE_ITEMS
        .iter()
        .filter_map(|item| fuzzy_score(query, item.label).map(|s| (s, item)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(b.1.label)));
    scored.into_iter().map(|(_, item)| item).collect()
}

pub fn render(frame: &mut Frame, area: Rect, query: &str, selected: usize) {
    let popup = centered_rect(70, 60, area);
    frame.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Command Palette (Esc to close) ")
        .borders(Borders::ALL)
        .border_type(theme::BORDER_TYPE)
        .border_style(theme::border_style(true));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let input = Paragraph::new(Line::from(vec![
        Span::styled("> ", Style::default().fg(theme::ACCENT_CYAN)),
        Span::styled(query, Style::default().fg(theme::TEXT_PRIMARY)),
        Span::styled("_", Style::default().fg(theme::ACCENT_CYAN)),
    ]))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_type(theme::BORDER_TYPE)
            .border_style(theme::border_style(false)),
    );
    frame.render_widget(input, chunks[0]);

    let matches = filtered_palette_items(query);
    let items: Vec<ListItem> = matches
        .iter()
        .map(|it| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("[{:^6}] ", it.shortcut),
                    Style::default().fg(theme::ACCENT_AMBER).add_modifier(Modifier::BOLD),
                ),
                Span::styled(it.label, Style::default().fg(theme::TEXT_PRIMARY)),
            ]))
        })
        .collect();

    let list = List::new(items).highlight_style(theme::selected_row_style());
    let mut state = ListState::default();
    if !matches.is_empty() {
        state.select(Some(selected.min(matches.len() - 1)));
    }
    frame.render_stateful_widget(list, chunks[1], &mut state);
}
