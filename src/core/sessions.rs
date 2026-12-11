use std::str::FromStr;

use anyhow::bail;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::core::liveness;
use crate::core::mastermind;
use crate::store::Store;
use crate::util::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Unassigned,
    Mastermind,
    Worker,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Unassigned => "unassigned",
            Role::Mastermind => "mastermind",
            Role::Worker => "worker",
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Role {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "unassigned" => Ok(Role::Unassigned),
            "mastermind" => Ok(Role::Mastermind),
            "worker" => Ok(Role::Worker),
            other => bail!("invalid role '{other}': expected 'mastermind' or 'worker'"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: String,
    pub client_name: String,
    pub client_version: String,
    pub model: Option<String>,
    pub pid: i64,
    pub ppid: i64,
    pub role: Role,
    pub status: String,
    pub current_task_id: Option<String>,
    pub started_at: i64,
    pub last_seen: i64,
    pub proc_start_time: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TakeoverRequest {
    pub request_id: i64,
    pub challenger_session_id: String,
    pub challenger_client: String,
    pub challenger_model: String,
    pub current_session_id: String,
    pub current_client: String,
    pub current_model: Option<String>,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum RegisterOutcome {
    Registered(SessionRecord),
    PendingTakeover(TakeoverRequest),
}

/// Insert a newly connected MCP session row (`status = 'connected'`).
pub fn create_session(
    store: &mut Store,
    session_id: &str,
    client_name: &str,
    client_version: &str,
    pid: u32,
    ppid: u32,
    proc_start_time: Option<u64>,
) -> anyhow::Result<()> {
    let now = now_ms();
    store.tx(|tx| {
        tx.execute(
            "INSERT OR REPLACE INTO sessions
             (session_id, client_name, client_version, model, pid, ppid, role, status,
              current_task_id, started_at, last_seen, proc_start_time)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, 'unassigned', 'connected', NULL, ?6, ?6, ?7)",
            params![
                session_id,
                client_name,
                client_version,
                pid as i64,
                ppid as i64,
                now,
                proc_start_time.map(|t| t as i64),
            ],
        )?;
        Ok(())
    })
}

/// Register a session as `mastermind` or `worker`.
///
/// When `require_tui_confirm` is `false` (direct library calls/tests), `force_takeover=true`
/// immediately transfers the single Mastermind lease.
pub fn register(
    store: &mut Store,
    session_id: &str,
    role: Role,
    model: &str,
    force_takeover: bool,
) -> anyhow::Result<SessionRecord> {
    match register_inner(store, session_id, role, model, force_takeover, false, None)? {
        RegisterOutcome::Registered(rec) => Ok(rec),
        RegisterOutcome::PendingTakeover(_) => {
            unreachable!("register without tui gate must not return pending takeover")
        }
    }
}

/// Register a session with strict single-Mastermind TUI confirmation gating.
///
/// If another **live** session currently holds `role = "mastermind"` and `force_takeover = true`,
/// this creates (or refreshes) a `'pending'` row in `mastermind_takeovers` while keeping the
/// challenger `unassigned` until the user approves or denies in `gary tui`.
pub fn register_with_tui_gate(
    store: &mut Store,
    session_id: &str,
    role: Role,
    model: &str,
    force_takeover: bool,
    reason: Option<&str>,
) -> anyhow::Result<RegisterOutcome> {
    register_inner(store, session_id, role, model, force_takeover, true, reason)
}

fn register_inner(
    store: &mut Store,
    session_id: &str,
    role: Role,
    model: &str,
    force_takeover: bool,
    require_tui_confirm: bool,
    reason: Option<&str>,
) -> anyhow::Result<RegisterOutcome> {
    if role == Role::Unassigned {
        bail!("cannot register with role 'unassigned'; choose 'mastermind' or 'worker'");
    }
    let now = now_ms();
    let clean_reason = reason.unwrap_or("").trim().to_string();

    store.tx(|tx| {
        let challenger_client: Option<String> = tx
            .query_row(
                "SELECT client_name FROM sessions WHERE session_id = ?1",
                [session_id],
                |r| r.get(0),
            )
            .ok();
        let Some(challenger_client) = challenger_client else {
            bail!("session '{session_id}' not found");
        };

        let mut takeover_from: Option<(String, Option<String>, &'static str)> = None;

        if role == Role::Mastermind {
            let mut others = Vec::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT session_id, client_name, model, pid, proc_start_time
                     FROM sessions
                     WHERE role = 'mastermind'
                       AND status != 'disconnected'
                       AND session_id != ?1",
                )?;
                let rows = stmt.query_map([session_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                    ))
                })?;
                for r in rows {
                    others.push(r?);
                }
            }

            let mut live_others = Vec::new();
            for (other_id, other_client, other_model, other_pid, other_start) in others {
                let alive = other_pid > 0
                    && liveness::pid_alive(other_pid as u32, other_start.map(|t| t as u64));
                if !alive {
                    disconnect_in_tx(tx, &other_id)?;
                    takeover_from =
                        Some((other_id, other_model, "previous_mastermind_exited"));
                } else {
                    live_others.push((other_id, other_client, other_model, other_pid));
                }
            }

            if let Some((other_id, other_client, other_model, other_pid)) = live_others.first() {
                if !force_takeover {
                    if require_tui_confirm {
                        bail!(
                            "mastermind lease held by session {other_id} ({other_client}, model {}, pid {other_pid}); pass force_takeover=true to request takeover confirmation in gary tui",
                            other_model.as_deref().unwrap_or("unknown")
                        );
                    } else {
                        bail!(
                            "mastermind lease held by session {other_id} ({other_client}, pid {other_pid}); pass force_takeover=true"
                        );
                    }
                }

                if require_tui_confirm {
                    tx.execute(
                        "UPDATE sessions
                         SET model = ?1, last_seen = ?2,
                             status = CASE WHEN status = 'disconnected' THEN 'connected' ELSE status END
                         WHERE session_id = ?3",
                        params![model, now, session_id],
                    )?;

                    let existing_id: Option<i64> = tx
                        .query_row(
                            "SELECT request_id
                             FROM mastermind_takeovers
                             WHERE challenger_session_id = ?1
                               AND current_session_id = ?2
                               AND status = 'pending'
                             ORDER BY request_id DESC
                             LIMIT 1",
                            params![session_id, other_id],
                            |r| r.get(0),
                        )
                        .ok();

                    let req_id = if let Some(eid) = existing_id {
                        if clean_reason.is_empty() {
                            tx.execute(
                                "UPDATE mastermind_takeovers
                                 SET challenger_model = ?1
                                 WHERE request_id = ?2",
                                params![model, eid],
                            )?;
                        } else {
                            tx.execute(
                                "UPDATE mastermind_takeovers
                                 SET challenger_model = ?1, reason = ?2
                                 WHERE request_id = ?3",
                                params![model, clean_reason, eid],
                            )?;
                        }
                        eid
                    } else {
                        tx.execute(
                            "INSERT INTO mastermind_takeovers
                             (challenger_session_id, challenger_client, challenger_model,
                              current_session_id, current_client, current_model,
                              reason, status, created_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
                            params![
                                session_id,
                                challenger_client,
                                model,
                                other_id,
                                other_client,
                                other_model,
                                clean_reason,
                                now
                            ],
                        )?;
                        tx.last_insert_rowid()
                    };

                    let req = get_takeover_request_tx(tx, req_id)?
                        .ok_or_else(|| anyhow::anyhow!("takeover request {req_id} vanished"))?;
                    return Ok(RegisterOutcome::PendingTakeover(req));
                }

                for (oid, _, omodel, _) in live_others {
                    tx.execute(
                        "UPDATE sessions SET role = 'unassigned', last_seen = ?1 WHERE session_id = ?2",
                        params![now, oid],
                    )?;
                    takeover_from = Some((oid, omodel, "force_takeover"));
                }
            }

            tx.execute(
                "UPDATE mastermind_takeovers
                 SET status = 'cancelled', decided_at = ?1
                 WHERE status = 'pending'",
                params![now],
            )?;

            if takeover_from.is_none()
                && let Some((prev_id, prev_model)) = mastermind::latest_mastermind_holder_tx(tx)?
                && prev_id != session_id
            {
                takeover_from = Some((prev_id, prev_model, "resumed_after_disconnect"));
            }
        }

        tx.execute(
            "UPDATE sessions
             SET role = ?1, model = ?2, last_seen = ?3,
                 status = CASE WHEN status = 'disconnected' THEN 'connected' ELSE status END
             WHERE session_id = ?4",
            params![role.as_str(), model, now, session_id],
        )?;

        if role == Role::Mastermind {
            let current_doc = mastermind::load_doc_tx(tx);
            if let Some((from_id, from_model, reason_tag)) = takeover_from {
                let from_lbl = from_model.as_deref().unwrap_or("unknown");
                let summary =
                    format!("Mastermind takeover ({reason_tag}): {from_lbl} -> {model}");
                mastermind::record_event_tx(
                    tx,
                    Some(session_id),
                    Some(model),
                    "takeover",
                    Some(&from_id),
                    from_model.as_deref(),
                    &summary,
                    current_doc.revision,
                    None,
                    now,
                )?;
            } else {
                let summary = format!("Mastermind registered ({model})");
                mastermind::record_event_tx(
                    tx,
                    Some(session_id),
                    Some(model),
                    "registered",
                    None,
                    None,
                    &summary,
                    current_doc.revision,
                    None,
                    now,
                )?;
            }
        }

        let rec = get_session_tx(tx, session_id)?
            .ok_or_else(|| anyhow::anyhow!("session '{session_id}' vanished"))?;
        Ok(RegisterOutcome::Registered(rec))
    })
}

/// Confirm and execute a pending Mastermind takeover request (`gary tui` `y`).
///
/// Atomically demotes any active competing Mastermind before promoting the challenger
/// so at most 1 active Mastermind ever exists.
pub fn approve_takeover(
    store: &mut Store,
    request_id: i64,
) -> anyhow::Result<(TakeoverRequest, SessionRecord)> {
    let now = now_ms();
    store.tx(|tx| {
        let Some(req) = get_takeover_request_tx(tx, request_id)? else {
            bail!("takeover request #{request_id} not found");
        };
        if req.status != "pending" {
            bail!(
                "takeover request #{request_id} is already '{}'",
                req.status
            );
        }

        let Some(_challenger) = get_session_tx(tx, &req.challenger_session_id)? else {
            tx.execute(
                "UPDATE mastermind_takeovers SET status = 'cancelled', decided_at = ?1 WHERE request_id = ?2",
                params![now, request_id],
            )?;
            bail!(
                "challenger session '{}' no longer exists",
                req.challenger_session_id
            );
        };

        // Demote all other active Mastermind sessions first so idx_single_active_mastermind holds.
        tx.execute(
            "UPDATE sessions
             SET role = 'unassigned', last_seen = ?1
             WHERE role = 'mastermind'
               AND status != 'disconnected'
               AND session_id != ?2",
            params![now, req.challenger_session_id],
        )?;

        tx.execute(
            "UPDATE sessions
             SET role = 'mastermind', model = ?1, last_seen = ?2,
                 status = CASE WHEN status = 'disconnected' THEN 'connected' ELSE status END
             WHERE session_id = ?3",
            params![req.challenger_model, now, req.challenger_session_id],
        )?;

        tx.execute(
            "UPDATE mastermind_takeovers
             SET status = 'approved', decided_at = ?1
             WHERE request_id = ?2",
            params![now, request_id],
        )?;
        tx.execute(
            "UPDATE mastermind_takeovers
             SET status = 'cancelled', decided_at = ?1
             WHERE status = 'pending' AND request_id != ?2",
            params![now, request_id],
        )?;

        let current_doc = mastermind::load_doc_tx(tx);
        let from_lbl = req.current_model.as_deref().unwrap_or("unknown");
        let summary = format!(
            "Mastermind takeover (confirmed in gary tui): {from_lbl} -> {}",
            req.challenger_model
        );
        mastermind::record_event_tx(
            tx,
            Some(&req.challenger_session_id),
            Some(&req.challenger_model),
            "takeover",
            Some(&req.current_session_id),
            req.current_model.as_deref(),
            &summary,
            current_doc.revision,
            None,
            now,
        )?;

        let updated_req = get_takeover_request_tx(tx, request_id)?
            .ok_or_else(|| anyhow::anyhow!("takeover request #{request_id} vanished"))?;
        let promoted = get_session_tx(tx, &req.challenger_session_id)?
            .ok_or_else(|| anyhow::anyhow!("challenger session vanished"))?;
        Ok((updated_req, promoted))
    })
}

/// Deny a pending Mastermind takeover request (`gary tui` `n`), keeping the current Mastermind active.
pub fn deny_takeover(store: &mut Store, request_id: i64) -> anyhow::Result<TakeoverRequest> {
    let now = now_ms();
    store.tx(|tx| {
        let Some(req) = get_takeover_request_tx(tx, request_id)? else {
            bail!("takeover request #{request_id} not found");
        };
        if req.status != "pending" {
            bail!(
                "takeover request #{request_id} is already '{}'",
                req.status
            );
        }
        tx.execute(
            "UPDATE mastermind_takeovers
             SET status = 'denied', decided_at = ?1
             WHERE request_id = ?2",
            params![now, request_id],
        )?;
        get_takeover_request_tx(tx, request_id)?
            .ok_or_else(|| anyhow::anyhow!("takeover request #{request_id} vanished"))
    })
}

pub fn get_takeover_request(
    conn: &Connection,
    request_id: i64,
) -> anyhow::Result<Option<TakeoverRequest>> {
    let mut stmt = conn.prepare(
        "SELECT request_id, challenger_session_id, challenger_client, challenger_model,
                current_session_id, current_client, current_model, reason,
                status, created_at, decided_at
         FROM mastermind_takeovers
         WHERE request_id = ?1",
    )?;
    let mut rows = stmt.query_map([request_id], map_takeover_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

fn get_takeover_request_tx(
    tx: &Transaction<'_>,
    request_id: i64,
) -> anyhow::Result<Option<TakeoverRequest>> {
    let mut stmt = tx.prepare(
        "SELECT request_id, challenger_session_id, challenger_client, challenger_model,
                current_session_id, current_client, current_model, reason,
                status, created_at, decided_at
         FROM mastermind_takeovers
         WHERE request_id = ?1",
    )?;
    let mut rows = stmt.query_map([request_id], map_takeover_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

pub fn latest_pending_takeover(conn: &Connection) -> anyhow::Result<Option<TakeoverRequest>> {
    let mut stmt = conn.prepare(
        "SELECT request_id, challenger_session_id, challenger_client, challenger_model,
                current_session_id, current_client, current_model, reason,
                status, created_at, decided_at
         FROM mastermind_takeovers
         WHERE status = 'pending'
         ORDER BY request_id DESC
         LIMIT 1",
    )?;
    let mut rows = stmt.query_map([], map_takeover_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

pub fn list_takeover_requests(
    conn: &Connection,
    limit: usize,
) -> anyhow::Result<Vec<TakeoverRequest>> {
    let lim = (limit.max(1) as i64).min(100);
    let mut stmt = conn.prepare(
        "SELECT request_id, challenger_session_id, challenger_client, challenger_model,
                current_session_id, current_client, current_model, reason,
                status, created_at, decided_at
         FROM mastermind_takeovers
         ORDER BY request_id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([lim], map_takeover_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn active_mastermind_count(conn: &Connection) -> anyhow::Result<usize> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sessions WHERE role = 'mastermind' AND status != 'disconnected'",
        [],
        |r| r.get(0),
    )?;
    Ok(count.max(0) as usize)
}

fn map_takeover_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TakeoverRequest> {
    Ok(TakeoverRequest {
        request_id: r.get(0)?,
        challenger_session_id: r.get(1)?,
        challenger_client: r.get(2)?,
        challenger_model: r.get(3)?,
        current_session_id: r.get(4)?,
        current_client: r.get(5)?,
        current_model: r.get(6)?,
        reason: r.get(7)?,
        status: r.get(8)?,
        created_at: r.get(9)?,
        decided_at: r.get(10)?,
    })
}

/// Update `last_seen` for `session_id`.
pub fn touch(store: &mut Store, session_id: &str) -> anyhow::Result<()> {
    let now = now_ms();
    store.tx(|tx| {
        tx.execute(
            "UPDATE sessions SET last_seen = ?1 WHERE session_id = ?2",
            params![now, session_id],
        )?;
        Ok(())
    })
}

/// Disconnect `session_id` and mark any `in_progress` tasks assigned to it as `orphaned`.
pub fn disconnect(store: &mut Store, session_id: &str) -> anyhow::Result<usize> {
    store.tx(|tx| disconnect_in_tx(tx, session_id))
}

pub fn disconnect_in_tx(tx: &Transaction<'_>, session_id: &str) -> anyhow::Result<usize> {
    let now = now_ms();
    tx.execute(
        "UPDATE sessions
         SET status = 'disconnected', current_task_id = NULL, last_seen = ?1
         WHERE session_id = ?2",
        params![now, session_id],
    )?;
    let orphaned = tx.execute(
        "UPDATE tasks
         SET status = 'orphaned', assigned_session_id = NULL, updated_at = ?1
         WHERE assigned_session_id = ?2 AND status = 'in_progress'",
        params![now, session_id],
    )?;
    Ok(orphaned)
}

/// Verify that `session_id` holds `required` role, returning its `SessionRecord`
/// or a clear role error.
pub fn require_role(
    conn: &Connection,
    session_id: &str,
    required: Role,
    tool_name: &str,
) -> anyhow::Result<SessionRecord> {
    let Some(sess) = get_session(conn, session_id)? else {
        bail!("session '{session_id}' not found; reconnect MCP session");
    };
    if sess.role != required {
        bail!(
            "tool {tool_name} requires role {required}; call register_session(role=...) first"
        );
    }
    Ok(sess)
}

pub fn get_session(conn: &Connection, session_id: &str) -> anyhow::Result<Option<SessionRecord>> {
    let mut stmt = conn.prepare(
        "SELECT session_id, client_name, client_version, model, pid, ppid,
                role, status, current_task_id, started_at, last_seen, proc_start_time
         FROM sessions WHERE session_id = ?1",
    )?;
    let mut rows = stmt.query_map([session_id], map_session_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

fn get_session_tx(tx: &Transaction<'_>, session_id: &str) -> anyhow::Result<Option<SessionRecord>> {
    let mut stmt = tx.prepare(
        "SELECT session_id, client_name, client_version, model, pid, ppid,
                role, status, current_task_id, started_at, last_seen, proc_start_time
         FROM sessions WHERE session_id = ?1",
    )?;
    let mut rows = stmt.query_map([session_id], map_session_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

pub fn list_sessions(conn: &Connection) -> anyhow::Result<Vec<SessionRecord>> {
    let mut stmt = conn.prepare(
        "SELECT session_id, client_name, client_version, model, pid, ppid,
                role, status, current_task_id, started_at, last_seen, proc_start_time
         FROM sessions
         ORDER BY CASE WHEN status = 'disconnected' THEN 1 ELSE 0 END, last_seen DESC",
    )?;
    let rows = stmt.query_map([], map_session_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let role_str: String = r.get(6)?;
    let role = Role::from_str(&role_str).unwrap_or(Role::Unassigned);
    Ok(SessionRecord {
        session_id: r.get(0)?,
        client_name: r.get(1)?,
        client_version: r.get(2)?,
        model: r.get(3)?,
        pid: r.get(4)?,
        ppid: r.get(5)?,
        role,
        status: r.get(7)?,
        current_task_id: r.get(8)?,
        started_at: r.get(9)?,
        last_seen: r.get(10)?,
        proc_start_time: r.get(11)?,
    })
}
