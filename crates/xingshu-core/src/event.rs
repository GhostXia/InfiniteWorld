use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{RevealTick, WorldTick};
use crate::digest::CanonicalHasher;
use crate::error::ErrorCode;
use crate::id::{ActorId, EntityId, EventSeq, RequestId, ResourceId};

/// Generic base action payloads (no game-specific content in core).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionPayload {
    Mint {
        to: ActorId,
        resource: ResourceId,
        amount: u64,
    },
    Transfer {
        to: ActorId,
        resource: ResourceId,
        amount: u64,
    },
    Reserve {
        resource: ResourceId,
        amount: u64,
    },
    Release {
        resource: ResourceId,
        amount: u64,
    },
    Burn {
        resource: ResourceId,
        amount: u64,
    },
    /// Contention action: claim up to `amount` from `pool_holder` into caller's account.
    /// Deterministic tie-breaking resolves simultaneous claims regardless of enqueue order.
    ClaimLastUnit {
        pool_holder: ActorId,
        resource: ResourceId,
        amount: u64,
    },
    /// Register an opaque entity owned by the caller.
    SpawnEntity {
        entity_id: EntityId,
        tag: String,
    },
    /// Mark a previously scheduled deferred task as cancelled so it will not fire (E25).
    CancelTask {
        task_id: u64,
    },
    /// Atomically transfer ownership of a unique (non-fungible) entity.
    TransferEntity {
        entity_id: EntityId,
        to: ActorId,
    },
    /// Generic mod-defined action routed through the same authoritative pipeline.
    Custom {
        mod_id: String,
        op: String,
        payload: String,
    },
}

impl ActionPayload {
    /// Canonical hash of the normalized action content used for request_conflict checks (E10).
    pub fn canonical_hash(&self) -> String {
        let mut h = CanonicalHasher::new();
        match self {
            ActionPayload::Mint {
                to,
                resource,
                amount,
            } => {
                h.update_str("mint");
                h.update_u64(to.0);
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::Transfer {
                to,
                resource,
                amount,
            } => {
                h.update_str("transfer");
                h.update_u64(to.0);
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::Reserve { resource, amount } => {
                h.update_str("reserve");
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::Release { resource, amount } => {
                h.update_str("release");
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::Burn { resource, amount } => {
                h.update_str("burn");
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::ClaimLastUnit {
                pool_holder,
                resource,
                amount,
            } => {
                h.update_str("claim_last_unit");
                h.update_u64(pool_holder.0);
                h.update_str(&resource.0);
                h.update_u64(*amount);
            }
            ActionPayload::SpawnEntity { entity_id, tag } => {
                h.update_str("spawn_entity");
                h.update_u64(entity_id.0);
                h.update_str(tag);
            }
            ActionPayload::CancelTask { task_id } => {
                h.update_str("cancel_task");
                h.update_u64(*task_id);
            }
            ActionPayload::TransferEntity { entity_id, to } => {
                h.update_str("transfer_entity");
                h.update_u64(entity_id.0);
                h.update_u64(to.0);
            }
            ActionPayload::Custom {
                mod_id,
                op,
                payload,
            } => {
                h.update_str("custom");
                h.update_str(mod_id);
                h.update_str(op);
                h.update_str(payload);
            }
        }
        h.finalize_hex()
    }
}

/// Audience allowed to observe an event once its `reveal_tick` has arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibilityTarget {
    Actor(ActorId),
    Group(BTreeSet<ActorId>),
    Public,
}

impl VisibilityTarget {
    pub fn allows(&self, actor: ActorId) -> bool {
        match self {
            VisibilityTarget::Actor(id) => *id == actor,
            VisibilityTarget::Group(members) => members.contains(&actor),
            VisibilityTarget::Public => true,
        }
    }
}

/// Authoritative business event emitted after state commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessEvent {
    pub event_seq: EventSeq,
    pub world_tick: WorldTick,
    pub reveal_tick: RevealTick,
    pub actor_id: ActorId,
    pub visibility: VisibilityTarget,
    pub request_id: RequestId,
    pub kind: String,
    pub detail: String,
    /// Structured metadata keys (e.g. `mod_id`, `op`, `entity_id`) avoiding brittle string parsing.
    pub meta: BTreeMap<String, String>,
    /// Optional causal parent event enabling chronicle/story Mods and cascade tracing (E32).
    pub caused_by: Option<EventSeq>,
}

/// Outcome of a submitted command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiptStatus {
    Applied,
    Rejected(ErrorCode),
    Conflict,
    Denied(ErrorCode),
}

impl ReceiptStatus {
    /// Stable canonical encoding independent of Rust `Debug` formatting.
    pub fn hash_into(&self, hasher: &mut CanonicalHasher) {
        match self {
            ReceiptStatus::Applied => hasher.update_bytes(&[1]),
            ReceiptStatus::Conflict => hasher.update_bytes(&[2]),
            ReceiptStatus::Rejected(code) => {
                hasher.update_bytes(&[3]);
                hasher.update_str(code.as_str());
            }
            ReceiptStatus::Denied(code) => {
                hasher.update_bytes(&[4]);
                hasher.update_str(code.as_str());
            }
        }
    }
}

/// Durable-style receipt returned and cached per RequestKey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub request_id: RequestId,
    pub actor_id: ActorId,
    pub event_seq: EventSeq,
    pub decided_tick: WorldTick,
    pub payload_hash: String,
    pub status: ReceiptStatus,
    pub message: String,
}

/// Deterministic ordering key for simultaneous events at the same tick.
/// Independent of internal enqueue order, threads, or container iteration (E09).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventOrderKey {
    pub due_tick: WorldTick,
    /// Lower number executes first (explicit rule priority).
    pub priority: u32,
    pub actor_id: ActorId,
    pub request_id: RequestId,
}

/// Strategy helper allowing Mods (e.g. fair auctions) to break same-tick ties without
/// giving lower `ActorId` values a permanent first-mover advantage.
pub fn deterministic_tie_score(
    seed: u64,
    tick: WorldTick,
    actor: ActorId,
    request_id: &str,
) -> u64 {
    let mut h = CanonicalHasher::new();
    h.update_u64(seed);
    h.update_u64(tick.0);
    h.update_u64(actor.0);
    h.update_str(request_id);
    let b = h.finalize_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}
