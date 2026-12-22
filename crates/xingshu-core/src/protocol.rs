//! M1 public protocol surface (draft 0.1).
//!
//! Exposes the four player-facing calls (`Describe`, `Observe`, `Act`, `Subscribe`)
//! with strict isolation from privileged/dev operations (E28), lawful `reveal_tick`
//! visibility filtering (E15), and opaque actor/token-bound incremental cursors (E29).

use std::fmt;

use crate::clock::WorldTick;
use crate::command::Command;
use crate::digest::CanonicalHasher;
use crate::error::ErrorCode;
use crate::event::{ActionPayload, BusinessEvent, Receipt};
use crate::id::{ActorId, BranchId, ControlToken, EntityId, RequestId, ResourceId, WorldId};
use crate::resource::AccountBalance;
use crate::world::{EntityRecord, World};

/// Independently versioned public protocol identifier (v1.5 §26.1).
pub const PROTOCOL_VERSION: &str = "0.1";

/// Default recommended batch size for resource-constrained hosts.
/// Callers needing larger batches (e.g. high-end servers) may use `subscribe_with_limit`.
pub const MAX_SUBSCRIBE_BATCH: usize = 64;

/// Authenticated caller context bound to a single actor and control token generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthContext {
    pub world_id: WorldId,
    pub branch_id: BranchId,
    pub actor_id: ActorId,
    pub control_token: ControlToken,
}

/// Player-accessible actions only.
/// Privileged/dev capabilities (`Mint`, clock mutation, save loading, omniscient
/// queries, arbitrary code execution) are intentionally absent (E28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicAction {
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
    ClaimLastUnit {
        pool_holder: ActorId,
        resource: ResourceId,
        amount: u64,
    },
    SpawnEntity {
        entity_id: EntityId,
        tag: String,
    },
    CancelTask {
        task_id: u64,
    },
    TransferEntity {
        entity_id: EntityId,
        to: ActorId,
    },
    Custom {
        mod_id: String,
        op: String,
        payload: String,
    },
}

impl PublicAction {
    fn into_core_payload(self) -> ActionPayload {
        match self {
            PublicAction::Transfer {
                to,
                resource,
                amount,
            } => ActionPayload::Transfer {
                to,
                resource,
                amount,
            },
            PublicAction::Reserve { resource, amount } => {
                ActionPayload::Reserve { resource, amount }
            }
            PublicAction::Release { resource, amount } => {
                ActionPayload::Release { resource, amount }
            }
            PublicAction::Burn { resource, amount } => ActionPayload::Burn { resource, amount },
            PublicAction::ClaimLastUnit {
                pool_holder,
                resource,
                amount,
            } => ActionPayload::ClaimLastUnit {
                pool_holder,
                resource,
                amount,
            },
            PublicAction::SpawnEntity { entity_id, tag } => {
                ActionPayload::SpawnEntity { entity_id, tag }
            }
            PublicAction::CancelTask { task_id } => ActionPayload::CancelTask { task_id },
            PublicAction::TransferEntity { entity_id, to } => {
                ActionPayload::TransferEntity { entity_id, to }
            }
            PublicAction::Custom {
                mod_id,
                op,
                payload,
            } => ActionPayload::Custom {
                mod_id,
                op,
                payload,
            },
        }
    }
}

/// Protocol error codes returned by public calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolErrorCode {
    Unauthorized,
    WorldMismatch,
    ResyncRequired,
    InvalidInput,
}

impl ProtocolErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProtocolErrorCode::Unauthorized => "unauthorized",
            ProtocolErrorCode::WorldMismatch => "world_mismatch",
            ProtocolErrorCode::ResyncRequired => "resync_required",
            ProtocolErrorCode::InvalidInput => "invalid_input",
        }
    }
}

impl fmt::Display for ProtocolErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError {
    pub code: ProtocolErrorCode,
    pub message: String,
}

impl ProtocolError {
    fn new(code: ProtocolErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Opaque incremental cursor bound to `(world, branch, actor, control_token, after_reveal_tick, after_seq)`.
///
/// Ordering by `(reveal_tick, event_seq)` prevents an immediately revealed event
/// with a higher `event_seq` from advancing the cursor past an earlier-recorded
/// event that has not yet reached its lawful `reveal_tick` (E15, E29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueCursor {
    after_reveal_tick: u64,
    after_seq: u64,
    binding_tag: String,
}

impl OpaqueCursor {
    fn compute_tag(auth: &AuthContext, after_reveal_tick: u64, after_seq: u64) -> String {
        let mut h = CanonicalHasher::new();
        h.update_str(PROTOCOL_VERSION);
        h.update_str(&auth.world_id.0);
        h.update_str(&auth.branch_id.0);
        h.update_u64(auth.actor_id.0);
        h.update_u64(auth.control_token.0);
        h.update_u64(after_reveal_tick);
        h.update_u64(after_seq);
        h.finalize_hex()
    }

    pub fn new_bound(auth: &AuthContext, after_seq: u64) -> Self {
        Self::new_bound_at(auth, 0, after_seq)
    }

    pub fn new_bound_at(auth: &AuthContext, after_reveal_tick: u64, after_seq: u64) -> Self {
        Self {
            after_reveal_tick,
            after_seq,
            binding_tag: Self::compute_tag(auth, after_reveal_tick, after_seq),
        }
    }

    pub fn after_reveal_tick(&self) -> u64 {
        self.after_reveal_tick
    }

    pub fn after_seq(&self) -> u64 {
        self.after_seq
    }

    fn verify_for(&self, auth: &AuthContext) -> bool {
        self.binding_tag == Self::compute_tag(auth, self.after_reveal_tick, self.after_seq)
    }

    fn pos(&self) -> (u64, u64) {
        (self.after_reveal_tick, self.after_seq)
    }
}

/// Response for `Describe`: exposes public capabilities only (no dev ops).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolDescriptor {
    pub protocol_version: &'static str,
    pub world_id: WorldId,
    pub branch_id: BranchId,
    pub public_actions: Vec<&'static str>,
}

/// Response for `Observe`: actor-scoped snapshot at the current world cut point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationSnapshot {
    pub world_tick: WorldTick,
    pub actor_id: ActorId,
    pub balances: Vec<(ResourceId, AccountBalance)>,
    pub entities: Vec<EntityRecord>,
    pub visible_events: Vec<BusinessEvent>,
    pub cursor: OpaqueCursor,
}

/// Response for `Subscribe`: bounded incremental events strictly after the input cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribeBatch {
    pub world_tick: WorldTick,
    pub events: Vec<BusinessEvent>,
    pub next_cursor: OpaqueCursor,
    pub has_more: bool,
}

fn check_auth(world: &World, auth: &AuthContext) -> Result<(), ProtocolError> {
    if auth.world_id != world.config().world_id || auth.branch_id != world.config().branch_id {
        return Err(ProtocolError::new(
            ProtocolErrorCode::WorldMismatch,
            "world or branch mismatch",
        ));
    }
    if !world.has_valid_control(auth.actor_id, auth.control_token) {
        return Err(ProtocolError::new(
            ProtocolErrorCode::Unauthorized,
            "invalid or revoked control token",
        ));
    }
    Ok(())
}

fn is_visible_to(event: &BusinessEvent, actor_id: ActorId, now: WorldTick) -> bool {
    event.visibility.allows(actor_id) && event.reveal_tick.0 <= now.0
}

/// Call 1: `Describe` — list public protocol metadata and allowed actions.
pub fn describe(world: &World, auth: &AuthContext) -> Result<ProtocolDescriptor, ProtocolError> {
    check_auth(world, auth)?;
    Ok(ProtocolDescriptor {
        protocol_version: PROTOCOL_VERSION,
        world_id: world.config().world_id.clone(),
        branch_id: world.config().branch_id.clone(),
        public_actions: vec![
            "transfer",
            "reserve",
            "release",
            "burn",
            "claim_last_unit",
            "spawn_entity",
            "cancel_task",
            "transfer_entity",
            "custom",
        ],
    })
}

/// Call 2: `Observe` — take an actor-scoped snapshot and issue a bound cursor.
/// Only includes facts owned by `auth.actor_id` with `reveal_tick <= world.now()` (E15).
pub fn observe(
    world: &World,
    auth: &AuthContext,
    resources: &[ResourceId],
) -> Result<ObservationSnapshot, ProtocolError> {
    check_auth(world, auth)?;
    let now = world.now();
    let balances = resources
        .iter()
        .map(|r| (r.clone(), world.ledger().balance(auth.actor_id, r)))
        .collect();
    let entities = world
        .entities()
        .values()
        .filter(|e| e.owner == auth.actor_id)
        .cloned()
        .collect();
    let mut visible_events: Vec<BusinessEvent> = world
        .events()
        .iter()
        .filter(|e| is_visible_to(e, auth.actor_id, now))
        .cloned()
        .collect();
    visible_events.sort_by_key(|e| (e.reveal_tick.0, e.event_seq.0));
    let (max_reveal, max_seq) = visible_events
        .last()
        .map_or((0, 0), |e| (e.reveal_tick.0, e.event_seq.0));
    Ok(ObservationSnapshot {
        world_tick: now,
        actor_id: auth.actor_id,
        balances,
        entities,
        visible_events,
        cursor: OpaqueCursor::new_bound_at(auth, max_reveal, max_seq),
    })
}

/// Call 3: `Act` — submit a public action through the authoritative world core.
/// Reuses idempotency, conflict detection, and control token checks.
pub fn act(
    world: &mut World,
    auth: &AuthContext,
    request_id: RequestId,
    due_tick: WorldTick,
    priority: u32,
    action: PublicAction,
) -> Result<Receipt, ProtocolError> {
    check_auth(world, auth)?;
    let cmd = Command {
        world_id: auth.world_id.clone(),
        branch_id: auth.branch_id.clone(),
        actor_id: auth.actor_id,
        control_token: auth.control_token,
        request_id,
        due_tick,
        priority,
        payload: action.into_core_payload(),
    };
    let receipt = world.submit_immediate(cmd);
    if receipt.status == crate::event::ReceiptStatus::Denied(ErrorCode::InvalidControlToken) {
        return Err(ProtocolError::new(
            ProtocolErrorCode::Unauthorized,
            "control token denied",
        ));
    }
    Ok(receipt)
}

/// Call 4: `Subscribe` — fetch visible events strictly after an opaque cursor using
/// the default `MAX_SUBSCRIBE_BATCH` cap.
pub fn subscribe(
    world: &World,
    auth: &AuthContext,
    cursor: &OpaqueCursor,
    limit: usize,
) -> Result<SubscribeBatch, ProtocolError> {
    if limit == 0 || limit > MAX_SUBSCRIBE_BATCH {
        return Err(ProtocolError::new(
            ProtocolErrorCode::InvalidInput,
            format!("limit must be within 1..={MAX_SUBSCRIBE_BATCH}"),
        ));
    }
    subscribe_with_limit(world, auth, cursor, Some(limit))
}

/// Configurable `Subscribe` variant allowing high-end hosts to pass larger limits
/// or `None` (no hardcoded kernel batch ceiling). Still enforces live auth, cursor
/// binding, and `reveal_tick` visibility (E15, E29).
pub fn subscribe_with_limit(
    world: &World,
    auth: &AuthContext,
    cursor: &OpaqueCursor,
    limit: Option<usize>,
) -> Result<SubscribeBatch, ProtocolError> {
    check_auth(world, auth)?;
    if matches!(limit, Some(0)) {
        return Err(ProtocolError::new(
            ProtocolErrorCode::InvalidInput,
            "limit must be >= 1 when specified",
        ));
    }
    if !cursor.verify_for(auth) {
        return Err(ProtocolError::new(
            ProtocolErrorCode::ResyncRequired,
            "cursor binding mismatch; take a fresh observe snapshot",
        ));
    }
    let now = world.now();
    let cursor_pos = cursor.pos();
    let mut matching: Vec<BusinessEvent> = world
        .events()
        .iter()
        .filter(|e| {
            is_visible_to(e, auth.actor_id, now) && (e.reveal_tick.0, e.event_seq.0) > cursor_pos
        })
        .cloned()
        .collect();
    matching.sort_by_key(|e| (e.reveal_tick.0, e.event_seq.0));
    let has_more = match limit {
        Some(lim) => {
            let more = matching.len() > lim;
            matching.truncate(lim);
            more
        }
        None => false,
    };
    let (next_reveal, next_seq) = matching
        .last()
        .map_or(cursor_pos, |e| (e.reveal_tick.0, e.event_seq.0));
    Ok(SubscribeBatch {
        world_tick: now,
        events: matching,
        next_cursor: OpaqueCursor::new_bound_at(auth, next_reveal, next_seq),
        has_more,
    })
}
