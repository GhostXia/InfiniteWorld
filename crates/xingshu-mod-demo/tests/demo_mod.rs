use xingshu_core::{
    ActorId, AuthContext, BranchId, ControlToken, EntityId, ModHost, PublicAction, ReceiptStatus,
    RequestId, World, WorldConfig, WorldId, WorldTick, act, observe,
};
use xingshu_mod_demo::CreditGuildMod;

#[test]
fn demo_mod_end_to_end_with_core_mod_host() {
    let (member_a, member_b, outsider) = (ActorId(1), ActorId(2), ActorId(3));
    let mut w = World::new_empty(WorldConfig::empty_default("demo-mod-world", 2026));
    for a in [member_a, member_b, outsider] {
        w.grant_control(a, ControlToken(1));
    }
    let auth = |actor: ActorId| AuthContext {
        world_id: WorldId("demo-mod-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: actor,
        control_token: ControlToken(1),
    };

    // 1. Register and finalize external mod without modifying `xingshu-core`.
    let mut host = ModHost::new();
    let mut guild_mod = CreditGuildMod::new([member_a, member_b], 100); // 1% interest per tick
    let mut borrow_ev_idx = 0usize;

    // 2. Player submits a custom mod action (`credit_guild:borrow` of 1000).
    let r = act(
        &mut w,
        &auth(member_a),
        RequestId("borrow-1".into()),
        WorldTick(1),
        0,
        PublicAction::Custom {
            mod_id: "credit_guild".into(),
            op: "borrow".into(),
            payload: "1000".into(),
        },
    )
    .unwrap();
    assert_eq!(r.status, ReceiptStatus::Applied);
    let ev = w.events()[borrow_ev_idx].clone();
    borrow_ev_idx += 1;

    // Dispatch event into mod via trait hook.
    xingshu_core::ModModule::on_event(&mut guild_mod, &ev, &mut w).unwrap();
    assert_eq!(guild_mod.credit_balance(member_a), -1000);

    // 3. Guild member B sees the group notification; outsider C does NOT.
    assert!(
        observe(&w, &auth(member_b), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "guild_credit_borrow")
    );
    assert!(
        !observe(&w, &auth(outsider), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "guild_credit_borrow")
    );

    // 4. Transferring a unique item triggers mod's `trade_count` attribute update.
    let relic = EntityId(42);
    act(
        &mut w,
        &auth(member_a),
        RequestId("mint-relic".into()),
        WorldTick(2),
        0,
        PublicAction::SpawnEntity {
            entity_id: relic,
            tag: "jade_seal".into(),
        },
    )
    .unwrap();
    act(
        &mut w,
        &auth(member_a),
        RequestId("trade-relic".into()),
        WorldTick(3),
        0,
        PublicAction::TransferEntity {
            entity_id: relic,
            to: member_b,
        },
    )
    .unwrap();
    let pending = w.events()[borrow_ev_idx..].to_vec();
    for e in &pending {
        xingshu_core::ModModule::on_event(&mut guild_mod, e, &mut w).unwrap();
    }
    assert_eq!(w.entities()[&relic].owner, member_b);
    assert_eq!(w.entities()[&relic].attributes["trade_count"], "1");

    // 5. Register mod into `ModHost`, finalize, and advance one tick -> fixed-point interest (-10).
    host.register(Box::new(guild_mod)).unwrap();
    assert_eq!(host.finalize().unwrap(), &["credit_guild"]);
    host.tick_all(WorldTick(4), &mut w).unwrap();
}
