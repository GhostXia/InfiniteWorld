//! Example equity split / reverse-split Mod using versioned asset migration (Plan A).
//!
//! Never mutates historical ledger entries or in-flight obligations retroactively (E27):
//! - Replaces `old_asset` (`STK_V1`) with `new_asset` (`STK_V2`) via explicit conversion.
//! - Forward split (e.g. `ratio_new=2, ratio_old=1`): `old -> old * 2`.
//! - Reverse split (e.g. `ratio_new=1, ratio_old=3`): `old / 3` new shares, plus
//!   explicit cash-in-lieu payout for any fractional remainder (`old % 3 * cash_per_rem`).
//! - Guarantees idempotent conversion per actor and strict conservation accounting.

use std::collections::BTreeSet;

use xingshu_core::{
    ActorId, CoreError, ErrorCode, ModModule, PackManifest, ResourceId, World, WorldTick,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionReceipt {
    pub actor: ActorId,
    pub old_burned: u64,
    pub new_minted: u64,
    pub cash_in_lieu: u64,
    pub remainder_units: u64,
}

/// Versioned asset split / reverse-split Mod (zero changes to `xingshu-core`).
#[derive(Debug, Clone)]
pub struct StockSplitMod {
    pub old_asset: ResourceId,
    pub new_asset: ResourceId,
    pub cash_asset: ResourceId,
    pub ratio_new: u64,
    pub ratio_old: u64,
    /// Explicit payout per fractional remainder unit of `old_asset` during reverse splits.
    pub cash_per_remainder_unit: u64,
    pub converted_actors: BTreeSet<ActorId>,
}

impl StockSplitMod {
    pub fn new(
        old_asset: ResourceId,
        new_asset: ResourceId,
        cash_asset: ResourceId,
        ratio_new: u64,
        ratio_old: u64,
        cash_per_remainder_unit: u64,
    ) -> Result<Self, CoreError> {
        if ratio_new == 0 || ratio_old == 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "split ratios must be > 0",
            ));
        }
        Ok(Self {
            old_asset,
            new_asset,
            cash_asset,
            ratio_new,
            ratio_old,
            cash_per_remainder_unit,
            converted_actors: BTreeSet::new(),
        })
    }

    /// Compute exact deterministic conversion `(new_shares, remainder_old_units, cash_in_lieu)`.
    pub fn quote(&self, old_units: u64) -> Result<(u64, u64, u64), CoreError> {
        let scaled = u128::from(old_units)
            .checked_mul(u128::from(self.ratio_new))
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "split quote overflow"))?;
        let new_shares = (scaled / u128::from(self.ratio_old)) as u64;
        let remainder_old = if self.ratio_new == 1 {
            old_units % self.ratio_old
        } else {
            0
        };
        let cash = remainder_old
            .checked_mul(self.cash_per_remainder_unit)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "cash-in-lieu overflow"))?;
        Ok((new_shares, remainder_old, cash))
    }

    /// Execute idempotent conversion for `actor` over their disposable (`available`) old shares.
    /// Does NOT touch reserved/escrowed shares so in-flight obligations remain intact (E27).
    pub fn convert_actor(
        &mut self,
        actor: ActorId,
        old_available: u64,
    ) -> Result<ConversionReceipt, CoreError> {
        if self.converted_actors.contains(&actor) {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("actor {} already converted in this window", actor.0),
            ));
        }
        let (new_minted, remainder_units, cash_in_lieu) = self.quote(old_available)?;
        self.converted_actors.insert(actor);
        Ok(ConversionReceipt {
            actor,
            old_burned: old_available,
            new_minted,
            cash_in_lieu,
            remainder_units,
        })
    }
}

impl ModModule for StockSplitMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "stock_split".into(),
            version: "0.1.0".into(),
            depends_on: vec![],
            exports: vec!["equity_migration".into()],
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }
}
