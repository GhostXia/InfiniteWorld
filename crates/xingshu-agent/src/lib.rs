//! Autonomous agent runtime using only the public M1 protocol (M4).
//!
//! All actors (NPCs or human proxies) share the exact same `observe` / `subscribe` /
//! `act` boundary with zero privileged reads (R01, E15, E18).

use xingshu_core::{
    AccountBalance, ActorId, AuthContext, OpaqueCursor, ProtocolError, PublicAction, ReceiptStatus,
    RequestId, ResourceId, World, WorldTick, act, observe, subscribe,
};

/// Explicit agent goal state; may be changed or suspended by the agent itself (R02).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentGoal {
    /// Keep at least `min_available` reserved as a safety buffer.
    MaintainBuffer {
        resource: ResourceId,
        min_reserve: u64,
    },
    /// Transfer surplus above `keep_amount` to `target`.
    ShareSurplus {
        resource: ResourceId,
        keep_amount: u64,
        target: ActorId,
    },
    /// Explicitly refuse orders / remain inactive (R02, R03).
    RefuseOrders,
}

/// Bounded per-actor private memory (never shared with other actors — R06, E15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentMemory {
    pub observed_events: u64,
    pub actions_taken: u64,
    pub refusals: u64,
    pub last_review_tick: Option<u64>,
    pub last_note: String,
}

/// Read-only view passed to a replaceable `DecisionPolicy`.
#[derive(Debug, Clone)]
pub struct AgentView<'a> {
    pub now: WorldTick,
    pub actor_id: ActorId,
    pub goal: &'a AgentGoal,
    pub memory: &'a AgentMemory,
    pub balances: &'a [(ResourceId, AccountBalance)],
}

/// Intent returned by a decision policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentIntent {
    Submit {
        action: PublicAction,
        note: &'static str,
    },
    Refuse {
        reason: &'static str,
    },
    Wait,
}

/// Replaceable reasoning interface (rule/utility default; LLM/script can swap in later).
pub trait DecisionPolicy {
    fn decide(&self, view: &AgentView<'_>) -> AgentIntent;
}

/// Deterministic zero-dependency utility/rule policy (works offline without API keys — E06).
#[derive(Debug, Default, Clone, Copy)]
pub struct UtilityPolicy;

impl DecisionPolicy for UtilityPolicy {
    fn decide(&self, view: &AgentView<'_>) -> AgentIntent {
        let balance_of = |res: &ResourceId| -> AccountBalance {
            view.balances
                .iter()
                .find(|(r, _)| r == res)
                .map_or_default(|(_, b)| *b)
        };

        match view.goal {
            AgentGoal::MaintainBuffer {
                resource,
                min_reserve,
            } => {
                let bal = balance_of(resource);
                if bal.reserved < *min_reserve && bal.available() > 0 {
                    let needed = min_reserve - bal.reserved;
                    let amount = needed.min(bal.available());
                    AgentIntent::Submit {
                        action: PublicAction::Reserve {
                            resource: resource.clone(),
                            amount,
                        },
                        note: "reserve_safety_buffer",
                    }
                } else {
                    AgentIntent::Wait
                }
            }
            AgentGoal::ShareSurplus {
                resource,
                keep_amount,
                target,
            } => {
                let bal = balance_of(resource);
                if bal.available() > *keep_amount {
                    let amount = bal.available() - keep_amount;
                    AgentIntent::Submit {
                        action: PublicAction::Transfer {
                            to: *target,
                            resource: resource.clone(),
                            amount,
                        },
                        note: "share_surplus",
                    }
                } else {
                    AgentIntent::Wait
                }
            }
            AgentGoal::RefuseOrders => AgentIntent::Refuse {
                reason: "actor_declined",
            },
        }
    }
}

/// Outcome of a single autonomous review step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentStepOutcome {
    NotDue,
    Acted(ReceiptStatus),
    Refused,
    Waited,
}

/// Single autonomous actor driven strictly via the public M1 protocol.
pub struct AutonomousAgent<P: DecisionPolicy = UtilityPolicy> {
    pub auth: AuthContext,
    pub goal: AgentGoal,
    pub memory: AgentMemory,
    pub tracked_resources: Vec<ResourceId>,
    pub review_interval: u64,
    pub next_review_tick: u64,
    cursor: Option<OpaqueCursor>,
    req_seq: u64,
    policy: P,
}

impl<P: DecisionPolicy> AutonomousAgent<P> {
    pub fn new(
        auth: AuthContext,
        goal: AgentGoal,
        tracked_resources: Vec<ResourceId>,
        review_interval: u64,
        first_review_tick: u64,
        policy: P,
    ) -> Self {
        Self {
            auth,
            goal,
            memory: AgentMemory::default(),
            tracked_resources,
            review_interval: review_interval.max(1),
            next_review_tick: first_review_tick,
            cursor: None,
            req_seq: 0,
            policy,
        }
    }

    pub fn set_goal(&mut self, new_goal: AgentGoal) {
        self.goal = new_goal;
    }

    /// Perform perception via `observe`/`subscribe` and, if due, decide & act via `act`.
    pub fn step(&mut self, world: &mut World) -> Result<AgentStepOutcome, ProtocolError> {
        let now = world.now();

        // Always update private perception via the public protocol only.
        let balances = match self.cursor.take() {
            None => {
                let snap = observe(world, &self.auth, &self.tracked_resources)?;
                self.memory.observed_events += snap.visible_events.len() as u64;
                self.cursor = Some(snap.cursor);
                snap.balances
            }
            Some(cur) => {
                let batch = subscribe(world, &self.auth, &cur, 32)?;
                self.memory.observed_events += batch.events.len() as u64;
                self.cursor = Some(batch.next_cursor);
                let snap = observe(world, &self.auth, &self.tracked_resources)?;
                snap.balances
            }
        };

        if now.0 < self.next_review_tick {
            return Ok(AgentStepOutcome::NotDue);
        }

        self.memory.last_review_tick = Some(now.0);
        self.next_review_tick = now.0.saturating_add(self.review_interval);

        let view = AgentView {
            now,
            actor_id: self.auth.actor_id,
            goal: &self.goal,
            memory: &self.memory,
            balances: &balances,
        };

        match self.policy.decide(&view) {
            AgentIntent::Submit { action, note } => {
                self.req_seq += 1;
                let req_id = RequestId(format!("a{}-r{}", self.auth.actor_id.0, self.req_seq));
                let receipt = act(world, &self.auth, req_id, now, 1, action)?;
                self.memory.actions_taken += 1;
                self.memory.last_note = note.to_string();
                Ok(AgentStepOutcome::Acted(receipt.status))
            }
            AgentIntent::Refuse { reason } => {
                self.memory.refusals += 1;
                self.memory.last_note = reason.to_string();
                Ok(AgentStepOutcome::Refused)
            }
            AgentIntent::Wait => {
                self.memory.last_note = "wait".to_string();
                Ok(AgentStepOutcome::Waited)
            }
        }
    }
}
