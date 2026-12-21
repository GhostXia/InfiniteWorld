//! M9 standalone world verification (E18, R12, R83).
//!
//! Proves a completely independent non-industrial, non-farm, non-econ world
//! can boot and complete a full `describe -> observe -> act -> subscribe ->
//! verify_world_invariants` loop using only `xingshu-core`.

use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, EntityId,
    PROTOCOL_VERSION, PublicAction, ReceiptStatus, RequestId, ResourceId, World, WorldConfig,
    WorldId, WorldTick, act, describe, observe, subscribe, verify_world_invariants,
};

#[test]
fn m9_standalone_world_runs_without_any_game_pack() {
    let custom_res = ResourceId("starlight".to_string());
    let mut cfg = WorldConfig::empty_default("standalone-archipelago", 9001);
    cfg.content_version = "blind-brief-v1".to_string();
    let mut world = World::new_empty(cfg);

    world.grant_control(ActorId(1), ControlToken(1));
    world.grant_control(ActorId(2), ControlToken(1));

    // Host genesis seeds initial resource outside public protocol.
    let _ = world.submit_immediate(Command {
        world_id: WorldId("standalone-archipelago".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("genesis".to_string()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: custom_res.clone(),
            amount: 42,
        },
    });

    let a1 = AuthContext {
        world_id: WorldId("standalone-archipelago".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };

    let desc = describe(&world, &a1).unwrap();
    assert_eq!(desc.protocol_version, PROTOCOL_VERSION);

    let snap = observe(&world, &a1, std::slice::from_ref(&custom_res)).unwrap();
    assert_eq!(snap.balances[0].1.owned, 42);

    let r_spawn = act(
        &mut world,
        &a1,
        RequestId("spawn-beacon".to_string()),
        WorldTick(1),
        0,
        PublicAction::SpawnEntity {
            entity_id: EntityId(77),
            tag: "lighthouse".to_string(),
        },
    )
    .unwrap();
    assert_eq!(r_spawn.status, ReceiptStatus::Applied);

    let r_xfer = act(
        &mut world,
        &a1,
        RequestId("send-light".to_string()),
        WorldTick(2),
        0,
        PublicAction::Transfer {
            to: ActorId(2),
            resource: custom_res.clone(),
            amount: 12,
        },
    )
    .unwrap();
    assert_eq!(r_xfer.status, ReceiptStatus::Applied);

    let delta = subscribe(&world, &a1, &snap.cursor, 10).unwrap();
    assert_eq!(delta.events.len(), 2);
    assert_eq!(world.ledger().balance(ActorId(1), &custom_res).owned, 30);
    assert_eq!(world.ledger().balance(ActorId(2), &custom_res).owned, 12);

    verify_world_invariants(&world).unwrap();
}
