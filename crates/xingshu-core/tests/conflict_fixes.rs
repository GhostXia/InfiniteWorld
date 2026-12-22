use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, Coord3, CoreError, EntityId,
    ErrorCode, FogMemory, ModHost, ModModule, Modifier, ModifierOp, ModifierSet, PackManifest,
    ReceiptStatus, RequestId, SpatialGrid, TimeBridge, World, WorldConfig, WorldId, WorldTick,
};

struct DenyCustomMod;

impl ModModule for DenyCustomMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "deny-custom".to_string(),
            version: "0.1.0".to_string(),
            depends_on: vec![],
            incompatible_with: vec![],
            exports: vec![],
            references: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn before_action(&self, cmd: &Command, _world: &World) -> Result<(), CoreError> {
        if matches!(cmd.payload, ActionPayload::Custom { .. }) {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "custom blocked by mod",
            ));
        }
        Ok(())
    }
}

#[test]
fn mod_host_checked_submission_enforces_before_action_veto() {
    let mut world = World::new_empty(WorldConfig::empty_default("w-cf", 1));
    let actor = ActorId(1);
    let tok = ControlToken(1);
    world.grant_control(actor, tok);

    let mut host = ModHost::new();
    host.register(Box::new(DenyCustomMod)).unwrap();
    host.finalize().unwrap();

    let blocked = Command {
        world_id: WorldId("w-cf".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: actor,
        request_id: RequestId("r1".to_string()),
        control_token: tok,
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Custom {
            mod_id: "x".to_string(),
            op: "y".to_string(),
            payload: "".to_string(),
        },
    };
    let r = host.submit_immediate_checked(&mut world, blocked);
    assert_eq!(r.status, ReceiptStatus::Denied(ErrorCode::Unauthorized));
    assert!(world.events().is_empty());

    let allowed = Command {
        world_id: WorldId("w-cf".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: actor,
        request_id: RequestId("r2".to_string()),
        control_token: tok,
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::SpawnEntity {
            entity_id: EntityId(1),
            tag: "ok".to_string(),
        },
    };
    let r2 = host.submit_immediate_checked(&mut world, allowed);
    assert_eq!(r2.status, ReceiptStatus::Applied);
}

#[test]
fn composite_digest_captures_external_primitives_without_breaking_state_digest() {
    let world = World::new_empty(WorldConfig::empty_default("w-cf", 2));
    let base_digest = world.state_digest();

    let mut grid = SpatialGrid::new(10).unwrap();
    let mut fog = FogMemory::new();
    let mut mods = ModifierSet::new();

    let d1 = world.composite_state_digest(|h| {
        grid.hash_into(h);
        fog.hash_into(h);
        mods.hash_into(h);
    });

    grid.upsert(EntityId(1), Coord3 { x: 5, y: 0, z: 0 });
    fog.mark_visible(
        ActorId(1),
        EntityId(1),
        Coord3 { x: 5, y: 0, z: 0 },
        "seen",
        WorldTick(0),
    );
    mods.insert(Modifier::new("t", "k", ModifierOp::AddFlat(1), 0, None));

    let d2 = world.composite_state_digest(|h| {
        grid.hash_into(h);
        fog.hash_into(h);
        mods.hash_into(h);
    });

    assert_eq!(world.state_digest(), base_digest);
    assert_ne!(d1, d2);
}

#[test]
fn task_board_zero_capacity_and_time_bridge_segmented_catchup() {
    let mut world = World::new_empty(WorldConfig::empty_default("w-cf", 3));
    let actor = ActorId(1);
    let tok = ControlToken(1);
    world.grant_control(actor, tok);

    let err = world
        .tasks_mut()
        .create_with_capacity(actor, Some(EntityId(10)), "mine", 0);
    assert_eq!(err.unwrap_err().code, ErrorCode::InsufficientAvailable);

    assert!(TimeBridge::try_new(0, 5, 0).is_err());
    assert!(TimeBridge::try_new(1000, 0, 0).is_err());

    let mut tb = TimeBridge::try_new(1000, 5, 0).unwrap();
    // 12 seconds elapsed: segmented into 5 + 5 + 2 instead of silently losing 7 ticks.
    assert_eq!(tb.poll(12_000), (5, false));
    assert_eq!(tb.poll(12_000), (5, false));
    assert_eq!(tb.poll(12_000), (2, false));
    assert_eq!(tb.poll(12_000), (0, false));

    // Explicit discard drops backlog cleanly when a host opts in.
    assert_eq!(tb.poll(50_000), (5, false));
    tb.discard_pending_catchup(50_000);
    assert_eq!(tb.poll(50_000), (0, false));
}

#[test]
fn remove_entity_with_cleanup_detaches_children_and_clears_reservations() {
    let mut world = World::new_empty(WorldConfig::empty_default("w-cf", 4));
    let actor = ActorId(1);
    let tok = ControlToken(1);
    world.grant_control(actor, tok);

    for id in [1, 2] {
        let r = world.submit_immediate(Command {
            world_id: WorldId("w-cf".to_string()),
            branch_id: BranchId("main".to_string()),
            actor_id: actor,
            request_id: RequestId(format!("s{id}")),
            control_token: tok,
            due_tick: WorldTick(0),
            priority: 0,
            payload: ActionPayload::SpawnEntity {
                entity_id: EntityId(id),
                tag: "node".to_string(),
            },
        });
        assert_eq!(r.status, ReceiptStatus::Applied);
    }

    world
        .set_entity_parent(EntityId(2), Some(EntityId(1)))
        .unwrap();
    world
        .tasks_mut()
        .create(actor, Some(EntityId(1)), "guard")
        .unwrap();

    let cleaned = world.remove_entity_with_cleanup(EntityId(1)).unwrap();
    assert_eq!(cleaned, 2); // 1 detached child + 1 released holder
    assert!(world.entity_ancestors(EntityId(2)).is_empty());
    assert!(world.tasks().holders(EntityId(1)).is_empty());
}
