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

/// Register a session as `mastermind` (enforcing single live Mastermind lease
/// unless `force_takeover = true`) or `worker`, recording `model`.
pub fn register(
    store: &mut Store,
    session_id: &str,
    role: Role,
    model: &str,
    force_takeover: bool,
) -> anyhow::Result<SessionRecord> {
    if role == Role::Unassigned {
        bail!("cannot register with role 'unassigned'; choose 'mastermind' or 'worker'");
    }
    let now = now_ms();
    store.tx(|tx| {
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM sessions WHERE session_id = ?1",
            [session_id],
            |r| r.get(0),
        )?;
        if !exists {
            bail!("session '{session_id}' not found");
        }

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

            for (other_id, other_client, other_model, other_pid, other_start) in others {
                let alive = other_pid > 0
                    && liveness::pid_alive(other_pid as u32, other_start.map(|t| t as u64));
                if !alive {
                    disconnect_in_tx(tx, &other_id)?;
                    takeover_from =
                        Some((other_id, other_model, "previous_mastermind_exited"));
                } else if !force_takeover {
                    bail!(
                        "mastermind lease held by session {other_id} ({other_client}, pid {other_pid}); pass force_takeover=true"
                    );
                } else {
                    tx.execute(
                        "UPDATE sessions SET role = 'unassigned', last_seen = ?1 WHERE session_id = ?2",
                        params![now, other_id],
                    )?;
                    takeover_from = Some((other_id, other_model, "force_takeover"));
                }
            }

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
            if let Some((from_id, from_model, reason)) = takeover_from {
                let from_lbl = from_model.as_deref().unwrap_or("unknown");
                let summary =
                    format!("Mastermind takeover ({reason}): {from_lbl} -> {model}");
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

        get_session_tx(tx, session_id)?
            .ok_or_else(|| anyhow::anyhow!("session '{session_id}' vanished"))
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
