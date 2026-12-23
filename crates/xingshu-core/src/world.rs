use std::collections::{BTreeMap, BTreeSet};

use crate::clock::{RevealTick, WorldTick};
use crate::command::Command;
use crate::digest::CanonicalHasher;
use crate::error::{CoreError, ErrorCode};
use crate::event::{
    ActionPayload, BusinessEvent, EventOrderKey, Receipt, ReceiptStatus, VisibilityTarget,
};
use crate::id::{ActorId, BranchId, ControlToken, EntityId, EventSeq, RequestKey, WorldId};
use crate::resource::{LedgerReason, MutationMeta, ResourceLedger};
use crate::rng::DeterministicRng;
use crate::task::TaskBoard;

/// Version metadata recorded in world state and included in state digests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldConfig {
    pub world_id: WorldId,
    pub branch_id: BranchId,
    pub core_version: String,
    pub rule_version: String,
    pub content_version: String,
    pub seed: u64,
}

impl WorldConfig {
    pub fn empty_default(world_id: impl Into<String>, seed: u64) -> Self {
        Self {
            world_id: WorldId(world_id.into()),
            branch_id: BranchId("main".to_string()),
            core_version: "0.1.0".to_string(),
            rule_version: "m0-base-1".to_string(),
            content_version: "none".to_string(),
            seed,
        }
    }
}

/// Queued command waiting for its due tick.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QueuedCommand {
    task_id: u64,
    command: Command,
}

/// Minimal entity record stored in the base core with mod attribute extension slot
/// and soft-delete timestamp (preserving history for fulfillment & disputes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityRecord {
    pub id: EntityId,
    pub owner: ActorId,
    pub tag: String,
    pub created_tick: WorldTick,
    pub removed_tick: Option<WorldTick>,
    /// Optional parent entity for 4X-style scope hierarchies (empire -> sector -> city -> pop).
    pub parent_id: Option<EntityId>,
    /// Multi-tag set allowing Mods to query categories like `"food"`, `"burnable"`, etc.
    pub tags: BTreeSet<String>,
    pub attributes: BTreeMap<String, String>,
}

/// Authoritative single-process in-memory world state (M0).
///
/// ponytail: M0 stores full dedup records, events, and ledger in memory with no
/// durability guarantee across crashes. Upgrade path: M3 SQLite atomic transaction
/// storing state delta + receipt + outbox together.
pub struct World {
    config: WorldConfig,
    now: WorldTick,
    next_event_seq: u64,
    next_task_id: u64,
    rng: DeterministicRng,
    entities: BTreeMap<EntityId, EntityRecord>,
    control_tokens: BTreeMap<ActorId, ControlToken>,
    public_pools: BTreeSet<ActorId>,
    queue: BTreeMap<EventOrderKey, QueuedCommand>,
    cancelled_tasks: BTreeSet<u64>,
    receipts: BTreeMap<RequestKey, Receipt>,
    ledger: ResourceLedger,
    events: Vec<BusinessEvent>,
    tasks: TaskBoard,
}

impl World {
    pub fn new_empty(config: WorldConfig) -> Self {
        let rng = DeterministicRng::new(config.seed);
        Self {
            config,
            now: WorldTick(0),
            next_event_seq: 1,
            next_task_id: 1,
            rng,
            entities: BTreeMap::new(),
            control_tokens: BTreeMap::new(),
            public_pools: BTreeSet::new(),
            queue: BTreeMap::new(),
            cancelled_tasks: BTreeSet::new(),
            receipts: BTreeMap::new(),
            ledger: ResourceLedger::new(),
            events: Vec::new(),
            tasks: TaskBoard::new(),
        }
    }

    pub fn config(&self) -> &WorldConfig {
        &self.config
    }

    pub fn now(&self) -> WorldTick {
        self.now
    }

    pub fn events(&self) -> &[BusinessEvent] {
        &self.events
    }

    pub fn ledger(&self) -> &ResourceLedger {
        &self.ledger
    }

    pub fn entities(&self) -> &BTreeMap<EntityId, EntityRecord> {
        &self.entities
    }

    pub fn tasks(&self) -> &TaskBoard {
        &self.tasks
    }

    pub fn tasks_mut(&mut self) -> &mut TaskBoard {
        &mut self.tasks
    }

    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Read-only derived random sample that never mutates authoritative RNG state (E24).
    pub fn preview_random(&self, domain_tag: u64, key: u64) -> u64 {
        self.rng.peek_derived(domain_tag, key)
    }

    /// Set a mod-defined attribute on an active (non-removed) entity.
    /// Rejects soft-removed entities to preserve historical integrity.
    pub fn set_entity_attr(
        &mut self,
        entity_id: EntityId,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), CoreError> {
        let rec = self.entities.get_mut(&entity_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("entity {} not found", entity_id),
            )
        })?;
        if rec.removed_tick.is_some() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("cannot modify attribute on removed entity {}", entity_id),
            ));
        }
        rec.attributes.insert(key.into(), value.into());
        Ok(())
    }

    /// Set a namespaced attribute `"{namespace}:{key}"` so independent mods writing the
    /// same short key (e.g. `"price"`) never overwrite each other without rewriting code.
    pub fn set_entity_attr_namespaced(
        &mut self,
        entity_id: EntityId,
        namespace: &str,
        key: &str,
        value: impl Into<String>,
    ) -> Result<(), CoreError> {
        self.set_entity_attr(entity_id, format!("{namespace}:{key}"), value)
    }

    /// Add a queryable tag to an active entity (supports namespaced `<mod_id>:<tag>`).
    pub fn add_entity_tag(
        &mut self,
        entity_id: EntityId,
        tag: impl Into<String>,
    ) -> Result<(), CoreError> {
        let rec = self.entities.get_mut(&entity_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("entity {} not found", entity_id),
            )
        })?;
        if rec.removed_tick.is_some() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("cannot tag removed entity {}", entity_id),
            ));
        }
        rec.tags.insert(tag.into());
        Ok(())
    }

    /// Deterministically list all active entity IDs carrying `tag`.
    pub fn entities_with_tag(&self, tag: &str) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|e| e.removed_tick.is_none() && e.tags.contains(tag))
            .map(|e| e.id)
            .collect()
    }

    /// Soft-remove an entity while keeping its record for history/dispute resolution.
    pub fn soft_remove_entity(&mut self, entity_id: EntityId) -> Result<(), CoreError> {
        let rec = self.entities.get_mut(&entity_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("entity {} not found", entity_id),
            )
        })?;
        if rec.removed_tick.is_none() {
            rec.removed_tick = Some(self.now);
        }
        Ok(())
    }

    /// Detach all active direct children pointing to `parent_id`, returning the count detached.
    pub fn detach_children(&mut self, parent_id: EntityId) -> usize {
        let mut count = 0;
        for rec in self.entities.values_mut() {
            if rec.removed_tick.is_none() && rec.parent_id == Some(parent_id) {
                rec.parent_id = None;
                count += 1;
            }
        }
        count
    }

    /// Soft-remove an entity, detach active direct children, and clear its task reservations.
    /// Returns the number of detached child entities plus released reservation holders.
    pub fn remove_entity_with_cleanup(&mut self, entity_id: EntityId) -> Result<usize, CoreError> {
        self.soft_remove_entity(entity_id)?;
        let detached = self.detach_children(entity_id);
        let released = self.tasks.release_entity_reservations(entity_id);
        Ok(detached + released)
    }

    /// Assign or clear an active entity's parent scope while rejecting self-parenting and cycles.
    pub fn set_entity_parent(
        &mut self,
        child_id: EntityId,
        parent_id: Option<EntityId>,
    ) -> Result<(), CoreError> {
        let child = self.entities.get(&child_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("entity {} not found", child_id),
            )
        })?;
        if child.removed_tick.is_some() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("cannot reparent removed entity {}", child_id),
            ));
        }

        if let Some(pid) = parent_id {
            if pid == child_id {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("entity {} cannot be its own parent", child_id),
                ));
            }
            let parent = self.entities.get(&pid).ok_or_else(|| {
                CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!("parent entity {} not found", pid),
                )
            })?;
            if parent.removed_tick.is_some() {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("cannot attach to removed parent entity {}", pid),
                ));
            }
            // Walk ancestor chain from `pid` to guarantee no cycle is introduced.
            let mut cursor = Some(pid);
            let mut visited = BTreeSet::new();
            while let Some(cur) = cursor {
                if cur == child_id {
                    return Err(CoreError::new(
                        ErrorCode::InvalidInput,
                        format!(
                            "reparenting {} under {} would create a cycle",
                            child_id, pid
                        ),
                    ));
                }
                if !visited.insert(cur) {
                    break;
                }
                cursor = self.entities.get(&cur).and_then(|e| e.parent_id);
            }
        }

        if let Some(rec) = self.entities.get_mut(&child_id) {
            rec.parent_id = parent_id;
        }
        Ok(())
    }

    /// Return an entity's ancestor chain ordered from nearest parent up to the root.
    pub fn entity_ancestors(&self, entity_id: EntityId) -> Vec<EntityId> {
        let mut chain = Vec::new();
        let mut visited = BTreeSet::new();
        visited.insert(entity_id);
        let mut cursor = self.entities.get(&entity_id).and_then(|e| e.parent_id);
        while let Some(cur) = cursor {
            if !visited.insert(cur) {
                break;
            }
            chain.push(cur);
            cursor = self.entities.get(&cur).and_then(|e| e.parent_id);
        }
        chain
    }

    /// Return active direct child entity IDs sorted deterministically by `EntityId`.
    ///
    /// ponytail: linear scan over `entities`; upgrade path is a derived child index
    /// maintained in an outer Mod or hook when entity counts exceed ~100k.
    pub fn entity_children(&self, parent_id: EntityId) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|e| e.removed_tick.is_none() && e.parent_id == Some(parent_id))
            .map(|e| e.id)
            .collect()
    }

    /// Check whether `(actor, token)` is currently authorized on this world.
    pub fn has_valid_control(&self, actor: ActorId, token: ControlToken) -> bool {
        self.control_tokens.get(&actor).copied() == Some(token)
    }

    /// Record a private/delayed fact whose lawful reveal time may be after `self.now`.
    /// Intended for core/dev scenarios only; never exposed through `PublicAction` (E15, E28).
    pub fn record_delayed_fact(
        &mut self,
        actor_id: ActorId,
        reveal_tick: RevealTick,
        kind: impl Into<String>,
        detail: impl Into<String>,
    ) -> EventSeq {
        self.record_scoped_fact(
            actor_id,
            VisibilityTarget::Actor(actor_id),
            reveal_tick,
            kind,
            detail,
        )
    }

    /// Record a fact with explicit unicast/group/public visibility scope.
    pub fn record_scoped_fact(
        &mut self,
        actor_id: ActorId,
        visibility: VisibilityTarget,
        reveal_tick: RevealTick,
        kind: impl Into<String>,
        detail: impl Into<String>,
    ) -> EventSeq {
        self.record_scoped_fact_caused(actor_id, visibility, reveal_tick, kind, detail, None)
    }

    /// Record a fact linked to a causal parent event (`caused_by`) for chronicle/audit Mods.
    pub fn record_scoped_fact_caused(
        &mut self,
        actor_id: ActorId,
        visibility: VisibilityTarget,
        reveal_tick: RevealTick,
        kind: impl Into<String>,
        detail: impl Into<String>,
        caused_by: Option<EventSeq>,
    ) -> EventSeq {
        let event_seq = self.alloc_event_seq();
        self.events.push(BusinessEvent {
            event_seq,
            world_tick: self.now,
            reveal_tick,
            actor_id,
            visibility,
            request_id: crate::id::RequestId(format!("fact-{}", event_seq.0)),
            kind: kind.into(),
            detail: detail.into(),
            meta: BTreeMap::new(),
            caused_by,
        });
        event_seq
    }

    /// Register or rotate an actor's active control token.
    /// Old tokens become invalid for new commands.
    pub fn grant_control(&mut self, actor: ActorId, token: ControlToken) {
        self.control_tokens.insert(actor, token);
    }

    /// Explicitly mark an actor account as a claimable public pool for `ClaimLastUnit`.
    /// Prevents players from draining arbitrary non-pool actor accounts via public actions.
    pub fn register_public_pool(&mut self, pool: ActorId) {
        self.public_pools.insert(pool);
    }

    /// Revoke public-pool status from an actor account.
    pub fn unregister_public_pool(&mut self, pool: ActorId) {
        self.public_pools.remove(&pool);
    }

    pub fn is_public_pool(&self, pool: ActorId) -> bool {
        self.public_pools.contains(&pool)
    }

    /// Query a previously recorded receipt by key (caller must check read authorization at protocol layer).
    pub fn receipt_for(&self, key: &RequestKey) -> Option<&Receipt> {
        self.receipts.get(key)
    }

    /// Enqueue a command for execution at `cmd.due_tick`.
    /// Returns the assigned task_id if queued, or an immediate rejection/dedup receipt.
    pub fn enqueue(&mut self, cmd: Command) -> Result<u64, Receipt> {
        if cmd.world_id != self.config.world_id || cmd.branch_id != self.config.branch_id {
            return Err(Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: self.now,
                payload_hash: cmd.payload.canonical_hash(),
                status: ReceiptStatus::Denied(ErrorCode::WorldMismatch),
                message: "command world/branch mismatch".to_string(),
            });
        }

        let expected_token = self.control_tokens.get(&cmd.actor_id).copied();
        if expected_token != Some(cmd.control_token) {
            return Err(Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: self.now,
                payload_hash: cmd.payload.canonical_hash(),
                status: ReceiptStatus::Denied(ErrorCode::InvalidControlToken),
                message: "invalid or stale control token".to_string(),
            });
        }

        let key = cmd.request_key();
        let payload_hash = cmd.payload.canonical_hash();
        if let Some(existing) = self.receipts.get(&key) {
            if existing.payload_hash == payload_hash {
                return Err(existing.clone());
            }
            return Err(Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: self.now,
                payload_hash,
                status: ReceiptStatus::Conflict,
                message: "request_conflict: same request_id with different payload".to_string(),
            });
        }

        let order_key = EventOrderKey {
            due_tick: cmd.due_tick,
            priority: cmd.priority,
            actor_id: cmd.actor_id,
            request_id: cmd.request_id.clone(),
        };

        // Check if an identical order key is already queued (dedup before execution).
        if let Some(queued) = self.queue.get(&order_key) {
            if queued.command.payload.canonical_hash() == payload_hash {
                return Ok(queued.task_id);
            }
            return Err(Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: self.now,
                payload_hash,
                status: ReceiptStatus::Conflict,
                message: "request_conflict: queued request_id with different payload".to_string(),
            });
        }

        let task_id = self.next_task_id;
        self.next_task_id += 1;
        self.queue.insert(
            order_key,
            QueuedCommand {
                task_id,
                command: cmd,
            },
        );
        Ok(task_id)
    }

    /// Submit a command and immediately process it if due at or before current tick.
    pub fn submit_immediate(&mut self, mut cmd: Command) -> Receipt {
        if cmd.due_tick < self.now {
            cmd.due_tick = self.now;
        }
        let target_tick = cmd.due_tick;
        let key = cmd.request_key();
        match self.enqueue(cmd) {
            Ok(_) => {
                let _ = self.step_to(target_tick);
                self.receipts.get(&key).cloned().unwrap_or_else(|| Receipt {
                    request_id: key.request_id,
                    actor_id: key.actor_id,
                    event_seq: EventSeq(0),
                    decided_tick: self.now,
                    payload_hash: String::new(),
                    status: ReceiptStatus::Rejected(ErrorCode::TaskCancelled),
                    message: "command did not produce a receipt".to_string(),
                })
            }
            Err(receipt) => receipt,
        }
    }

    /// Advance the world to `target_tick`, executing due queued commands in canonical order.
    pub fn step_to(&mut self, target_tick: WorldTick) -> Result<usize, CoreError> {
        if target_tick < self.now {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "cannot step backwards from {} to {}",
                    self.now.0, target_tick.0
                ),
            ));
        }
        let mut executed = 0usize;
        while self
            .queue
            .first_key_value()
            .is_some_and(|(k, _)| k.due_tick <= target_tick)
        {
            let (order_key, queued) = self.queue.pop_first().expect("checked non-empty");
            self.now = order_key.due_tick;
            if self.cancelled_tasks.remove(&queued.task_id) {
                self.record_cancelled_receipt(&queued.command);
                continue;
            }
            self.execute_command(queued.command);
            executed += 1;
        }
        self.now = target_tick;
        Ok(executed)
    }

    fn record_cancelled_receipt(&mut self, cmd: &Command) {
        let key = cmd.request_key();
        let event_seq = self.alloc_event_seq();
        let receipt = Receipt {
            request_id: cmd.request_id.clone(),
            actor_id: cmd.actor_id,
            event_seq,
            decided_tick: self.now,
            payload_hash: cmd.payload.canonical_hash(),
            status: ReceiptStatus::Rejected(ErrorCode::TaskCancelled),
            message: "deferred task cancelled before execution".to_string(),
        };
        self.events.push(BusinessEvent {
            event_seq,
            world_tick: self.now,
            reveal_tick: RevealTick(self.now.0),
            actor_id: cmd.actor_id,
            visibility: VisibilityTarget::Actor(cmd.actor_id),
            request_id: cmd.request_id.clone(),
            kind: "task_cancelled".to_string(),
            detail: receipt.message.clone(),
            meta: BTreeMap::new(),
            caused_by: None,
        });
        self.receipts.insert(key, receipt);
    }

    fn alloc_event_seq(&mut self) -> EventSeq {
        let seq = EventSeq(self.next_event_seq);
        self.next_event_seq += 1;
        seq
    }

    fn execute_command(&mut self, cmd: Command) {
        let key = cmd.request_key();
        let payload_hash = cmd.payload.canonical_hash();

        // Double-check idempotency at execution time; existing receipt stays authoritative.
        if self.receipts.contains_key(&key) {
            return;
        }

        let event_seq = self.alloc_event_seq();
        let tick = self.now;
        let mut event_meta = BTreeMap::new();
        let result: Result<(String, String), CoreError> = match &cmd.payload {
            ActionPayload::Mint {
                to,
                resource,
                amount,
            } => self
                .ledger
                .mint(event_seq, tick, *to, resource, *amount, "mint")
                .map(|()| {
                    (
                        "mint".to_string(),
                        format!("to={} res={} amt={}", to, resource, amount),
                    )
                }),
            ActionPayload::Transfer {
                to,
                resource,
                amount,
            } => self
                .ledger
                .transfer(
                    MutationMeta {
                        event_seq,
                        tick,
                        reason: &LedgerReason::Transfer,
                        note: "transfer",
                    },
                    cmd.actor_id,
                    *to,
                    resource,
                    *amount,
                )
                .map(|()| {
                    (
                        "transfer".to_string(),
                        format!(
                            "from={} to={} res={} amt={}",
                            cmd.actor_id, to, resource, amount
                        ),
                    )
                }),
            ActionPayload::Reserve { resource, amount } => self
                .ledger
                .reserve(event_seq, tick, cmd.actor_id, resource, *amount, "reserve")
                .map(|()| {
                    (
                        "reserve".to_string(),
                        format!("actor={} res={} amt={}", cmd.actor_id, resource, amount),
                    )
                }),
            ActionPayload::Release { resource, amount } => self
                .ledger
                .release(event_seq, tick, cmd.actor_id, resource, *amount, "release")
                .map(|()| {
                    (
                        "release".to_string(),
                        format!("actor={} res={} amt={}", cmd.actor_id, resource, amount),
                    )
                }),
            ActionPayload::Burn { resource, amount } => self
                .ledger
                .burn(
                    MutationMeta {
                        event_seq,
                        tick,
                        reason: &LedgerReason::Burn,
                        note: "burn",
                    },
                    cmd.actor_id,
                    resource,
                    *amount,
                )
                .map(|()| {
                    (
                        "burn".to_string(),
                        format!("actor={} res={} amt={}", cmd.actor_id, resource, amount),
                    )
                }),
            ActionPayload::ClaimLastUnit {
                pool_holder,
                resource,
                amount,
            } => {
                if *pool_holder != cmd.actor_id && !self.public_pools.contains(pool_holder) {
                    Err(CoreError::new(
                        ErrorCode::Unauthorized,
                        format!("actor {} is not a registered public pool", pool_holder),
                    ))
                } else {
                    self.ledger
                        .transfer(
                            MutationMeta {
                                event_seq,
                                tick,
                                reason: &LedgerReason::ClaimLastUnit,
                                note: "claim_last_unit",
                            },
                            *pool_holder,
                            cmd.actor_id,
                            resource,
                            *amount,
                        )
                        .map(|()| {
                            // Record a deterministic authoritative draw linked to this event.
                            let draw = self.rng.next_u64();
                            (
                                "claim_last_unit".to_string(),
                                format!(
                                    "winner={} pool={} res={} amt={} draw={}",
                                    cmd.actor_id, pool_holder, resource, amount, draw
                                ),
                            )
                        })
                }
            }
            ActionPayload::SpawnEntity { entity_id, tag } => {
                if self.entities.contains_key(entity_id) {
                    Err(CoreError::new(
                        ErrorCode::DuplicateId,
                        format!("entity {} already exists", entity_id),
                    ))
                } else {
                    self.entities.insert(
                        *entity_id,
                        EntityRecord {
                            id: *entity_id,
                            owner: cmd.actor_id,
                            tag: tag.clone(),
                            created_tick: tick,
                            removed_tick: None,
                            parent_id: None,
                            tags: BTreeSet::new(),
                            attributes: BTreeMap::new(),
                        },
                    );
                    Ok((
                        "spawn_entity".to_string(),
                        format!("entity={} owner={} tag={}", entity_id, cmd.actor_id, tag),
                    ))
                }
            }
            ActionPayload::CancelTask { task_id } => {
                match self.queue.values().find(|q| q.task_id == *task_id) {
                    Some(q) if q.command.actor_id != cmd.actor_id => Err(CoreError::new(
                        ErrorCode::Unauthorized,
                        format!(
                            "actor {} cannot cancel task {} owned by {}",
                            cmd.actor_id, task_id, q.command.actor_id
                        ),
                    )),
                    Some(_) => {
                        self.cancelled_tasks.insert(*task_id);
                        Ok(("cancel_task".to_string(), format!("task_id={}", task_id)))
                    }
                    None => Err(CoreError::new(
                        ErrorCode::UnknownEntity,
                        format!("queued task {} not found", task_id),
                    )),
                }
            }
            ActionPayload::TransferEntity { entity_id, to } => {
                match self.entities.get_mut(entity_id) {
                    None => Err(CoreError::new(
                        ErrorCode::UnknownEntity,
                        format!("entity {} not found", entity_id),
                    )),
                    Some(rec) if rec.removed_tick.is_some() => Err(CoreError::new(
                        ErrorCode::InvalidInput,
                        format!("entity {} has been removed", entity_id),
                    )),
                    Some(rec) if rec.owner != cmd.actor_id => Err(CoreError::new(
                        ErrorCode::Unauthorized,
                        format!("actor {} does not own entity {}", cmd.actor_id, entity_id),
                    )),
                    Some(rec) => {
                        let from = rec.owner;
                        rec.owner = *to;
                        event_meta.insert("entity_id".to_string(), entity_id.0.to_string());
                        event_meta.insert("from".to_string(), from.0.to_string());
                        event_meta.insert("to".to_string(), to.0.to_string());
                        Ok((
                            "transfer_entity".to_string(),
                            format!("entity={} from={} to={}", entity_id, from, to),
                        ))
                    }
                }
            }
            ActionPayload::Custom {
                mod_id,
                op,
                payload,
            } => {
                event_meta.insert("mod_id".to_string(), mod_id.clone());
                event_meta.insert("op".to_string(), op.clone());
                event_meta.insert("payload".to_string(), payload.clone());
                Ok((
                    "custom".to_string(),
                    format!("mod={mod_id} op={op} payload={payload}"),
                ))
            }
        };

        let receipt = match result {
            Ok((kind, detail)) => {
                self.events.push(BusinessEvent {
                    event_seq,
                    world_tick: tick,
                    reveal_tick: RevealTick(tick.0),
                    actor_id: cmd.actor_id,
                    visibility: VisibilityTarget::Actor(cmd.actor_id),
                    request_id: cmd.request_id.clone(),
                    kind,
                    detail: detail.clone(),
                    meta: event_meta,
                    caused_by: None,
                });
                Receipt {
                    request_id: cmd.request_id.clone(),
                    actor_id: cmd.actor_id,
                    event_seq,
                    decided_tick: tick,
                    payload_hash,
                    status: ReceiptStatus::Applied,
                    message: detail,
                }
            }
            Err(err) => {
                self.events.push(BusinessEvent {
                    event_seq,
                    world_tick: tick,
                    reveal_tick: RevealTick(tick.0),
                    actor_id: cmd.actor_id,
                    visibility: VisibilityTarget::Actor(cmd.actor_id),
                    request_id: cmd.request_id.clone(),
                    kind: "rejected".to_string(),
                    detail: err.to_string(),
                    meta: BTreeMap::new(),
                    caused_by: None,
                });
                Receipt {
                    request_id: cmd.request_id.clone(),
                    actor_id: cmd.actor_id,
                    event_seq,
                    decided_tick: tick,
                    payload_hash,
                    status: ReceiptStatus::Rejected(err.code),
                    message: err.to_string(),
                }
            }
        };

        self.receipts.insert(key, receipt);
    }

    /// Stream canonical world state into an existing hasher so hosts can compose
    /// external primitives (`SpatialGrid`, `FogMemory`, `ModifierSet`) into one SyncHash.
    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_str(&self.config.world_id.0);
        h.update_str(&self.config.branch_id.0);
        h.update_str(&self.config.core_version);
        h.update_str(&self.config.rule_version);
        h.update_str(&self.config.content_version);
        h.update_u64(self.now.0);
        h.update_u64(self.next_event_seq);
        h.update_u64(self.next_task_id);
        h.update_u64(self.rng.state());

        h.update_u64(self.entities.len() as u64);
        for (id, rec) in &self.entities {
            h.update_u64(id.0);
            h.update_u64(rec.owner.0);
            h.update_str(&rec.tag);
            h.update_u64(rec.created_tick.0);
            h.update_bool(rec.removed_tick.is_some());
            if let Some(rt) = rec.removed_tick {
                h.update_u64(rt.0);
            }
            h.update_bool(rec.parent_id.is_some());
            if let Some(pid) = rec.parent_id {
                h.update_u64(pid.0);
            }
            h.update_u64(rec.tags.len() as u64);
            for t in &rec.tags {
                h.update_str(t);
            }
            h.update_u64(rec.attributes.len() as u64);
            for (ak, av) in &rec.attributes {
                h.update_str(ak);
                h.update_str(av);
            }
        }

        h.update_u64(self.control_tokens.len() as u64);
        for (actor, tok) in &self.control_tokens {
            h.update_u64(actor.0);
            h.update_u64(tok.0);
        }

        h.update_u64(self.public_pools.len() as u64);
        for pool in &self.public_pools {
            h.update_u64(pool.0);
        }

        h.update_u64(self.queue.len() as u64);
        for (k, v) in &self.queue {
            h.update_u64(k.due_tick.0);
            h.update_u64(k.priority as u64);
            h.update_u64(k.actor_id.0);
            h.update_str(&k.request_id.0);
            h.update_u64(v.task_id);
            h.update_str(&v.command.payload.canonical_hash());
        }

        h.update_u64(self.cancelled_tasks.len() as u64);
        for tid in &self.cancelled_tasks {
            h.update_u64(*tid);
        }

        h.update_u64(self.receipts.len() as u64);
        for (k, r) in &self.receipts {
            h.update_str(&k.world_id.0);
            h.update_str(&k.branch_id.0);
            h.update_u64(k.actor_id.0);
            h.update_str(&k.request_id.0);
            h.update_u64(r.event_seq.0);
            h.update_u64(r.decided_tick.0);
            h.update_str(&r.payload_hash);
            r.status.hash_into(h);
        }

        self.ledger.hash_into(h);
        self.tasks.hash_into(h);
    }

    /// Compute canonical SHA-256 digest of authoritative world state.
    /// Excludes wall timestamps, host names, paths, logs, and caches (E23).
    pub fn state_digest(&self) -> String {
        let mut h = CanonicalHasher::new();
        self.hash_into(&mut h);
        h.finalize_hex()
    }

    /// Compute a composite SHA-256 digest combining core `World` state with external
    /// deterministic extensions (e.g. `SpatialGrid`, `FogMemory`, `ModifierSet`).
    pub fn composite_state_digest(
        &self,
        mut write_extensions: impl FnMut(&mut CanonicalHasher),
    ) -> String {
        let mut h = CanonicalHasher::new();
        self.hash_into(&mut h);
        write_extensions(&mut h);
        h.finalize_hex()
    }

    /// Deterministically rebuild a world from its initial config, control grants,
    /// accepted command log, and target tick (D1/D2 replay verification).
    pub fn replay(
        config: WorldConfig,
        grants: &[(ActorId, ControlToken)],
        commands: &[Command],
        target_tick: WorldTick,
    ) -> Result<Self, CoreError> {
        let mut world = Self::new_empty(config);
        for &(actor, token) in grants {
            world.grant_control(actor, token);
        }
        for cmd in commands {
            let _ = world.enqueue(cmd.clone());
        }
        world.step_to(target_tick)?;
        Ok(world)
    }
}
