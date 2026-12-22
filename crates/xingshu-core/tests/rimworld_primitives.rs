use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, EntityId, RequestId, RevealTick,
    TaskBoard, TaskStatus, VisibilityTarget, World, WorldConfig, WorldId, WorldTick,
};

#[test]
fn rimworld_primitives_tags_causality_and_interruptible_tasks() {
    let mut w = World::new_empty(WorldConfig::empty_default("rim-world", 1));
    let (a1, a2) = (ActorId(1), ActorId(2));
    w.grant_control(a1, ControlToken(1));
    w.grant_control(a2, ControlToken(1));

    let berry = EntityId(10);
    let _ = w.submit_immediate(Command {
        world_id: WorldId("rim-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: a1,
        control_token: ControlToken(1),
        request_id: RequestId("spawn".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::SpawnEntity {
            entity_id: berry,
            tag: "berry_pile".into(),
        },
    });

    // Multi-tags queryable by any Mod.
    w.add_entity_tag(berry, "food").unwrap();
    w.add_entity_tag(berry, "mod_rot:perishable").unwrap();
    assert_eq!(w.entities_with_tag("food"), vec![berry]);
    assert_eq!(w.entities_with_tag("mod_rot:perishable"), vec![berry]);

    // Causal event chain: drought -> crop wilt.
    let e_drought = w.record_scoped_fact_caused(
        a1,
        VisibilityTarget::Public,
        RevealTick(1),
        "drought",
        "water depleted",
        None,
    );
    let e_wilt = w.record_scoped_fact_caused(
        a1,
        VisibilityTarget::Public,
        RevealTick(2),
        "wilt",
        "crops died",
        Some(e_drought),
    );
    let wilt_ev = w.events().iter().find(|e| e.event_seq == e_wilt).unwrap();
    assert_eq!(wilt_ev.caused_by, Some(e_drought));

    // Interruptible task with exclusive entity reservation lock.
    let mut board = TaskBoard::new();
    let t1 = board.create(a1, Some(berry), "haul").unwrap();
    assert_eq!(board.reserved_by(berry), Some(a1));
    // Actor 2 cannot steal the reserved berry pile.
    assert!(board.create(a2, Some(berry), "eat").is_err());

    board.start(t1, a1).unwrap();
    assert_eq!(board.get(t1).unwrap().status, TaskStatus::Running);
    // Preempted (e.g. combat): suspend keeps reservation safe, then resume & complete.
    board.suspend(t1, a1).unwrap();
    assert_eq!(board.get(t1).unwrap().status, TaskStatus::Suspended);
    assert_eq!(board.reserved_by(berry), Some(a1));
    board.start(t1, a1).unwrap();
    board.complete(t1, a1).unwrap();
    assert_eq!(board.reserved_by(berry), None);

    // Now actor 2 can reserve the berry pile.
    let t2 = board.create(a2, Some(berry), "eat").unwrap();
    assert_eq!(board.reserved_by(berry), Some(a2));
    board.cancel(t2, a2).unwrap();
    assert_eq!(board.reserved_by(berry), None);

    // Soft-removed entities disappear from active tag queries and cannot be tagged.
    w.soft_remove_entity(berry).unwrap();
    assert!(w.entities_with_tag("food").is_empty());
    assert!(w.add_entity_tag(berry, "late_tag").is_err());
}
