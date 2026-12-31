use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::store::Store;

pub const WORKFLOW_CONFIG_META_KEY: &str = "workflow_config";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowConfig {
    /// "human_triggered" (default) or "auto_watch"
    pub review_mode: String,
    /// "tui_gate" (default) or "mastermind_approve"
    pub merge_policy: String,
    /// Max parallel worker threads/sessions (1 = strictly serial)
    pub max_parallel_workers: usize,
    /// Preferred LLM coding CLIs/models (e.g. ["Claude Code", "Codex", "OpenCode"])
    pub preferred_llms: Vec<String>,
    /// Project verification command workers should run (e.g. "cargo test")
    pub test_command: String,
    /// Extra project conventions or user notes for Mastermind & Workers
    pub project_notes: String,
    /// "block" (default): leaked keys and serious flaws can't be submitted or merged.
    /// "warn": they are only shown.
    #[serde(default = "default_security_policy")]
    pub security_policy: String,
}

fn default_security_policy() -> String {
    crate::security::gate::BLOCK.to_string()
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            review_mode: "human_triggered".to_string(),
            merge_policy: "tui_gate".to_string(),
            max_parallel_workers: 2,
            preferred_llms: Vec::new(),
            test_command: String::new(),
            project_notes: String::new(),
            security_policy: default_security_policy(),
        }
    }
}

pub fn load_workflow_config(conn: &Connection) -> WorkflowConfig {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [WORKFLOW_CONFIG_META_KEY],
            |r| r.get(0),
        )
        .ok();
    match raw {
        Some(s) => serde_json::from_str(&s).unwrap_or_default(),
        None => WorkflowConfig::default(),
    }
}

pub fn save_workflow_config(store: &Store, cfg: &WorkflowConfig) -> anyhow::Result<()> {
    let json = serde_json::to_string(cfg)?;
    store.set_meta(WORKFLOW_CONFIG_META_KEY, &json)?;
    Ok(())
}
