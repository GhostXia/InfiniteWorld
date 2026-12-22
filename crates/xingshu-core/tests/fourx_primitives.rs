use xingshu_core::{
    ActionPayload, ActorId, BranchId, CanonicalHasher, Command, ControlToken, EntityId, Modifier,
    ModifierOp, ModifierSet, ReceiptStatus, RequestId, World, WorldConfig, WorldId, WorldTick,
};

fn spawn(world: &mut World, actor: ActorId, tok: ControlToken, req: &str, id: u64, tag: &str) {
    let r = world.submit_immediate(Command {
        world_id: WorldId("w-4x".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: actor,
        request_id: RequestId(req.to_string()),
        control_token: tok,
        due_tick: world.now(),
        priority: 0,
        payload: ActionPayload::SpawnEntity {
            entity_id: EntityId(id),
            tag: tag.to_string(),
        },
    });
    assert_eq!(r.status, ReceiptStatus::Applied);
}

#[test]
fn modifier_set_stacks_expires_clamps_and_stays_deterministic() {
    let mut a = ModifierSet::new();
    let mut b = ModifierSet::new();

    let mods = vec![
        Modifier::new(
            "tech:iron_tools",
            "yield_flat",
            ModifierOp::AddFlat(20),
            10,
            None,
        ),
        Modifier::new(
            "edict:tax_cut",
            "yield_bps",
            ModifierOp::AddBps(2_500),
            20,
            Some(WorldTick(50)),
        ),
        Modifier::new(
            "mod_weather:rain",
            "yield_bps",
            ModifierOp::AddBps(2_500),
            20,
            None,
        ),
        Modifier::new(
            "mod_civic:festival",
            "yield_mul",
            ModifierOp::MulBps(12_000),
            30,
            Some(WorldTick(30)),
        ),
    ];

    for m in &mods {
        a.insert(m.clone());
    }
    for m in mods.iter().rev() {
        b.insert(m.clone());
    }

    // Insertion order must not affect digest or evaluation.
    let mut ha = CanonicalHasher::new();
    a.hash_into(&mut ha);
    let mut hb = CanonicalHasher::new();
    b.hash_into(&mut hb);
    assert_eq!(ha.finalize_hex(), hb.finalize_hex());

    // At tick 10: (100 + 20) = 120; +50% AddBps = 180; *1.2 MulBps = 216.
    let bd10 = a.evaluate(100, WorldTick(10), None);
    assert_eq!(bd10.after_flat, 120);
    assert_eq!(bd10.total_add_bps, 5_000);
    assert_eq!(bd10.after_add_bps, 180);
    assert_eq!(bd10.final_value, 216);
    assert_eq!(bd10.applied.len(), 4);

    // Clamp works after reduction.
    let bd_clamped = a.evaluate(100, WorldTick(10), Some((0, 200)));
    assert_eq!(bd_clamped.final_value, 200);

    // Upsert same (source, key) replaces instead of duplicating.
    a.insert(Modifier::new(
        "tech:iron_tools",
        "yield_flat",
        ModifierOp::AddFlat(30),
        10,
        None,
    ));
    assert_eq!(a.len(), 4);

    // At tick 30: festival (expire_tick=30) is inactive.
    // (100 + 30) = 130; +50% = 195.
    let bd30 = a.evaluate(100, WorldTick(30), None);
    assert_eq!(bd30.final_value, 195);
    assert_eq!(bd30.applied.len(), 3);

    // Prune expired removes only festival at tick 30, then tax_cut at tick 50.
    assert_eq!(a.prune_expired(WorldTick(30)), 1);
    assert_eq!(a.prune_expired(WorldTick(50)), 1);
    assert_eq!(a.len(), 2);

    // Digest reflects mutation.
    let mut ha2 = CanonicalHasher::new();
    a.hash_into(&mut ha2);
    assert_ne!(ha2.finalize_hex(), {
        let mut h = CanonicalHasher::new();
        b.hash_into(&mut h);
        h.finalize_hex()
    });
}

#[test]
fn entity_parent_hierarchy_validates_cycles_and_updates_digest() {
    let mut world = World::new_empty(WorldConfig::empty_default("w-4x", 42));
    let owner = ActorId(1);
    let tok = ControlToken(9);
    world.grant_control(owner, tok);

    spawn(&mut world, owner, tok, "s1", 1, "empire");
    spawn(&mut world, owner, tok, "s2", 2, "sector");
    spawn(&mut world, owner, tok, "s3", 3, "city");
    spawn(&mut world, owner, tok, "s4", 4, "city");

    let d0 = world.state_digest();

    // Build empire(1) -> sector(2) -> city(3), city(4)
    world
        .set_entity_parent(EntityId(2), Some(EntityId(1)))
        .unwrap();
    world
        .set_entity_parent(EntityId(3), Some(EntityId(2)))
        .unwrap();
    world
        .set_entity_parent(EntityId(4), Some(EntityId(2)))
        .unwrap();

    assert_ne!(world.state_digest(), d0);
    assert_eq!(
        world.entity_ancestors(EntityId(3)),
        vec![EntityId(2), EntityId(1)]
    );
    assert_eq!(
        world.entity_children(EntityId(2)),
        vec![EntityId(3), EntityId(4)]
    );

    // Reject self-parenting and cycles.
    assert!(
        world
            .set_entity_parent(EntityId(1), Some(EntityId(1)))
            .is_err()
    );
    assert!(
        world
            .set_entity_parent(EntityId(1), Some(EntityId(3)))
            .is_err()
    );

    // Soft-removed child is excluded from active children and cannot be reparented.
    world.soft_remove_entity(EntityId(4)).unwrap();
    assert_eq!(world.entity_children(EntityId(2)), vec![EntityId(3)]);
    assert!(
        world
            .set_entity_parent(EntityId(4), Some(EntityId(1)))
            .is_err()
    );
    assert!(
        world
            .set_entity_parent(EntityId(3), Some(EntityId(4)))
            .is_err()
    );

    // Clearing parent detaches cleanly.
    world.set_entity_parent(EntityId(3), None).unwrap();
    assert!(world.entity_ancestors(EntityId(3)).is_empty());
    assert!(world.entity_children(EntityId(2)).is_empty());
}
