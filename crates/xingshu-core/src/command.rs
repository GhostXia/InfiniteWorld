use crate::clock::WorldTick;
use crate::event::ActionPayload;
use crate::id::{ActorId, BranchId, ControlToken, RequestId, RequestKey, WorldId};

/// Input command envelope submitted to the authoritative world core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub world_id: WorldId,
    pub branch_id: BranchId,
    pub actor_id: ActorId,
    pub control_token: ControlToken,
    pub request_id: RequestId,
    /// Authoritative tick at which this command is due to execute.
    pub due_tick: WorldTick,
    /// Explicit rule priority (smaller fires first at the same tick).
    pub priority: u32,
    pub payload: ActionPayload,
}

impl Command {
    pub fn request_key(&self) -> RequestKey {
        RequestKey {
            world_id: self.world_id.clone(),
            branch_id: self.branch_id.clone(),
            actor_id: self.actor_id,
            request_id: self.request_id.clone(),
        }
    }
}
