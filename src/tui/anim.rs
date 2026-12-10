//! Pure animation frame helpers driven by `app.tick_count` (100ms per tick).

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::core::pet::PetState;
use crate::tui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetMood {
    Sleepy,
    Chill,
    Cheerful,
    Hyped,
    Celebrating,
    Hungry,
}

impl PetMood {
    pub fn label(&self) -> &'static str {
        match self {
            PetMood::Sleepy => "sleepy",
            PetMood::Chill => "chill",
            PetMood::Cheerful => "cheerful",
            PetMood::Hyped => "hyped!",
            PetMood::Celebrating => "party!",
            PetMood::Hungry => "hungry",
        }
    }
}

pub fn derive_pet_mood(
    pet: &PetState,
    active_workers: usize,
    review_count: usize,
    celebrating: bool,
) -> PetMood {
    if celebrating {
        PetMood::Celebrating
    } else if pet.hunger < 30 {
        PetMood::Hungry
    } else if active_workers >= 2 {
        PetMood::Hyped
    } else if active_workers == 1 || review_count > 0 {
        PetMood::Cheerful
    } else if pet.happiness >= 75 {
        PetMood::Chill
    } else {
        PetMood::Sleepy
    }
}

/// Animated snail mascot in the sticky header.
pub fn snail_header_frame(tick: u64, has_active: bool, has_collision: bool) -> &'static str {
    if has_collision {
        const FRAMES: &[&str] = &["!_@_O", "?_@_o"];
        return FRAMES[((tick / 3) as usize) % FRAMES.len()];
    }
    if has_active {
        const FRAMES: &[&str] = &["·_@_o", "··_@_O", "···_@_o", "··_@_o"];
        return FRAMES[((tick / 3) as usize) % FRAMES.len()];
    }
    const IDLE_FRAMES: &[&str] = &["_@_o", "_@_o", "_@_O", "_@_o", "_@_-", "_@_o"];
    IDLE_FRAMES[((tick / 5) as usize) % IDLE_FRAMES.len()]
}

/// Cute 4-line animated ASCII snail shown in `[1] Pulse` when no sessions are connected yet.
pub fn empty_pulse_snail(tick: u64) -> [&'static str; 4] {
    match (tick / 5) % 4 {
        0 => [
            "    .----.   @   @   ",
            "   / .-\"-.`.  \\v/    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` or paste a Starter Prompt.",
            " ,-\\ `-.' /.'  /     ",
        ],
        1 => [
            "    .----.   o   o   ",
            "   / .-\"-.`.  \\|/    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` or paste a Starter Prompt.",
            " ,-\\ `-.' /.'  /     ",
        ],
        2 => [
            "    .----.   -   -   ",
            "   / .-\"-.`.  \\v/    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` or paste a Starter Prompt.",
            " ,-\\ `-.' /.'  /     ",
        ],
        _ => [
            "    .----.   @   @   ",
            "   / .-\"-.`.  /v\\    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` or paste a Starter Prompt.",
            " ,-\\ `-.' /.'  /     ",
        ],
    }
}

/// Render Gary the Snail's interactive miniature terrarium widget lines.
pub fn pet_terrarium_lines(pet: &PetState, mood: PetMood, tick: u64) -> Vec<Line<'static>> {
    let (_, hat_icon) = pet.current_hat();
    // Ping-pong horizontal wander offset 0..=8
    let phase = ((tick / 5) % 16) as usize;
    let offset = if phase <= 8 { phase } else { 16 - phase };
    let pad = " ".repeat(offset);

    let (eyes, mouth, particle) = match mood {
        PetMood::Celebrating => {
            if (tick / 2).is_multiple_of(2) {
                ("^   ^", "\\o/", "✦ 🎉 *")
            } else {
                ("★   ★", "\\v/", "* ✦ ♪")
            }
        }
        PetMood::Hyped => {
            if (tick / 2).is_multiple_of(2) {
                ("@   @", "\\v/", "♪ ✦")
            } else {
                ("O   O", "\\|/", "✦ ♪")
            }
        }
        PetMood::Cheerful => ("@   @", "\\v/", "♪"),
        PetMood::Hungry => ("o   o", "\\~/", "(leaf?)"),
        PetMood::Sleepy => {
            if (tick / 6).is_multiple_of(2) {
                ("-   -", "\\_/", "zZz")
            } else {
                ("-   -", "\\_/", " zZ")
            }
        }
        PetMood::Chill => {
            if (tick / 8).is_multiple_of(5) {
                ("-   -", "\\v/", "")
            } else {
                ("@   @", "\\v/", "·")
            }
        }
    };

    let hat_line = if hat_icon.is_empty() {
        format!("{pad}               {particle}")
    } else {
        format!("{pad}    {hat_icon}          {particle}")
    };

    let ground_scroll = match (tick / 4) % 4 {
        0 => "~~..~~..*..~~..~~..*..~~..~~",
        1 => ".~~..~~..*..~~..~~..*..~~..~",
        2 => "..~~..~~..*..~~..~~..*..~~..",
        _ => "~..~~..~~..*..~~..~~..*..~~.",
    };

    let happy_bar = mini_bar(pet.happiness, 5);
    let full_bar = mini_bar(pet.hunger, 5);

    vec![
        Line::from(Span::styled(
            hat_line,
            Style::default().fg(theme::ACCENT_AMBER),
        )),
        Line::from(Span::styled(
            format!("{pad}   .----.   {eyes}"),
            Style::default()
                .fg(theme::ACCENT_MINT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("{pad}  / .-\"-.`.  {mouth}"),
            Style::default().fg(theme::ACCENT_CYAN),
        )),
        Line::from(Span::styled(
            format!("{pad}  | | '\\ \\ \\_/ )"),
            Style::default().fg(theme::ACCENT_CYAN),
        )),
        Line::from(Span::styled(
            format!("{pad},-' `-.' /.'  /"),
            Style::default().fg(theme::ACCENT_BLUE),
        )),
        Line::from(Span::styled(
            ground_scroll,
            Style::default().fg(theme::ACCENT_GREEN),
        )),
        Line::from(vec![
            Span::styled(
                format!("Lv.{} ", pet.level),
                Style::default()
                    .fg(theme::ACCENT_MAGENTA)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("({}/{}) ", pet.xp, pet.xp_for_next_level()),
                theme::muted_style(),
            ),
            Span::styled(
                format!("[{}]", mood.label()),
                Style::default().fg(theme::ACCENT_PINK),
            ),
        ]),
        Line::from(vec![
            Span::styled("♥ ", Style::default().fg(theme::ACCENT_RED)),
            Span::styled(happy_bar, Style::default().fg(theme::ACCENT_PINK)),
            Span::styled("  🌿 ", Style::default().fg(theme::ACCENT_GREEN)),
            Span::styled(full_bar, Style::default().fg(theme::ACCENT_GREEN)),
            Span::styled("  f:feed P:pet H:hat", theme::dim_style()),
        ]),
    ]
}

fn mini_bar(pct: u8, width: usize) -> String {
    let filled = (((pct as usize).min(100)) * width).div_ceil(100).min(width);
    let mut s = String::with_capacity(width);
    for i in 0..width {
        s.push(if i < filled { '█' } else { '░' });
    }
    s
}

/// Per-session status spinner or badge glyph.
pub fn status_spinner(status: &str, tick: u64) -> &'static str {
    match status {
        "coding" => {
            const BRAILLE: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            BRAILLE[(tick as usize) % BRAILLE.len()]
        }
        "testing" => {
            const BOUNCE: &[&str] = &["[=   ]", "[ =  ]", "[  = ]", "[   =]", "[  = ]", "[ =  ]"];
            BOUNCE[((tick / 2) as usize) % BOUNCE.len()]
        }
        "idle" | "connected" => {
            const BREATHE: &[&str] = &["●", "◉", "○", "◉"];
            BREATHE[((tick / 4) as usize) % BREATHE.len()]
        }
        "disconnected" => "×",
        _ => "·",
    }
}

/// Compact 8-char live heartbeat waveform (`▁▂▃▄▅▆▇█`).
pub fn heartbeat_wave(tick: u64, active_count: usize) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    if active_count == 0 {
        let idx = ((tick / 6) % 2) as usize;
        let ch = BARS[idx];
        return std::iter::repeat_n(ch, 8).collect();
    }
    let phase = (tick as usize) % 8;
    let amp = active_count.clamp(1, 3);
    (0..8)
        .map(|i| {
            let d = (i + 8 - phase) % 8;
            let level = match d {
                0 => 4 + amp,
                1 | 7 => 2 + amp,
                2 | 6 => 1 + (amp / 2),
                _ => 0,
            }
            .min(BARS.len() - 1);
            BARS[level]
        })
        .collect()
}

/// Rotating radar sweep glyph for `[3] Radar`.
pub fn radar_sweep(tick: u64) -> &'static str {
    const SWEEP: &[&str] = &["◐", "◓", "◑", "◒"];
    SWEEP[((tick / 2) as usize) % SWEEP.len()]
}

/// 5-cell coupling heat bar (`░`/`▓`).
pub fn coupling_bar(total_coupling: usize) -> String {
    let filled = match total_coupling {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        6..=9 => 3,
        10..=14 => 4,
        _ => 5,
    };
    let mut s = String::with_capacity(5);
    for i in 0..5 {
        s.push(if i < filled { '▓' } else { '░' });
    }
    s
}

/// Alternating sparkle glyph for footer toast notifications.
pub fn toast_sparkle(tick: u64) -> &'static str {
    if (tick / 3).is_multiple_of(2) {
        "✦"
    } else {
        "✧"
    }
}

/// Subtle animated chevron for Gate review items.
pub fn gate_chevron(tick: u64) -> &'static str {
    if (tick / 4).is_multiple_of(2) {
        "»"
    } else {
        "›"
    }
}
