use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, ErrorCode, ReceiptStatus, RequestId,
    ResourceId, World, WorldConfig, WorldId, WorldTick,
};

#[test]
fn p0_1_cancel_task_rejects_other_actors_and_unknown_tasks() {
    let mut w = World::new_empty(WorldConfig::empty_default("p0-sec", 1));
    let alice = ActorId(1);
    let mallory = ActorId(2);
    w.grant_control(alice, ControlToken(1));
    w.grant_control(mallory, ControlToken(1));

    // Alice queues a future task at tick 10.
    let tid = w
        .enqueue(Command {
            world_id: WorldId("p0-sec".into()),
            branch_id: BranchId("main".into()),
            actor_id: alice,
            control_token: ControlToken(1),
            request_id: RequestId("alice-future".into()),
            due_tick: WorldTick(10),
            priority: 0,
            payload: ActionPayload::SpawnEntity {
                entity_id: xingshu_core::EntityId(1),
                tag: "camp".into(),
            },
        })
        .unwrap();

    // Mallory tries to cancel Alice's task -> rejected with Unauthorized.
    let attack = w.submit_immediate(Command {
        world_id: WorldId("p0-sec".into()),
        branch_id: BranchId("main".into()),
        actor_id: mallory,
        control_token: ControlToken(1),
        request_id: RequestId("mallory-cancel".into()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::CancelTask { task_id: tid },
    });
    assert_eq!(
        attack.status,
        ReceiptStatus::Rejected(ErrorCode::Unauthorized)
    );

    // Cancelling a non-existent task ID -> rejected with UnknownEntity.
    let missing = w.submit_immediate(Command {
        world_id: WorldId("p0-sec".into()),
        branch_id: BranchId("main".into()),
        actor_id: alice,
        control_token: ControlToken(1),
        request_id: RequestId("alice-missing".into()),
        due_tick: WorldTick(2),
        priority: 0,
        payload: ActionPayload::CancelTask { task_id: 9999 },
    });
    assert_eq!(
        missing.status,
        ReceiptStatus::Rejected(ErrorCode::UnknownEntity)
    );

    // Alice's task still executes at tick 10 despite Mallory's attack.
    w.step_to(WorldTick(10)).unwrap();
    assert!(w.entities().contains_key(&xingshu_core::EntityId(1)));
}

#[test]
fn p0_2_claim_last_unit_rejects_non_public_pool_and_allows_registered_pool() {
    let res = ResourceId("gold".into());
    let mut w = World::new_empty(WorldConfig::empty_default("p0-pool", 2));
    let victim = ActorId(1);
    let attacker = ActorId(2);
    let pool = ActorId(100);
    w.grant_control(victim, ControlToken(1));
    w.grant_control(attacker, ControlToken(1));
    w.grant_control(pool, ControlToken(1));

    // Mint funds to victim (NOT a public pool) and to pool.
    for (req, to) in [("m-v", victim), ("m-p", pool)] {
        let r = w.submit_immediate(Command {
            world_id: WorldId("p0-pool".into()),
            branch_id: BranchId("main".into()),
            actor_id: to,
            control_token: ControlToken(1),
            request_id: RequestId(req.into()),
            due_tick: WorldTick(0),
            priority: 0,
            payload: ActionPayload::Mint {
                to,
                resource: res.clone(),
                amount: 100,
            },
        });
        assert_eq!(r.status, ReceiptStatus::Applied);
    }

    // Attacker tries to drain victim via ClaimLastUnit -> Unauthorized!
    let theft = w.submit_immediate(Command {
        world_id: WorldId("p0-pool".into()),
        branch_id: BranchId("main".into()),
        actor_id: attacker,
        control_token: ControlToken(1),
        request_id: RequestId("steal".into()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::ClaimLastUnit {
            pool_holder: victim,
            resource: res.clone(),
            amount: 50,
        },
    });
    assert_eq!(
        theft.status,
        ReceiptStatus::Rejected(ErrorCode::Unauthorized)
    );
    assert_eq!(w.ledger().balance(victim, &res).owned, 100);
    assert_eq!(w.ledger().balance(attacker, &res).owned, 0);

    // Explicitly register `pool` as a public pool -> claim succeeds.
    w.register_public_pool(pool);
    let ok = w.submit_immediate(Command {
        world_id: WorldId("p0-pool".into()),
        branch_id: BranchId("main".into()),
        actor_id: attacker,
        control_token: ControlToken(1),
        request_id: RequestId("claim-pool".into()),
        due_tick: WorldTick(2),
        priority: 0,
        payload: ActionPayload::ClaimLastUnit {
            pool_holder: pool,
            resource: res.clone(),
            amount: 10,
        },
    });
    assert_eq!(ok.status, ReceiptStatus::Applied);
    assert_eq!(w.ledger().balance(attacker, &res).owned, 10);
    assert_eq!(w.ledger().balance(pool, &res).owned, 90);
}
