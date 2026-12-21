//! Lightweight deterministic recipe & state-transformation pack (chemistry/alchemy/crafting).
//!
//! Uses pure integer mass/unit accounting and explicit environmental bounds
//! (e.g., temperature range) without floating-point simulation or heavy chemistry solvers.
//! Completely decoupled from `xingshu-core` (E18, R54, R74).

use std::collections::BTreeMap;

use xingshu_core::{CoreError, ErrorCode, ResourceId};

/// Discrete resource quantity list (`ResourceId -> amount`).
pub type ItemMap = BTreeMap<ResourceId, u64>;

/// Environmental condition bounds required for a transformation (e.g. kiln temperature).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvCondition {
    pub temp_min: i64,
    pub temp_max: i64,
}

impl EnvCondition {
    pub fn allows(self, temp: i64) -> bool {
        temp >= self.temp_min && temp <= self.temp_max
    }
}

/// Declarative transformation recipe (crafting, smelting, alchemy, cooking).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub id: String,
    pub inputs: ItemMap,
    pub outputs: ItemMap,
    pub byproducts: ItemMap,
    pub duration_ticks: u64,
    pub env: EnvCondition,
    pub require_mass_conservation: bool,
}

impl Recipe {
    /// Validate internal recipe integrity (non-empty inputs, optional mass conservation).
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.inputs.is_empty() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("recipe '{}' must declare at least one input", self.id),
            ));
        }
        if self.env.temp_min > self.env.temp_max {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("recipe '{}' has inverted temp range", self.id),
            ));
        }
        if self.require_mass_conservation {
            let in_sum: u64 = self.inputs.values().copied().sum();
            let out_sum: u64 = self
                .outputs
                .values()
                .chain(self.byproducts.values())
                .copied()
                .sum();
            if in_sum != out_sum {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "recipe '{}' violates mass conservation: in={in_sum} out+byproduct={out_sum}",
                        self.id
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Execute transformation atomically against `inventory`:
    /// either consumes all inputs and yields all outputs + byproducts,
    /// or fails without any partial deduction.
    pub fn execute(&self, inventory: &mut ItemMap, current_temp: i64) -> Result<(), CoreError> {
        self.validate()?;
        if !self.env.allows(current_temp) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "recipe '{}' temp {current_temp} outside {}..={}",
                    self.id, self.env.temp_min, self.env.temp_max
                ),
            ));
        }
        // Check all inputs before mutating anything (atomic).
        for (res, &need) in &self.inputs {
            let have = inventory.get(res).copied().unwrap_or(0);
            if have < need {
                return Err(CoreError::new(
                    ErrorCode::InsufficientAvailable,
                    format!("recipe '{}' missing {}: have {have} < {need}", self.id, res),
                ));
            }
        }
        for (res, &need) in &self.inputs {
            let entry = inventory.entry(res.clone()).or_insert(0);
            *entry -= need;
        }
        for (res, &gain) in self.outputs.iter().chain(self.byproducts.iter()) {
            let entry = inventory.entry(res.clone()).or_insert(0);
            *entry = entry.checked_add(gain).ok_or_else(|| {
                CoreError::new(ErrorCode::Overflow, format!("overflow producing {res}"))
            })?;
        }
        Ok(())
    }
}
