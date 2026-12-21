use std::collections::BTreeMap;

use crate::clock::WorldTick;
use crate::digest::CanonicalHasher;
use crate::error::{CoreError, ErrorCode};
use crate::id::{ActorId, EventSeq, ResourceId};

/// Per-actor resource account distinguishing ownership from reserved (frozen) share.
/// Disposable amount is strictly `owned - reserved`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccountBalance {
    pub owned: u64,
    pub reserved: u64,
}

impl AccountBalance {
    pub fn available(&self) -> u64 {
        self.owned.saturating_sub(self.reserved)
    }
}

/// Traceable resource ledger reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerReason {
    Mint,
    Burn,
    Transfer,
    Reserve,
    Release,
    ClaimLastUnit,
    Fee,
}

/// Traceable ledger mutation context grouping common metadata.
#[derive(Debug, Clone, Copy)]
pub struct MutationMeta<'a> {
    pub event_seq: EventSeq,
    pub tick: WorldTick,
    pub reason: &'a LedgerReason,
    pub note: &'a str,
}

/// Immutable ledger entry recording every resource mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub event_seq: EventSeq,
    pub tick: WorldTick,
    pub resource: ResourceId,
    pub from: Option<ActorId>,
    pub to: Option<ActorId>,
    pub amount: u64,
    pub reason: LedgerReason,
    pub note: String,
}

/// Conservation accounting summary for a single resource type (E16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceTotals {
    pub initial: u64,
    pub minted: u64,
    pub burned: u64,
}

/// Deterministic, traceable resource ledger stored in sorted BTreeMaps.
#[derive(Debug, Clone, Default)]
pub struct ResourceLedger {
    balances: BTreeMap<(ActorId, ResourceId), AccountBalance>,
    totals: BTreeMap<ResourceId, ResourceTotals>,
    entries: Vec<LedgerEntry>,
}

fn ensure_nonzero(amount: u64, op: &str) -> Result<(), CoreError> {
    if amount == 0 {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            format!("{op} amount must be > 0"),
        ));
    }
    Ok(())
}

impl ResourceLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn balance(&self, actor: ActorId, resource: &ResourceId) -> AccountBalance {
        self.balances
            .get(&(actor, resource.clone()))
            .copied()
            .unwrap_or_default()
    }

    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    pub fn mint(
        &mut self,
        event_seq: EventSeq,
        tick: WorldTick,
        to: ActorId,
        resource: &ResourceId,
        amount: u64,
        note: impl Into<String>,
    ) -> Result<(), CoreError> {
        ensure_nonzero(amount, "mint")?;
        let key = (to, resource.clone());
        let cur_bal = self.balances.get(&key).copied().unwrap_or_default();
        let new_owned = cur_bal
            .owned
            .checked_add(amount)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "account balance overflow"))?;
        let cur_tot = self.totals.get(resource).copied().unwrap_or_default();
        let new_minted = cur_tot
            .minted
            .checked_add(amount)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "resource minted overflow"))?;

        self.balances.entry(key).or_default().owned = new_owned;
        self.totals.entry(resource.clone()).or_default().minted = new_minted;
        self.entries.push(LedgerEntry {
            event_seq,
            tick,
            resource: resource.clone(),
            from: None,
            to: Some(to),
            amount,
            reason: LedgerReason::Mint,
            note: note.into(),
        });
        Ok(())
    }

    pub fn burn(
        &mut self,
        meta: MutationMeta<'_>,
        from: ActorId,
        resource: &ResourceId,
        amount: u64,
    ) -> Result<(), CoreError> {
        ensure_nonzero(amount, "burn")?;
        let key = (from, resource.clone());
        let bal = self.balances.get(&key).copied().unwrap_or_default();
        if bal.available() < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "actor {} available {} < {} for {}",
                    from,
                    bal.available(),
                    amount,
                    resource
                ),
            ));
        }
        let tot = self.totals.get(resource).copied().unwrap_or_default();
        let new_burned = tot
            .burned
            .checked_add(amount)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "resource burned overflow"))?;

        self.balances.entry(key).or_default().owned = bal.owned - amount;
        self.totals.entry(resource.clone()).or_default().burned = new_burned;
        self.entries.push(LedgerEntry {
            event_seq: meta.event_seq,
            tick: meta.tick,
            resource: resource.clone(),
            from: Some(from),
            to: None,
            amount,
            reason: meta.reason.clone(),
            note: meta.note.to_string(),
        });
        Ok(())
    }

    pub fn transfer(
        &mut self,
        meta: MutationMeta<'_>,
        from: ActorId,
        to: ActorId,
        resource: &ResourceId,
        amount: u64,
    ) -> Result<(), CoreError> {
        ensure_nonzero(amount, "transfer")?;
        let from_key = (from, resource.clone());
        let from_bal = self.balances.get(&from_key).copied().unwrap_or_default();
        if from_bal.available() < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "actor {} available {} < {} for {}",
                    from,
                    from_bal.available(),
                    amount,
                    resource
                ),
            ));
        }
        if from == to {
            return Ok(());
        }
        let to_key = (to, resource.clone());
        let to_bal = self.balances.get(&to_key).copied().unwrap_or_default();
        let new_to_owned = to_bal
            .owned
            .checked_add(amount)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "recipient balance overflow"))?;

        self.balances.entry(from_key).or_default().owned = from_bal.owned - amount;
        self.balances.entry(to_key).or_default().owned = new_to_owned;
        self.entries.push(LedgerEntry {
            event_seq: meta.event_seq,
            tick: meta.tick,
            resource: resource.clone(),
            from: Some(from),
            to: Some(to),
            amount,
            reason: meta.reason.clone(),
            note: meta.note.to_string(),
        });
        Ok(())
    }

    pub fn reserve(
        &mut self,
        event_seq: EventSeq,
        tick: WorldTick,
        actor: ActorId,
        resource: &ResourceId,
        amount: u64,
        note: impl Into<String>,
    ) -> Result<(), CoreError> {
        ensure_nonzero(amount, "reserve")?;
        let key = (actor, resource.clone());
        let bal = self.balances.get_mut(&key).ok_or_else(|| {
            CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "actor {} available 0 < {} to reserve {}",
                    actor, amount, resource
                ),
            )
        })?;
        if bal.available() < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!(
                    "actor {} available {} < {} to reserve {}",
                    actor,
                    bal.available(),
                    amount,
                    resource
                ),
            ));
        }
        bal.reserved = bal
            .reserved
            .checked_add(amount)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "reserved overflow"))?;
        self.entries.push(LedgerEntry {
            event_seq,
            tick,
            resource: resource.clone(),
            from: Some(actor),
            to: Some(actor),
            amount,
            reason: LedgerReason::Reserve,
            note: note.into(),
        });
        Ok(())
    }

    pub fn release(
        &mut self,
        event_seq: EventSeq,
        tick: WorldTick,
        actor: ActorId,
        resource: &ResourceId,
        amount: u64,
        note: impl Into<String>,
    ) -> Result<(), CoreError> {
        ensure_nonzero(amount, "release")?;
        let key = (actor, resource.clone());
        let bal = self.balances.get_mut(&key).ok_or_else(|| {
            CoreError::new(
                ErrorCode::InsufficientReserved,
                format!(
                    "actor {} reserved 0 < {} to release {}",
                    actor, amount, resource
                ),
            )
        })?;
        if bal.reserved < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientReserved,
                format!(
                    "actor {} reserved {} < {} to release {}",
                    actor, bal.reserved, amount, resource
                ),
            ));
        }
        bal.reserved -= amount;
        self.entries.push(LedgerEntry {
            event_seq,
            tick,
            resource: resource.clone(),
            from: Some(actor),
            to: Some(actor),
            amount,
            reason: LedgerReason::Release,
            note: note.into(),
        });
        Ok(())
    }

    /// Verify strict conservation: initial + minted - burned == sum(owned),
    /// and every account satisfies reserved <= owned (E16).
    pub fn verify_conservation(&self) -> Result<(), CoreError> {
        let mut sums: BTreeMap<&ResourceId, u64> = BTreeMap::new();
        for ((_, res), bal) in &self.balances {
            if bal.reserved > bal.owned {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "reserved {} exceeds owned {} for {}",
                        bal.reserved, bal.owned, res
                    ),
                ));
            }
            let entry = sums.entry(res).or_insert(0);
            *entry = entry
                .checked_add(bal.owned)
                .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "conservation sum overflow"))?;
        }
        for (res, tot) in &self.totals {
            let expected = tot
                .initial
                .checked_add(tot.minted)
                .and_then(|v| v.checked_sub(tot.burned))
                .ok_or_else(|| {
                    CoreError::new(ErrorCode::Overflow, "conservation expected overflow")
                })?;
            let actual = sums.get(res).copied().unwrap_or(0);
            if actual != expected {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "conservation violated for {}: expected {}, actual {}",
                        res, expected, actual
                    ),
                ));
            }
        }
        Ok(())
    }

    pub fn hash_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_u64(self.balances.len() as u64);
        for ((actor, res), bal) in &self.balances {
            hasher.update_u64(actor.0);
            hasher.update_str(&res.0);
            hasher.update_u64(bal.owned);
            hasher.update_u64(bal.reserved);
        }
        hasher.update_u64(self.totals.len() as u64);
        for (res, tot) in &self.totals {
            hasher.update_str(&res.0);
            hasher.update_u64(tot.initial);
            hasher.update_u64(tot.minted);
            hasher.update_u64(tot.burned);
        }
    }
}
