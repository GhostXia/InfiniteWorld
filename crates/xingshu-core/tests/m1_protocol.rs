use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, OpaqueCursor,
    PROTOCOL_VERSION, ProtocolErrorCode, PublicAction, ReceiptStatus, RequestId, ResourceId,
    RevealTick, World, WorldConfig, WorldId, WorldTick, act, describe, observe, subscribe,
};

fn auth(world_id: &str, actor: u64, token: u64) -> AuthContext {
    AuthContext {
        world_id: WorldId(world_id.to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(actor),
        control_token: ControlToken(token),
    }
}

#[test]
fn e28_describe_excludes_privileged_ops() {
    let mut w = World::new_empty(WorldConfig::empty_default("m1-desc", 1));
    w.grant_control(ActorId(1), ControlToken(1));
    let desc = describe(&w, &auth("m1-desc", 1, 1)).unwrap();
    assert_eq!(desc.protocol_version, PROTOCOL_VERSION);
    for forbidden in ["mint", "set_clock", "load_save", "omniscient_query", "eval"] {
        assert!(!desc.public_actions.contains(&forbidden));
    }
}

#[test]
fn e15_hidden_and_other_actor_facts_do_not_leak_before_reveal() {
    let mut w = World::new_empty(WorldConfig::empty_default("m1-vis", 2));
    w.grant_control(ActorId(1), ControlToken(1));
    w.grant_control(ActorId(2), ControlToken(1));

    let owner = auth("m1-vis", 1, 1);
    let intruder = auth("m1-vis", 2, 1);

    let snap0 = observe(&w, &owner, &[]).unwrap();
    assert!(snap0.visible_events.is_empty());

    // Private fact owned by actor 1 revealed only at tick 50.
    w.record_delayed_fact(ActorId(1), RevealTick(50), "wilt", "canal damaged");
    // Private fact owned by actor 2 revealed immediately.
    w.record_delayed_fact(ActorId(2), RevealTick(0), "sabotage", "secret action");

    // At tick 0, actor 1 sees nothing — same event count and cursor seq as before.
    let batch0 = subscribe(&w, &owner, &snap0.cursor, 10).unwrap();
    assert!(batch0.events.is_empty());
    assert_eq!(batch0.next_cursor.after_seq(), snap0.cursor.after_seq());

    // At tick 49, still hidden.
    w.step_to(WorldTick(49)).unwrap();
    let batch49 = subscribe(&w, &owner, &snap0.cursor, 10).unwrap();
    assert!(batch49.events.is_empty());

    // At tick 50, actor 1 learns only its own delayed fact (never actor 2's).
    w.step_to(WorldTick(50)).unwrap();
    let batch50 = subscribe(&w, &owner, &snap0.cursor, 10).unwrap();
    assert_eq!(batch50.events.len(), 1);
    assert_eq!(batch50.events[0].kind, "wilt");

    // Actor 2 sees only its own fact.
    let intruder_snap = observe(&w, &intruder, &[]).unwrap();
    assert_eq!(intruder_snap.visible_events.len(), 1);
    assert_eq!(intruder_snap.visible_events[0].kind, "sabotage");
}

#[test]
fn e15_e29_delayed_event_not_skipped_by_later_immediate_event() {
    let mut w = World::new_empty(WorldConfig::empty_default("m1-order", 4));
    w.grant_control(ActorId(1), ControlToken(1));
    let a1 = auth("m1-order", 1, 1);

    let snap = observe(&w, &a1, &[]).unwrap();
    // event_seq=1 recorded at tick 0, revealed at tick 10.
    w.record_delayed_fact(ActorId(1), RevealTick(10), "delayed", "must not be skipped");
    // event_seq=2 recorded and revealed immediately at tick 1.
    let _ = act(
        &mut w,
        &a1,
        RequestId("imm-1".to_string()),
        WorldTick(1),
        0,
        PublicAction::SpawnEntity {
            entity_id: xingshu_core::EntityId(77),
            tag: "marker".to_string(),
        },
    )
    .unwrap();

    // At tick 1, only the immediate event is visible.
    let b1 = subscribe(&w, &a1, &snap.cursor, 10).unwrap();
    assert_eq!(b1.events.len(), 1);
    assert_eq!(b1.events[0].kind, "spawn_entity");

    // At tick 10, the earlier-recorded delayed fact MUST still be delivered.
    w.step_to(WorldTick(10)).unwrap();
    let b2 = subscribe(&w, &a1, &b1.next_cursor, 10).unwrap();
    assert_eq!(b2.events.len(), 1);
    assert_eq!(b2.events[0].kind, "delayed");
}

#[test]
fn e29_act_dedup_cursor_resync_and_token_revocation() {
    let res = ResourceId("water".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("m1-sub", 3));
    w.grant_control(ActorId(1), ControlToken(1));
    w.grant_control(ActorId(2), ControlToken(1));

    // Dev setup mints initial stock through core directly (not public protocol).
    let _ = w.submit_immediate(Command {
        world_id: WorldId("m1-sub".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("dev-seed".to_string()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: res.clone(),
            amount: 10,
        },
    });

    let a1 = auth("m1-sub", 1, 1);
    let snap = observe(&w, &a1, std::slice::from_ref(&res)).unwrap();
    assert_eq!(snap.balances[0].1.owned, 10);

    // Act inserted after snapshot must appear via subscribe without omission.
    let r1 = act(
        &mut w,
        &a1,
        RequestId("xfer-1".to_string()),
        WorldTick(1),
        0,
        PublicAction::Transfer {
            to: ActorId(2),
            resource: res.clone(),
            amount: 3,
        },
    )
    .unwrap();
    assert_eq!(r1.status, ReceiptStatus::Applied);

    // Retry same request -> exact same receipt, balance deducted once.
    let r2 = act(
        &mut w,
        &a1,
        RequestId("xfer-1".to_string()),
        WorldTick(1),
        0,
        PublicAction::Transfer {
            to: ActorId(2),
            resource: res.clone(),
            amount: 3,
        },
    )
    .unwrap();
    assert_eq!(r1, r2);
    assert_eq!(w.ledger().balance(ActorId(1), &res).owned, 7);

    // Subscribe fetches the new transfer event cleanly and advances cursor.
    let batch = subscribe(&w, &a1, &snap.cursor, 1).unwrap();
    assert_eq!(batch.events.len(), 1);
    assert_eq!(batch.events[0].kind, "transfer");

    // Re-polling with the new cursor yields no duplicates.
    let batch_dup = subscribe(&w, &a1, &batch.next_cursor, 10).unwrap();
    assert!(batch_dup.events.is_empty());

    // Tampered / foreign cursor returns resync_required.
    let foreign_cursor = OpaqueCursor::new_bound(&auth("m1-sub", 2, 1), 0);
    let err = subscribe(&w, &a1, &foreign_cursor, 10).unwrap_err();
    assert_eq!(err.code, ProtocolErrorCode::ResyncRequired);

    // Rotating control token revokes old session for both Act and Subscribe.
    w.grant_control(ActorId(1), ControlToken(2));
    assert_eq!(
        subscribe(&w, &a1, &batch.next_cursor, 10).unwrap_err().code,
        ProtocolErrorCode::Unauthorized
    );
    assert_eq!(
        act(
            &mut w,
            &a1,
            RequestId("late-after-revoke".to_string()),
            WorldTick(2),
            0,
            PublicAction::Reserve {
                resource: res,
                amount: 1
            }
        )
        .unwrap_err()
        .code,
        ProtocolErrorCode::Unauthorized
    );
}
