use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, EntityId, ModHost, ReceiptStatus,
    RequestId, ResourceId, World, WorldConfig, WorldId, WorldTick, verify_world_invariants,
};
use xingshu_pack_econ::EconMod;
use xingshu_pack_farm::{FarmMod, FarmPlot, GrowthRate};

fn run_farm_and_econ_unified_flow() -> (String, u64, u64, u64) {
    let grain = ResourceId("grain".into());
    let farm_auth = ActorId(900);
    let treasury = ActorId(901);
    let farmer = ActorId(1);
    let worker = ActorId(2);

    let mut world = World::new_empty(WorldConfig::empty_default("unified-w1", 2026));
    world.grant_control(farm_auth, ControlToken(1));
    world.grant_control(treasury, ControlToken(2));
    world.grant_control(farmer, ControlToken(3));
    world.grant_control(worker, ControlToken(4));

    // Mount both independent official packs into the SAME ModHost.
    let mut farm = FarmMod::new(farm_auth, ControlToken(1));
    farm.add_plot(
        EntityId(10),
        FarmPlot {
            owner: farmer,
            resource: grain.clone(),
            yield_amount: 100,
            // Watered at tick 0 -> rate 3/tick -> 960 / 3 = ripe at tick 320.
            changes: vec![(0, GrowthRate::Watered)],
            harvested: false,
        },
    );
    let econ = EconMod::new(treasury, ControlToken(2), grain.clone(), 50, 2, 1000).unwrap();

    let mut host = ModHost::new();
    host.register(Box::new(farm)).unwrap();
    host.register(Box::new(econ)).unwrap();
    host.finalize().unwrap();

    // Before tick 320: plot is not yet ripe, farmer has 0 grain.
    world.step_to(WorldTick(319)).unwrap();
    host.tick_all(WorldTick(319), &mut world).unwrap();
    assert_eq!(world.ledger().balance(farmer, &grain).owned, 0);

    // At tick 320: FarmMod harvests 100 grain directly into World::ledger().
    world.step_to(WorldTick(320)).unwrap();
    host.tick_all(WorldTick(320), &mut world).unwrap();
    assert_eq!(world.ledger().balance(farmer, &grain).owned, 100);

    // Farmer pays 60 grain dues to guild treasury through authoritative World::ledger().
    let dues = host.submit_immediate_checked(
        &mut world,
        Command {
            world_id: WorldId("unified-w1".into()),
            branch_id: BranchId("main".into()),
            actor_id: farmer,
            control_token: ControlToken(3),
            request_id: RequestId("dues-1".into()),
            due_tick: WorldTick(321),
            priority: 0,
            payload: ActionPayload::Transfer {
                to: treasury,
                resource: grain.clone(),
                amount: 60,
            },
        },
    );
    assert_eq!(dues.status, ReceiptStatus::Applied);
    assert_eq!(world.ledger().balance(treasury, &grain).owned, 60);

    // Duplicate-signer payout attempt is rejected by EconMod without moving funds.
    let bad_idx = world.events().len();
    let bad_payout = host.submit_immediate_checked(
        &mut world,
        Command {
            world_id: WorldId("unified-w1".into()),
            branch_id: BranchId("main".into()),
            actor_id: farmer,
            control_token: ControlToken(3),
            request_id: RequestId("pay-bad".into()),
            due_tick: WorldTick(322),
            priority: 0,
            payload: ActionPayload::Custom {
                mod_id: "xingshu-pack-econ".into(),
                op: "payout".into(),
                payload: "to=2,amt=40,signers=1|1".into(),
            },
        },
    );
    assert_eq!(bad_payout.status, ReceiptStatus::Applied);
    let bad_ev = world.events()[bad_idx].clone();
    assert!(host.dispatch_event(&bad_ev, &mut world).is_err());
    assert_eq!(world.ledger().balance(worker, &grain).owned, 0);

    // Valid 2-of-2 multisig payout moves 40 grain from treasury to worker in World::ledger().
    let ok_idx = world.events().len();
    let ok_payout = host.submit_immediate_checked(
        &mut world,
        Command {
            world_id: WorldId("unified-w1".into()),
            branch_id: BranchId("main".into()),
            actor_id: farmer,
            control_token: ControlToken(3),
            request_id: RequestId("pay-ok".into()),
            due_tick: WorldTick(323),
            priority: 0,
            payload: ActionPayload::Custom {
                mod_id: "xingshu-pack-econ".into(),
                op: "payout".into(),
                payload: "to=2,amt=40,signers=1|2".into(),
            },
        },
    );
    assert_eq!(ok_payout.status, ReceiptStatus::Applied);
    let ok_ev = world.events()[ok_idx].clone();
    host.dispatch_event(&ok_ev, &mut world).unwrap();

    // Global conservation and invariants hold across both packs!
    world.ledger().verify_conservation().unwrap();
    verify_world_invariants(&world).unwrap();

    // Causal chain links payout execution event back to the Custom command event.
    let exec_ev = world
        .events()
        .iter()
        .find(|e| e.kind == "econ:payout_executed")
        .expect("payout_executed fact recorded");
    assert_eq!(exec_ev.caused_by, Some(ok_ev.event_seq));

    (
        world.state_digest(),
        world.ledger().balance(farmer, &grain).owned,
        world.ledger().balance(treasury, &grain).owned,
        world.ledger().balance(worker, &grain).owned,
    )
}

#[test]
fn farm_and_econ_share_unified_world_ledger_and_replay_deterministically() {
    let r1 = run_farm_and_econ_unified_flow();
    let r2 = run_farm_and_econ_unified_flow();
    assert_eq!(r1, r2);
    assert_eq!((r1.1, r1.2, r1.3), (40, 20, 40));
}
