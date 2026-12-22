#![deny(clippy::print_stdout, clippy::print_stderr)]

pub mod indexer;
pub mod languages;
pub mod overview;
pub mod query;
pub mod resolve;

use crate::store::Store;
use crate::util::now_ms;

/// Re-index the repository if `meta.last_index_ms` is missing or older than
/// `max_age_ms`. Returns `true` if indexing ran.
pub fn ensure_fresh(store: &mut Store, max_age_ms: i64) -> anyhow::Result<bool> {
    let last_ms = store
        .get_meta("last_index_ms")?
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    if now_ms().saturating_sub(last_ms) > max_age_ms {
        indexer::index_repo(store, false)?;
        return Ok(true);
    }
    Ok(false)
}
