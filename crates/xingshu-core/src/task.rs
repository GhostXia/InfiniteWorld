//! Thin interruptible task state machine & entity reservation lock (RimWorld-style).
//!
//! Provides only the minimal base primitives (`Pending`/`Running`/`Suspended`/
//! `Completed`/`Cancelled` + exclusive entity reservation) so any Mod can build
//! hauling, farming, crafting, combat preemption, or custom work-priority rules on top.

use std::collections::{BTreeMap, BTreeSet};

use crate::digest::CanonicalHasher;
use crate::error::{CoreError, ErrorCode};
use crate::id::{ActorId, EntityId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,
    Running,
    Suspended,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRecord {
    pub id: u64,
    pub actor: ActorId,
    pub target: Option<EntityId>,
    pub kind: String,
    pub status: TaskStatus,
}

/// Deterministic task board with configurable per-entity reservation locks.
/// Default capacity is `1` (exclusive); Mods may pass `> 1` for shared resources
/// (e.g. a 4-seat table or a multi-team ore vein).
#[derive(Debug, Clone, Default)]
pub struct TaskBoard {
    next_id: u64,
    tasks: BTreeMap<u64, TaskRecord>,
    reservations: BTreeMap<EntityId, BTreeSet<ActorId>>,
}

impl TaskBoard {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tasks: BTreeMap::new(),
            reservations: BTreeMap::new(),
        }
    }

    pub fn get(&self, task_id: u64) -> Option<&TaskRecord> {
        self.tasks.get(&task_id)
    }

    /// Return the first holder if exclusively reserved (back-compatible helper).
    pub fn reserved_by(&self, entity: EntityId) -> Option<ActorId> {
        self.reservations
            .get(&entity)
            .and_then(|s| s.iter().next().copied())
    }

    /// Return all actors currently holding a reservation on `entity`.
    pub fn holders(&self, entity: EntityId) -> Vec<ActorId> {
        self.reservations
            .get(&entity)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Create a new task, optionally acquiring an exclusive (`capacity = 1`) reservation.
    pub fn create(
        &mut self,
        actor: ActorId,
        target: Option<EntityId>,
        kind: impl Into<String>,
    ) -> Result<u64, CoreError> {
        self.create_with_capacity(actor, target, kind, 1)
    }

    /// Create a new task with a caller/Mod-chosen per-entity holder capacity.
    /// `max_holders == 0` explicitly forbids reserving a target entity (aligns with
    /// `MapConstraints::max_entities_per_node = Some(0)`).
    pub fn create_with_capacity(
        &mut self,
        actor: ActorId,
        target: Option<EntityId>,
        kind: impl Into<String>,
        max_holders: usize,
    ) -> Result<u64, CoreError> {
        if let Some(eid) = target {
            if max_holders == 0 {
                return Err(CoreError::new(
                    ErrorCode::InsufficientAvailable,
                    format!("entity {} reservation capacity is 0", eid.0),
                ));
            }
            if let Some(set) = self.reservations.get(&eid)
                && !set.contains(&actor)
                && set.len() >= max_holders
            {
                return Err(CoreError::new(
                    ErrorCode::InsufficientAvailable,
                    format!(
                        "entity {} reached reservation capacity {max_holders}",
                        eid.0
                    ),
                ));
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        if let Some(eid) = target {
            self.reservations.entry(eid).or_default().insert(actor);
        }
        self.tasks.insert(
            id,
            TaskRecord {
                id,
                actor,
                target,
                kind: kind.into(),
                status: TaskStatus::Pending,
            },
        );
        Ok(id)
    }

    /// Release all reservations held on `entity`, returning the number of holders cleared.
    pub fn release_entity_reservations(&mut self, entity: EntityId) -> usize {
        self.reservations
            .remove(&entity)
            .map_or(0, |holders| holders.len())
    }

    pub fn start(&mut self, task_id: u64, actor: ActorId) -> Result<(), CoreError> {
        let t = self.task_mut_owned(task_id, actor)?;
        match t.status {
            TaskStatus::Pending | TaskStatus::Suspended => {
                t.status = TaskStatus::Running;
                Ok(())
            }
            _ => Err(CoreError::new(
                ErrorCode::InvalidInput,
                "only pending or suspended task can start",
            )),
        }
    }

    /// Interrupt/suspend a running task (e.g. preempted by combat) keeping its reservation or state.
    pub fn suspend(&mut self, task_id: u64, actor: ActorId) -> Result<(), CoreError> {
        let t = self.task_mut_owned(task_id, actor)?;
        if t.status != TaskStatus::Running {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "only running task can be suspended",
            ));
        }
        t.status = TaskStatus::Suspended;
        Ok(())
    }

    pub fn complete(&mut self, task_id: u64, actor: ActorId) -> Result<(), CoreError> {
        self.finish(task_id, actor, TaskStatus::Completed)
    }

    pub fn cancel(&mut self, task_id: u64, actor: ActorId) -> Result<(), CoreError> {
        self.finish(task_id, actor, TaskStatus::Cancelled)
    }

    fn finish(
        &mut self,
        task_id: u64,
        actor: ActorId,
        final_status: TaskStatus,
    ) -> Result<(), CoreError> {
        let target = {
            let t = self.task_mut_owned(task_id, actor)?;
            if matches!(t.status, TaskStatus::Completed | TaskStatus::Cancelled) {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "task already finished",
                ));
            }
            t.status = final_status;
            t.target
        };
        if let Some(eid) = target
            && let Some(set) = self.reservations.get_mut(&eid)
        {
            set.remove(&actor);
            if set.is_empty() {
                self.reservations.remove(&eid);
            }
        }
        Ok(())
    }

    pub fn hash_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_u64(self.next_id);
        hasher.update_u64(self.tasks.len() as u64);
        for (id, t) in &self.tasks {
            hasher.update_u64(*id);
            hasher.update_u64(t.actor.0);
            hasher.update_bool(t.target.is_some());
            if let Some(eid) = t.target {
                hasher.update_u64(eid.0);
            }
            hasher.update_str(&t.kind);
            hasher.update_bytes(&[match t.status {
                TaskStatus::Pending => 0,
                TaskStatus::Running => 1,
                TaskStatus::Suspended => 2,
                TaskStatus::Completed => 3,
                TaskStatus::Cancelled => 4,
            }]);
        }
        hasher.update_u64(self.reservations.len() as u64);
        for (eid, set) in &self.reservations {
            hasher.update_u64(eid.0);
            hasher.update_u64(set.len() as u64);
            for a in set {
                hasher.update_u64(a.0);
            }
        }
    }

    fn task_mut_owned(
        &mut self,
        task_id: u64,
        actor: ActorId,
    ) -> Result<&mut TaskRecord, CoreError> {
        let t = self.tasks.get_mut(&task_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("task {task_id} not found"),
            )
        })?;
        if t.actor != actor {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "actor does not own task",
            ));
        }
        Ok(t)
    }
}
