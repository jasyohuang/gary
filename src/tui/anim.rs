//! Pure animation frame helpers driven by `app.tick_count` (100ms per tick),
//! honoring `TuiConfig` (`reduced_motion`, `ascii`, and adaptive `Palette`).

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::core::pet::{PET_HATS, PetState};
use crate::tui::theme::{self, TuiConfig};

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

pub fn effective_tick(tick: u64, cfg: &TuiConfig) -> u64 {
    if cfg.reduced_motion { 0 } else { tick }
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

pub fn snail_header_frame_cfg(
    tick: u64,
    has_active: bool,
    has_collision: bool,
    cfg: &TuiConfig,
) -> &'static str {
    if cfg.reduced_motion || cfg.ascii {
        return if has_collision { "!_@_O" } else { "_@_o" };
    }
    snail_header_frame(tick, has_active, has_collision)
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

/// Render Gary the Snail's interactive miniature terrarium widget lines (default config).
pub fn pet_terrarium_lines(pet: &PetState, mood: PetMood, tick: u64) -> Vec<Line<'static>> {
    pet_terrarium_lines_cfg(pet, mood, tick, &TuiConfig::default())
}

/// Config-aware interactive Gary the Snail terrarium (`Palette`, `reduced_motion`, `ascii`).
pub fn pet_terrarium_lines_cfg(
    pet: &PetState,
    mood: PetMood,
    tick: u64,
    cfg: &TuiConfig,
) -> Vec<Line<'static>> {
    let pal = cfg.palette();
    let t = effective_tick(tick, cfg);
    let (hat_name, hat_icon) = PET_HATS
        .get(pet.hat_index.min(pet.unlocked_hat_count().saturating_sub(1)))
        .copied()
        .unwrap_or(("none", ""));
    let hat_display = if cfg.ascii {
        if hat_name == "none" {
            ""
        } else {
            hat_name
        }
    } else {
        hat_icon
    };

    // Ping-pong horizontal wander offset 0..=8 (0 when reduced motion)
    let offset = if cfg.reduced_motion {
        2
    } else {
        let phase = ((t / 5) % 16) as usize;
        if phase <= 8 { phase } else { 16 - phase }
    };
    let pad = " ".repeat(offset);

    let (eyes, mouth, particle) = match mood {
        PetMood::Celebrating => {
            if cfg.ascii {
                ("^   ^", "\\o/", "* !")
            } else if (t / 2).is_multiple_of(2) {
                ("^   ^", "\\o/", "✦ *")
            } else {
                ("*   *", "\\v/", "* ✦")
            }
        }
        PetMood::Hyped => {
            if cfg.ascii {
                ("@   @", "\\v/", "!")
            } else if (t / 2).is_multiple_of(2) {
                ("@   @", "\\v/", "♪ ✦")
            } else {
                ("O   O", "\\|/", "✦ ♪")
            }
        }
        PetMood::Cheerful => ("@   @", "\\v/", if cfg.ascii { "+" } else { "♪" }),
        PetMood::Hungry => ("o   o", "\\~/", "(leaf?)"),
        PetMood::Sleepy => {
            if (t / 6).is_multiple_of(2) {
                ("-   -", "\\_/", "zZz")
            } else {
                ("-   -", "\\_/", " zZ")
            }
        }
        PetMood::Chill => {
            if !cfg.reduced_motion && (t / 8).is_multiple_of(5) {
                ("-   -", "\\v/", "")
            } else {
                ("@   @", "\\v/", if cfg.ascii { "." } else { "·" })
            }
        }
    };

    let hat_line = if hat_display.is_empty() {
        format!("{pad}               {particle}")
    } else {
        format!("{pad}    {hat_display:<8}   {particle}")
    };

    let ground_scroll = if cfg.reduced_motion {
        "~~..~~..*..~~..~~..*..~~..~~"
    } else {
        match (t / 4) % 4 {
            0 => "~~..~~..*..~~..~~..*..~~..~~",
            1 => ".~~..~~..*..~~..~~..*..~~..~",
            2 => "..~~..~~..*..~~..~~..*..~~..",
            _ => "~..~~..~~..*..~~..~~..*..~~.",
        }
    };

    let next_xp = pet.xp_for_next_level();
    let xp_bar = xp_progress_bar(pet.xp, next_xp, 8, cfg.ascii);

    vec![
        Line::from(Span::styled(hat_line, Style::default().fg(pal.amber))),
        Line::from(Span::styled(
            format!("{pad}   .----.   {eyes}"),
            Style::default().fg(pal.mint).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("{pad}  / .-\"-.`.  {mouth}"),
            Style::default().fg(pal.cyan),
        )),
        Line::from(Span::styled(
            format!("{pad}  | | '\\ \\ \\_/ )"),
            Style::default().fg(pal.cyan),
        )),
        Line::from(Span::styled(
            format!("{pad},-' `-.' /.'  /"),
            Style::default().fg(pal.blue),
        )),
        Line::from(Span::styled(ground_scroll, Style::default().fg(pal.green))),
        Line::from(vec![
            Span::styled(
                format!("Lv.{} ", pet.level),
                Style::default()
                    .fg(pal.magenta)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("[{xp_bar}] "), Style::default().fg(pal.cyan)),
            Span::styled(
                format!("{}/{} ", pet.xp, next_xp),
                theme::muted_style_cfg(cfg),
            ),
            Span::styled(format!("[{}]", mood.label()), Style::default().fg(pal.pink)),
        ]),
        Line::from(vec![
            Span::styled("Happy:", theme::muted_style_cfg(cfg)),
            Span::styled(format!("{}% ", pet.happiness), Style::default().fg(pal.pink)),
            Span::styled("Full:", theme::muted_style_cfg(cfg)),
            Span::styled(format!("{}% ", pet.hunger), Style::default().fg(pal.green)),
            Span::styled("f:feed P:pet H:hat", theme::muted_style_cfg(cfg)),
        ]),
    ]
}

/// Sub-cell determinate progress bar (`▏▎▍▌▋▊▉█`) with ASCII fallback (`#`).
pub fn xp_progress_bar(xp: u64, next: u64, width: usize, ascii: bool) -> String {
    if width == 0 {
        return String::new();
    }
    let denom = next.max(1);
    let num = xp.min(denom);
    if ascii {
        let filled = ((num * width as u64) / denom) as usize;
        let mut s = String::with_capacity(width);
        for i in 0..width {
            s.push(if i < filled { '#' } else { ' ' });
        }
        return s;
    }
    const PARTIALS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths_total = ((num * (width as u64) * 8) / denom) as usize;
    let full = eighths_total / 8;
    let rem = eighths_total % 8;
    let mut s = String::with_capacity(width);
    for i in 0..width {
        if i < full {
            s.push('█');
        } else if i == full && rem > 0 {
            s.push(PARTIALS[rem]);
        } else {
            s.push(' ');
        }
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
        "idle" | "connected" => "◉",
        "disconnected" => "✗",
        _ => "◦",
    }
}

pub fn status_spinner_cfg(status: &str, tick: u64, cfg: &TuiConfig) -> &'static str {
    if cfg.reduced_motion || cfg.ascii {
        return match status {
            "coding" => {
                if cfg.ascii {
                    "*"
                } else {
                    "◉"
                }
            }
            "testing" => "T",
            "idle" | "connected" => {
                if cfg.ascii {
                    "o"
                } else {
                    "◦"
                }
            }
            "disconnected" => {
                if cfg.ascii {
                    "x"
                } else {
                    "✗"
                }
            }
            _ => "-",
        };
    }
    status_spinner(status, tick)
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
    coupling_bar_cfg(total_coupling, false)
}

pub fn coupling_bar_cfg(total_coupling: usize, ascii: bool) -> String {
    let filled = match total_coupling {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        6..=9 => 3,
        10..=14 => 4,
        _ => 5,
    };
    let (on, off) = if ascii { ('#', '.') } else { ('▓', '░') };
    let mut s = String::with_capacity(5);
    for i in 0..5 {
        s.push(if i < filled { on } else { off });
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
