//! Three-state RTS Fog-of-War memory primitive (`Unexplored` / `Visible` / `ExploredStale`).
//!
//! Complements `VisibilityTarget` and `reveal_tick` by preserving last-seen snapshots
//! after an entity leaves an actor's live line of sight so both UI and code AI operate
//! on identical, fair reconnaissance information.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::WorldTick;
use crate::digest::CanonicalHasher;
use crate::id::{ActorId, EntityId};
use crate::space::Coord3;

/// Stale snapshot retained after an actor loses live sight of an entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSeenRecord {
    pub entity_id: EntityId,
    pub last_seen_tick: WorldTick,
    pub last_pos: Coord3,
    pub summary: String,
}

/// Three-state fog-of-war visibility for a `(actor, entity)` pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibilityState {
    Unexplored,
    Visible(LastSeenRecord),
    ExploredStale(LastSeenRecord),
}

/// Deterministic per-actor fog-of-war memory table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FogMemory {
    last_seen: BTreeMap<(ActorId, EntityId), LastSeenRecord>,
    visible: BTreeMap<ActorId, BTreeSet<EntityId>>,
}

impl FogMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that `actor` currently sees `entity_id` at `pos` on `tick`.
    pub fn mark_visible(
        &mut self,
        actor: ActorId,
        entity_id: EntityId,
        pos: Coord3,
        summary: impl Into<String>,
        tick: WorldTick,
    ) {
        let rec = LastSeenRecord {
            entity_id,
            last_seen_tick: tick,
            last_pos: pos,
            summary: summary.into(),
        };
        self.last_seen.insert((actor, entity_id), rec);
        self.visible.entry(actor).or_default().insert(entity_id);
    }

    /// Transition `(actor, entity_id)` out of live sight while keeping its last-seen snapshot.
    pub fn mark_lost_sight(&mut self, actor: ActorId, entity_id: EntityId) {
        if let Some(set) = self.visible.get_mut(&actor) {
            set.remove(&entity_id);
            if set.is_empty() {
                self.visible.remove(&actor);
            }
        }
    }

    /// Clear all memory and visibility for `(actor, entity_id)`.
    pub fn forget(&mut self, actor: ActorId, entity_id: EntityId) {
        self.mark_lost_sight(actor, entity_id);
        self.last_seen.remove(&(actor, entity_id));
    }

    /// Query the current fog-of-war state of `entity_id` from `actor`'s perspective.
    pub fn state_of(&self, actor: ActorId, entity_id: EntityId) -> VisibilityState {
        let Some(rec) = self.last_seen.get(&(actor, entity_id)) else {
            return VisibilityState::Unexplored;
        };
        let is_live = self
            .visible
            .get(&actor)
            .is_some_and(|set| set.contains(&entity_id));
        if is_live {
            VisibilityState::Visible(rec.clone())
        } else {
            VisibilityState::ExploredStale(rec.clone())
        }
    }

    /// Deterministically list all known entities (`Visible` or `ExploredStale`) for `actor`.
    pub fn known_entities(&self, actor: ActorId) -> Vec<VisibilityState> {
        let live = self.visible.get(&actor);
        self.last_seen
            .range((actor, EntityId(0))..=(actor, EntityId(u64::MAX)))
            .map(|((_, eid), rec)| {
                if live.is_some_and(|s| s.contains(eid)) {
                    VisibilityState::Visible(rec.clone())
                } else {
                    VisibilityState::ExploredStale(rec.clone())
                }
            })
            .collect()
    }

    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_u64(self.last_seen.len() as u64);
        for ((actor, eid), rec) in &self.last_seen {
            h.update_u64(actor.0);
            h.update_u64(eid.0);
            h.update_u64(rec.last_seen_tick.0);
            h.update_i64(rec.last_pos.x);
            h.update_i64(rec.last_pos.y);
            h.update_i64(rec.last_pos.z);
            h.update_str(&rec.summary);
        }
        h.update_u64(self.visible.len() as u64);
        for (actor, set) in &self.visible {
            h.update_u64(actor.0);
            h.update_u64(set.len() as u64);
            for eid in set {
                h.update_u64(eid.0);
            }
        }
    }
}
