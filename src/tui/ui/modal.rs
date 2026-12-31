use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Clear, List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Wrap,
};

use crate::core::locks::LockRecord;
use crate::core::mastermind::brief_sid;
use crate::core::sessions::TakeoverRequest;
use crate::store::registry::RegistryEntry;
use crate::tui::app::{Notice, NoticeKind};
use crate::tui::theme::{self, TuiConfig};

pub fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let target_w = ((u32::from(r.width) * u32::from(percent_x)) / 100) as u16;
    let clamped_w = target_w.clamp(30.min(r.width), 80.min(r.width));
    let target_h = ((u32::from(r.height) * u32::from(percent_y)) / 100) as u16;
    let clamped_h = target_h.clamp(5.min(r.height), r.height);

    let x = r.x + r.width.saturating_sub(clamped_w) / 2;
    // Slightly above vertical center for crisp dialog posture
    let y_center = r.height.saturating_sub(clamped_h) / 2;
    let y = r.y + y_center.saturating_sub(1);
    Rect::new(x, y, clamped_w, clamped_h)
}

pub fn render_confirm_rethink(frame: &mut Frame, area: Rect, task_id: &str, cfg: &TuiConfig) {
    let pal = cfg.palette();
    let popup = centered_rect(70, 34, area);
    frame.render_widget(Clear, popup);
    let text = vec![
        Line::from(Span::styled(
            format!("Rethink task {task_id}? [y/N]"),
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Captures worktree diff + error log into the forensic ledger,"),
        Line::from("stashes dirty edits cleanly, and resets the task to 'ready'."),
        Line::from(""),
        Line::from(Span::styled(
            "Press y to confirm, or Enter / n / Esc to cancel.",
            theme::muted_style_cfg(cfg),
        )),
    ];
    let block = theme::modal_block("Confirm Rethink", cfg);
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

/// Upper bound on the rows `text` takes when word-wrapped to `width` cells. A word longer
/// than a row, such as a long branch name, is counted as starting on a row of its own.
fn wrapped_rows(text: &str, width: usize) -> usize {
    let width = width.max(1);
    let mut rows = 1;
    let mut used = 0;
    for word in text.split_whitespace() {
        let len = theme::cell_width(word);
        if used > 0 && used + 1 + len <= width {
            used += 1 + len;
            continue;
        }
        if used > 0 {
            rows += 1;
        }
        let full_rows = len.saturating_sub(1) / width;
        rows += full_rows;
        used = len - full_rows * width;
    }
    rows
}

/// Ask whether to merge `branch` into `target`. The popup grows as needed, so that a long
/// branch name wraps instead of being cut off.
pub fn render_confirm_merge(
    frame: &mut Frame,
    area: Rect,
    task_id: &str,
    branch: &str,
    target: &str,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let text = vec![
        Line::from(Span::styled(
            format!("Merge {task_id} ({branch}) into {target}? [y/N]"),
            Style::default().fg(pal.green).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Runs `git merge --no-ff` in your project and marks the task done."),
        Line::from(""),
        Line::from(Span::styled(
            "Press y to merge, or Enter / n / Esc to cancel.",
            theme::muted_style_cfg(cfg),
        )),
    ];
    let popup = grow_to_fit(centered_rect(70, 32, area), area, &text);
    frame.render_widget(Clear, popup);
    let block = theme::modal_block("Merge", cfg);
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

/// Make `popup` tall enough for all of `text`, as far as `area` allows.
fn grow_to_fit(mut popup: Rect, area: Rect, text: &[Line]) -> Rect {
    let inner_width = usize::from(popup.width.saturating_sub(2));
    let rows: usize = text
        .iter()
        .map(|line| wrapped_rows(&line.to_string(), inner_width))
        .sum();
    let needed = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(area.height);
    if popup.height < needed {
        popup.height = needed;
        popup.y = area.y + (area.height - needed) / 2;
    }
    popup
}

pub fn render_confirm_unlock(
    frame: &mut Frame,
    area: Rect,
    path: &str,
    locks: &[LockRecord],
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let mut text = vec![
        Line::from(Span::styled(
            format!("Unlock {path}? [y/N]"),
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Workers will be able to change these again:"),
    ];
    for lock in locks {
        let who = if lock.locked_by == "human" { "you" } else { &lock.locked_by };
        let task = lock.task_id.as_ref().map(|t| format!(" for {t}")).unwrap_or_default();
        let folder = if lock.module_path == path { "" } else { " (whole folder)" };
        text.push(Line::from(format!(
            "- {}{folder}, locked by {who}{task}: {}",
            lock.module_path, lock.reason
        )));
    }
    text.push(Line::from(""));
    text.push(Line::from(Span::styled(
        "Press y to unlock, or Enter / n / Esc to cancel.",
        theme::muted_style_cfg(cfg),
    )));
    let popup = grow_to_fit(centered_rect(70, 32, area), area, &text);
    frame.render_widget(Clear, popup);
    let block = theme::modal_block("Unlock", cfg);
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

pub fn render_confirm_takeover(
    frame: &mut Frame,
    area: Rect,
    req: &TakeoverRequest,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let popup = centered_rect(76, 48, area);
    frame.render_widget(Clear, popup);

    let cur_model = req.current_model.as_deref().unwrap_or("unknown");
    let mut text = vec![
        Line::from(Span::styled(
            "Approve Mastermind handover to incoming LLM session? [y/N]",
            Style::default().fg(pal.amber).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("Current:    ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!(
                    "{} ({}) [{}]",
                    req.current_client,
                    cur_model,
                    brief_sid(&req.current_session_id)
                ),
                Style::default().fg(pal.text_primary),
            ),
        ]),
        Line::from(vec![
            Span::styled("Challenger: ", theme::muted_style_cfg(cfg)),
            Span::styled(
                format!(
                    "{} ({}) [{}]",
                    req.challenger_client,
                    req.challenger_model,
                    brief_sid(&req.challenger_session_id)
                ),
                Style::default().fg(pal.cyan).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    if !req.reason.trim().is_empty() {
        text.push(Line::from(vec![
            Span::styled("Reason:     ", theme::muted_style_cfg(cfg)),
            Span::styled(req.reason.trim(), Style::default().fg(pal.text_primary)),
        ]));
    }
    text.push(Line::from(""));
    text.push(Line::from(Span::styled(
        "Only 1 Mastermind may be active. Approving demotes the current Mastermind.",
        Style::default().fg(pal.mint),
    )));
    text.push(Line::from(Span::styled(
        "[y] Approve  [n] Deny  [Esc] Decide later (reopen with O)",
        theme::muted_style_cfg(cfg),
    )));

    let title = format!("Mastermind Handover Request #{}", req.request_id);
    let block = theme::modal_block(&title, cfg);
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );
}

pub fn render_reject_notes(
    frame: &mut Frame,
    area: Rect,
    task_id: &str,
    input: &str,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let popup = centered_rect(72, 34, area);
    frame.render_widget(Clear, popup);
    let block = theme::modal_block("Send back", cfg);
    let inner = block.inner(popup);
    let text = vec![
        Line::from(Span::styled(
            format!("Reject task {task_id} - enter guidance notes:"),
            Style::default().fg(pal.red).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("> ", Style::default().fg(pal.cyan)),
            Span::raw(input),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Press Enter to reject, Esc to cancel.",
            theme::muted_style_cfg(cfg),
        )),
    ];
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        popup,
    );

    if inner.height >= 3 && inner.width >= 4 {
        let x = inner
            .x
            .saturating_add(2 + theme::cell_width(input) as u16)
            .min(inner.right().saturating_sub(1));
        frame.set_cursor_position((x, inner.y + 2));
    }
}

/// Ask for a reason. `text` says what it is for, its first line highlighted.
pub fn render_reason(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    text: &[String],
    input: &str,
    action: &str,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let bold = Style::default().fg(pal.red).add_modifier(Modifier::BOLD);
    let cursor = if cfg.ascii { "_" } else { "▏" };
    let mut lines: Vec<Line> = Vec::new();
    for (i, line) in text.iter().enumerate() {
        lines.push(Line::from(Span::styled(line.clone(), if i == 0 { bold } else { Style::default() })));
    }
    lines.extend([
        Line::from(""),
        Line::from(vec![Span::styled("> ", Style::default().fg(pal.cyan)), Span::raw(format!("{input}{cursor}"))]),
        Line::from(""),
        Line::from(Span::styled(
            format!("Press Enter to {action}, Esc to cancel."),
            theme::muted_style_cfg(cfg),
        )),
    ]);
    let popup = grow_to_fit(centered_rect(72, 34, area), area, &lines);
    frame.render_widget(Clear, popup);
    let block = theme::modal_block(title, cfg);
    frame.render_widget(Paragraph::new(lines).block(block).wrap(Wrap { trim: false }), popup);
}

pub fn render_project_switcher(
    frame: &mut Frame,
    area: Rect,
    projects: &[(String, RegistryEntry)],
    selected: usize,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let popup = centered_rect(76, 60, area);
    frame.render_widget(Clear, popup);

    let items: Vec<ListItem> = if projects.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No registered repositories.",
            theme::muted_style_cfg(cfg),
        )))]
    } else {
        projects
            .iter()
            .map(|(hash, entry)| {
                let p_str = entry.path.display().to_string();
                let p_short = theme::truncate_start(&p_str, 34, cfg.ascii);
                ListItem::new(Line::from(vec![
                    Span::styled(format!("[{}] ", entry.mode), Style::default().fg(pal.cyan)),
                    Span::styled(
                        format!("{} ", entry.name),
                        Style::default()
                            .fg(pal.text_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{p_short} ({})", &hash[..8.min(hash.len())]),
                        theme::muted_style_cfg(cfg),
                    ),
                ]))
            })
            .collect()
    };

    let block = theme::modal_block("Project Switcher (Enter to switch, Esc to close)", cfg);
    let list = List::new(items)
        .block(block)
        .highlight_style(theme::selection_style(true, cfg));

    let mut state = ListState::default();
    if !projects.is_empty() {
        state.select(Some(selected.min(projects.len() - 1)));
    }
    frame.render_stateful_widget(list, popup, &mut state);
}

pub fn render_message_log(
    frame: &mut Frame,
    area: Rect,
    messages: &[Notice],
    scroll: u16,
    cfg: &TuiConfig,
) {
    let pal = cfg.palette();
    let g = cfg.glyphs();
    let popup = centered_rect(80, 72, area);
    frame.render_widget(Clear, popup);

    let block = theme::modal_block("Session Message Log (j/k scroll, Esc to close)", cfg);
    let lines: Vec<Line> = if messages.is_empty() {
        vec![Line::from(Span::styled(
            "No messages logged in this session yet.",
            theme::muted_style_cfg(cfg),
        ))]
    } else {
        messages
            .iter()
            .rev()
            .map(|n| {
                let (tag, fg) = match n.kind {
                    NoticeKind::Success => (g.ok, pal.green),
                    NoticeKind::Warning => (g.warn, pal.amber),
                    NoticeKind::Error => (g.err, pal.red),
                    NoticeKind::Info => (g.active, pal.cyan),
                };
                Line::from(vec![
                    Span::styled(format!("{} ", n.timestamp), theme::muted_style_cfg(cfg)),
                    Span::styled(
                        format!("{tag:<3} "),
                        Style::default().fg(fg).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(&n.text, Style::default().fg(pal.text_primary)),
                ])
            })
            .collect()
    };

    let total_lines = lines.len();
    let inner_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1)])
        .split(popup);
    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    frame.render_widget(para, inner_layout[0]);

    if total_lines > popup.height.saturating_sub(2) as usize {
        let mut sb_state = ScrollbarState::new(total_lines).position(scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::default().orientation(ScrollbarOrientation::VerticalRight),
            popup.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut sb_state,
        );
    }
}
