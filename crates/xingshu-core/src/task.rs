//! Thin interruptible task state machine & entity reservation lock (RimWorld-style).
//!
//! Provides only the minimal base primitives (`Pending`/`Running`/`Suspended`/
//! `Completed`/`Cancelled` + exclusive entity reservation) so any Mod can build
//! hauling, farming, crafting, combat preemption, or custom work-priority rules on top.

use std::collections::BTreeMap;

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

/// Deterministic task board with exclusive per-entity reservation locks.
#[derive(Debug, Clone, Default)]
pub struct TaskBoard {
    next_id: u64,
    tasks: BTreeMap<u64, TaskRecord>,
    /// Prevents two actors from claiming the same target entity simultaneously.
    reservations: BTreeMap<EntityId, ActorId>,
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

    pub fn reserved_by(&self, entity: EntityId) -> Option<ActorId> {
        self.reservations.get(&entity).copied()
    }

    /// Create a new task, optionally acquiring an exclusive reservation on `target`.
    pub fn create(
        &mut self,
        actor: ActorId,
        target: Option<EntityId>,
        kind: impl Into<String>,
    ) -> Result<u64, CoreError> {
        if let Some(eid) = target
            && let Some(&holder) = self.reservations.get(&eid)
            && holder != actor
        {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("entity {} is already reserved by actor {}", eid.0, holder.0),
            ));
        }
        let id = self.next_id;
        self.next_id += 1;
        if let Some(eid) = target {
            self.reservations.insert(eid, actor);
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
            && self.reservations.get(&eid).copied() == Some(actor)
        {
            self.reservations.remove(&eid);
        }
        Ok(())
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
