//! Full suite of example Mods covering every category from our counterexample audit:
//! 1. `TaxMod` — reactive event hook tracking tax on every `transfer` / `transfer_entity`.
//! 2. `SectChatMod` — handles `Custom(sect_chat:say)` with `VisibilityTarget::Group`.
//! 3. `DurabilityMod` — decrements item durability on transfer and soft-removes at 0.
//! 4. `ScriptedRuleMod` — declarative rule string applied without recompiling core.
//! 5. `BallisticsMod` — fixed-point (`SCALE = 1000`) sub-step physics with zero floats.

use std::collections::BTreeSet;

use xingshu_core::{
    ActorId, BusinessEvent, CoreError, EntityId, ModModule, PackManifest, RevealTick,
    VisibilityTarget, World, WorldTick,
};

fn simple_manifest(id: &str, deps: &[&str], exports: &[&str]) -> PackManifest {
    PackManifest {
        id: id.into(),
        version: "0.1.0".into(),
        depends_on: deps.iter().map(|s| (*s).into()).collect(),
        exports: exports.iter().map(|s| (*s).into()).collect(),
        references: vec![],
        incompatible_with: vec![],
    }
}

/// #2 Reactive tax/audit mod intercepting transfers via `on_event`.
#[derive(Debug, Default)]
pub struct TaxMod {
    pub transfer_count: u64,
    pub total_tax_accrued: u64,
}

impl ModModule for TaxMod {
    fn manifest(&self) -> PackManifest {
        simple_manifest("tax_mod", &[], &["tax_ledger"])
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, _world: &mut World) -> Result<(), CoreError> {
        if event.kind == "transfer" || event.kind == "transfer_entity" {
            self.transfer_count += 1;
            self.total_tax_accrued += 5;
        }
        Ok(())
    }
}

/// #3 Group-multicast sect chat mod driven by `PublicAction::Custom`.
#[derive(Debug)]
pub struct SectChatMod {
    pub members: BTreeSet<ActorId>,
    pub messages_routed: u64,
}

impl SectChatMod {
    pub fn new(members: impl IntoIterator<Item = ActorId>) -> Self {
        Self {
            members: members.into_iter().collect(),
            messages_routed: 0,
        }
    }
}

impl ModModule for SectChatMod {
    fn manifest(&self) -> PackManifest {
        simple_manifest("sect_chat", &[], &["sect_channel"])
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, world: &mut World) -> Result<(), CoreError> {
        if event.kind == "custom"
            && event.meta.get("mod_id").map(String::as_str) == Some("sect_chat")
            && event.meta.get("op").map(String::as_str) == Some("say")
            && self.members.contains(&event.actor_id)
            && let Some(text) = event.meta.get("payload")
        {
            self.messages_routed += 1;
            world.record_scoped_fact(
                event.actor_id,
                VisibilityTarget::Group(self.members.clone()),
                RevealTick(world.now().0),
                "sect_message",
                text.clone(),
            );
        }
        Ok(())
    }
}

/// #4 Unique-item durability mod: wears item on each transfer and soft-removes at 0.
#[derive(Debug, Default)]
pub struct DurabilityMod {
    pub broken_entities: Vec<EntityId>,
}

impl ModModule for DurabilityMod {
    fn manifest(&self) -> PackManifest {
        simple_manifest("durability_mod", &["tax_mod"], &["item_wear"])
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, world: &mut World) -> Result<(), CoreError> {
        if event.kind != "transfer_entity" {
            return Ok(());
        }
        if let Some(raw_id) = event
            .meta
            .get("entity_id")
            .and_then(|s| s.parse::<u64>().ok())
        {
            let eid = EntityId(raw_id);
            let cur: u64 = world
                .entities()
                .get(&eid)
                .and_then(|e| e.attributes.get("durability"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            if cur > 0 {
                let next = cur - 1;
                world.set_entity_attr(eid, "durability", next.to_string())?;
                if next == 0 {
                    world.soft_remove_entity(eid)?;
                    self.broken_entities.push(eid);
                }
            }
        }
        Ok(())
    }
}

/// #5 Safe declarative scripted mod (no host code execution, no recompile needed).
#[derive(Debug)]
pub struct ScriptedRuleMod {
    pub target: EntityId,
    pub key: String,
    pub value: String,
}

impl ScriptedRuleMod {
    /// Parse a tiny declarative rule `"key=value"` (rejects malformed expressions).
    pub fn from_rule(target: EntityId, rule: &str) -> Result<Self, String> {
        let (k, v) = rule
            .split_once('=')
            .ok_or_else(|| "rule must be formatted as key=value".to_string())?;
        if k.trim().is_empty() {
            return Err("rule key cannot be empty".into());
        }
        Ok(Self {
            target,
            key: k.trim().to_string(),
            value: v.trim().to_string(),
        })
    }
}

impl ModModule for ScriptedRuleMod {
    fn manifest(&self) -> PackManifest {
        simple_manifest("scripted_rule", &[], &["dynamic_attr"])
    }

    fn on_tick(&mut self, _tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        if world
            .entities()
            .get(&self.target)
            .is_some_and(|e| e.removed_tick.is_none())
        {
            world.set_entity_attr(self.target, self.key.clone(), self.value.clone())?;
        }
        Ok(())
    }
}

/// #7 Fixed-point sub-step ballistics mod (pure `i64`, `SCALE = 1000`, zero floats).
#[derive(Debug)]
pub struct BallisticsMod {
    pub projectile: EntityId,
    pub pos_x_mm: i64,
    pub vel_x_mm: i64,
    pub drag_mm: i64,
    pub sub_steps: u32,
}

impl BallisticsMod {
    pub fn new(
        projectile: EntityId,
        pos_x_mm: i64,
        vel_x_mm: i64,
        drag_mm: i64,
        sub_steps: u32,
    ) -> Self {
        Self {
            projectile,
            pos_x_mm,
            vel_x_mm,
            drag_mm,
            sub_steps: sub_steps.max(1),
        }
    }
}

impl ModModule for BallisticsMod {
    fn manifest(&self) -> PackManifest {
        simple_manifest("ballistics", &[], &["fixed_point_physics"])
    }

    fn on_tick(&mut self, _tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        for _ in 0..self.sub_steps {
            self.pos_x_mm = self.pos_x_mm.saturating_add(self.vel_x_mm);
            if self.vel_x_mm > self.drag_mm {
                self.vel_x_mm -= self.drag_mm;
            } else if self.vel_x_mm < -self.drag_mm {
                self.vel_x_mm += self.drag_mm;
            } else {
                self.vel_x_mm = 0;
            }
        }
        if world.entities().contains_key(&self.projectile) {
            world.set_entity_attr(self.projectile, "pos_x_mm", self.pos_x_mm.to_string())?;
            world.set_entity_attr(self.projectile, "vel_x_mm", self.vel_x_mm.to_string())?;
        }
        Ok(())
    }
}
