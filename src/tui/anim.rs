//! Pure animation frame helpers driven by `app.tick_count` (100ms per tick).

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
            "   | | '\\ \\ \\_/ )    Run `gary setup` then start an MCP session.",
            " ,-\\ `-.' /.'  /     ",
        ],
        1 => [
            "    .----.   o   o   ",
            "   / .-\"-.`.  \\|/    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` then start an MCP session.",
            " ,-\\ `-.' /.'  /     ",
        ],
        2 => [
            "    .----.   -   -   ",
            "   / .-\"-.`.  \\v/    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` then start an MCP session.",
            " ,-\\ `-.' /.'  /     ",
        ],
        _ => [
            "    .----.   @   @   ",
            "   / .-\"-.`.  /v\\    Waiting for AI agents...",
            "   | | '\\ \\ \\_/ )    Run `gary setup` then start an MCP session.",
            " ,-\\ `-.' /.'  /     ",
        ],
    }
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
        // Gentle breathing baseline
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
