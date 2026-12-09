use std::sync::OnceLock;

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(ThemeSet::load_defaults)
}

/// Highlight a unified diff string using `syntect` ("Diff" syntax) and convert
/// styled tokens into `ratatui::text::Line`s with `Color::Rgb`.
pub fn highlight_diff(diff_text: &str) -> Vec<Line<'static>> {
    if diff_text.trim().is_empty() {
        return vec![Line::from(Span::styled(
            "(no diff changes)",
            Style::default().fg(Color::Rgb(130, 138, 152)),
        ))];
    }

    let ss = syntax_set();
    let ts = theme_set();
    let syntax = ss
        .find_syntax_by_name("Diff")
        .unwrap_or_else(|| ss.find_syntax_plain_text());
    let theme = ts
        .themes
        .get("base16-ocean.dark")
        .or_else(|| ts.themes.values().next())
        .expect("syntect ships default themes");

    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut lines = Vec::new();

    for raw_line in LinesWithEndings::from(diff_text) {
        let display_line = raw_line.trim_end_matches(['\r', '\n']);
        match highlighter.highlight_line(raw_line, ss) {
            Ok(ranges) => {
                let mut spans = Vec::with_capacity(ranges.len());
                for (style, text) in ranges {
                    let clean = text.trim_end_matches(['\r', '\n']);
                    if clean.is_empty() {
                        continue;
                    }
                    let fg = Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b);
                    spans.push(Span::styled(clean.to_string(), Style::default().fg(fg)));
                }
                if spans.is_empty() {
                    lines.push(Line::from(""));
                } else {
                    lines.push(Line::from(spans));
                }
            }
            Err(_) => {
                lines.push(Line::from(display_line.to_string()));
            }
        }
    }

    lines
}
