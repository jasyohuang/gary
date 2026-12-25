use ratatui::style::{Color, Modifier, Style};
use crate::core::brief::TaskStage;
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders};

pub const BORDER_TYPE: BorderType = BorderType::Rounded;

pub const BG_SELECTED: Color = Color::Rgb(42, 48, 62);
pub const BG_PILL: Color = Color::Rgb(125, 207, 255);
pub const FG_ON_PILL: Color = Color::Rgb(20, 24, 34);

pub const BORDER_MUTED: Color = Color::Rgb(110, 118, 136);
pub const BORDER_FOCUSED: Color = Color::Rgb(125, 207, 255);
pub const BORDER_PET: Color = Color::Rgb(158, 206, 106);

pub const TEXT_PRIMARY: Color = Color::Reset;
pub const TEXT_MUTED: Color = Color::Rgb(140, 148, 166);
pub const TEXT_DIM: Color = Color::Rgb(110, 118, 136);

pub const ACCENT_CYAN: Color = Color::Rgb(125, 207, 255);
pub const ACCENT_MINT: Color = Color::Rgb(115, 218, 202);
pub const ACCENT_GREEN: Color = Color::Rgb(158, 206, 106);
pub const ACCENT_BLUE: Color = Color::Rgb(122, 162, 247);
pub const ACCENT_AMBER: Color = Color::Rgb(224, 175, 104);
pub const ACCENT_RED: Color = Color::Rgb(247, 118, 142);
pub const ACCENT_MAGENTA: Color = Color::Rgb(187, 154, 247);
pub const ACCENT_PINK: Color = Color::Rgb(245, 169, 184);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorMode {
    #[default]
    TrueColor,
    Ansi16,
    Mono,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::TrueColor => "truecolor",
            ColorMode::Ansi16 => "ansi16",
            ColorMode::Mono => "mono",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            ColorMode::TrueColor => ColorMode::Ansi16,
            ColorMode::Ansi16 => ColorMode::Mono,
            ColorMode::Mono => ColorMode::TrueColor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiConfig {
    pub color_mode: ColorMode,
    pub ascii: bool,
    pub reduced_motion: bool,
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::TrueColor,
            ascii: false,
            reduced_motion: false,
        }
    }
}

impl TuiConfig {
    pub fn from_env() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
            || std::env::var_os("GARY_NO_COLOR").is_some_and(|v| !v.is_empty());

        let color_mode = if no_color {
            ColorMode::Mono
        } else {
            let ct = std::env::var("COLORTERM")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let term = std::env::var("TERM")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if term == "dumb" {
                ColorMode::Mono
            } else if ct.contains("truecolor") || ct.contains("24bit") {
                ColorMode::TrueColor
            } else {
                ColorMode::Ansi16
            }
        };

        let env_ascii = std::env::var("GARY_ASCII")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"));
        let non_utf8_locale = !locale_looks_utf8();
        let ascii = env_ascii || non_utf8_locale;

        let reduced_motion = std::env::var("GARY_REDUCED_MOTION")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"));

        Self {
            color_mode,
            ascii,
            reduced_motion,
        }
    }

    pub fn palette(self) -> Palette {
        Palette::for_mode(self.color_mode)
    }

    pub fn glyphs(self) -> Glyphs {
        Glyphs::for_ascii(self.ascii)
    }
}

fn locale_looks_utf8() -> bool {
    for var in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(val) = std::env::var(var)
            && !val.trim().is_empty()
        {
            let lower = val.to_ascii_lowercase();
            return lower.contains("utf-8") || lower.contains("utf8");
        }
    }
    // Modern macOS/Linux terminals default to UTF-8 when locale vars are unset.
    true
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub text_primary: Color,
    pub text_muted: Color,
    pub border_muted: Color,
    pub border_focus: Color,
    pub border_pet: Color,
    pub cyan: Color,
    pub mint: Color,
    pub green: Color,
    pub blue: Color,
    pub amber: Color,
    pub red: Color,
    pub magenta: Color,
    pub pink: Color,
}

impl Palette {
    pub fn for_mode(mode: ColorMode) -> Self {
        match mode {
            ColorMode::Mono => Self {
                text_primary: Color::Reset,
                text_muted: Color::Reset,
                border_muted: Color::Reset,
                border_focus: Color::Reset,
                border_pet: Color::Reset,
                cyan: Color::Reset,
                mint: Color::Reset,
                green: Color::Reset,
                blue: Color::Reset,
                amber: Color::Reset,
                red: Color::Reset,
                magenta: Color::Reset,
                pink: Color::Reset,
            },
            ColorMode::Ansi16 => Self {
                text_primary: Color::Reset,
                text_muted: Color::DarkGray,
                border_muted: Color::DarkGray,
                border_focus: Color::Cyan,
                border_pet: Color::Green,
                cyan: Color::Cyan,
                mint: Color::Cyan,
                green: Color::Green,
                blue: Color::Blue,
                amber: Color::Yellow,
                red: Color::Red,
                magenta: Color::Magenta,
                pink: Color::LightMagenta,
            },
            ColorMode::TrueColor => Self {
                text_primary: Color::Reset,
                text_muted: TEXT_MUTED,
                border_muted: BORDER_MUTED,
                border_focus: BORDER_FOCUSED,
                border_pet: BORDER_PET,
                cyan: ACCENT_CYAN,
                mint: ACCENT_MINT,
                green: ACCENT_GREEN,
                blue: ACCENT_BLUE,
                amber: ACCENT_AMBER,
                red: ACCENT_RED,
                magenta: ACCENT_MAGENTA,
                pink: ACCENT_PINK,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Glyphs {
    pub focus_mark: &'static str,
    pub sep: &'static str,
    pub ok: &'static str,
    pub err: &'static str,
    pub warn: &'static str,
    pub active: &'static str,
    pub idle: &'static str,
    pub par: &'static str,
    pub ser: &'static str,
    pub ellipsis: &'static str,
    pub chev_l: &'static str,
    pub chev_r: &'static str,
}

impl Glyphs {
    pub fn for_ascii(ascii: bool) -> Self {
        if ascii {
            Self {
                focus_mark: "> ",
                sep: " | ",
                ok: "OK",
                err: "ERR",
                warn: "!",
                active: "*",
                idle: "o",
                par: "||",
                ser: "->",
                ellipsis: "...",
                chev_l: "<",
                chev_r: ">",
            }
        } else {
            Self {
                focus_mark: "▸ ",
                sep: " ⋅ ",
                ok: "✓",
                err: "✗",
                warn: "!",
                active: "◉",
                idle: "◦",
                par: "∥",
                ser: "→",
                ellipsis: "…",
                chev_l: "‹",
                chev_r: "›",
            }
        }
    }
}

pub fn panel_border_type(focused: bool, cfg: &TuiConfig) -> BorderType {
    if cfg.ascii {
        BorderType::Plain
    } else if focused {
        BorderType::Thick
    } else {
        BorderType::Rounded
    }
}

/// Focused panes use Thick border + `▸ ` title prefix + accent color;
/// unfocused panes use Rounded border + muted color so focus is clear even under NO_COLOR.
pub fn panel_block(title: &str, focused: bool, cfg: &TuiConfig) -> Block<'static> {
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let trimmed = title.trim();
    let formatted_title = if focused {
        format!(" {}{} ", g.focus_mark, trimmed)
    } else {
        format!(" {trimmed} ")
    };
    let border_fg = if focused {
        pal.border_focus
    } else {
        pal.border_muted
    };
    let title_style = if focused {
        Style::default()
            .fg(pal.border_focus)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(pal.text_muted)
    };
    Block::default()
        .title(formatted_title)
        .title_style(title_style)
        .borders(Borders::ALL)
        .border_type(panel_border_type(focused, cfg))
        .border_style(Style::default().fg(border_fg))
}

pub fn modal_block(title: &str, cfg: &TuiConfig) -> Block<'static> {
    let pal = cfg.palette();
    let bt = if cfg.ascii {
        BorderType::Plain
    } else {
        BorderType::Thick
    };
    Block::default()
        .title(format!(" {} ", title.trim()))
        .title_style(
            Style::default()
                .fg(pal.border_focus)
                .add_modifier(Modifier::BOLD),
        )
        .borders(Borders::ALL)
        .border_type(bt)
        .border_style(Style::default().fg(pal.border_focus))
}

pub fn pet_block(title: &str, cfg: &TuiConfig) -> Block<'static> {
    let pal = cfg.palette();
    let bt = if cfg.ascii {
        BorderType::Plain
    } else {
        BorderType::Rounded
    };
    Block::default()
        .title(format!(" {} ", title.trim()))
        .title_style(
            Style::default()
                .fg(pal.border_pet)
                .add_modifier(Modifier::BOLD),
        )
        .borders(Borders::ALL)
        .border_type(bt)
        .border_style(Style::default().fg(pal.border_pet))
}

/// Canonical reverse-video highlight when the list is focused; subtle dimmed underline otherwise.
pub fn selection_style(focused: bool, cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    if focused {
        match cfg.color_mode {
            ColorMode::Mono => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            ColorMode::Ansi16 | ColorMode::TrueColor => Style::default()
                .fg(pal.cyan)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
        }
    } else {
        Style::default().add_modifier(Modifier::DIM | Modifier::UNDERLINED)
    }
}

pub fn tab_active_style(cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    match cfg.color_mode {
        ColorMode::Mono => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
        ColorMode::Ansi16 | ColorMode::TrueColor => Style::default()
            .fg(pal.cyan)
            .add_modifier(Modifier::REVERSED | Modifier::BOLD),
    }
}

pub fn muted_style_cfg(cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    if cfg.color_mode == ColorMode::Mono {
        Style::default().add_modifier(Modifier::DIM)
    } else {
        Style::default().fg(pal.text_muted)
    }
}

pub fn status_pill_style_cfg(status: &str, cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    match status {
        "coding" => Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
        "testing" => Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
        "idle" | "connected" => Style::default().fg(pal.mint),
        "disconnected" => Style::default().fg(pal.red).add_modifier(Modifier::DIM),
        _ => muted_style_cfg(cfg),
    }
}

pub fn role_badge_style_cfg(role: &str, cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    match role {
        "mastermind" => Style::default()
            .fg(pal.magenta)
            .add_modifier(Modifier::BOLD),
        "worker" => Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
        _ => muted_style_cfg(cfg),
    }
}

pub fn task_status_style_cfg(status: &str, cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    match status {
        "ready" => Style::default().fg(pal.cyan),
        "in_progress" => Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
        "review" => Style::default().fg(pal.blue).add_modifier(Modifier::BOLD),
        "blocked" | "orphaned" => Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
        "done" => muted_style_cfg(cfg),
        _ => muted_style_cfg(cfg),
    }
}

pub fn task_stage_style(stage: TaskStage, cfg: &TuiConfig) -> Style {
    let pal = cfg.palette();
    let bold = |fg| Style::default().fg(fg).add_modifier(Modifier::BOLD);
    match stage {
        TaskStage::Review => bold(pal.amber),
        TaskStage::Stuck => bold(pal.red),
        TaskStage::InProgress => bold(pal.green),
        TaskStage::Ready => bold(pal.cyan),
        TaskStage::Waiting | TaskStage::Done => muted_style_cfg(cfg),
    }
}

/// Plain words for a wave's stored mode.
pub fn wave_mode_label(mode: &str) -> &'static str {
    if mode == "parallel" { "side by side" } else { "one at a time" }
}

/// Measure display cell width using Ratatui's own width calculation.
pub fn cell_width(s: &str) -> usize {
    Line::from(s).width()
}

/// Tail truncation (`Connection refused...`) preserving char boundaries and cell budget.
pub fn truncate_end(s: &str, max_cells: usize, ascii: bool) -> String {
    if max_cells == 0 {
        return String::new();
    }
    if cell_width(s) <= max_cells {
        return s.to_string();
    }
    let ell = if ascii { "..." } else { "…" };
    let ell_w = cell_width(ell);
    if max_cells <= ell_w {
        return ".".repeat(max_cells);
    }
    let budget = max_cells - ell_w;
    let mut out = String::new();
    for ch in s.chars() {
        let next = format!("{out}{ch}");
        if cell_width(&next) > budget {
            break;
        }
        out.push(ch);
    }
    out.push_str(ell);
    out
}

/// Start truncation (`…/ui/radar.rs`) so filenames at the end always survive.
pub fn truncate_start(s: &str, max_cells: usize, ascii: bool) -> String {
    if max_cells == 0 {
        return String::new();
    }
    if cell_width(s) <= max_cells {
        return s.to_string();
    }
    let ell = if ascii { "..." } else { "…" };
    let ell_w = cell_width(ell);
    if max_cells <= ell_w {
        return ".".repeat(max_cells);
    }
    let budget = max_cells - ell_w;
    let rev_chars: Vec<char> = s.chars().rev().collect();
    let mut tail_rev = Vec::new();
    let mut acc = String::new();
    for ch in rev_chars {
        let mut candidate = String::with_capacity(acc.len() + ch.len_utf8());
        candidate.push(ch);
        candidate.push_str(&acc);
        if cell_width(&candidate) > budget {
            break;
        }
        acc = candidate;
        tail_rev.push(ch);
    }
    if tail_rev.is_empty() {
        truncate_end(s, max_cells, ascii)
    } else {
        format!("{ell}{acc}")
    }
}

pub fn border_style(focused: bool) -> Style {
    Style::default().fg(if focused { BORDER_FOCUSED } else { BORDER_MUTED })
}

pub fn pet_border_style() -> Style {
    Style::default().fg(BORDER_PET)
}

pub fn active_tab_style() -> Style {
    Style::default()
        .bg(BG_PILL)
        .fg(FG_ON_PILL)
        .add_modifier(Modifier::BOLD)
}

pub fn selected_row_style() -> Style {
    Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

pub fn header_style() -> Style {
    Style::default().fg(TEXT_PRIMARY)
}

pub fn muted_style() -> Style {
    Style::default().fg(TEXT_MUTED)
}

pub fn dim_style() -> Style {
    Style::default().fg(TEXT_DIM)
}

pub fn status_pill_style(status: &str) -> Style {
    status_pill_style_cfg(status, &TuiConfig::default())
}

pub fn role_badge_style(role: &str) -> Style {
    role_badge_style_cfg(role, &TuiConfig::default())
}

pub fn task_status_style(status: &str) -> Style {
    task_status_style_cfg(status, &TuiConfig::default())
}
