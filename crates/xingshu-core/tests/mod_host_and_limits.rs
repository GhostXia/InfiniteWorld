use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, CoreError, EntityId,
    ModHost, ModModule, PackManifest, RequestId, RevealTick, World, WorldConfig, WorldId,
    WorldTick, observe, subscribe, subscribe_with_limit,
};

struct DummyMod {
    id: &'static str,
    dep: Option<&'static str>,
    target_entity: EntityId,
}

impl ModModule for DummyMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: self.id.into(),
            version: "0.1.0".into(),
            depends_on: self.dep.into_iter().map(String::from).collect(),
            exports: vec![],
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        world.set_entity_attr(self.target_entity, self.id, tick.0.to_string())
    }
}

#[test]
fn mod_host_entity_attrs_soft_remove_and_unbounded_subscribe() {
    let mut w = World::new_empty(WorldConfig::empty_default("mod-world", 1));
    w.grant_control(ActorId(1), ControlToken(1));
    let _ = w.submit_immediate(Command {
        world_id: WorldId("mod-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("spawn-1".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::SpawnEntity {
            entity_id: EntityId(1),
            tag: "plot".into(),
        },
    });

    let mut host = ModHost::new();
    // Register child before parent; finalize must sort deterministically.
    host.register(Box::new(DummyMod {
        id: "farm_ext",
        dep: Some("base_mod"),
        target_entity: EntityId(1),
    }))
    .unwrap();
    host.register(Box::new(DummyMod {
        id: "base_mod",
        dep: None,
        target_entity: EntityId(1),
    }))
    .unwrap();
    assert_eq!(host.finalize().unwrap(), &["base_mod", "farm_ext"]);

    let d_before = w.state_digest();
    host.tick_all(WorldTick(5), &mut w).unwrap();
    let d_after_attr = w.state_digest();
    assert_ne!(d_before, d_after_attr);
    assert_eq!(
        w.entities()[&EntityId(1)].attributes["farm_ext"],
        "5".to_string()
    );

    w.soft_remove_entity(EntityId(1)).unwrap();
    assert_eq!(w.entities()[&EntityId(1)].removed_tick, Some(WorldTick(0)));
    assert_ne!(d_after_attr, w.state_digest());

    // Emit 80 events (> default MAX_SUBSCRIBE_BATCH=64).
    let auth = AuthContext {
        world_id: WorldId("mod-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };
    let snap = observe(&w, &auth, &[]).unwrap();
    for i in 0..80 {
        w.record_delayed_fact(ActorId(1), RevealTick(0), "ev", format!("n={i}"));
    }

    // Default `subscribe` rejects > 64.
    assert!(subscribe(&w, &auth, &snap.cursor, 80).is_err());
    // Configurable `subscribe_with_limit(..., None)` returns all 80 cleanly.
    let batch = subscribe_with_limit(&w, &auth, &snap.cursor, None).unwrap();
    assert_eq!(batch.events.len(), 80);
    assert!(!batch.has_more);
}
