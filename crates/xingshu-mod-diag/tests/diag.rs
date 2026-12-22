use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, EntityId, ModHost, RequestId, World,
    WorldConfig, WorldId, WorldTick,
};
use xingshu_mod_diag::{DiagnosticMod, inspect_world};

#[test]
fn diagnostic_mod_reports_invariants_tombstones_bare_keys_and_event_growth() {
    let mut w = World::new_empty(WorldConfig::empty_default("diag-world", 1));
    w.grant_control(ActorId(1), ControlToken(1));

    for id in [1u64, 2] {
        let _ = w.submit_immediate(Command {
            world_id: WorldId("diag-world".into()),
            branch_id: BranchId("main".into()),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId(format!("spawn-{id}")),
            due_tick: WorldTick(0),
            priority: 0,
            payload: ActionPayload::SpawnEntity {
                entity_id: EntityId(id),
                tag: "item".into(),
            },
        });
    }

    // One bare key (collision risk), one properly namespaced key.
    w.set_entity_attr(EntityId(1), "price", "10").unwrap();
    w.set_entity_attr_namespaced(EntityId(1), "market", "price", "10")
        .unwrap();

    // Soft-remove both entities -> tombstone ratio 100% > 50%.
    w.soft_remove_entity(EntityId(1)).unwrap();
    w.soft_remove_entity(EntityId(2)).unwrap();

    let report = inspect_world(&w, Some(1));
    assert!(report.invariants_ok);
    assert_eq!(report.total_entities, 2);
    assert_eq!(report.active_entities, 0);
    assert_eq!(report.removed_entities, 2);
    assert_eq!(
        report.bare_attribute_keys,
        vec![(EntityId(1), "price".into())]
    );
    assert!(report.warnings.iter().any(|w| w.contains("unnamespaced")));
    assert!(report.warnings.iter().any(|w| w.contains("tombstone")));
    assert!(report.warnings.iter().any(|w| w.contains("event count")));

    // Verify attachable as a regular Mod inside `ModHost`.
    let mut host = ModHost::new();
    host.register(Box::new(DiagnosticMod::new(None))).unwrap();
    host.finalize().unwrap();
    host.tick_all(WorldTick(1), &mut w).unwrap();
}
