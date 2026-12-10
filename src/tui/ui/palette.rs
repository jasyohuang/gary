use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};

use crate::tui::app::{PALETTE_ITEMS, PaletteItem, fuzzy_score};
use crate::tui::theme::{self, TuiConfig};
use crate::tui::ui::modal::centered_rect;

pub fn filtered_palette_items(query: &str) -> Vec<&'static PaletteItem> {
    let mut scored: Vec<(i64, &'static PaletteItem)> = PALETTE_ITEMS
        .iter()
        .filter_map(|item| fuzzy_score(query, item.label).map(|s| (s, item)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(b.1.label)));
    scored.into_iter().map(|(_, item)| item).collect()
}

pub fn render(frame: &mut Frame, area: Rect, query: &str, selected: usize, cfg: &TuiConfig) {
    let pal = cfg.palette();
    let popup = centered_rect(76, 62, area);
    frame.render_widget(Clear, popup);

    let block = theme::modal_block("Command Palette (Esc to close)", cfg);
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(inner);

    let matches = filtered_palette_items(query);
    let count_lbl = format!("  ({}/{})", matches.len(), PALETTE_ITEMS.len());

    let input = Paragraph::new(Line::from(vec![
        Span::styled("> ", Style::default().fg(pal.cyan)),
        Span::styled(query, Style::default().fg(pal.text_primary)),
        Span::styled(count_lbl, theme::muted_style_cfg(cfg)),
    ]))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(pal.border_muted)),
    );
    frame.render_widget(input, chunks[0]);

    let items: Vec<ListItem> = matches
        .iter()
        .map(|it| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("[{:^6}] ", it.shortcut),
                    Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
                ),
                Span::styled(it.label, Style::default().fg(pal.text_primary)),
            ]))
        })
        .collect();

    let list = List::new(items).highlight_style(theme::selection_style(true, cfg));
    let mut state = ListState::default();
    if !matches.is_empty() {
        state.select(Some(selected.min(matches.len() - 1)));
    }
    frame.render_stateful_widget(list, chunks[1], &mut state);

    if chunks[0].width >= 4 {
        let cursor_x = chunks[0]
            .x
            .saturating_add(2 + theme::cell_width(query) as u16)
            .min(chunks[0].right().saturating_sub(1));
        frame.set_cursor_position((cursor_x, chunks[0].y));
    }
}
