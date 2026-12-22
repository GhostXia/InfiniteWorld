//! Optional version-bridge / adapter Mod prototype (zero changes to `xingshu-core`).
//!
//! Keeps `xingshu-core` on a single clean API surface without carrying legacy debt.
//! Server owners running older scripts/mods/configs attach this bridge externally to
//! translate legacy `v0` payloads, modifiers, and configs into canonical types.
//!
//! Red line: translation NEVER bypasses core invariants (E28 privileged-op denial,
//! conservation, permissions, determinism, or `reveal_tick`).

use std::collections::BTreeMap;

use xingshu_core::{
    ActionPayload, ActorId, CoreError, ErrorCode, ModModule, Modifier, ModifierOp, ModifierSet,
    PackManifest, ResourceId, TimeBridge, World, WorldTick,
};

/// Auditable output wrapper returned by every bridge translation step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationReport<T> {
    pub from_version: &'static str,
    pub to_version: &'static str,
    pub value: T,
    pub warnings: Vec<String>,
}

/// Legacy `v0` action envelope representing renamed ops or deprecated field names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyActionV0 {
    /// Old `"pay"` op renamed to canonical `ActionPayload::Transfer`.
    Pay {
        target_actor: ActorId,
        currency: String,
        qty: u64,
    },
    /// Old namespaceless custom op; bridge maps via `op_remap` and namespaces by `mod_id`.
    ScriptOp {
        mod_id: String,
        legacy_op: String,
        body: String,
    },
    /// Privileged legacy op that must ALWAYS be blocked (E28 red line).
    PrivilegedLegacy { op_name: String },
}

/// Legacy `v0` modifier format (percent integer discounts/bonuses instead of basis points).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyModifierV0 {
    pub mod_id: String,
    pub key: String,
    pub flat_delta: Option<i64>,
    /// Legacy whole-percent adjustment (`+20` = `+20%`, `-50` = `-50%`).
    pub percent_delta: Option<i64>,
}

/// Legacy `v0` time-bridge config where `0` used to be silently clamped to `1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyTimeConfigV0 {
    pub tick_duration_ms: u64,
    pub max_catchup_ticks: u64,
    pub start_wall_ms: u64,
}

/// Configurable outer version-bridge Mod mounting cleanly into [`xingshu_core::ModHost`].
#[derive(Debug, Clone, Default)]
pub struct VersionBridgeMod {
    /// Maps legacy `op` names to canonical names (e.g. `"old_trade"` -> `"market:trade"`).
    pub op_remap: BTreeMap<String, String>,
    /// Maps legacy resource names to canonical `ResourceId`s (e.g. `"coin"` -> `"gold"`).
    pub resource_remap: BTreeMap<String, String>,
    /// When `false` (default), `0` values in legacy time configs fail loudly.
    /// When `true`, translates `0 -> 1` and emits an explicit audit warning.
    pub allow_legacy_zero_clamp: bool,
    pub translated_count: u64,
    pub warning_count: u64,
}

impl VersionBridgeMod {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn translate_action_v0(
        &mut self,
        legacy: LegacyActionV0,
    ) -> Result<TranslationReport<ActionPayload>, CoreError> {
        let mut warnings = Vec::new();
        let value = match legacy {
            LegacyActionV0::Pay {
                target_actor,
                currency,
                qty,
            } => {
                let mapped_res = self
                    .resource_remap
                    .get(&currency)
                    .cloned()
                    .unwrap_or_else(|| currency.clone());
                if mapped_res != currency {
                    warnings.push(format!("remapped resource '{currency}' -> '{mapped_res}'"));
                }
                warnings.push("translated deprecated action 'Pay' -> 'Transfer'".to_string());
                ActionPayload::Transfer {
                    to: target_actor,
                    resource: ResourceId(mapped_res),
                    amount: qty,
                }
            }
            LegacyActionV0::ScriptOp {
                mod_id,
                legacy_op,
                body,
            } => {
                let op = self
                    .op_remap
                    .get(&legacy_op)
                    .cloned()
                    .unwrap_or_else(|| format!("{mod_id}:{legacy_op}"));
                if op != legacy_op {
                    warnings.push(format!("remapped script op '{legacy_op}' -> '{op}'"));
                }
                ActionPayload::Custom {
                    mod_id,
                    op,
                    payload: body,
                }
            }
            LegacyActionV0::PrivilegedLegacy { op_name } => {
                return Err(CoreError::new(
                    ErrorCode::Unauthorized,
                    format!(
                        "version bridge refuses privileged legacy op '{op_name}' (E28 red line)"
                    ),
                ));
            }
        };

        self.translated_count += 1;
        self.warning_count += warnings.len() as u64;
        Ok(TranslationReport {
            from_version: "v0",
            to_version: "0.1",
            value,
            warnings,
        })
    }

    pub fn translate_modifiers_v0(
        &mut self,
        legacy_mods: &[LegacyModifierV0],
    ) -> TranslationReport<ModifierSet> {
        let mut set = ModifierSet::new();
        let mut warnings = Vec::new();

        for (idx, m) in legacy_mods.iter().enumerate() {
            let source = format!("bridge:v0:{}", m.mod_id);
            if let Some(flat) = m.flat_delta {
                set.insert(Modifier::new(
                    &source,
                    format!("{}_flat_{idx}", m.key),
                    ModifierOp::AddFlat(flat),
                    0,
                    None,
                ));
            }
            if let Some(pct) = m.percent_delta {
                let bps = pct.saturating_mul(100);
                set.insert(Modifier::new(
                    &source,
                    format!("{}_bps_{idx}", m.key),
                    ModifierOp::AddBps(bps),
                    0,
                    None,
                ));
                warnings.push(format!(
                    "converted legacy percent {pct}% from '{}' -> {bps} bps",
                    m.mod_id
                ));
            }
        }

        self.translated_count += 1;
        self.warning_count += warnings.len() as u64;
        TranslationReport {
            from_version: "v0",
            to_version: "0.1",
            value: set,
            warnings,
        }
    }

    pub fn translate_time_config_v0(
        &mut self,
        cfg: LegacyTimeConfigV0,
    ) -> Result<TranslationReport<TimeBridge>, CoreError> {
        let mut warnings = Vec::new();
        let mut tick_ms = cfg.tick_duration_ms;
        let mut max_catchup = cfg.max_catchup_ticks;

        if tick_ms == 0 || max_catchup == 0 {
            if !self.allow_legacy_zero_clamp {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "legacy TimeConfig contains 0; enable allow_legacy_zero_clamp to explicitly map 0 -> 1",
                ));
            }
            if tick_ms == 0 {
                tick_ms = 1;
                warnings.push(
                    "legacy zero clamp applied: tick_duration_ms 0 -> 1 (fix source config)"
                        .to_string(),
                );
            }
            if max_catchup == 0 {
                max_catchup = 1;
                warnings.push(
                    "legacy zero clamp applied: max_catchup_ticks 0 -> 1 (fix source config)"
                        .to_string(),
                );
            }
        }

        let bridge = TimeBridge::try_new(tick_ms, max_catchup, cfg.start_wall_ms)?;
        self.translated_count += 1;
        self.warning_count += warnings.len() as u64;
        Ok(TranslationReport {
            from_version: "v0",
            to_version: "0.1",
            value: bridge,
            warnings,
        })
    }
}

impl ModModule for VersionBridgeMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "xingshu-mod-bridge".to_string(),
            version: "0.1.0".to_string(),
            depends_on: vec![],
            incompatible_with: vec![],
            exports: vec!["bridge:v0_to_0_1".to_string()],
            references: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }
}
