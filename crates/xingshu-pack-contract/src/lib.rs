//! Decoupled contracts and bounded delegation pack (R32, R37, P4).
//!
//! Ensures delegations expire/revoke cleanly and cannot overspend, and bilateral
//! contracts settle or penalize breaches deterministically without losing value.

use xingshu_core::{ActorId, CoreError, ErrorCode, WorldTick};

/// Bounded spending delegation from `grantor` to `delegate` (R32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delegation {
    pub grantor: ActorId,
    pub delegate: ActorId,
    pub max_amount: u64,
    pub spent: u64,
    pub expires_at: WorldTick,
    pub revoked: bool,
}

impl Delegation {
    pub fn new(
        grantor: ActorId,
        delegate: ActorId,
        max_amount: u64,
        expires_at: WorldTick,
    ) -> Self {
        Self {
            grantor,
            delegate,
            max_amount,
            spent: 0,
            expires_at,
            revoked: false,
        }
    }

    pub fn revoke(&mut self) {
        self.revoked = true;
    }

    pub fn remaining(&self) -> u64 {
        self.max_amount.saturating_sub(self.spent)
    }

    /// Consume `amount` under this delegation, checking actor, revocation, expiry, and cap.
    pub fn spend(&mut self, caller: ActorId, now: WorldTick, amount: u64) -> Result<(), CoreError> {
        if caller != self.delegate {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "caller is not the authorized delegate",
            ));
        }
        if self.revoked {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "delegation has been revoked",
            ));
        }
        if now >= self.expires_at {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                format!("delegation expired at tick {}", self.expires_at.0),
            ));
        }
        if amount > self.remaining() {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "delegation remaining {} < requested {amount}",
                    self.remaining()
                ),
            ));
        }
        self.spent += amount;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractStatus {
    Open,
    Fulfilled,
    Breached,
    Cancelled,
}

/// Bilateral escrowed contract with explicit deadline and settlement rules (R37, P4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contract {
    pub id: String,
    pub creator: ActorId,
    pub counterparty: ActorId,
    pub escrow_amount: u64,
    pub deadline: WorldTick,
    pub status: ContractStatus,
}

impl Contract {
    pub fn new(
        id: impl Into<String>,
        creator: ActorId,
        counterparty: ActorId,
        escrow_amount: u64,
        deadline: WorldTick,
    ) -> Self {
        Self {
            id: id.into(),
            creator,
            counterparty,
            escrow_amount,
            deadline,
            status: ContractStatus::Open,
        }
    }

    /// Fulfill contract before deadline; returns `(recipient, amount)`.
    pub fn fulfill(&mut self, actor: ActorId, now: WorldTick) -> Result<(ActorId, u64), CoreError> {
        if self.status != ContractStatus::Open {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "contract is no longer open",
            ));
        }
        if actor != self.counterparty {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "only counterparty may fulfill contract",
            ));
        }
        if now > self.deadline {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("contract missed deadline {}", self.deadline.0),
            ));
        }
        self.status = ContractStatus::Fulfilled;
        Ok((self.counterparty, self.escrow_amount))
    }

    /// Settle expired contract as breached; refunds escrow to `creator`.
    pub fn settle_breach(&mut self, now: WorldTick) -> Result<(ActorId, u64), CoreError> {
        if self.status != ContractStatus::Open {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "contract is no longer open",
            ));
        }
        if now <= self.deadline {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "contract deadline has not passed yet",
            ));
        }
        self.status = ContractStatus::Breached;
        Ok((self.creator, self.escrow_amount))
    }
}
