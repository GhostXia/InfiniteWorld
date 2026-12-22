//! Reference example Mod attached strictly via `xingshu-core::ModHost`.
//!
//! Demonstrates WITHOUT modifying a single line of `xingshu-core`:
//! - Handling `ActionPayload::Custom` actions inside `on_event` (e.g. `credit_bank:borrow`).
//! - Maintaining a signed `i128` credit/debt ledger alongside `u64` physical stock.
//! - Reacting to `transfer_entity` events (e.g. incrementing trade count / wear attribute).
//! - Emitting group-scoped notifications (`VisibilityTarget::Group`).
//! - Fixed-point deterministic interest accrual in `on_tick` (zero floating-point drift).

pub mod modifier;
pub mod stock;
pub mod suite;

pub use modifier::{ModifierKind, PriceModifier, apply_price_modifiers};
pub use stock::{ConversionReceipt, StockSplitMod};
pub use suite::{BallisticsMod, DurabilityMod, ScriptedRuleMod, SectChatMod, TaxMod};

use std::collections::{BTreeMap, BTreeSet};

use xingshu_core::{
    ActorId, BusinessEvent, CoreError, EntityId, ModModule, PackManifest, RevealTick,
    VisibilityTarget, World, WorldTick,
};

/// Example bank/tax/guild mod using pure fixed-point integer math (1000 = 1.0x).
#[derive(Debug, Clone)]
pub struct CreditGuildMod {
    pub mod_id: String,
    pub guild_members: BTreeSet<ActorId>,
    /// Signed `i128` net credit positions (negative = owes debt).
    pub credit_ledger: BTreeMap<ActorId, i128>,
    /// Simple per-tick fixed-point interest rate in basis points (100 = 1%).
    pub interest_bps: i128,
    pub entity_transfers_seen: u64,
    pub last_tick: u64,
}

impl CreditGuildMod {
    pub fn new(guild_members: impl IntoIterator<Item = ActorId>, interest_bps: i128) -> Self {
        Self {
            mod_id: "credit_guild".into(),
            guild_members: guild_members.into_iter().collect(),
            credit_ledger: BTreeMap::new(),
            interest_bps,
            entity_transfers_seen: 0,
            last_tick: 0,
        }
    }

    pub fn credit_balance(&self, actor: ActorId) -> i128 {
        self.credit_ledger.get(&actor).copied().unwrap_or(0)
    }

    fn apply_borrow(&mut self, actor: ActorId, amount: i128, world: &mut World) {
        if amount <= 0 {
            return;
        }
        *self.credit_ledger.entry(actor).or_insert(0) -= amount;
        world.record_scoped_fact(
            actor,
            VisibilityTarget::Group(self.guild_members.clone()),
            RevealTick(world.now().0),
            "guild_credit_borrow",
            format!("actor={} borrowed={amount}", actor.0),
        );
    }
}

impl ModModule for CreditGuildMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: self.mod_id.clone(),
            version: "0.1.0".into(),
            depends_on: vec![],
            exports: vec!["credit_ledger".into()],
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        self.last_tick = tick.0;
        // Deterministic integer interest accrual on negative debt balances.
        for bal in self.credit_ledger.values_mut() {
            if *bal < 0 {
                let interest = (*bal * self.interest_bps) / 10_000;
                *bal += interest;
            }
        }
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, world: &mut World) -> Result<(), CoreError> {
        match event.kind.as_str() {
            "custom"
                if event.meta.get("mod_id").map(String::as_str) == Some("credit_guild")
                    && event.meta.get("op").map(String::as_str) == Some("borrow") =>
            {
                if let Some(raw) = event.meta.get("payload")
                    && let Ok(amount) = raw.trim().parse::<i128>()
                {
                    self.apply_borrow(event.actor_id, amount, world);
                }
            }
            "transfer_entity" => {
                self.entity_transfers_seen += 1;
                if let Some(raw_id) = event
                    .meta
                    .get("entity_id")
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    let eid = EntityId(raw_id);
                    let _ = world.set_entity_attr(
                        eid,
                        "trade_count",
                        self.entity_transfers_seen.to_string(),
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }
}
