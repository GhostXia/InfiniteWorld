//! Thin Mod host slot enabling Minecraft-style open mod ecosystems (E18, E31).
//!
//! External mods implement `ModModule` and attach without editing `xingshu-core`.
//! Load and tick order are validated and fixed deterministically via
//! `validate_and_order_packs` (rejecting duplicate IDs, missing deps, and cycles).

use std::collections::BTreeMap;

use crate::clock::WorldTick;
use crate::command::Command;
use crate::error::{CoreError, ErrorCode};
use crate::event::{BusinessEvent, Receipt, ReceiptStatus};
use crate::id::EventSeq;
use crate::pack::{PackManifest, validate_and_order_packs};
use crate::world::World;

/// External mod / rule-pack contract.
pub trait ModModule {
    fn manifest(&self) -> PackManifest;
    fn on_tick(&mut self, tick: WorldTick, world: &mut World) -> Result<(), CoreError>;
    /// Optional pre-commit veto hook allowing Mods (e.g. curfew / anti-cheat) to reject actions.
    fn before_action(&self, _cmd: &Command, _world: &World) -> Result<(), CoreError> {
        Ok(())
    }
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
        self.register_with_alias(module, id)
    }

    /// Register a mod under a host-chosen alias without modifying the mod's source code.
    /// Automatically resolves `mod_id` collisions and namespaces exports when aliased.
    pub fn register_with_alias(
        &mut self,
        module: Box<dyn ModModule>,
        alias: impl Into<String>,
    ) -> Result<(), CoreError> {
        let alias = alias.into();
        if self.mods.contains_key(&alias) {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("mod alias '{alias}' already registered"),
            ));
        }
        self.mods.insert(alias, module);
        self.load_order.clear();
        Ok(())
    }

    /// Validate dependencies, exports, references, and cycles, fixing deterministic tick order (E31).
    /// Uses each mod's registered alias as its effective ID and namespaces duplicate exports
    /// cleanly when registered under a distinct alias.
    pub fn finalize(&mut self) -> Result<&[String], CoreError> {
        let manifests: Vec<PackManifest> = self
            .mods
            .iter()
            .map(|(alias, m)| {
                let mut mf = m.manifest();
                let was_aliased = mf.id != *alias;
                mf.id = alias.clone();
                if was_aliased {
                    mf.exports = mf
                        .exports
                        .into_iter()
                        .map(|e| format!("{alias}:{e}"))
                        .collect();
                }
                mf
            })
            .collect();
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

    /// Enqueue a command only after all finalized mods' `before_action` hooks allow it.
    /// Keeps `World::enqueue` backward-compatible for modless worlds.
    pub fn enqueue_checked(&self, world: &mut World, cmd: Command) -> Result<u64, Receipt> {
        if let Err(err) = self.check_before_action(&cmd, world) {
            return Err(Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: world.now(),
                payload_hash: cmd.payload.canonical_hash(),
                status: ReceiptStatus::Denied(err.code),
                message: err.message,
            });
        }
        world.enqueue(cmd)
    }

    /// Submit an immediate command through `before_action` veto hooks before execution.
    pub fn submit_immediate_checked(&self, world: &mut World, cmd: Command) -> Receipt {
        if let Err(err) = self.check_before_action(&cmd, world) {
            return Receipt {
                request_id: cmd.request_id,
                actor_id: cmd.actor_id,
                event_seq: EventSeq(0),
                decided_tick: world.now(),
                payload_hash: cmd.payload.canonical_hash(),
                status: ReceiptStatus::Denied(err.code),
                message: err.message,
            };
        }
        world.submit_immediate(cmd)
    }

    /// Run all finalized mods' `before_action` veto hooks in deterministic load order.
    pub fn check_before_action(&self, cmd: &Command, world: &World) -> Result<(), CoreError> {
        if self.load_order.len() != self.mods.len() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ModHost::finalize() must succeed before check_before_action()",
            ));
        }
        for id in &self.load_order {
            if let Some(m) = self.mods.get(id) {
                m.before_action(cmd, world)?;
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
