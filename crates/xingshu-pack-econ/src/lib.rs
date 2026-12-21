//! Independent economy, treasury, and governance pack (M6).
//!
//! Covers key v1.5 §27 invariants:
//! - R15: Snapshot-weighted voting with override/revocation; each voter counts at most once.
//! - R17: Daily spending cap and distinct multi-sign threshold (split orders cannot bypass).
//! - R18: Dissolution pays debts before distributing remaining treasury.
//! - R78: Dual-proposal overspend prevention (treasury 100 can reserve only one 80).
//!
//! Decoupled from `xingshu-core` (E18, R19).

use std::collections::{BTreeMap, BTreeSet};

use xingshu_core::{ActorId, CoreError, ErrorCode};

/// Voting ballot with fixed snapshot weights and revocation/override support (R15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ballot {
    weights: BTreeMap<ActorId, u64>,
    votes: BTreeMap<ActorId, bool>,
    closed: bool,
}

impl Ballot {
    pub fn new(snapshot_weights: impl IntoIterator<Item = (ActorId, u64)>) -> Self {
        Self {
            weights: snapshot_weights.into_iter().collect(),
            votes: BTreeMap::new(),
            closed: false,
        }
    }

    /// Cast or override a vote before close. Only snapshot members may vote.
    pub fn cast(&mut self, voter: ActorId, approve: bool) -> Result<(), CoreError> {
        if self.closed {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ballot already closed",
            ));
        }
        if !self.weights.contains_key(&voter) {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "voter not in snapshot",
            ));
        }
        self.votes.insert(voter, approve);
        Ok(())
    }

    /// Revoke a previously cast vote before close.
    pub fn revoke(&mut self, voter: ActorId) -> Result<(), CoreError> {
        if self.closed {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ballot already closed",
            ));
        }
        self.votes.remove(&voter);
        Ok(())
    }

    /// Close ballot and return `(yes_weight, no_weight)`. Each voter counts at most once.
    pub fn close(&mut self) -> (u64, u64) {
        self.closed = true;
        let mut yes = 0u64;
        let mut no = 0u64;
        for (&voter, &approve) in &self.votes {
            let w = self.weights.get(&voter).copied().unwrap_or(0);
            if approve {
                yes += w;
            } else {
                no += w;
            }
        }
        (yes, no)
    }
}

/// Guild treasury enforcing reservations, daily caps, multi-sign, and debt-first dissolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treasury {
    pub balance: u64,
    pub reserved: u64,
    pub daily_cap: u64,
    pub daily_spent: u64,
    pub multisig_threshold: usize,
    pub debts: BTreeMap<ActorId, u64>,
}

impl Treasury {
    pub fn new(balance: u64, daily_cap: u64, multisig_threshold: usize) -> Self {
        Self {
            balance,
            reserved: 0,
            daily_cap,
            daily_spent: 0,
            multisig_threshold: multisig_threshold.max(1),
            debts: BTreeMap::new(),
        }
    }

    pub fn available(&self) -> u64 {
        self.balance.saturating_sub(self.reserved)
    }

    /// Reserve funds for a proposal; rejects if insufficient unreserved funds (R78).
    pub fn reserve_proposal(&mut self, amount: u64) -> Result<(), CoreError> {
        if self.available() < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "treasury available {} < proposal {amount}",
                    self.available()
                ),
            ));
        }
        self.reserved += amount;
        Ok(())
    }

    /// Approve and execute payout checking distinct signers and cumulative daily cap (R17).
    pub fn payout(&mut self, amount: u64, signers: &[ActorId]) -> Result<(), CoreError> {
        let unique: BTreeSet<ActorId> = signers.iter().copied().collect();
        if unique.len() < self.multisig_threshold {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                format!(
                    "multisig requires {} unique signers, got {}",
                    self.multisig_threshold,
                    unique.len()
                ),
            ));
        }
        if self.daily_spent.saturating_add(amount) > self.daily_cap {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "daily cap exceeded: {} + {amount} > {}",
                    self.daily_spent, self.daily_cap
                ),
            ));
        }
        if self.available() < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("treasury available {} < payout {amount}", self.available()),
            ));
        }
        self.balance -= amount;
        self.daily_spent += amount;
        Ok(())
    }

    /// Dissolve treasury: settle recorded debts first, then return `(paid_debts, remaining_pool)` (R18).
    pub fn dissolve(&mut self) -> (BTreeMap<ActorId, u64>, u64) {
        let mut paid = BTreeMap::new();
        for (&creditor, &owed) in &self.debts {
            let pay = owed.min(self.balance);
            self.balance -= pay;
            paid.insert(creditor, pay);
        }
        self.debts.clear();
        self.reserved = 0;
        let remainder = self.balance;
        self.balance = 0;
        (paid, remainder)
    }
}
