//! Thin Mod host slot enabling Minecraft-style open mod ecosystems (E18, E31).
//!
//! External mods implement `ModModule` and attach without editing `xingshu-core`.
//! Load and tick order are validated and fixed deterministically via
//! `validate_and_order_packs` (rejecting duplicate IDs, missing deps, and cycles).

use std::collections::BTreeMap;

use crate::clock::WorldTick;
use crate::error::{CoreError, ErrorCode};
use crate::event::BusinessEvent;
use crate::pack::{PackManifest, validate_and_order_packs};
use crate::world::World;

/// External mod / rule-pack contract.
pub trait ModModule {
    fn manifest(&self) -> PackManifest;
    fn on_tick(&mut self, tick: WorldTick, world: &mut World) -> Result<(), CoreError>;
    /// Optional event hook fired in deterministic load order when an event is dispatched.
    fn on_event(&mut self, _event: &BusinessEvent, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }
}

/// Deterministic mod host driving registered mods in topological dependency order.
#[derive(Default)]
pub struct ModHost {
    mods: BTreeMap<String, Box<dyn ModModule>>,
    load_order: Vec<String>,
}

impl ModHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a mod prior to calling `finalize()`.
    pub fn register(&mut self, module: Box<dyn ModModule>) -> Result<(), CoreError> {
        let id = module.manifest().id;
        if self.mods.contains_key(&id) {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("mod '{id}' already registered"),
            ));
        }
        self.mods.insert(id, module);
        self.load_order.clear();
        Ok(())
    }

    /// Validate dependencies, exports, references, and cycles, fixing deterministic tick order (E31).
    pub fn finalize(&mut self) -> Result<&[String], CoreError> {
        let manifests: Vec<PackManifest> = self.mods.values().map(|m| m.manifest()).collect();
        self.load_order = validate_and_order_packs(&manifests)?;
        Ok(&self.load_order)
    }

    pub fn load_order(&self) -> &[String] {
        &self.load_order
    }

    /// Advance all finalized mods in deterministic dependency order for `tick`.
    pub fn tick_all(&mut self, tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        if self.load_order.len() != self.mods.len() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ModHost::finalize() must succeed before tick_all()",
            ));
        }
        for id in &self.load_order {
            if let Some(m) = self.mods.get_mut(id) {
                m.on_tick(tick, world)?;
            }
        }
        Ok(())
    }

    /// Dispatch a committed business event to all finalized mods in deterministic order.
    pub fn dispatch_event(
        &mut self,
        event: &BusinessEvent,
        world: &mut World,
    ) -> Result<(), CoreError> {
        if self.load_order.len() != self.mods.len() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ModHost::finalize() must succeed before dispatch_event()",
            ));
        }
        for id in &self.load_order {
            if let Some(m) = self.mods.get_mut(id) {
                m.on_event(event, world)?;
            }
        }
        Ok(())
    }
}
