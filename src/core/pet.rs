use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::util::now_ms;

pub const PET_STATE_META_KEY: &str = "gary_pet_state";

pub const PET_HATS: &[(&str, &str)] = &[
    ("none", ""),
    ("leaf", "🌿"),
    ("cap", "🧢"),
    ("goggles", "🥽"),
    ("wizard", "🧙"),
    ("crown", "👑"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetState {
    pub name: String,
    pub xp: u64,
    pub level: u32,
    pub happiness: u8,
    pub hunger: u8,
    pub hat_index: usize,
    pub tasks_celebrated: u64,
    pub last_interaction_ms: i64,
}

impl Default for PetState {
    fn default() -> Self {
        Self {
            name: "Gary".to_string(),
            xp: 0,
            level: 1,
            happiness: 80,
            hunger: 80,
            hat_index: 1, // starts with cute leaf!
            tasks_celebrated: 0,
            last_interaction_ms: 0,
        }
    }
}

impl PetState {
    /// XP required to advance from current `level` to `level + 1`.
    pub fn xp_for_next_level(&self) -> u64 {
        (self.level.max(1) as u64) * 50
    }

    /// Number of hats unlocked at the current level (level 1 unlocks none+leaf, +1 per level).
    pub fn unlocked_hat_count(&self) -> usize {
        (self.level as usize + 1).clamp(2, PET_HATS.len())
    }

    pub fn current_hat(&self) -> (&'static str, &'static str) {
        let idx = self.hat_index.min(self.unlocked_hat_count() - 1);
        PET_HATS[idx]
    }

    pub fn award_xp(&mut self, amount: u64) -> bool {
        self.xp += amount;
        let mut leveled_up = false;
        while self.xp >= self.xp_for_next_level() {
            self.xp -= self.xp_for_next_level();
            self.level += 1;
            leveled_up = true;
        }
        leveled_up
    }
}

pub fn load_pet(conn: &Connection) -> PetState {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [PET_STATE_META_KEY],
            |r| r.get(0),
        )
        .ok();
    match raw {
        Some(s) => serde_json::from_str(&s).unwrap_or_default(),
        None => PetState::default(),
    }
}

pub fn save_pet(store: &Store, pet: &PetState) -> anyhow::Result<()> {
    let json = serde_json::to_string(pet)?;
    store.set_meta(PET_STATE_META_KEY, &json)?;
    Ok(())
}

/// Feed Gary a crisp garden leaf (+25 fullness, +10 happiness, +5 XP).
pub fn feed_pet(store: &Store) -> anyhow::Result<(PetState, bool)> {
    let mut pet = load_pet(&store.conn);
    pet.hunger = pet.hunger.saturating_add(25).min(100);
    pet.happiness = pet.happiness.saturating_add(10).min(100);
    pet.last_interaction_ms = now_ms();
    let leveled = pet.award_xp(5);
    save_pet(store, &pet)?;
    Ok((pet, leveled))
}

/// Pat Gary's shell (+15 happiness, +5 XP).
pub fn pat_pet(store: &Store) -> anyhow::Result<(PetState, bool)> {
    let mut pet = load_pet(&store.conn);
    pet.happiness = pet.happiness.saturating_add(15).min(100);
    pet.last_interaction_ms = now_ms();
    let leveled = pet.award_xp(5);
    save_pet(store, &pet)?;
    Ok((pet, leveled))
}

/// Cycle through Gary's unlocked hats.
pub fn cycle_hat(store: &Store) -> anyhow::Result<PetState> {
    let mut pet = load_pet(&store.conn);
    let unlocked = pet.unlocked_hat_count();
    pet.hat_index = (pet.hat_index + 1) % unlocked;
    pet.last_interaction_ms = now_ms();
    save_pet(store, &pet)?;
    Ok(pet)
}

/// Award +25 XP and happiness whenever new `done` tasks are observed.
/// Returns `Some(celebrated_delta)` if Gary celebrated new completions.
pub fn sync_pet_with_tasks(store: &Store, done_count: u64) -> anyhow::Result<Option<(PetState, bool)>> {
    let mut pet = load_pet(&store.conn);
    if done_count <= pet.tasks_celebrated {
        return Ok(None);
    }
    let delta = done_count - pet.tasks_celebrated;
    pet.tasks_celebrated = done_count;
    pet.happiness = pet.happiness.saturating_add((delta * 10).min(100) as u8).min(100);
    pet.last_interaction_ms = now_ms();
    let leveled = pet.award_xp(delta * 25);
    save_pet(store, &pet)?;
    Ok(Some((pet, leveled)))
}
