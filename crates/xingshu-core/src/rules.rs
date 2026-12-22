//! Rule version effective-tick schedule and in-flight obligation pinning (E27).
//!
//! Ensures rule upgrades apply strictly from their declared `effective_tick`
//! onward without retroactively rewriting existing contracts or in-flight orders.

use std::collections::BTreeMap;

use crate::clock::WorldTick;
use crate::error::{CoreError, ErrorCode};

/// Single declared rule version entry with extensible Mod parameter map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleVersionEntry {
    pub version: String,
    pub effective_tick: WorldTick,
    /// Example deterministic numeric parameter (e.g., fee rate in basis points).
    pub fee_bps: u64,
    /// Open-ended Mod parameters keyed by `<mod_id>:<param>`.
    pub params: BTreeMap<String, String>,
}

/// Ordered schedule of rule versions indexed by effective world tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSchedule {
    entries: Vec<RuleVersionEntry>,
}

impl RuleSchedule {
    /// Construct a validated schedule. Rejects empty schedules or duplicate/unordered effective ticks.
    pub fn new(entries: Vec<RuleVersionEntry>) -> Result<Self, CoreError> {
        if entries.is_empty() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "rule schedule cannot be empty",
            ));
        }
        let mut prev_tick: Option<WorldTick> = None;
        for entry in &entries {
            if let Some(prev) = prev_tick
                && entry.effective_tick <= prev
            {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "rule effective_tick must be strictly increasing ({} <= {})",
                        entry.effective_tick.0, prev.0
                    ),
                ));
            }
            prev_tick = Some(entry.effective_tick);
        }
        Ok(Self { entries })
    }

    /// Resolve the rule version active at `tick`.
    pub fn active_at(&self, tick: WorldTick) -> Result<&RuleVersionEntry, CoreError> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.effective_tick <= tick)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("no rule version active at tick {}", tick.0),
                )
            })
    }

    /// Look up a pinned rule version by exact identifier (used when settling in-flight obligations).
    pub fn by_version(&self, version: &str) -> Result<&RuleVersionEntry, CoreError> {
        self.entries
            .iter()
            .find(|e| e.version == version)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("unknown pinned rule version: {version}"),
                )
            })
    }
}

/// Obligation bound to the rule version that was active when it was created (E27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlightObligation {
    pub id: String,
    pub created_tick: WorldTick,
    pub pinned_rule_version: String,
    pub gross_amount: u64,
}

impl InFlightObligation {
    /// Capture a new obligation pinned to the rule active at `created_tick`.
    pub fn create(
        id: impl Into<String>,
        created_tick: WorldTick,
        gross_amount: u64,
        schedule: &RuleSchedule,
    ) -> Result<Self, CoreError> {
        let active = schedule.active_at(created_tick)?;
        Ok(Self {
            id: id.into(),
            created_tick,
            pinned_rule_version: active.version.clone(),
            gross_amount,
        })
    }

    /// Settle fee strictly using the pinned rule version, ignoring later upgrades (E27).
    pub fn settle_fee(&self, schedule: &RuleSchedule) -> Result<u64, CoreError> {
        let rule = schedule.by_version(&self.pinned_rule_version)?;
        Ok((u128::from(self.gross_amount) * u128::from(rule.fee_bps) / 10_000) as u64)
    }
}
