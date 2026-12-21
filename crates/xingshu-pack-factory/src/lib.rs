//! Independent regional factory & mining rule pack (M5).
//!
//! Covers key v1.5 §27 invariants:
//! - R47: Per-zone capacity limits without cross-zone borrowing.
//! - R48: Atomic dual-end relay reservation (no partial deduction).
//! - R50: Exact integer ore conservation and largest-remainder allocation (137, 5:3:2 -> 69/41/27).
//! - R51: Outage fallback switching without retroactively rewriting prior output.
//!
//! Decoupled from `xingshu-core` (E18).

use std::collections::BTreeMap;

use xingshu_core::{CoreError, ErrorCode};

/// Zone capacity tracker (R47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneGrid {
    caps: BTreeMap<u32, u64>,
    used: BTreeMap<u32, u64>,
}

impl ZoneGrid {
    pub fn new(zone_caps: impl IntoIterator<Item = (u32, u64)>) -> Self {
        let mut caps = BTreeMap::new();
        let mut used = BTreeMap::new();
        for (z, c) in zone_caps {
            caps.insert(z, c);
            used.insert(z, 0);
        }
        Self { caps, used }
    }

    pub fn used(&self, zone: u32) -> u64 {
        self.used.get(&zone).copied().unwrap_or(0)
    }

    pub fn available(&self, zone: u32) -> u64 {
        let cap = self.caps.get(&zone).copied().unwrap_or(0);
        cap.saturating_sub(self.used(zone))
    }

    /// Deploy load strictly inside `zone`; cannot borrow unused headroom from other zones (R47).
    pub fn deploy(&mut self, zone: u32, load: u64) -> Result<(), CoreError> {
        let cap = self.caps.get(&zone).copied().ok_or_else(|| {
            CoreError::new(ErrorCode::UnknownEntity, format!("unknown zone {zone}"))
        })?;
        let cur = self.used(zone);
        if cur.saturating_add(load) > cap {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("zone {zone} capacity exceeded: {cur} + {load} > {cap}"),
            ));
        }
        self.used.insert(zone, cur + load);
        Ok(())
    }

    /// Atomic dual-end relay setup: charges `cost_a` on `zone_a` and `cost_b` on `zone_b`,
    /// or leaves both untouched on failure (R48).
    pub fn establish_relay(
        &mut self,
        zone_a: u32,
        cost_a: u64,
        zone_b: u32,
        cost_b: u64,
    ) -> Result<(), CoreError> {
        if zone_a == zone_b {
            return self.deploy(zone_a, cost_a.saturating_add(cost_b));
        }
        if self.available(zone_a) < cost_a {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("zone {zone_a} insufficient for relay cost {cost_a}"),
            ));
        }
        if self.available(zone_b) < cost_b {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("zone {zone_b} insufficient for relay cost {cost_b}"),
            ));
        }
        *self.used.entry(zone_a).or_insert(0) += cost_a;
        *self.used.entry(zone_b).or_insert(0) += cost_b;
        Ok(())
    }
}

/// Finite ore vein ensuring total extraction never exceeds remaining ore (R50).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OreVein {
    pub initial: u64,
    pub remaining: u64,
    pub extracted: u64,
}

impl OreVein {
    pub fn new(initial: u64) -> Self {
        Self {
            initial,
            remaining: initial,
            extracted: 0,
        }
    }

    pub fn mine(&mut self, requested: u64) -> u64 {
        let taken = requested.min(self.remaining);
        self.remaining -= taken;
        self.extracted += taken;
        debug_assert_eq!(self.remaining + self.extracted, self.initial);
        taken
    }
}

/// Distribute `total` strictly conserving mass using largest-remainder allocation.
/// Ties break deterministically by lower slice index.
/// Example (R50): `allocate_proportional(137, &[5, 3, 2]) == [69, 41, 27]`.
pub fn allocate_proportional(total: u64, weights: &[u64]) -> Result<Vec<u64>, CoreError> {
    let sum_w: u128 = weights.iter().map(|&w| u128::from(w)).sum();
    if sum_w == 0 {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "total weight must be > 0",
        ));
    }
    let mut shares = Vec::with_capacity(weights.len());
    let mut rems = Vec::with_capacity(weights.len());
    let mut allocated = 0u64;

    for (idx, &w) in weights.iter().enumerate() {
        let num = u128::from(total) * u128::from(w);
        let q = (num / sum_w) as u64;
        let r = num % sum_w;
        shares.push(q);
        rems.push((r, idx));
        allocated += q;
    }

    let leftover = (total - allocated) as usize;
    // Sort by descending remainder, then ascending index for determinism.
    rems.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for &(_, idx) in rems.iter().take(leftover) {
        shares[idx] += 1;
    }
    debug_assert_eq!(shares.iter().sum::<u64>(), total);
    Ok(shares)
}

/// Simple route output tracker validating outage fallback without rewriting history (R51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayPipeline {
    pub primary_active: bool,
    pub backup_active: bool,
    pub history: Vec<u64>,
}

impl RelayPipeline {
    pub fn new() -> Self {
        Self {
            primary_active: true,
            backup_active: false,
            history: Vec::new(),
        }
    }

    pub fn tick_output(&mut self, primary_rate: u64, backup_rate: u64) -> u64 {
        let out = if self.primary_active {
            primary_rate
        } else if self.backup_active {
            backup_rate
        } else {
            0
        };
        self.history.push(out);
        out
    }

    pub fn total_output(&self) -> u64 {
        self.history.iter().sum()
    }
}

impl Default for RelayPipeline {
    fn default() -> Self {
        Self::new()
    }
}
