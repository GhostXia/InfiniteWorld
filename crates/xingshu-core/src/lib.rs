//! Xingshu base world core (M0).
//!
//! Pure standard-library authoritative simulation kernel with zero game content,
//! zero network/GUI dependencies, deterministic ordering, traceable resource
//! accounting, idempotent command deduplication, and canonical state digests.

pub mod cascade;
pub mod clock;
pub mod command;
pub mod contract;
pub mod digest;
pub mod error;
pub mod event;
pub mod fog;
pub mod id;
pub mod mod_host;
pub mod modifier;
pub mod pack;
pub mod protocol;
pub mod resource;
pub mod rng;
pub mod rules;
pub mod space;
pub mod spatial;
pub mod task;
pub mod world;

pub use cascade::CascadeGuard;
pub use clock::{RevealTick, TimeBridge, WallTimeMs, WorldTick};
pub use command::Command;
pub use contract::{TraceDiff, TraceStep, diff_traces, extract_trace, verify_world_invariants};
pub use digest::CanonicalHasher;
pub use error::{CoreError, ErrorCode};
pub use event::{
    ActionPayload, BusinessEvent, EventOrderKey, Receipt, ReceiptStatus, VisibilityTarget,
    deterministic_tie_score,
};
pub use fog::{FogMemory, LastSeenRecord, VisibilityState};
pub use id::{
    ActorId, BranchId, ControlToken, EntityId, EventSeq, RequestId, RequestKey, ResourceId, WorldId,
};
pub use mod_host::{ModHost, ModModule};
pub use modifier::{BPS_SCALE, Modifier, ModifierBreakdown, ModifierOp, ModifierSet};
pub use pack::{PackManifest, validate_and_order_packs};
pub use protocol::{
    AuthContext, MAX_SUBSCRIBE_BATCH, ObservationSnapshot, OpaqueCursor, PROTOCOL_VERSION,
    ProtocolDescriptor, ProtocolError, ProtocolErrorCode, PublicAction, SubscribeBatch, act,
    describe, observe, subscribe, subscribe_with_limit,
};
pub use resource::{
    AccountBalance, LedgerEntry, LedgerReason, MutationMeta, ResourceLedger, ResourceTotals,
};
pub use rng::DeterministicRng;
pub use rules::{InFlightObligation, RuleSchedule, RuleVersionEntry};
pub use space::{Coord3, Edge, NodeId, TopologyGraph};
pub use spatial::{CellKey, SpatialGrid};
pub use task::{TaskBoard, TaskRecord, TaskStatus};
pub use world::{EntityRecord, World, WorldConfig};
