//! Farm repair action with final-refusal receipts and idempotency (v1.5 Appendix A, R31).

use std::collections::BTreeMap;

/// Repair window bounds relative to 08:00 (minutes): `[180, 255)`.
pub const REPAIR_WINDOW_START: u64 = 180;
pub const REPAIR_WINDOW_END: u64 = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixResult {
    Fixed,
    Reject,
    Denied,
    Conflict,
}

impl FixResult {
    pub fn as_str(self) -> &'static str {
        match self {
            FixResult::Fixed => "fixed",
            FixResult::Reject => "reject",
            FixResult::Denied => "denied",
            FixResult::Conflict => "conflict",
        }
    }

    pub fn from_str_code(s: &str) -> Option<Self> {
        match s {
            "fixed" => Some(FixResult::Fixed),
            "reject" => Some(FixResult::Reject),
            "denied" => Some(FixResult::Denied),
            "conflict" => Some(FixResult::Conflict),
            _ => None,
        }
    }
}

/// Persisted farm field state for repair idempotency & window enforcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FarmField {
    pub plot_id: u64,
    pub stock: u64,
    pub broken: bool,
    pub generation: u64,
    pub receipts: BTreeMap<String, (u64, FixResult)>,
}

impl FarmField {
    pub fn new(plot_id: u64, stock: u64, broken: bool) -> Self {
        Self {
            plot_id,
            stock,
            broken,
            generation: 0,
            receipts: BTreeMap::new(),
        }
    }

    /// Execute a repair attempt matching v1.5 Appendix A `fix()`.
    ///
    /// - Unauthorized requests return `Denied` without consuming stock or storing a receipt.
    /// - Explicit business refusals (`Reject`) are final for that request key.
    /// - Same request key with a different `plot` returns `Conflict`.
    pub fn fix(&mut self, received_at: u64, key: &str, plot: u64, authorized: bool) -> FixResult {
        if !authorized {
            return FixResult::Denied;
        }
        if let Some(&(old_plot, old_result)) = self.receipts.get(key) {
            return if old_plot == plot {
                old_result
            } else {
                FixResult::Conflict
            };
        }
        let ok = plot == self.plot_id
            && (REPAIR_WINDOW_START..REPAIR_WINDOW_END).contains(&received_at)
            && self.broken
            && self.stock > 0;
        let result = if ok {
            self.stock -= 1;
            self.broken = false;
            self.generation += 1;
            FixResult::Fixed
        } else {
            FixResult::Reject
        };
        self.receipts.insert(key.to_string(), (plot, result));
        result
    }
}
