use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, ErrorCode, ReceiptStatus, RequestId,
    ResourceId, World, WorldConfig, WorldId, WorldTick,
};

#[derive(Debug, Clone)]
pub struct ScenarioResult {
    pub name: String,
    pub passed: bool,
    pub event_count: usize,
    pub digest: String,
    pub detail: String,
}

fn make_cmd(
    world_id: &str,
    actor: u64,
    req: &str,
    due_tick: u64,
    priority: u32,
    payload: ActionPayload,
) -> Command {
    Command {
        world_id: WorldId(world_id.to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(actor),
        control_token: ControlToken(1),
        request_id: RequestId(req.to_string()),
        due_tick: WorldTick(due_tick),
        priority,
        payload,
    }
}

/// E07, E18: Empty world advances cleanly without World-001 content or GUI.
pub fn run_empty(world_id: &str, ticks: u64, seed: u64) -> ScenarioResult {
    let mut world = World::new_empty(WorldConfig::empty_default(world_id, seed));
    world.step_to(WorldTick(ticks)).expect("step_to");
    world.ledger().verify_conservation().expect("conservation");
    ScenarioResult {
        name: "empty".to_string(),
        passed: world.now() == WorldTick(ticks) && world.events().is_empty(),
        event_count: world.events().len(),
        digest: world.state_digest(),
        detail: format!("advanced empty world '{}' to tick {}", world_id, ticks),
    }
}

/// E09: Two simultaneous claims for the last unit produce identical winner and
/// digest regardless of internal enqueue order.
pub fn run_contention(reverse_enqueue: bool) -> (ScenarioResult, World) {
    let res = ResourceId("unit_token".to_string());
    let pool = ActorId(0);
    let a = ActorId(1);
    let b = ActorId(2);
    let mut world = World::new_empty(WorldConfig::empty_default("m0-contention", 20261221));
    world.grant_control(pool, ControlToken(1));
    world.register_public_pool(pool);
    world.grant_control(a, ControlToken(1));
    world.grant_control(b, ControlToken(1));

    let mint = make_cmd(
        "m0-contention",
        pool.0,
        "mint-1",
        0,
        0,
        ActionPayload::Mint {
            to: pool,
            resource: res.clone(),
            amount: 1,
        },
    );
    world.enqueue(mint).expect("mint enqueued");

    let claim_a = make_cmd(
        "m0-contention",
        a.0,
        "claim-a",
        10,
        1,
        ActionPayload::ClaimLastUnit {
            pool_holder: pool,
            resource: res.clone(),
            amount: 1,
        },
    );
    let claim_b = make_cmd(
        "m0-contention",
        b.0,
        "claim-b",
        10,
        1,
        ActionPayload::ClaimLastUnit {
            pool_holder: pool,
            resource: res.clone(),
            amount: 1,
        },
    );

    if reverse_enqueue {
        world.enqueue(claim_b).expect("claim_b");
        world.enqueue(claim_a).expect("claim_a");
    } else {
        world.enqueue(claim_a).expect("claim_a");
        world.enqueue(claim_b).expect("claim_b");
    }

    world.step_to(WorldTick(20)).expect("step_to");
    world.ledger().verify_conservation().expect("conservation");

    let a_bal = world.ledger().balance(a, &res).owned;
    let b_bal = world.ledger().balance(b, &res).owned;
    let pool_bal = world.ledger().balance(pool, &res).owned;
    let ok = a_bal == 1 && b_bal == 0 && pool_bal == 0;
    let result = ScenarioResult {
        name: if reverse_enqueue {
            "contention_reversed".to_string()
        } else {
            "contention_forward".to_string()
        },
        passed: ok,
        event_count: world.events().len(),
        digest: world.state_digest(),
        detail: format!("pool={} a={} b={}", pool_bal, a_bal, b_bal),
    };
    (result, world)
}

pub fn run_swap_order() -> ScenarioResult {
    let (fwd, w_fwd) = run_contention(false);
    let (rev, w_rev) = run_contention(true);
    let ok =
        fwd.passed && rev.passed && fwd.digest == rev.digest && w_fwd.events() == w_rev.events();
    ScenarioResult {
        name: "swap-order".to_string(),
        passed: ok,
        event_count: fwd.event_count,
        digest: fwd.digest.clone(),
        detail: format!(
            "forward_eq_reverse={} events_eq={}",
            fwd.digest == rev.digest,
            w_fwd.events() == w_rev.events()
        ),
    }
}

/// E10: Replay same request ID applies once; same ID with different payload returns Conflict.
pub fn run_retry_dedup() -> ScenarioResult {
    let res = ResourceId("water".to_string());
    let mut world = World::new_empty(WorldConfig::empty_default("m0-dedup", 42));
    world.grant_control(ActorId(1), ControlToken(1));

    let mint = make_cmd(
        "m0-dedup",
        1,
        "req-mint",
        0,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 10,
        },
    );
    let r1 = world.submit_immediate(mint.clone());
    let r2 = world.submit_immediate(mint);
    let conflict_cmd = make_cmd(
        "m0-dedup",
        1,
        "req-mint",
        0,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 99,
        },
    );
    let r3 = world.submit_immediate(conflict_cmd);

    let bal = world.ledger().balance(ActorId(1), &res).owned;
    let ok = r1.status == ReceiptStatus::Applied
        && r2 == r1
        && r3.status == ReceiptStatus::Conflict
        && bal == 10;
    world.ledger().verify_conservation().expect("conservation");
    ScenarioResult {
        name: "retry-dedup".to_string(),
        passed: ok,
        event_count: world.events().len(),
        digest: world.state_digest(),
        detail: format!("balance={} r1={:?} r3={:?}", bal, r1.status, r3.status),
    }
}

/// E16: Conservation and reserved-share enforcement.
pub fn run_conservation() -> ScenarioResult {
    let res = ResourceId("credit".to_string());
    let mut world = World::new_empty(WorldConfig::empty_default("m0-conservation", 7));
    world.grant_control(ActorId(1), ControlToken(1));
    world.grant_control(ActorId(2), ControlToken(1));

    let _ = world.submit_immediate(make_cmd(
        "m0-conservation",
        1,
        "m1",
        0,
        0,
        ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 100,
        },
    ));
    let _ = world.submit_immediate(make_cmd(
        "m0-conservation",
        1,
        "res1",
        1,
        0,
        ActionPayload::Reserve {
            resource: res.clone(),
            amount: 80,
        },
    ));
    let r_over = world.submit_immediate(make_cmd(
        "m0-conservation",
        1,
        "t_over",
        2,
        0,
        ActionPayload::Transfer {
            to: ActorId(2),
            resource: res.clone(),
            amount: 30,
        },
    ));
    let r_ok = world.submit_immediate(make_cmd(
        "m0-conservation",
        1,
        "t_ok",
        3,
        0,
        ActionPayload::Transfer {
            to: ActorId(2),
            resource: res.clone(),
            amount: 20,
        },
    ));
    world.ledger().verify_conservation().expect("conservation");
    let b1 = world.ledger().balance(ActorId(1), &res);
    let b2 = world.ledger().balance(ActorId(2), &res);
    let ok = r_over.status == ReceiptStatus::Rejected(ErrorCode::InsufficientAvailable)
        && r_ok.status == ReceiptStatus::Applied
        && b1.owned == 80
        && b1.reserved == 80
        && b1.available() == 0
        && b2.owned == 20;
    ScenarioResult {
        name: "conservation".to_string(),
        passed: ok,
        event_count: world.events().len(),
        digest: world.state_digest(),
        detail: format!(
            "a1(owned={},reserved={}) a2(owned={})",
            b1.owned, b1.reserved, b2.owned
        ),
    }
}

/// E24: Observation/preview RNG calls never mutate authoritative state or digest.
pub fn run_rng_isolation() -> ScenarioResult {
    let w1 = World::new_empty(WorldConfig::empty_default("m0-rng", 12345));
    let w2 = World::new_empty(WorldConfig::empty_default("m0-rng", 12345));
    for i in 0..100 {
        let _ = w2.preview_random(99, i);
    }
    let ok = w1.rng_state() == w2.rng_state() && w1.state_digest() == w2.state_digest();
    ScenarioResult {
        name: "rng-isolation".to_string(),
        passed: ok,
        event_count: w1.events().len(),
        digest: w1.state_digest(),
        detail: format!(
            "rng_state_eq={} digest_eq={}",
            w1.rng_state() == w2.rng_state(),
            w1.state_digest() == w2.state_digest()
        ),
    }
}

/// E25: Cancelled deferred task does not mutate resources when its due tick arrives.
pub fn run_deferred_cancel() -> ScenarioResult {
    let res = ResourceId("grain".to_string());
    let mut world = World::new_empty(WorldConfig::empty_default("m0-cancel", 99));
    world.grant_control(ActorId(1), ControlToken(1));

    let task_id = world
        .enqueue(make_cmd(
            "m0-cancel",
            1,
            "late-mint",
            100,
            1,
            ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 50,
            },
        ))
        .expect("enqueue deferred task");

    world
        .enqueue(make_cmd(
            "m0-cancel",
            1,
            "cancel-it",
            50,
            0,
            ActionPayload::CancelTask { task_id },
        ))
        .expect("enqueue cancel");

    world.step_to(WorldTick(120)).expect("step_to");
    let bal = world.ledger().balance(ActorId(1), &res).owned;
    let ok = bal == 0;
    ScenarioResult {
        name: "deferred-cancel".to_string(),
        passed: ok,
        event_count: world.events().len(),
        digest: world.state_digest(),
        detail: format!("cancelled_task_id={} final_balance={}", task_id, bal),
    }
}

pub fn run_named(name: &str) -> Result<Vec<ScenarioResult>, String> {
    match name {
        "empty" => Ok(vec![run_empty("m0-empty", 10, 1)]),
        "contention" => Ok(vec![run_contention(false).0]),
        "swap-order" => Ok(vec![run_swap_order()]),
        "retry-dedup" => Ok(vec![run_retry_dedup()]),
        "conservation" => Ok(vec![run_conservation()]),
        "rng-isolation" => Ok(vec![run_rng_isolation()]),
        "deferred-cancel" => Ok(vec![run_deferred_cancel()]),
        "all" => Ok(vec![
            run_empty("m0-empty", 10, 1),
            run_contention(false).0,
            run_swap_order(),
            run_retry_dedup(),
            run_conservation(),
            run_rng_isolation(),
            run_deferred_cancel(),
        ]),
        other => Err(format!("unknown scenario: {}", other)),
    }
}
