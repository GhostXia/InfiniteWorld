//! Configurable public API & custom 2D/3D UI read gateway.
//!
//! Allows the server owner / administrator to explicitly choose which read views,
//! resources, and public actions are exposed, while keeping privileged/dev ops
//! permanently unreachable from the public boundary (E15, E24, E28, E29, R93, R94).

pub mod access;
pub mod defense;

pub use access::{AccessControl, ActorPermission, UserRole, VisibilityScope};
pub use defense::{
    DefenseError, DefenseGuard, KeyRecord, SignedEnvelope, envelope_digest, sign_envelope_digest,
    solve_pow, verify_pow,
};

use std::collections::BTreeSet;
use std::fmt;

use xingshu_core::{
    AccountBalance, AuthContext, BusinessEvent, EntityRecord, MAX_SUBSCRIBE_BATCH, OpaqueCursor,
    PROTOCOL_VERSION, ProtocolError, PublicAction, Receipt, RequestId, ResourceId, World,
    WorldTick, act, describe, observe, subscribe_with_limit,
};

/// API gateway error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiErrorCode {
    ForbiddenByPolicy,
    Protocol(xingshu_core::ProtocolErrorCode),
}

impl ApiErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ApiErrorCode::ForbiddenByPolicy => "forbidden_by_policy",
            ApiErrorCode::Protocol(c) => c.as_str(),
        }
    }
}

impl fmt::Display for ApiErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
}

impl ApiError {
    fn policy(msg: impl Into<String>) -> Self {
        Self {
            code: ApiErrorCode::ForbiddenByPolicy,
            message: msg.into(),
        }
    }
}

impl From<ProtocolError> for ApiError {
    fn from(e: ProtocolError) -> Self {
        Self {
            code: ApiErrorCode::Protocol(e.code),
            message: e.message,
        }
    }
}

/// Server-owner / administrator configurable exposure policy.
///
/// Even the most permissive policy only exposes the safe M1 public surface;
/// privileged actions (`mint`, clock override, save load, omniscient query,
/// arbitrary script execution) can never be enabled here (E28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiExposurePolicy {
    pub allow_describe: bool,
    pub allow_observe_balances: bool,
    pub allow_observe_entities: bool,
    pub allow_observe_events: bool,
    pub allow_subscribe: bool,
    /// Allowlist of public action names (e.g. `"transfer"`, `"reserve"`).
    pub allowed_actions: BTreeSet<String>,
    /// Optional resource allowlist for custom UI reads (`None` = no extra filter).
    pub visible_resources: Option<BTreeSet<ResourceId>>,
    /// Owner-configurable `subscribe` batch size cap (`None` = unlimited for high-end hosts).
    pub max_subscribe_batch: Option<usize>,
}

impl ApiExposurePolicy {
    /// Strict read-only preset suitable for public 2D/3D UI viewers (no `act`).
    pub fn readonly_ui() -> Self {
        Self {
            allow_describe: true,
            allow_observe_balances: true,
            allow_observe_entities: true,
            allow_observe_events: true,
            allow_subscribe: true,
            allowed_actions: BTreeSet::new(),
            visible_resources: None,
            max_subscribe_batch: Some(MAX_SUBSCRIBE_BATCH),
        }
    }

    /// Standard player preset exposing the safe public protocol surface.
    pub fn player_default() -> Self {
        let mut allowed_actions = BTreeSet::new();
        for name in [
            "transfer",
            "reserve",
            "release",
            "burn",
            "claim_last_unit",
            "spawn_entity",
            "cancel_task",
            "transfer_entity",
            "custom",
        ] {
            allowed_actions.insert(name.to_string());
        }
        Self {
            allow_describe: true,
            allow_observe_balances: true,
            allow_observe_entities: true,
            allow_observe_events: true,
            allow_subscribe: true,
            allowed_actions,
            visible_resources: None,
            max_subscribe_batch: Some(MAX_SUBSCRIBE_BATCH),
        }
    }

    /// Closed preset exposing nothing until the owner explicitly opts in.
    pub fn deny_all() -> Self {
        Self {
            allow_describe: false,
            allow_observe_balances: false,
            allow_observe_entities: false,
            allow_observe_events: false,
            allow_subscribe: false,
            allowed_actions: BTreeSet::new(),
            visible_resources: Some(BTreeSet::new()),
            max_subscribe_batch: Some(0),
        }
    }

    pub fn allow_action(&mut self, name: impl Into<String>) {
        self.allowed_actions.insert(name.into());
    }

    pub fn disallow_action(&mut self, name: &str) {
        self.allowed_actions.remove(name);
    }

    pub fn permits_action(&self, name: &str) -> bool {
        self.allowed_actions.contains(name)
    }
}

fn action_name(action: &PublicAction) -> &'static str {
    match action {
        PublicAction::Transfer { .. } => "transfer",
        PublicAction::Reserve { .. } => "reserve",
        PublicAction::Release { .. } => "release",
        PublicAction::Burn { .. } => "burn",
        PublicAction::ClaimLastUnit { .. } => "claim_last_unit",
        PublicAction::SpawnEntity { .. } => "spawn_entity",
        PublicAction::CancelTask { .. } => "cancel_task",
        PublicAction::TransferEntity { .. } => "transfer_entity",
        PublicAction::Custom { .. } => "custom",
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Filtered descriptor reflecting the owner's active `ApiExposurePolicy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExposedDescriptor {
    pub protocol_version: &'static str,
    pub world_id: String,
    pub branch_id: String,
    pub exposed_actions: Vec<String>,
    pub allow_observe_balances: bool,
    pub allow_observe_entities: bool,
    pub allow_observe_events: bool,
    pub allow_subscribe: bool,
}

/// Client-agnostic snapshot view for any 2D/3D custom UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSnapshotView {
    pub world_tick: u64,
    pub actor_id: u64,
    pub balances: Vec<(ResourceId, AccountBalance)>,
    pub entities: Vec<EntityRecord>,
    pub events: Vec<BusinessEvent>,
    pub cursor: OpaqueCursor,
}

impl UiSnapshotView {
    /// Serialize to compact JSON for consumption by any 2D/3D frontend or script.
    pub fn to_json(&self) -> String {
        let mut bals = String::new();
        for (i, (r, b)) in self.balances.iter().enumerate() {
            if i > 0 {
                bals.push(',');
            }
            bals.push_str(&format!(
                "{{\"resource\":\"{}\",\"owned\":{},\"reserved\":{},\"available\":{}}}",
                json_escape(&r.0),
                b.owned,
                b.reserved,
                b.available()
            ));
        }
        let mut ents = String::new();
        for (i, e) in self.entities.iter().enumerate() {
            if i > 0 {
                ents.push(',');
            }
            ents.push_str(&format!(
                "{{\"id\":{},\"owner\":{},\"tag\":\"{}\",\"created_tick\":{}}}",
                e.id.0,
                e.owner.0,
                json_escape(&e.tag),
                e.created_tick.0
            ));
        }
        let mut evs = String::new();
        for (i, ev) in self.events.iter().enumerate() {
            if i > 0 {
                evs.push(',');
            }
            evs.push_str(&format!(
                "{{\"seq\":{},\"tick\":{},\"reveal_tick\":{},\"kind\":\"{}\",\"detail\":\"{}\"}}",
                ev.event_seq.0,
                ev.world_tick.0,
                ev.reveal_tick.0,
                json_escape(&ev.kind),
                json_escape(&ev.detail)
            ));
        }
        format!(
            "{{\"protocol\":\"{PROTOCOL_VERSION}\",\"world_tick\":{},\"actor_id\":{},\"cursor_reveal\":{},\"cursor_seq\":{},\"balances\":[{bals}],\"entities\":[{ents}],\"events\":[{evs}]}}",
            self.world_tick,
            self.actor_id,
            self.cursor.after_reveal_tick(),
            self.cursor.after_seq()
        )
    }
}

/// Configurable API gateway wrapping the public M1 protocol.
#[derive(Debug, Clone)]
pub struct ApiGateway {
    policy: ApiExposurePolicy,
}

impl ApiGateway {
    pub fn new(policy: ApiExposurePolicy) -> Self {
        Self { policy }
    }

    pub fn policy(&self) -> &ApiExposurePolicy {
        &self.policy
    }

    /// Replace the active exposure policy at runtime (takes effect on next request).
    pub fn set_policy(&mut self, policy: ApiExposurePolicy) {
        self.policy = policy;
    }

    pub fn describe(
        &self,
        world: &World,
        auth: &AuthContext,
    ) -> Result<ExposedDescriptor, ApiError> {
        if !self.policy.allow_describe {
            return Err(ApiError::policy("describe endpoint disabled by policy"));
        }
        let base = describe(world, auth)?;
        let exposed_actions = base
            .public_actions
            .into_iter()
            .filter(|a| self.policy.permits_action(a))
            .map(String::from)
            .collect();
        Ok(ExposedDescriptor {
            protocol_version: base.protocol_version,
            world_id: base.world_id.0,
            branch_id: base.branch_id.0,
            exposed_actions,
            allow_observe_balances: self.policy.allow_observe_balances,
            allow_observe_entities: self.policy.allow_observe_entities,
            allow_observe_events: self.policy.allow_observe_events,
            allow_subscribe: self.policy.allow_subscribe,
        })
    }

    pub fn observe_ui(
        &self,
        world: &World,
        auth: &AuthContext,
        requested_resources: &[ResourceId],
    ) -> Result<UiSnapshotView, ApiError> {
        let filtered_res: Vec<ResourceId> = if !self.policy.allow_observe_balances {
            Vec::new()
        } else if let Some(ref allow) = self.policy.visible_resources {
            requested_resources
                .iter()
                .filter(|r| allow.contains(*r))
                .cloned()
                .collect()
        } else {
            requested_resources.to_vec()
        };

        let snap = observe(world, auth, &filtered_res)?;
        Ok(UiSnapshotView {
            world_tick: snap.world_tick.0,
            actor_id: snap.actor_id.0,
            balances: if self.policy.allow_observe_balances {
                snap.balances
            } else {
                Vec::new()
            },
            entities: if self.policy.allow_observe_entities {
                snap.entities
            } else {
                Vec::new()
            },
            events: if self.policy.allow_observe_events {
                snap.visible_events
            } else {
                Vec::new()
            },
            cursor: snap.cursor,
        })
    }

    pub fn subscribe_ui(
        &self,
        world: &World,
        auth: &AuthContext,
        cursor: &OpaqueCursor,
        limit: usize,
    ) -> Result<(Vec<BusinessEvent>, OpaqueCursor, bool), ApiError> {
        if !self.policy.allow_subscribe || !self.policy.allow_observe_events {
            return Err(ApiError::policy("subscribe endpoint disabled by policy"));
        }
        if let Some(cap) = self.policy.max_subscribe_batch
            && limit > cap
        {
            return Err(ApiError::policy(format!(
                "subscribe limit {limit} exceeds server policy cap {cap}"
            )));
        }
        let batch = subscribe_with_limit(world, auth, cursor, Some(limit))?;
        Ok((batch.events, batch.next_cursor, batch.has_more))
    }

    pub fn act(
        &self,
        world: &mut World,
        auth: &AuthContext,
        request_id: RequestId,
        due_tick: WorldTick,
        priority: u32,
        action: PublicAction,
    ) -> Result<Receipt, ApiError> {
        let name = action_name(&action);
        if !self.policy.permits_action(name) {
            return Err(ApiError::policy(format!(
                "action '{name}' is not enabled by server policy"
            )));
        }
        Ok(act(world, auth, request_id, due_tick, priority, action)?)
    }
}
