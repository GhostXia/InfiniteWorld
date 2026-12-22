use std::collections::BTreeMap;

use crate::clock::WorldTick;
use crate::digest::CanonicalHasher;

/// Basis-point scale: `10_000 bps == 100% (1.0x)`.
pub const BPS_SCALE: i128 = 10_000;

/// Pure-integer modifier operation (zero floats for cross-platform determinism).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifierOp {
    /// Added directly to the base value before percentage modifiers.
    AddFlat(i64),
    /// Additive percentage in basis points (`+2_500` = `+25%`, `-1_000` = `-10%`).
    /// All active `AddBps` modifiers are summed before scaling `(base + flat)`.
    AddBps(i64),
    /// Multiplicative factor in basis points (`10_000` = `1.0x`, `15_000` = `1.5x`).
    /// Applied sequentially in canonical `(priority, source, key)` order.
    MulBps(i64),
}

impl ModifierOp {
    fn hash_into(&self, h: &mut CanonicalHasher) {
        match self {
            Self::AddFlat(v) => {
                h.update_u64(1);
                h.update_i64(*v);
            }
            Self::AddBps(v) => {
                h.update_u64(2);
                h.update_i64(*v);
            }
            Self::MulBps(v) => {
                h.update_u64(3);
                h.update_i64(*v);
            }
        }
    }
}

/// Traceable, optionally expiring modifier entry inspired by 4X modifier stacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modifier {
    /// Origin identifier (prefer `<mod_id>:<reason>`, e.g. `"tech:iron_tools"`).
    pub source: String,
    /// Slot key within the source; upserting `(source, key)` replaces the previous entry.
    pub key: String,
    pub op: ModifierOp,
    /// Deterministic ordering hint (lower values apply first for `MulBps`).
    pub priority: i32,
    /// If `Some(tick)`, the modifier is inactive when `now >= tick`.
    pub expire_tick: Option<WorldTick>,
}

impl Modifier {
    pub fn new(
        source: impl Into<String>,
        key: impl Into<String>,
        op: ModifierOp,
        priority: i32,
        expire_tick: Option<WorldTick>,
    ) -> Self {
        Self {
            source: source.into(),
            key: key.into(),
            op,
            priority,
            expire_tick,
        }
    }

    pub fn is_active(&self, now: WorldTick) -> bool {
        match self.expire_tick {
            Some(exp) => now < exp,
            None => true,
        }
    }
}

/// Full auditable breakdown returned by [`ModifierSet::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifierBreakdown {
    pub base: i64,
    pub after_flat: i64,
    pub total_add_bps: i64,
    pub after_add_bps: i64,
    pub final_value: i64,
    pub applied: Vec<Modifier>,
}

/// Deterministic, traceable stack of pure-integer modifiers.
///
/// Multiple Mods can stack modifiers onto the same stat without overwriting one
/// another, and both UI and code players can inspect the exact source breakdown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModifierSet {
    entries: BTreeMap<(String, String), Modifier>,
}

impl ModifierSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Insert or replace a modifier keyed by `(source, key)`.
    pub fn insert(&mut self, modifier: Modifier) {
        let id = (modifier.source.clone(), modifier.key.clone());
        self.entries.insert(id, modifier);
    }

    pub fn remove(&mut self, source: &str, key: &str) -> Option<Modifier> {
        self.entries.remove(&(source.to_string(), key.to_string()))
    }

    pub fn remove_source(&mut self, source: &str) -> usize {
        let before = self.entries.len();
        self.entries.retain(|(src, _), _| src != source);
        before - self.entries.len()
    }

    /// Remove all modifiers where `now >= expire_tick`.
    pub fn prune_expired(&mut self, now: WorldTick) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, m| m.is_active(now));
        before - self.entries.len()
    }

    /// Evaluate the active modifier stack at `now` using pure `i128` intermediates.
    ///
    /// Order: `base` -> sum `AddFlat` -> sum `AddBps` -> sequential `MulBps`
    /// -> optional `[min, max]` clamp.
    pub fn evaluate(
        &self,
        base: i64,
        now: WorldTick,
        clamp: Option<(i64, i64)>,
    ) -> ModifierBreakdown {
        let mut applied: Vec<Modifier> = self
            .entries
            .values()
            .filter(|m| m.is_active(now))
            .cloned()
            .collect();
        applied
            .sort_by(|a, b| (a.priority, &a.source, &a.key).cmp(&(b.priority, &b.source, &b.key)));

        let mut flat_sum: i128 = 0;
        let mut add_bps_sum: i128 = 0;
        for m in &applied {
            match m.op {
                ModifierOp::AddFlat(v) => flat_sum = flat_sum.saturating_add(i128::from(v)),
                ModifierOp::AddBps(v) => add_bps_sum = add_bps_sum.saturating_add(i128::from(v)),
                ModifierOp::MulBps(_) => {}
            }
        }

        let after_flat_wide = i128::from(base).saturating_add(flat_sum);
        let add_scale = BPS_SCALE.saturating_add(add_bps_sum);
        let after_add_wide = after_flat_wide.saturating_mul(add_scale) / BPS_SCALE;

        let mut current = after_add_wide;
        for m in &applied {
            if let ModifierOp::MulBps(factor) = m.op {
                current = current.saturating_mul(i128::from(factor)) / BPS_SCALE;
            }
        }

        let mut final_value = clamp_i128_to_i64(current);
        if let Some((min_v, max_v)) = clamp {
            final_value = final_value.clamp(min_v, max_v);
        }

        ModifierBreakdown {
            base,
            after_flat: clamp_i128_to_i64(after_flat_wide),
            total_add_bps: clamp_i128_to_i64(add_bps_sum),
            after_add_bps: clamp_i128_to_i64(after_add_wide),
            final_value,
            applied,
        }
    }

    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_u64(self.entries.len() as u64);
        for m in self.entries.values() {
            h.update_str(&m.source);
            h.update_str(&m.key);
            m.op.hash_into(h);
            h.update_i64(i64::from(m.priority));
            h.update_bool(m.expire_tick.is_some());
            if let Some(exp) = m.expire_tick {
                h.update_u64(exp.0);
            }
        }
    }
}

fn clamp_i128_to_i64(v: i128) -> i64 {
    v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}
