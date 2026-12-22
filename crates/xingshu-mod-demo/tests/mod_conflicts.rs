//! Adversarial multi-mod conflict tests verifying how `ModHost` and `xingshu-core`
//! handle collisions, cycles, ordering sensitivity, removed-entity races, and cascades.

use xingshu_core::{
    ActionPayload, ActorId, BranchId, CascadeGuard, Command, ControlToken, CoreError, EntityId,
    ModHost, ModModule, PackManifest, RequestId, World, WorldConfig, WorldId, WorldTick,
};

struct AttrWriterMod {
    id: &'static str,
    dep: Option<&'static str>,
    export: Option<&'static str>,
    target: EntityId,
    key: &'static str,
    val: &'static str,
}

impl ModModule for AttrWriterMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: self.id.into(),
            version: "0.1.0".into(),
            depends_on: self.dep.into_iter().map(String::from).collect(),
            exports: self.export.into_iter().map(String::from).collect(),
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        world.set_entity_attr(self.target, self.key, self.val)
    }
}

struct SoftRemoveMod {
    id: &'static str,
    target: EntityId,
}

impl ModModule for SoftRemoveMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: self.id.into(),
            version: "0.1.0".into(),
            depends_on: vec![],
            exports: vec![],
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        world.soft_remove_entity(self.target)
    }
}

fn spawn_test_world() -> (World, EntityId) {
    let mut w = World::new_empty(WorldConfig::empty_default("conflict-world", 1));
    w.grant_control(ActorId(1), ControlToken(1));
    let eid = EntityId(1);
    let _ = w.submit_immediate(Command {
        world_id: WorldId("conflict-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("spawn".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::SpawnEntity {
            entity_id: eid,
            tag: "shared_item".into(),
        },
    });
    (w, eid)
}

#[test]
fn conflict_1_duplicate_mod_id_and_duplicate_export_rejected() {
    let mut h1 = ModHost::new();
    h1.register(Box::new(AttrWriterMod {
        id: "dup",
        dep: None,
        export: None,
        target: EntityId(1),
        key: "k",
        val: "1",
    }))
    .unwrap();
    assert!(
        h1.register(Box::new(AttrWriterMod {
            id: "dup",
            dep: None,
            export: None,
            target: EntityId(1),
            key: "k",
            val: "2",
        }))
        .is_err()
    );

    let mut h2 = ModHost::new();
    h2.register(Box::new(AttrWriterMod {
        id: "mod_a",
        dep: None,
        export: Some("tax_ledger"),
        target: EntityId(1),
        key: "k",
        val: "1",
    }))
    .unwrap();
    h2.register(Box::new(AttrWriterMod {
        id: "mod_b",
        dep: None,
        export: Some("tax_ledger"),
        target: EntityId(1),
        key: "k",
        val: "2",
    }))
    .unwrap();
    assert!(h2.finalize().is_err());
}

#[test]
fn conflict_2_circular_dependency_rejected() {
    let mut host = ModHost::new();
    host.register(Box::new(AttrWriterMod {
        id: "mod_a",
        dep: Some("mod_b"),
        export: None,
        target: EntityId(1),
        key: "k",
        val: "a",
    }))
    .unwrap();
    host.register(Box::new(AttrWriterMod {
        id: "mod_b",
        dep: Some("mod_a"),
        export: None,
        target: EntityId(1),
        key: "k",
        val: "b",
    }))
    .unwrap();
    assert!(host.finalize().is_err());
}

#[test]
fn conflict_3_same_attr_overwrite_is_registration_order_independent() {
    let run = |register_alpha_first: bool| {
        let (mut w, eid) = spawn_test_world();
        let mut host = ModHost::new();
        let alpha = Box::new(AttrWriterMod {
            id: "alpha",
            dep: None,
            export: None,
            target: eid,
            key: "price",
            val: "100",
        });
        let beta = Box::new(AttrWriterMod {
            id: "beta",
            dep: None,
            export: None,
            target: eid,
            key: "price",
            val: "200",
        });
        if register_alpha_first {
            host.register(alpha).unwrap();
            host.register(beta).unwrap();
        } else {
            host.register(beta).unwrap();
            host.register(alpha).unwrap();
        }
        host.finalize().unwrap();
        host.tick_all(WorldTick(1), &mut w).unwrap();
        (
            w.entities()[&eid].attributes["price"].clone(),
            w.state_digest(),
        )
    };

    let (p1, d1) = run(true);
    let (p2, d2) = run(false);
    // Deterministic alphabetical order: `alpha` runs before `beta`, so `beta` ("200") wins both times.
    assert_eq!(p1, "200");
    assert_eq!(p2, "200");
    assert_eq!(d1, d2);
}

#[test]
fn conflict_4_write_after_another_mod_soft_removes_entity_is_blocked() {
    let (mut w, eid) = spawn_test_world();
    let mut host = ModHost::new();
    // `a_destroyer` runs before `z_writer` alphabetically.
    host.register(Box::new(SoftRemoveMod {
        id: "a_destroyer",
        target: eid,
    }))
    .unwrap();
    host.register(Box::new(AttrWriterMod {
        id: "z_writer",
        dep: None,
        export: None,
        target: eid,
        key: "buff",
        val: "shiny",
    }))
    .unwrap();
    host.finalize().unwrap();

    // `z_writer` fails loudly instead of silently reviving/mutating the destroyed entity.
    assert!(host.tick_all(WorldTick(1), &mut w).is_err());
    assert!(w.entities()[&eid].removed_tick.is_some());
    assert!(!w.entities()[&eid].attributes.contains_key("buff"));
}

#[test]
fn conflict_5_ping_pong_event_cascade_trips_circuit_breaker() {
    let mut guard = CascadeGuard::new(4, 5);
    guard.on_tick(1);
    // Simulate Mod A <-> Mod B mutually re-triggering until depth/budget exceeded.
    let mut tripped = false;
    for depth in 0..10 {
        if guard.admit(depth).is_err() {
            tripped = true;
            break;
        }
    }
    assert!(tripped);
    assert!(guard.is_tripped());
}

#[test]
fn conflict_resolution_alias_and_namespace_coexist_without_mod_changes() {
    let (mut w, eid) = spawn_test_world();
    let mut host = ModHost::new();

    // Two mods share identical mod_id ("dup_pkg") AND identical export ("tax_ledger")!
    // Host resolves collision solely via `register_with_alias` — zero source changes.
    host.register(Box::new(AttrWriterMod {
        id: "dup_pkg",
        dep: None,
        export: Some("tax_ledger"),
        target: eid,
        key: "a:price",
        val: "100",
    }))
    .unwrap();
    host.register_with_alias(
        Box::new(AttrWriterMod {
            id: "dup_pkg",
            dep: None,
            export: Some("tax_ledger"),
            target: eid,
            key: "b:price",
            val: "200",
        }),
        "dup_pkg_alt",
    )
    .unwrap();
    assert_eq!(host.finalize().unwrap(), &["dup_pkg", "dup_pkg_alt"]);

    // Host namespaced attribute helper keeps identical short keys ("price") isolated.
    w.set_entity_attr_namespaced(eid, "mod_a", "price", "100")
        .unwrap();
    w.set_entity_attr_namespaced(eid, "mod_b", "price", "200")
        .unwrap();
    assert_eq!(w.entities()[&eid].attributes["mod_a:price"], "100");
    assert_eq!(w.entities()[&eid].attributes["mod_b:price"], "200");
}
