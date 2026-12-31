pub mod anim;
pub mod app;
pub mod diff;
pub mod event;
pub mod theme;
pub mod ui;

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, KeyCode,
    KeyEvent, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::store::Store;
use crate::tui::app::{AppState, Modal, Tab};
use crate::tui::event::{AppEvent, poll_event};
use crate::tui::theme::TuiConfig;
use crate::tui::ui::palette::filtered_palette_items;

/// Run the passive side-pane TUI cockpit with environment-detected config.
pub fn run_tui(repo: &Path) -> anyhow::Result<()> {
    run_tui_with_config(repo, TuiConfig::from_env())
}

/// Run the passive side-pane TUI cockpit with an explicit [`TuiConfig`].
pub fn run_tui_with_config(repo: &Path, cfg: TuiConfig) -> anyhow::Result<()> {
    let store = Store::open(repo)?;
    let mut app = AppState::new_with_config(store, cfg)?;

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;

    // Install panic hook to restore extra modes and terminal state cleanly.
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mut out = io::stdout();
        let _ = execute!(
            out,
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
        prev_hook(info);
    }));

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let res = event_loop(&mut terminal, &mut app);

    let _ = execute!(
        terminal.backend_mut(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
    let _ = terminal.show_cursor();

    res
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut AppState,
) -> anyhow::Result<()> {
    let mut last_tick = Instant::now();
    while !app.should_quit {
        terminal.draw(|frame| ui::draw(frame, app))?;

        let timeout = Duration::from_millis(100).saturating_sub(last_tick.elapsed());
        match poll_event(timeout)? {
            AppEvent::Key(key) => {
                let prev_mouse = app.mouse_enabled;
                handle_key(app, key);
                if app.mouse_enabled != prev_mouse {
                    if app.mouse_enabled {
                        let _ = execute!(terminal.backend_mut(), EnableMouseCapture);
                    } else {
                        let _ = execute!(terminal.backend_mut(), DisableMouseCapture);
                    }
                }
            }
            AppEvent::Mouse(_) => {}
            AppEvent::Resize(_, _) => {}
            AppEvent::Tick => {}
        }

        if last_tick.elapsed() >= Duration::from_millis(100) {
            app.on_tick();
            last_tick = Instant::now();
        }
    }
    Ok(())
}

pub fn handle_key(app: &mut AppState, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    // Modal handling takes precedence
    match std::mem::replace(&mut app.modal, Modal::None) {
        Modal::None => {}
        Modal::Help { scroll } => {
            let last = app.help_max_scroll.get();
            let scroll = match key.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => return,
                KeyCode::Up | KeyCode::Char('k') => scroll.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => scroll.saturating_add(1).min(last),
                KeyCode::PageUp => scroll.saturating_sub(8),
                KeyCode::PageDown | KeyCode::Char(' ') => scroll.saturating_add(8).min(last),
                _ => scroll,
            };
            app.modal = Modal::Help { scroll };
            return;
        }
        Modal::Messages { mut scroll } => {
            match key.code {
                KeyCode::Esc | KeyCode::Char('L') | KeyCode::Char('q') => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    app.modal = Modal::Messages { scroll };
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = scroll.saturating_add(1);
                    app.modal = Modal::Messages { scroll };
                }
                KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(8);
                    app.modal = Modal::Messages { scroll };
                }
                KeyCode::PageDown => {
                    scroll = scroll.saturating_add(8);
                    app.modal = Modal::Messages { scroll };
                }
                _ => app.modal = Modal::Messages { scroll },
            }
            return;
        }
        Modal::ConfirmRethink { task_id } => {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    app.confirm_rethink(&task_id);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                    app.notify_info(format!("Cancelled rethink for {task_id}"));
                }
                _ => app.modal = Modal::ConfirmRethink { task_id },
            }
            return;
        }
        Modal::ConfirmMerge { task_id, branch } => {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    app.confirm_merge(&task_id);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                    app.notify_info(format!("Cancelled merge for {task_id}"));
                }
                _ => app.modal = Modal::ConfirmMerge { task_id, branch },
            }
            return;
        }
        Modal::ConfirmUnlock { path, locks } => {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => app.confirm_unlock(&path, &locks),
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                    app.notify_info(format!("{path} stays locked"));
                }
                _ => app.modal = Modal::ConfirmUnlock { path, locks },
            }
            return;
        }
        Modal::ConfirmTakeover { request } => {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    app.confirm_approve_takeover(request.request_id);
                }
                KeyCode::Char('n') | KeyCode::Char('N') => {
                    app.confirm_deny_takeover(request.request_id);
                }
                KeyCode::Esc | KeyCode::Enter => {
                    app.defer_takeover(request.request_id);
                }
                _ => app.modal = Modal::ConfirmTakeover { request },
            }
            return;
        }
        Modal::RejectNotes { task_id, mut input } => {
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    app.confirm_reject(&task_id, &input);
                }
                KeyCode::Backspace => {
                    input.pop();
                    app.modal = Modal::RejectNotes { task_id, input };
                }
                KeyCode::Char(c) => {
                    input.push(c);
                    app.modal = Modal::RejectNotes { task_id, input };
                }
                _ => app.modal = Modal::RejectNotes { task_id, input },
            }
            return;
        }
        Modal::MergeAnyway { task_id, finding_ids, mut input } => {
            match key.code {
                KeyCode::Esc => return,
                KeyCode::Enter if !input.trim().is_empty() => {
                    app.confirm_merge_anyway(&task_id, &finding_ids, &input);
                    return;
                }
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                _ => {}
            }
            app.modal = Modal::MergeAnyway { task_id, finding_ids, input };
            return;
        }
        Modal::IgnoreFinding { finding_id, title, mut input } => {
            match key.code {
                KeyCode::Esc => return,
                KeyCode::Enter if !input.trim().is_empty() => {
                    app.confirm_ignore_finding(&finding_id, &input);
                    return;
                }
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                _ => {}
            }
            app.modal = Modal::IgnoreFinding { finding_id, title, input };
            return;
        }
        Modal::ProjectSwitcher { projects, mut selected } => {
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    selected = selected.saturating_sub(1);
                    app.modal = Modal::ProjectSwitcher { projects, selected };
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if !projects.is_empty() {
                        selected = (selected + 1).min(projects.len() - 1);
                    }
                    app.modal = Modal::ProjectSwitcher { projects, selected };
                }
                KeyCode::Enter => {
                    if let Some((_, entry)) = projects.get(selected)
                        && let Err(e) = app.switch_project(entry)
                    {
                        app.set_toast(format!("Switch failed: {e}"));
                    }
                }
                _ => app.modal = Modal::ProjectSwitcher { projects, selected },
            }
            return;
        }
        Modal::Palette { mut query, mut selected } => {
            let matches = filtered_palette_items(&query);
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Up => {
                    selected = selected.saturating_sub(1);
                    app.modal = Modal::Palette { query, selected };
                }
                KeyCode::Char('k') if ctrl => {
                    selected = selected.saturating_sub(1);
                    app.modal = Modal::Palette { query, selected };
                }
                KeyCode::Down => {
                    if !matches.is_empty() {
                        selected = (selected + 1).min(matches.len() - 1);
                    }
                    app.modal = Modal::Palette { query, selected };
                }
                KeyCode::Char('j') if ctrl => {
                    if !matches.is_empty() {
                        selected = (selected + 1).min(matches.len() - 1);
                    }
                    app.modal = Modal::Palette { query, selected };
                }
                KeyCode::Enter => {
                    if let Some(item) = matches.get(selected) {
                        app.execute_palette_action(item.action);
                    }
                }
                KeyCode::Backspace => {
                    query.pop();
                    selected = 0;
                    app.modal = Modal::Palette { query, selected };
                }
                KeyCode::Char(c) => {
                    query.push(c);
                    selected = 0;
                    app.modal = Modal::Palette { query, selected };
                }
                _ => app.modal = Modal::Palette { query, selected },
            }
            return;
        }
    }

    // Filter input mode
    if app.filter_active {
        match key.code {
            KeyCode::Esc => {
                app.filter_active = false;
                app.filter_text.clear();
                app.clamp_selections();
            }
            KeyCode::Enter => {
                app.filter_active = false;
            }
            KeyCode::Backspace => {
                app.filter_text.pop();
                app.clamp_selections();
            }
            KeyCode::Char(c) => {
                app.filter_text.push(c);
                app.clamp_selections();
            }
            _ => {}
        }
        return;
    }

    // Global & view shortcuts
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('p') => {
                app.modal = Modal::Palette {
                    query: String::new(),
                    selected: 0,
                };
                return;
            }
            KeyCode::Char('u') => {
                app.move_half_page(false);
                return;
            }
            KeyCode::Char('d') => {
                app.move_half_page(true);
                return;
            }
            _ => {}
        }
    }

    match key.code {
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('?') => app.modal = Modal::Help { scroll: 0 },
        KeyCode::Char('L') => app.modal = Modal::Messages { scroll: 0 },
        KeyCode::Char('z') => app.toggle_pause(),
        KeyCode::Char(':') => {
            app.modal = Modal::Palette {
                query: String::new(),
                selected: 0,
            };
        }
        KeyCode::Char('/') => {
            app.filter_active = true;
        }
        KeyCode::Esc => {
            if app.inspector_focused {
                app.inspector_focused = false;
            } else if !app.filter_text.is_empty() {
                app.filter_text.clear();
                app.clamp_selections();
            } else {
                app.dismiss_sticky_notice();
            }
        }
        KeyCode::Enter => {
            if app.tab == Tab::Radar && !app.inspector_focused && app.radar_toggle_selected_dir() {
                return;
            }
            if app.show_inspector {
                app.inspector_focused = !app.inspector_focused;
            }
        }
        KeyCode::Char(' ') if app.tab == Tab::Radar && !app.inspector_focused => {
            app.radar_toggle_selected_dir();
        }
        KeyCode::Char('h') if app.tab == Tab::Radar && !app.inspector_focused => {
            app.radar_collapse_or_parent();
        }
        KeyCode::Char('1') => {
            app.tab = Tab::Pulse;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
        }
        KeyCode::Char('2') => {
            app.tab = Tab::Board;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
        }
        KeyCode::Char('3') => {
            app.tab = Tab::Radar;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
            app.ensure_selected_radar_graph();
        }
        KeyCode::Char('4') => {
            app.tab = Tab::Gate;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
            app.ensure_selected_gate_diff();
        }
        KeyCode::Char('5') => {
            app.tab = Tab::Plan;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
        }
        KeyCode::Char('6') => {
            app.tab = Tab::Security;
            app.inspector_focused = false;
            app.inspector_scroll = 0;
        }
        KeyCode::Char('c') if app.tab == Tab::Security => app.check_security(),
        KeyCode::Char('e') if app.tab == Tab::Security => app.toggle_ignored_finding(),
        KeyCode::Tab | KeyCode::Right => {
            app.tab = app.tab.next();
            app.inspector_focused = false;
            app.inspector_scroll = 0;
            if app.tab == Tab::Gate {
                app.ensure_selected_gate_diff();
            } else if app.tab == Tab::Radar {
                app.ensure_selected_radar_graph();
            }
        }
        KeyCode::BackTab | KeyCode::Left => {
            app.tab = app.tab.prev();
            app.inspector_focused = false;
            app.inspector_scroll = 0;
            if app.tab == Tab::Gate {
                app.ensure_selected_gate_diff();
            } else if app.tab == Tab::Radar {
                app.ensure_selected_radar_graph();
            }
        }
        KeyCode::Char('g') | KeyCode::Home => app.jump_start(),
        KeyCode::Char('G') | KeyCode::End => app.jump_end(),
        KeyCode::Char(']') if app.tab == Tab::Plan => app.cycle_plan(1),
        KeyCode::Char('[') if app.tab == Tab::Plan => app.cycle_plan(-1),
        KeyCode::Char(']') => app.jump_gate_hunk(true),
        KeyCode::Char('[') => app.jump_gate_hunk(false),
        KeyCode::Up | KeyCode::Char('k') => {
            if app.inspector_focused {
                app.inspector_scroll = app.inspector_scroll.saturating_sub(1);
            } else {
                app.move_selection(-1);
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if app.inspector_focused {
                app.inspector_scroll = app.inspector_scroll.saturating_add(1);
            } else {
                app.move_selection(1);
            }
        }
        KeyCode::PageUp => {
            app.inspector_scroll = app.inspector_scroll.saturating_sub(10);
        }
        KeyCode::PageDown => {
            app.inspector_scroll = app.inspector_scroll.saturating_add(10);
        }
        KeyCode::Char('i') => {
            app.show_inspector = !app.show_inspector;
            if !app.show_inspector {
                app.inspector_focused = false;
            }
        }
        KeyCode::Char('m') => {
            app.mouse_enabled = !app.mouse_enabled;
            app.set_toast(if app.mouse_enabled {
                "Mouse capture ON"
            } else {
                "Mouse capture OFF"
            });
        }
        KeyCode::Char('p') => app.open_project_switcher(),
        KeyCode::Char('y') => app.copy_selected_brief(),
        KeyCode::Char('s') => app.copy_selected_starter_prompt(),
        KeyCode::Char('T') => app.copy_mastermind_takeover(),
        KeyCode::Char('O') => app.open_takeover_review(),
        KeyCode::Char('r') => {
            if let Some(tid) = app.selected_task_id() {
                app.modal = Modal::ConfirmRethink { task_id: tid };
            } else {
                app.set_toast("No task selected");
            }
        }
        KeyCode::Char('l') => app.toggle_selected_lock(),
        KeyCode::Char('R') => {
            if let Ok(stats) = crate::graph::indexer::index_repo(&mut app.store, false) {
                let _ = app.recompute_collisions();
                let _ = app.refresh_snapshot();
                app.set_toast(format!(
                    "Indexed {} files ({} changed) in {} ms",
                    stats.files_scanned, stats.files_changed, stats.ms
                ));
            }
        }
        KeyCode::Char('M') if app.tab == Tab::Gate => {
            app.ask_merge();
        }
        KeyCode::Char('X') if app.tab == Tab::Gate => {
            if let Some(t) = app.filtered_gate_tasks().get(app.selected_gate).cloned() {
                app.modal = Modal::RejectNotes {
                    task_id: t.task_id.clone(),
                    input: String::new(),
                };
            }
        }
        _ => {}
    }
}
