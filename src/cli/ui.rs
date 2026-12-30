//! Colored output and keyboard-driven questions for commands a person runs in a terminal.
//!
//! Colors are the terminal's own 16, so text stays readable on light and dark backgrounds.
//! Pipes, scripts and `TERM=dumb` never get this output: check [`output_is_rich`] and
//! [`input_is_rich`] first and fall back to plain lines.

use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::{cursor, execute, terminal};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::store::paths::gary_home_dir;
use crate::tui::theme::{ColorMode, TuiConfig};

/// Width of the name column in [`fact`] lines.
const LABEL_WIDTH: usize = 16;

/// Whether stdout is a terminal that can show colors and move the cursor.
pub fn output_is_rich() -> bool {
    io::stdout().is_terminal() && terminal_is_capable()
}

/// Whether questions can be answered with the arrow keys.
pub fn input_is_rich() -> bool {
    io::stdin().is_terminal() && output_is_rich()
}

#[cfg(windows)]
fn terminal_is_capable() -> bool {
    std::env::var_os("TERM").is_none_or(|t| t != "dumb")
        && crossterm::ansi_support::supports_ansi()
}

#[cfg(not(windows))]
fn terminal_is_capable() -> bool {
    std::env::var_os("TERM").is_some_and(|t| !t.is_empty() && t != "dumb")
}

// ---------------------------------------------------------------------------
// Look
// ---------------------------------------------------------------------------

pub fn plain() -> Style {
    Style::default()
}
pub fn bold() -> Style {
    Style::default().bold()
}
pub fn dim() -> Style {
    Style::default().dim()
}
pub fn accent() -> Style {
    Style::default().fg(Color::Cyan)
}
pub fn good() -> Style {
    Style::default().fg(Color::Green)
}
pub fn bad() -> Style {
    Style::default().fg(Color::Red)
}
pub fn warn() -> Style {
    Style::default().fg(Color::Yellow)
}

/// Symbols and color support of the current terminal.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub color: bool,
    pub ascii: bool,
    pub motion: bool,
}

impl Look {
    pub fn from_env() -> Self {
        let cfg = TuiConfig::from_env();
        Self {
            color: cfg.color_mode != ColorMode::Mono,
            ascii: cfg.ascii,
            motion: !cfg.reduced_motion,
        }
    }

    pub fn pick(self, unicode: &'static str, ascii: &'static str) -> &'static str {
        if self.ascii { ascii } else { unicode }
    }

    pub fn done(self) -> &'static str {
        self.pick("✓", "+")
    }
}

/// Columns that can be used without the terminal wrapping the line.
pub fn columns() -> usize {
    let cols = terminal::size().map_or(80, |(cols, _)| usize::from(cols));
    // A terminal that does not know its size reports 0.
    if cols == 0 { 79 } else { cols.saturating_sub(1).max(20) }
}

fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// Make text from files or agents safe to show on one line: control characters and invisible
/// or direction-changing ones must not reach the terminal.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => '↵',
            '\t' => ' ',
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' => '·',
            c if c.is_control() => '·',
            c => c,
        })
        .collect()
}

/// Cut `line` to `max` columns, ending in "…" if something was removed.
fn fit(line: Line<'static>, max: usize, look: Look) -> Line<'static> {
    if line.width() <= max {
        return line;
    }
    let ellipsis = look.pick("…", "...");
    let mut left = max.saturating_sub(width(ellipsis));
    let mut spans = Vec::new();
    for span in line.spans {
        let mut kept = String::new();
        let mut full = false;
        for c in span.content.chars() {
            let w = width(c.encode_utf8(&mut [0; 4]));
            if w > left {
                full = true;
                break;
            }
            left -= w;
            kept.push(c);
        }
        spans.push(Span::styled(kept, span.style));
        if full {
            break;
        }
    }
    spans.push(Span::styled(ellipsis, dim()));
    Line::from(spans)
}

/// Break `text` at spaces into lines of at most `max` columns. Longer words are split.
fn wrap(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let used = width(lines.last().unwrap());
        if used > 0 && used + 1 + width(word) <= max {
            let last = lines.last_mut().unwrap();
            last.push(' ');
            last.push_str(word);
            continue;
        }
        if used > 0 {
            lines.push(String::new());
        }
        for c in word.chars() {
            let last = lines.last_mut().unwrap();
            if !last.is_empty() && width(last) + width(c.encode_utf8(&mut [0; 4])) > max {
                lines.push(String::new());
            }
            lines.last_mut().unwrap().push(c);
        }
    }
    lines
}

/// `text` wrapped to `max` columns, with `first` before the first line and `rest` before others.
pub fn wrapped(
    first: Vec<Span<'static>>,
    rest: Vec<Span<'static>>,
    text: &str,
    style: Style,
    max: usize,
) -> Vec<Line<'static>> {
    let indent = Line::from(first.clone()).width().max(Line::from(rest.clone()).width());
    wrap(text, max.saturating_sub(indent))
        .into_iter()
        .enumerate()
        .map(|(i, part)| {
            let mut spans = if i == 0 { first.clone() } else { rest.clone() };
            spans.push(Span::styled(part, style));
            Line::from(spans)
        })
        .collect()
}

fn to_ansi(line: &Line<'_>, color: bool) -> String {
    use ratatui::style::Modifier;
    let mut out = String::new();
    for span in &line.spans {
        let mut codes: Vec<&str> = Vec::new();
        for (modifier, code) in
            [(Modifier::BOLD, "1"), (Modifier::DIM, "2"), (Modifier::REVERSED, "7")]
        {
            if span.style.add_modifier.contains(modifier) {
                codes.push(code);
            }
        }
        if color {
            codes.extend(match span.style.fg {
                Some(Color::Red) => Some("31"),
                Some(Color::Green) => Some("32"),
                Some(Color::Yellow) => Some("33"),
                Some(Color::Blue) => Some("34"),
                Some(Color::Magenta) => Some("35"),
                Some(Color::Cyan) => Some("36"),
                _ => None,
            });
        }
        if codes.is_empty() {
            out.push_str(&span.content);
        } else {
            out.push_str(&format!("\x1b[{}m{}\x1b[0m", codes.join(";"), span.content));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// Print one line, cut to the width of the terminal.
pub fn say(look: Look, line: Line<'static>) {
    println!("{}", to_ansi(&fit(line, columns(), look), look.color));
}

pub fn banner(look: Look) {
    println!();
    for line in banner_lines(look, columns()) {
        say(look, line);
    }
    println!();
}

fn banner_lines(look: Look, max: usize) -> Vec<Line<'static>> {
    let name = concat!("G.A.R.Y. ", env!("CARGO_PKG_VERSION"));
    let tagline = "Get Agents Ready for You";
    let art = [
        ("╔═╗ ╔═╗ ╦═╗ ╦ ╦", Color::Cyan),
        ("║ ╦ ╠═╣ ╠╦╝ ╚╦╝", Color::Blue),
        ("╚═╝ ╩ ╩ ╩╚═  ╩ ", Color::Magenta),
    ];
    let beside = [
        Span::styled("_@_o", good().bold()),
        Span::styled(name, bold()),
        Span::styled(tagline, dim()),
    ];
    if look.ascii || max < 50 {
        let [snail, name, tagline] = beside;
        return vec![Line::from(vec!["  ".into(), snail, "  ".into(), name]), {
            Line::from(vec!["        ".into(), tagline])
        }];
    }
    art.into_iter()
        .zip(beside)
        .map(|((row, color), text)| {
            Line::from(vec![
                "  ".into(),
                Span::styled(row, Style::default().fg(color).bold()),
                "   ".into(),
                text,
            ])
        })
        .collect()
}

fn fact_line(mark: Span<'static>, label: &str, value: Vec<Span<'static>>) -> Line<'static> {
    let mut spans =
        vec!["  ".into(), mark, " ".into(), Span::styled(format!("{label:<LABEL_WIDTH$}"), bold())];
    spans.extend(value);
    Line::from(spans)
}

pub fn done_mark(look: Look) -> Span<'static> {
    Span::styled(look.done(), good())
}

/// "✓ Label   value" with a long value wrapping below itself.
pub fn fact_lines(
    mark: Span<'static>,
    label: &str,
    value: &str,
    style: Style,
    max: usize,
) -> Vec<Line<'static>> {
    let first = fact_line(mark, label, Vec::new()).spans;
    wrapped(first, vec![" ".repeat(4 + LABEL_WIDTH).into()], &clean(value), style, max)
}

/// Print "✓ Label   value", with values lined up below each other.
pub fn fact(look: Look, label: &str, value: Vec<Span<'static>>) {
    match value.as_slice() {
        [only] => {
            show(look, &fact_lines(done_mark(look), label, &only.content, only.style, columns()));
        }
        _ => say(look, fact_line(done_mark(look), label, value)),
    }
}

/// Print lines that are already laid out.
pub fn show(look: Look, lines: &[Line<'static>]) {
    for line in lines {
        println!("{}", to_ansi(line, look.color));
    }
}

/// Print a report with an empty line around it.
pub fn show_report(look: Look, lines: &[Line<'static>]) {
    println!();
    show(look, lines);
    println!();
}

/// A path for display, with the home folder as `~`.
pub fn path(path: &Path) -> String {
    tilde(&path.display().to_string())
}

/// Shorten the home folder to `~` wherever a path in `text` starts with it.
pub fn tilde(text: &str) -> String {
    let home = gary_home_dir().map(|h| h.display().to_string()).unwrap_or_default();
    if home.len() < 2 || cfg!(windows) {
        return text.to_string();
    }
    text.replace(&format!("{home}/"), "~/")
}

/// Print `error: ...` to stderr, the first word in red on a terminal.
pub fn error(error: &anyhow::Error) {
    if io::stderr().is_terminal() && terminal_is_capable() {
        let label = Line::from(Span::styled("error:", bad().bold()));
        eprintln!("{} {error:#}", to_ansi(&label, Look::from_env().color));
    } else {
        eprintln!("error: {error:#}");
    }
}

/// A line that needs attention, wrapped rather than cut.
pub fn attention(look: Look, text: &str) {
    show(look, &attention_lines(text, columns()));
}

pub fn attention_lines(text: &str, max: usize) -> Vec<Line<'static>> {
    let first = vec!["  ".into(), Span::styled("! ", warn().bold())];
    wrapped(first, vec!["    ".into()], &clean(text), warn(), max)
}

pub fn heading(look: Look, title: &'static str, hint: &'static str) {
    println!();
    say(
        look,
        Line::from(vec![
            "  ".into(),
            Span::styled(title, accent().bold()),
            "  ".into(),
            Span::styled(hint, dim()),
        ]),
    );
    println!();
}

/// A bar showing how files divide over programming languages, with its legend.
pub fn language_bar(look: Look, languages: &[(String, usize)]) {
    show(look, &language_lines(look, languages, 4 + LABEL_WIDTH, columns()));
}

pub fn language_lines(
    look: Look,
    languages: &[(String, usize)],
    indent: usize,
    max: usize,
) -> Vec<Line<'static>> {
    const COLORS: [Color; 5] =
        [Color::Cyan, Color::Magenta, Color::Yellow, Color::Green, Color::Blue];
    let total: usize = languages.iter().map(|(_, n)| n).sum();
    if total == 0 {
        return Vec::new();
    }
    // The last color is for everything that does not get its own.
    let mut parts: Vec<(String, usize)> = languages.iter().take(COLORS.len()).cloned().collect();
    if languages.len() > COLORS.len() {
        let shown: usize = languages.iter().take(COLORS.len() - 1).map(|(_, n)| n).sum();
        parts[COLORS.len() - 1] = ("Other".to_string(), total - shown);
    }

    let indent = " ".repeat(indent);
    let room = max.saturating_sub(indent.len());
    let mut lines = Vec::new();
    // Without color the pieces of the bar cannot be told apart.
    if look.color && !look.ascii && room >= 20 {
        let bar_width = room.min(44);
        let mut cells: Vec<usize> =
            parts.iter().map(|(_, n)| (n * bar_width / total).max(1)).collect();
        let used: usize = cells.iter().sum();
        // Rounding goes to the largest part, which is always the first.
        cells[0] = (cells[0] + bar_width).saturating_sub(used).max(1);
        let mut spans = vec![Span::raw(indent.clone())];
        for (i, n) in cells.into_iter().enumerate() {
            spans.push(Span::styled("━".repeat(n), Style::default().fg(COLORS[i]).bold()));
        }
        lines.push(Line::from(spans));
    }
    let mut row = vec![Span::raw(indent.clone())];
    for (i, (name, n)) in parts.iter().enumerate() {
        let share = match n * 100 / total {
            0 => "<1%".to_string(),
            share => format!("{share}%"),
        };
        let entry = format!("{name} {share}  ");
        if row.len() > 1 && Line::from(row.clone()).width() + 2 + width(&entry) > max {
            lines.push(Line::from(std::mem::replace(&mut row, vec![Span::raw(indent.clone())])));
        }
        row.push(Span::styled(look.pick("● ", "* "), Style::default().fg(COLORS[i])));
        row.push(Span::raw(entry));
    }
    lines.push(Line::from(row));
    lines
}

/// A box with numbered steps. The right side stays open so that long text cannot break it.
pub fn steps(look: Look, title: &'static str, steps: &[(&'static str, &'static str)]) {
    for line in step_lines(look, title, steps, columns()) {
        say(look, line);
    }
}

fn step_lines(
    look: Look,
    title: &'static str,
    steps: &[(&'static str, &'static str)],
    max: usize,
) -> Vec<Line<'static>> {
    let edge = || Span::styled(look.pick("  │  ", "  |  "), accent());
    let rule = |n: usize| look.pick("─", "-").repeat(n);
    let long = max.saturating_sub(4).min(60);
    let mut lines = vec![Line::from(vec![
        Span::styled(look.pick("  ╭─ ", "  +- "), accent()),
        Span::styled(title, bold()),
        Span::styled(format!(" {}", rule(long.saturating_sub(title.len() + 3))), accent()),
    ])];
    for (i, (what, why)) in steps.iter().enumerate() {
        lines.push(Line::from(vec![edge()]));
        let first = vec![edge(), Span::styled(format!("{}  ", i + 1), accent().bold())];
        let rest = vec![edge(), "   ".into()];
        lines.extend(wrapped(first, rest.clone(), what, good().bold(), max));
        lines.extend(wrapped(rest.clone(), rest, why, plain(), max));
    }
    lines.push(Line::from(vec![edge()]));
    lines.push(Line::from(Span::styled(
        format!("{}{}", look.pick("  ╰", "  +"), rule(long)),
        accent(),
    )));
    lines
}

/// An animated line while something slow runs. It disappears when dropped.
pub struct Working {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Working {
    /// Shows `label` and how many files `count` has reached.
    pub fn counting_files(look: Look, label: &'static str, count: Arc<AtomicUsize>) -> Self {
        Self::start(look, label, move || {
            format!("{} files", number(count.load(Ordering::Relaxed)))
        })
    }

    pub fn start(
        look: Look,
        label: &'static str,
        detail: impl Fn() -> String + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            const ASCII: [&str; 4] = ["|", "/", "-", "\\"];
            let mut tick = 0;
            while !stopped.load(Ordering::Relaxed) {
                let frame = match (look.motion, look.ascii) {
                    (false, _) => "*",
                    (true, true) => ASCII[tick % ASCII.len()],
                    (true, false) => FRAMES[tick % FRAMES.len()],
                };
                let line = fact_line(
                    Span::styled(frame, accent().bold()),
                    label,
                    vec![Span::styled(detail(), dim())],
                );
                let text = to_ansi(&fit(line, columns(), look), look.color);
                let mut out = io::stdout().lock();
                let _ = write!(out, "\r{text}\x1b[K");
                let _ = out.flush();
                drop(out);
                tick += 1;
                std::thread::park_timeout(Duration::from_millis(100));
            }
            print!("\r\x1b[K");
            let _ = io::stdout().flush();
        });
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// 12345 as "12,345".
pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------------------
// Questions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Answered,
    /// The person wants to return to the previous question.
    Back,
}

/// Result of a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    Finish,
}

/// What is asked, apart from the kind of answer.
#[derive(Debug, Clone, Default)]
pub struct Question {
    /// Short name, shown with the answer afterwards.
    pub label: &'static str,
    pub text: &'static str,
    /// For example "2 of 6".
    pub progress: String,
    pub can_go_back: bool,
}

pub trait Prompt {
    /// Apply one key. Escape and Ctrl-C are handled by [`Asker`].
    fn key(&mut self, key: KeyEvent) -> Step;
    fn paste(&mut self, _text: &str) {}
    fn body(&self, look: Look, max: usize) -> Vec<Line<'static>>;
    /// Names the keys that work here.
    fn keys(&self) -> &'static str;
    fn answer(&self) -> String;
}

pub struct Choice {
    pub label: &'static str,
    pub note: &'static str,
}

/// Pick one of a few options.
pub struct Select {
    pub options: Vec<Choice>,
    pub selected: usize,
}

impl Prompt for Select {
    fn key(&mut self, key: KeyEvent) -> Step {
        let count = self.options.len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = (self.selected + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                self.selected = (self.selected + 1) % count;
            }
            KeyCode::Char(c) => {
                if let Some(n) = c.to_digit(10)
                    && (1..=count).contains(&(n as usize))
                {
                    self.selected = n as usize - 1;
                }
            }
            KeyCode::Enter => return Step::Finish,
            _ => {}
        }
        Step::Stay
    }

    fn body(&self, look: Look, max: usize) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        for (i, option) in self.options.iter().enumerate() {
            let (mark, style) = if i == self.selected {
                (Span::styled(look.pick("● ", "(*) "), good()), accent().bold())
            } else {
                (Span::styled(look.pick("○ ", "( ) "), dim()), plain())
            };
            let indent = vec![Span::raw(" ".repeat(mark.width()))];
            lines.extend(wrapped(vec![mark], indent.clone(), option.label, style, max));
            lines.extend(wrapped(indent.clone(), indent, option.note, dim(), max));
        }
        lines
    }

    fn keys(&self) -> &'static str {
        "Up/Down move, Enter choose"
    }

    fn answer(&self) -> String {
        self.options[self.selected].label.to_string()
    }
}

pub struct Item {
    pub label: String,
    pub note: &'static str,
    pub checked: bool,
}

/// Pick any number of options.
pub struct MultiSelect {
    pub items: Vec<Item>,
    pub cursor: usize,
    /// Shown as the answer if nothing is checked.
    pub none: &'static str,
}

impl Prompt for MultiSelect {
    fn key(&mut self, key: KeyEvent) -> Step {
        let count = self.items.len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.cursor = (self.cursor + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                self.cursor = (self.cursor + 1) % count;
            }
            KeyCode::Char(' ') => self.items[self.cursor].checked ^= true,
            KeyCode::Enter => return Step::Finish,
            _ => {}
        }
        Step::Stay
    }

    fn body(&self, look: Look, max: usize) -> Vec<Line<'static>> {
        let longest = self.items.iter().map(|i| width(&clean(&i.label))).max().unwrap_or(0);
        self.items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let here = i == self.cursor;
                let label = clean(&item.label);
                let pad = " ".repeat(longest - width(&label) + 2);
                let line = Line::from(vec![
                    Span::styled(if here { look.pick("› ", "> ") } else { "  " }, accent().bold()),
                    if item.checked {
                        Span::styled(look.pick("■ ", "[x] "), good())
                    } else {
                        Span::styled(look.pick("□ ", "[ ] "), dim())
                    },
                    Span::styled(label, if here { accent().bold() } else { plain() }),
                    Span::raw(pad),
                    Span::styled(item.note, dim()),
                ]);
                fit(line, max, look)
            })
            .collect()
    }

    fn keys(&self) -> &'static str {
        "Up/Down move, Space check, Enter continue"
    }

    fn answer(&self) -> String {
        let checked: Vec<String> =
            self.items.iter().filter(|i| i.checked).map(|i| clean(&i.label)).collect();
        if checked.is_empty() { self.none.to_string() } else { checked.join(", ") }
    }
}

/// Pick a number of workers, drawn as that many snails.
pub struct Count {
    pub value: usize,
    typing: bool,
}

impl Count {
    const ARROW_MAX: usize = 16;

    pub fn new(value: usize) -> Self {
        Self { value: value.max(1), typing: false }
    }
}

impl Prompt for Count {
    fn key(&mut self, key: KeyEvent) -> Step {
        match key.code {
            KeyCode::Up | KeyCode::Right | KeyCode::Char('+' | 'k' | 'l') => {
                if self.value < Self::ARROW_MAX {
                    self.value += 1;
                }
                self.typing = false;
            }
            KeyCode::Down | KeyCode::Left | KeyCode::Char('-' | 'j' | 'h') => {
                self.value = self.value.saturating_sub(1).max(1);
                self.typing = false;
            }
            KeyCode::Char(c) => {
                if let Some(digit) = c.to_digit(10).map(|d| d as usize) {
                    let value = if self.typing { self.value * 10 + digit } else { digit };
                    if (1..100).contains(&value) {
                        self.value = value;
                        self.typing = true;
                    }
                }
            }
            KeyCode::Backspace => {
                self.value = (self.value / 10).max(1);
                self.typing = self.value >= 10;
            }
            KeyCode::Enter => return Step::Finish,
            _ => {}
        }
        Step::Stay
    }

    fn body(&self, look: Look, max: usize) -> Vec<Line<'static>> {
        const SHOWN: usize = 8;
        let more = self.value.saturating_sub(SHOWN);
        let mut snails = vec!["_@_o"; self.value.min(SHOWN)].join(" ");
        if more > 0 {
            snails.push_str(&format!(" +{more}"));
        }
        let what = match self.value {
            1 => "one task at a time",
            _ => "tasks at the same time",
        };
        let number = Line::from(vec![
            Span::styled(look.pick("◂ ", "< "), dim()),
            Span::styled(self.value.to_string(), accent().bold()),
            Span::styled(look.pick(" ▸  ", " >  "), dim()),
            Span::styled(what, dim()),
        ]);
        vec![fit(number, max, look), fit(Line::from(Span::styled(snails, good())), max, look)]
    }

    fn keys(&self) -> &'static str {
        "Left/Right change, or type a number, Enter continue"
    }

    fn answer(&self) -> String {
        self.value.to_string()
    }
}

/// Type or edit one line of text.
pub struct Text {
    chars: Vec<char>,
    cursor: usize,
    /// Shown while the field is empty, and as the answer if it stays empty.
    pub empty: &'static str,
}

impl Text {
    pub fn new(value: &str, empty: &'static str) -> Self {
        let chars: Vec<char> = value.chars().collect();
        Self { cursor: chars.len(), chars, empty }
    }

    pub fn value(&self) -> String {
        self.chars.iter().collect::<String>().trim().to_string()
    }

    fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }
}

impl Prompt for Text {
    fn key(&mut self, key: KeyEvent) -> Step {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter => return Step::Finish,
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.chars.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.chars.len(),
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.chars.len(),
            KeyCode::Char('u') if ctrl => {
                self.chars.drain(..self.cursor);
                self.cursor = 0;
            }
            KeyCode::Char('w') if ctrl => {
                let before = &self.chars[..self.cursor];
                let end = before.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
                let start =
                    before[..end].iter().rposition(|c| c.is_whitespace()).map_or(0, |i| i + 1);
                self.chars.drain(start..self.cursor);
                self.cursor = start;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.chars.len() => {
                self.chars.remove(self.cursor);
            }
            // Windows reports AltGr, which many layouts need for ordinary symbols, as Ctrl+Alt.
            KeyCode::Char(c) if !ctrl || key.modifiers.contains(KeyModifiers::ALT) => {
                self.insert(c);
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, text: &str) {
        for c in text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n").chars() {
            self.insert(if c == '\r' { '\n' } else { c });
        }
    }

    fn body(&self, look: Look, max: usize) -> Vec<Line<'static>> {
        let mark = Span::styled(look.pick("› ", "> "), accent().bold());
        if self.chars.is_empty() {
            let line = Line::from(vec![
                mark,
                Span::styled(" ", plain().reversed()),
                Span::styled(self.empty, dim()),
            ]);
            return vec![fit(line, max, look)];
        }
        let cell = |i: usize| self.chars.get(i).map_or(" ".into(), |c| clean(&c.to_string()));
        // Show the part around the cursor that fits, starting as far left as possible.
        let room = max.saturating_sub(mark.width()).max(2);
        let mut start = self.cursor;
        let mut used = width(&cell(self.cursor));
        while start > 0 && used + width(&cell(start - 1)) <= room {
            start -= 1;
            used += width(&cell(start));
        }
        let mut end = self.cursor + 1;
        while end < self.chars.len() && used + width(&cell(end)) <= room {
            used += width(&cell(end));
            end += 1;
        }
        let part = |range: std::ops::Range<usize>| range.map(cell).collect::<String>();
        vec![Line::from(vec![
            mark,
            Span::raw(part(start..self.cursor)),
            Span::styled(cell(self.cursor), plain().reversed()),
            Span::raw(part(self.cursor + 1..end.max(self.cursor + 1))),
        ])]
    }

    fn keys(&self) -> &'static str {
        "Type to edit, Enter continue"
    }

    fn answer(&self) -> String {
        let value = self.value();
        if value.is_empty() { self.empty.to_string() } else { clean(&value) }
    }
}

/// Asks questions one after another, and restores the terminal when dropped.
pub struct Asker {
    look: Look,
    /// Column widths of the lines on screen for each answered question, for going back.
    answered: Vec<Vec<usize>>,
}

impl Asker {
    pub fn start(look: Look) -> anyhow::Result<Self> {
        terminal::enable_raw_mode()?;
        // From here on, dropping this value undoes the changes.
        let asker = Self { look, answered: Vec::new() };
        execute!(io::stdout(), EnableBracketedPaste, cursor::Hide)?;
        Ok(asker)
    }

    /// Ask `question`. Fails if the person cancels with Ctrl-C.
    pub fn ask(&mut self, question: &Question, prompt: &mut dyn Prompt) -> anyhow::Result<Reply> {
        let mut shown: Vec<usize> = Vec::new();
        loop {
            let frame = frame(question, prompt, self.look, columns());
            shown = self.replace(&shown, &frame)?;
            let step = match crossterm::event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                    match key.code {
                        KeyCode::Char('c' | 'd') if ctrl => {
                            self.replace(&shown, &[])?;
                            anyhow::bail!("cancelled");
                        }
                        KeyCode::Esc if question.can_go_back => {
                            if let Some(previous) = self.answered.pop() {
                                shown.splice(0..0, previous);
                            }
                            self.replace(&shown, &[])?;
                            return Ok(Reply::Back);
                        }
                        _ => prompt.key(key),
                    }
                }
                Event::Paste(text) => {
                    prompt.paste(&text);
                    Step::Stay
                }
                _ => Step::Stay,
            };
            if step == Step::Finish {
                let mark = done_mark(self.look);
                let line = fact_line(mark, question.label, vec![Span::raw(prompt.answer())]);
                let lines = self.replace(&shown, &[fit(line, columns(), self.look)])?;
                self.answered.push(lines);
                return Ok(Reply::Answered);
            }
        }
    }

    /// Draw `lines` over the lines whose widths are `old`. Returns the new widths.
    fn replace(&self, old: &[usize], lines: &[Line<'static>]) -> anyhow::Result<Vec<usize>> {
        // If the window became narrower, the terminal has wrapped the old lines.
        let cols = columns() + 1;
        let rows: usize = old.iter().map(|w| w.div_ceil(cols).max(1)).sum();
        let mut text = String::new();
        if rows > 0 {
            text.push_str(&format!("\x1b[{rows}A\r\x1b[J"));
        }
        for line in lines {
            text.push_str(&to_ansi(line, self.look.color));
            text.push_str("\r\n");
        }
        let mut out = io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()?;
        Ok(lines.iter().map(Line::width).collect())
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste, cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}

fn frame(question: &Question, prompt: &dyn Prompt, look: Look, max: usize) -> Vec<Line<'static>> {
    let edge = || Span::styled(look.pick("  │ ", "  | "), accent());
    let mut text = question.text.to_string();
    if !question.progress.is_empty() {
        text = format!("{text} ({})", question.progress);
    }
    let first = vec![Span::styled(look.pick("  ◆ ", "  ? "), accent().bold())];
    let mut lines = wrapped(first, vec![edge()], &text, bold(), max);
    for body in prompt.body(look, max.saturating_sub(4)) {
        let mut spans = vec![edge()];
        spans.extend(body.spans);
        lines.push(Line::from(spans));
    }
    let mut keys = prompt.keys().to_string();
    if question.can_go_back {
        keys.push_str(", Esc back");
    }
    let end = vec![Span::styled(look.pick("  ╰ ", "  + "), accent())];
    lines.extend(wrapped(end, vec!["    ".into()], &keys, dim(), max));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Look = Look { color: true, ascii: false, motion: true };

    fn press(prompt: &mut dyn Prompt, codes: &[KeyCode]) -> bool {
        codes.iter().any(|code| {
            prompt.key(KeyEvent::new(*code, KeyModifiers::NONE)) == Step::Finish
        })
    }

    fn select() -> Select {
        Select {
            options: vec![
                Choice { label: "First", note: "What the first one does, in a few words" },
                Choice { label: "Second", note: "What the second one does" },
            ],
            selected: 0,
        }
    }

    fn tools() -> MultiSelect {
        let item = |label: &str| Item { label: label.into(), note: "found", checked: false };
        MultiSelect { items: vec![item("Codex"), item("evil\x1b[2Jname")], cursor: 0, none: "Any" }
    }

    fn texts(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn select_moves_around_the_ends_and_takes_numbers() {
        let mut p = select();
        assert!(!press(&mut p, &[KeyCode::Up]));
        assert_eq!(p.selected, 1);
        press(&mut p, &[KeyCode::Down]);
        assert_eq!(p.selected, 0);
        press(&mut p, &[KeyCode::Char('2'), KeyCode::Char('9'), KeyCode::Char('0')]);
        assert_eq!(p.answer(), "Second");
        assert!(press(&mut p, &[KeyCode::Enter]));
    }

    #[test]
    fn multi_select_checks_with_space() {
        let mut p = tools();
        assert_eq!(p.answer(), "Any");
        press(&mut p, &[KeyCode::Char(' '), KeyCode::Down, KeyCode::Char(' ')]);
        assert_eq!(p.answer(), "Codex, evil·[2Jname");
        press(&mut p, &[KeyCode::Char(' ')]);
        assert_eq!(p.answer(), "Codex");
    }

    #[test]
    fn count_stays_in_range() {
        let mut p = Count::new(2);
        press(&mut p, &[KeyCode::Left, KeyCode::Left, KeyCode::Left]);
        assert_eq!(p.value, 1);
        press(&mut p, &[KeyCode::Char('1'), KeyCode::Char('2'), KeyCode::Char('3')]);
        assert_eq!(p.value, 12);
        press(&mut p, &[KeyCode::Backspace, KeyCode::Char('0')]);
        assert_eq!(p.value, 1);
        press(&mut p, &[KeyCode::Right; 30]);
        assert_eq!(p.value, 16);
        // A larger number that is already set is kept.
        let mut p = Count::new(40);
        press(&mut p, &[KeyCode::Right]);
        assert_eq!(p.value, 40);
    }

    #[test]
    fn text_can_be_edited_cleared_and_pasted() {
        let mut p = Text::new("cargo tset", "none");
        press(&mut p, &[KeyCode::Left, KeyCode::Backspace, KeyCode::Backspace]);
        p.paste("es\r\n");
        assert_eq!(p.value(), "cargo test");
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        p.key(ctrl('e'));
        p.key(ctrl('w'));
        assert_eq!(p.value(), "cargo");
        p.key(ctrl('u'));
        assert_eq!((p.value().as_str(), p.answer().as_str()), ("", "none"));
    }

    #[test]
    fn long_text_keeps_the_cursor_in_view() {
        let mut p = Text::new(&"abcdefghij".repeat(20), "none");
        let shown = |p: &Text| texts(&p.body(LOOK, 22)).remove(0);
        assert_eq!(shown(&p), "› bcdefghijabcdefghij ");
        press(&mut p, &[KeyCode::Home]);
        assert_eq!(shown(&p), "› abcdefghijabcdefghij");
        assert_eq!(texts(&Text::new("a\nb\x1b", "").body(LOOK, 22)), ["› a↵b· "]);
    }

    #[test]
    fn nothing_is_wider_than_the_terminal() {
        let mut long = tools();
        long.items[0].label = "日本語 tool with a long name ".repeat(5);
        let prompts: [&dyn Prompt; 5] =
            [&select(), &long, &Count::new(30), &Text::new(&"é日".repeat(99), ""), &Text::new("", "x")];
        let question = Question {
            label: "Label",
            text: "A question that is long enough to need more than one line in a small window?",
            progress: "2 of 6".into(),
            can_go_back: true,
        };
        let languages: Vec<(String, usize)> =
            (1..9).rev().map(|n| (format!("Language{n}"), n * n * n)).collect();
        for max in [20, 33, 49, 50, 79, 200] {
            for ascii in [false, true] {
                let look = Look { ascii, ..LOOK };
                let mut lines: Vec<Line> =
                    banner_lines(look, max).into_iter().map(|l| fit(l, max, look)).collect();
                lines.extend(prompts.iter().flat_map(|p| frame(&question, *p, look, max)));
                lines.extend(step_lines(look, "Next steps", &[("Say \"hello there\"", "Why it helps")], max));
                for line in &lines {
                    assert!(line.width() <= max, "{} > {max}: {line}", line.width());
                }
                if max >= 50 {
                    for line in language_lines(look, &languages, 20, max) {
                        assert!(line.to_string().trim_end().chars().count() <= max, "{line}");
                    }
                }
            }
        }
    }

    #[test]
    fn language_bar_adds_up() {
        let one = [("Rust".to_string(), 7)];
        let lines = texts(&language_lines(LOOK, &one, 20, 79));
        assert_eq!(lines[0].matches('━').count(), 44);
        assert!(lines[1].contains("● Rust 100%"));
        assert!(language_lines(LOOK, &[], 20, 79).is_empty());

        let many: Vec<(String, usize)> =
            [500, 3, 2, 2, 1, 1, 1].iter().enumerate().map(|(i, n)| (format!("L{i}"), *n)).collect();
        let lines = texts(&language_lines(LOOK, &many, 20, 79));
        assert_eq!(lines[0].matches('━').count(), 44);
        let legend = lines[1..].join("");
        assert!(legend.contains("Other <1%") && !legend.contains("L4"), "{legend}");
        // Without color there is no bar, only the legend.
        assert_eq!(language_lines(Look { color: false, ..LOOK }, &one, 20, 79).len(), 1);
    }

    #[test]
    fn colors_can_be_turned_off() {
        let line = Line::from(vec![Span::styled("a", accent().bold()), Span::raw("b")]);
        assert_eq!(to_ansi(&line, true), "\x1b[1;36ma\x1b[0mb");
        assert_eq!(to_ansi(&line, false), "\x1b[1ma\x1b[0mb");
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!([number(0), number(999), number(1000), number(1234567)], ["0", "999", "1,000", "1,234,567"]);
    }
}
