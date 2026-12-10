use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::BorderType;

pub const BORDER_TYPE: BorderType = BorderType::Rounded;

pub const BG_SELECTED: Color = Color::Rgb(42, 48, 62);
pub const BG_PILL: Color = Color::Rgb(125, 207, 255);
pub const FG_ON_PILL: Color = Color::Rgb(20, 24, 34);

pub const BORDER_MUTED: Color = Color::Rgb(72, 80, 98);
pub const BORDER_FOCUSED: Color = Color::Rgb(125, 207, 255);
pub const BORDER_PET: Color = Color::Rgb(158, 206, 106);

pub const TEXT_PRIMARY: Color = Color::Rgb(228, 232, 242);
pub const TEXT_MUTED: Color = Color::Rgb(140, 148, 166);
pub const TEXT_DIM: Color = Color::Rgb(92, 100, 118);

pub const ACCENT_CYAN: Color = Color::Rgb(125, 207, 255);
pub const ACCENT_MINT: Color = Color::Rgb(115, 218, 202);
pub const ACCENT_GREEN: Color = Color::Rgb(158, 206, 106);
pub const ACCENT_BLUE: Color = Color::Rgb(122, 162, 247);
pub const ACCENT_AMBER: Color = Color::Rgb(224, 175, 104);
pub const ACCENT_RED: Color = Color::Rgb(247, 118, 142);
pub const ACCENT_MAGENTA: Color = Color::Rgb(187, 154, 247);
pub const ACCENT_PINK: Color = Color::Rgb(245, 169, 184);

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
    Style::default()
        .bg(BG_SELECTED)
        .fg(TEXT_PRIMARY)
        .add_modifier(Modifier::BOLD)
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
    match status {
        "coding" => Style::default()
            .fg(ACCENT_GREEN)
            .add_modifier(Modifier::BOLD),
        "testing" => Style::default()
            .fg(ACCENT_BLUE)
            .add_modifier(Modifier::BOLD),
        "idle" | "connected" => Style::default().fg(ACCENT_MINT),
        "disconnected" => Style::default().fg(ACCENT_RED).add_modifier(Modifier::DIM),
        _ => Style::default().fg(TEXT_MUTED),
    }
}

pub fn role_badge_style(role: &str) -> Style {
    match role {
        "mastermind" => Style::default()
            .fg(ACCENT_MAGENTA)
            .add_modifier(Modifier::BOLD),
        "worker" => Style::default()
            .fg(ACCENT_CYAN)
            .add_modifier(Modifier::BOLD),
        _ => Style::default().fg(TEXT_DIM),
    }
}

pub fn task_status_style(status: &str) -> Style {
    match status {
        "ready" => Style::default().fg(ACCENT_CYAN),
        "in_progress" => Style::default().fg(ACCENT_GREEN),
        "review" => Style::default().fg(ACCENT_BLUE),
        "blocked" | "orphaned" => Style::default().fg(ACCENT_RED).add_modifier(Modifier::BOLD),
        "done" => Style::default().fg(TEXT_DIM),
        _ => Style::default().fg(TEXT_MUTED),
    }
}
