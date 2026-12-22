//! Optional diagnostic & health-check Mod (zero overhead when disabled).
//!
//! Keeps heavy diagnostics outside `xingshu-core` while reusing core's thin
//! invariant checks (`verify_world_invariants`). Hosts can attach this crate on
//! demand to detect event growth, tombstone buildup, and unnamespaced attribute
//! keys that risk silent cross-Mod overwrites.

use xingshu_core::{
    CoreError, EntityId, ModModule, PackManifest, World, WorldTick, verify_world_invariants,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    pub invariants_ok: bool,
    pub total_entities: usize,
    pub active_entities: usize,
    pub removed_entities: usize,
    pub total_events: usize,
    pub bare_attribute_keys: Vec<(EntityId, String)>,
    pub warnings: Vec<String>,
}

/// Run a non-mutating health inspection over `world`.
/// `event_warn_threshold` is configurable (pass `None` to disable growth warnings).
pub fn inspect_world(world: &World, event_warn_threshold: Option<usize>) -> HealthReport {
    let mut warnings = Vec::new();
    let invariants_ok = match verify_world_invariants(world) {
        Ok(()) => true,
        Err(e) => {
            warnings.push(format!("invariant_failed: {e}"));
            false
        }
    };

    let total_entities = world.entities().len();
    let mut active_entities = 0usize;
    let mut removed_entities = 0usize;
    let mut bare_attribute_keys = Vec::new();

    for (&eid, rec) in world.entities() {
        if rec.removed_tick.is_some() {
            removed_entities += 1;
        } else {
            active_entities += 1;
        }
        for key in rec.attributes.keys() {
            if !key.contains(':') {
                bare_attribute_keys.push((eid, key.clone()));
            }
        }
    }

    if !bare_attribute_keys.is_empty() {
        warnings.push(format!(
            "found {} unnamespaced attribute key(s); prefer '<mod_id>:<key>' to avoid silent collisions",
            bare_attribute_keys.len()
        ));
    }

    if total_entities > 0 && removed_entities * 2 > total_entities {
        warnings.push(format!(
            "tombstone ratio high: {removed_entities}/{total_entities} entities are soft-removed"
        ));
    }

    let total_events = world.events().len();
    if let Some(limit) = event_warn_threshold
        && total_events > limit
    {
        warnings.push(format!(
            "event count {total_events} exceeded configured warning threshold {limit}"
        ));
    }

    HealthReport {
        invariants_ok,
        total_entities,
        active_entities,
        removed_entities,
        total_events,
        bare_attribute_keys,
        warnings,
    }
}

/// Optional periodic diagnostic Mod attachable to `ModHost`.
#[derive(Debug)]
pub struct DiagnosticMod {
    pub event_warn_threshold: Option<usize>,
    pub last_report: Option<HealthReport>,
}

impl DiagnosticMod {
    pub fn new(event_warn_threshold: Option<usize>) -> Self {
        Self {
            event_warn_threshold,
            last_report: None,
        }
    }
}

impl ModModule for DiagnosticMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "diag_health".into(),
            version: "0.1.0".into(),
            exports: vec!["health_report".into()],
            ..Default::default()
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        self.last_report = Some(inspect_world(world, self.event_warn_threshold));
        Ok(())
    }
}
