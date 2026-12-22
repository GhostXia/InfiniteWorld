//! Deterministic merchant price modifier pipeline (`Base -> Add -> Mul(bps) -> Clamp`).
//!
//! Prevents stacking bugs when multiple Mods modify the same merchant (e.g. two `-50%`
//! discounts turning prices to `0` or negative). Uses pure integer math (zero floats).
//!
//! Note: For new Mods needing traceable `source`, `expire_tick`, or `AddBps`, prefer
//! [`xingshu_core::ModifierSet`]. Use [`to_core_modifier_set`] to bridge legacy
//! [`PriceModifier`] lists into the core stack without rewriting existing callers.

use xingshu_core::{Modifier, ModifierOp, ModifierSet};

/// Single deterministic modifier contributed by a Mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModifierKind {
    /// Flat integer adjustment (may be negative for coupons).
    AddFlat(i64),
    /// Multiplicative basis-point adjustment (`10_000` = 1.0x, `5_000` = 50% off).
    MulBps(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceModifier {
    pub mod_id: String,
    pub kind: ModifierKind,
}

/// Convert a slice of demo [`PriceModifier`] entries into the canonical [`xingshu_core::ModifierSet`].
pub fn to_core_modifier_set(modifiers: &[PriceModifier]) -> ModifierSet {
    let mut set = ModifierSet::new();
    for (idx, m) in modifiers.iter().enumerate() {
        let op = match m.kind {
            ModifierKind::AddFlat(d) => ModifierOp::AddFlat(d),
            ModifierKind::MulBps(bps) => ModifierOp::MulBps(bps.min(i64::MAX as u64) as i64),
        };
        set.insert(Modifier::new(
            &m.mod_id,
            format!("price_{idx}"),
            op,
            0,
            None,
        ));
    }
    set
}

/// Evaluate `base_price` deterministically across all registered modifiers:
/// 1. Apply all `AddFlat` adjustments (sorted by `mod_id` for order independence).
/// 2. Apply all `MulBps` multipliers sequentially (sorted by `mod_id`).
/// 3. Clamp result into `min_price..=max_price` (preventing 0-cost/negative exploits).
pub fn apply_price_modifiers(
    base_price: u64,
    modifiers: &[PriceModifier],
    min_price: u64,
    max_price: u64,
) -> u64 {
    let mut adds: Vec<(&str, i64)> = Vec::new();
    let mut muls: Vec<(&str, u64)> = Vec::new();
    for m in modifiers {
        match m.kind {
            ModifierKind::AddFlat(d) => adds.push((&m.mod_id, d)),
            ModifierKind::MulBps(bps) => muls.push((&m.mod_id, bps)),
        }
    }
    adds.sort_by_key(|&(id, _)| id);
    muls.sort_by_key(|&(id, _)| id);

    let mut value: i128 = i128::from(base_price);
    for (_, delta) in adds {
        value = value.saturating_add(i128::from(delta));
    }
    if value < 0 {
        value = 0;
    }
    for (_, bps) in muls {
        value = (value * i128::from(bps)) / 10_000;
    }

    let floor = i128::from(min_price);
    let ceil = i128::from(max_price.max(min_price));
    value.clamp(floor, ceil) as u64
}
