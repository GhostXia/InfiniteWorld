use xingshu_core::{
    ActionPayload, ActorId, BranchId, CanonicalHasher, Command, ControlToken, ErrorCode,
    ReceiptStatus, RequestId, ResourceId, World, WorldConfig, WorldId, WorldTick,
};

fn cmd(
    world_id: &str,
    actor: u64,
    token: u64,
    req: &str,
    due_tick: u64,
    priority: u32,
    payload: ActionPayload,
) -> Command {
    Command {
        world_id: WorldId(world_id.to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(actor),
        control_token: ControlToken(token),
        request_id: RequestId(req.to_string()),
        due_tick: WorldTick(due_tick),
        priority,
        payload,
    }
}

#[test]
fn sha256_known_vector_abc() {
    let mut h = CanonicalHasher::new();
    h.update_bytes(b"abc");
    assert_eq!(
        h.finalize_hex(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn e07_e18_empty_world_advances_without_content() {
    let mut world = World::new_empty(WorldConfig::empty_default("empty-001", 1));
    world.step_to(WorldTick(50)).unwrap();
    assert_eq!(world.now(), WorldTick(50));
    assert!(world.events().is_empty());
    assert!(world.entities().is_empty());
    world.ledger().verify_conservation().unwrap();
}

#[test]
fn e08_e09_swap_enqueue_order_and_d1_replay_match() {
    let run = |reverse: bool| {
        let res = ResourceId("last_slot".to_string());
        let mut w = World::new_empty(WorldConfig::empty_default("w-tie", 2026));
        w.grant_control(ActorId(0), ControlToken(1));
        w.register_public_pool(ActorId(0));
        w.grant_control(ActorId(1), ControlToken(1));
        w.grant_control(ActorId(2), ControlToken(1));

        w.enqueue(cmd(
            "w-tie",
            0,
            1,
            "seed-pool",
            0,
            0,
            ActionPayload::Mint {
                to: ActorId(0),
                resource: res.clone(),
                amount: 1,
            },
        ))
        .unwrap();

        let c1 = cmd(
            "w-tie",
            1,
            1,
            "claim-1",
            10,
            1,
            ActionPayload::ClaimLastUnit {
                pool_holder: ActorId(0),
                resource: res.clone(),
                amount: 1,
            },
        );
        let c2 = cmd(
            "w-tie",
            2,
            1,
            "claim-2",
            10,
            1,
            ActionPayload::ClaimLastUnit {
                pool_holder: ActorId(0),
                resource: res.clone(),
                amount: 1,
            },
        );

        if reverse {
            w.enqueue(c2).unwrap();
            w.enqueue(c1).unwrap();
        } else {
            w.enqueue(c1).unwrap();
            w.enqueue(c2).unwrap();
        }

        w.step_to(WorldTick(20)).unwrap();
        w.ledger().verify_conservation().unwrap();
        (
            w.state_digest(),
            w.events().to_vec(),
            w.ledger().balance(ActorId(1), &res).owned,
            w.ledger().balance(ActorId(2), &res).owned,
        )
    };

    let (d1, e1, a1, b1) = run(false);
    let (d2, e2, a2, b2) = run(true);
    let (d3, e3, _, _) = run(false);

    assert_eq!(a1, 1);
    assert_eq!(b1, 0);
    assert_eq!(a2, 1);
    assert_eq!(b2, 0);
    assert_eq!(d1, d2);
    assert_eq!(e1, e2);
    assert_eq!(d1, d3);
    assert_eq!(e1, e3);
}

#[test]
fn e10_dedup_conflict_and_control_token() {
    let res = ResourceId("water".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("w-dedup", 9));
    w.grant_control(ActorId(1), ControlToken(1));

    let mint = cmd(
        "w-dedup",
        1,
        1,
        "req-1",
        0,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 5,
        },
    );
    let r1 = w.submit_immediate(mint.clone());
    assert_eq!(r1.status, ReceiptStatus::Applied);

    // Retry same request ID and payload -> exact same receipt, no double mint.
    let r2 = w.submit_immediate(mint);
    assert_eq!(r2, r1);
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 5);

    // Same request ID with different payload -> Conflict.
    let r3 = w.submit_immediate(cmd(
        "w-dedup",
        1,
        1,
        "req-1",
        0,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 99,
        },
    ));
    assert_eq!(r3.status, ReceiptStatus::Conflict);
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 5);

    // Rotate control token -> old token denied.
    w.grant_control(ActorId(1), ControlToken(2));
    let r4 = w.submit_immediate(cmd(
        "w-dedup",
        1,
        1,
        "req-2",
        1,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 1,
        },
    ));
    assert_eq!(
        r4.status,
        ReceiptStatus::Denied(ErrorCode::InvalidControlToken)
    );
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 5);

    // World mismatch denied.
    let r5 = w.submit_immediate(cmd(
        "other-world",
        1,
        2,
        "req-3",
        1,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 1,
        },
    ));
    assert_eq!(r5.status, ReceiptStatus::Denied(ErrorCode::WorldMismatch));
}

#[test]
fn e16_e26_conservation_reserve_and_rejection() {
    let res = ResourceId("stone".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("w-ledger", 3));
    w.grant_control(ActorId(1), ControlToken(1));
    w.grant_control(ActorId(2), ControlToken(1));

    assert_eq!(
        w.submit_immediate(cmd(
            "w-ledger",
            1,
            1,
            "m",
            0,
            0,
            ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 100
            }
        ))
        .status,
        ReceiptStatus::Applied
    );
    assert_eq!(
        w.submit_immediate(cmd(
            "w-ledger",
            1,
            1,
            "r",
            1,
            0,
            ActionPayload::Reserve {
                resource: res.clone(),
                amount: 80
            }
        ))
        .status,
        ReceiptStatus::Applied
    );

    // Cannot transfer reserved share.
    assert_eq!(
        w.submit_immediate(cmd(
            "w-ledger",
            1,
            1,
            "t-fail",
            2,
            0,
            ActionPayload::Transfer {
                to: ActorId(2),
                resource: res.clone(),
                amount: 21
            }
        ))
        .status,
        ReceiptStatus::Rejected(ErrorCode::InsufficientAvailable)
    );
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 100);
    assert_eq!(w.ledger().balance(ActorId(2), &res).owned, 0);

    // Release 30, then transfer 50 succeeds.
    assert_eq!(
        w.submit_immediate(cmd(
            "w-ledger",
            1,
            1,
            "rel",
            3,
            0,
            ActionPayload::Release {
                resource: res.clone(),
                amount: 30
            }
        ))
        .status,
        ReceiptStatus::Applied
    );
    assert_eq!(
        w.submit_immediate(cmd(
            "w-ledger",
            1,
            1,
            "t-ok",
            4,
            0,
            ActionPayload::Transfer {
                to: ActorId(2),
                resource: res.clone(),
                amount: 50
            }
        ))
        .status,
        ReceiptStatus::Applied
    );
    w.ledger().verify_conservation().unwrap();
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 50);
    assert_eq!(w.ledger().balance(ActorId(1), &res).reserved, 50);
    assert_eq!(w.ledger().balance(ActorId(2), &res).owned, 50);
}

#[test]
fn e23_digest_detects_queue_reserve_and_rng_changes() {
    let res = ResourceId("gold".to_string());
    let base = World::new_empty(WorldConfig::empty_default("w-dig", 100));
    let base_digest = base.state_digest();

    // Changing RNG seed changes digest.
    let diff_rng = World::new_empty(WorldConfig::empty_default("w-dig", 101));
    assert_ne!(base_digest, diff_rng.state_digest());

    // Enqueuing a command changes digest.
    let mut with_queue = World::new_empty(WorldConfig::empty_default("w-dig", 100));
    with_queue.grant_control(ActorId(1), ControlToken(1));
    let after_grant = with_queue.state_digest();
    assert_ne!(base_digest, after_grant);

    with_queue
        .enqueue(cmd(
            "w-dig",
            1,
            1,
            "q1",
            10,
            0,
            ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 10,
            },
        ))
        .unwrap();
    assert_ne!(after_grant, with_queue.state_digest());
}

#[test]
fn e24_preview_rng_does_not_affect_authoritative_state() {
    let w1 = World::new_empty(WorldConfig::empty_default("w-rng", 777));
    let w2 = World::new_empty(WorldConfig::empty_default("w-rng", 777));
    let p1 = w2.preview_random(1, 42);
    let p2 = w2.preview_random(1, 42);
    assert_eq!(p1, p2);
    assert_eq!(w1.rng_state(), w2.rng_state());
    assert_eq!(w1.state_digest(), w2.state_digest());
}

#[test]
fn e25_cancelled_deferred_task_does_not_fire() {
    let res = ResourceId("crop".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("w-cancel", 55));
    w.grant_control(ActorId(1), ControlToken(1));

    let tid = w
        .enqueue(cmd(
            "w-cancel",
            1,
            1,
            "delayed",
            100,
            1,
            ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 25,
            },
        ))
        .unwrap();

    w.enqueue(cmd(
        "w-cancel",
        1,
        1,
        "cancel",
        50,
        0,
        ActionPayload::CancelTask { task_id: tid },
    ))
    .unwrap();

    w.step_to(WorldTick(150)).unwrap();
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 0);
    assert!(w.events().iter().any(|e| e.kind == "task_cancelled"));
}
