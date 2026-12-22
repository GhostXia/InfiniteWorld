use xingshu_core::{
    ActorId, AuthContext, BranchId, ControlToken, EntityId, ModHost, PublicAction, ReceiptStatus,
    RequestId, World, WorldConfig, WorldId, WorldTick, act, observe, verify_world_invariants,
};
use xingshu_mod_demo::{
    BallisticsMod, CreditGuildMod, DurabilityMod, ScriptedRuleMod, SectChatMod, TaxMod,
};

fn run_full_mod_world() -> String {
    let (a1, a2, outsider) = (ActorId(1), ActorId(2), ActorId(3));
    let mut w = World::new_empty(WorldConfig::empty_default("full-mod-suite", 2026));
    for a in [a1, a2, outsider] {
        w.grant_control(a, ControlToken(1));
    }
    let auth = |actor: ActorId| AuthContext {
        world_id: WorldId("full-mod-suite".into()),
        branch_id: BranchId("main".into()),
        actor_id: actor,
        control_token: ControlToken(1),
    };

    // Spawn a fragile relic (durability = 2) and a projectile entity.
    let relic = EntityId(10);
    let arrow = EntityId(20);
    act(
        &mut w,
        &auth(a1),
        RequestId("mk-relic".into()),
        WorldTick(0),
        0,
        PublicAction::SpawnEntity {
            entity_id: relic,
            tag: "fragile_relic".into(),
        },
    )
    .unwrap();
    w.set_entity_attr(relic, "durability", "2").unwrap();
    act(
        &mut w,
        &auth(a1),
        RequestId("mk-arrow".into()),
        WorldTick(0),
        0,
        PublicAction::SpawnEntity {
            entity_id: arrow,
            tag: "arrow".into(),
        },
    )
    .unwrap();

    // Register ALL 6 Mods simultaneously into one ModHost.
    let mut host = ModHost::new();
    host.register(Box::new(DurabilityMod::default())).unwrap();
    host.register(Box::new(TaxMod::default())).unwrap();
    host.register(Box::new(SectChatMod::new([a1, a2]))).unwrap();
    host.register(Box::new(CreditGuildMod::new([a1, a2], 100)))
        .unwrap();
    host.register(Box::new(
        ScriptedRuleMod::from_rule(relic, "weather=storm").unwrap(),
    ))
    .unwrap();
    host.register(Box::new(BallisticsMod::new(arrow, 0, 100, 10, 4)))
        .unwrap();

    let order = host.finalize().unwrap().to_vec();
    // Dependency rule: `tax_mod` MUST load/run before `durability_mod`.
    let tax_pos = order.iter().position(|id| id == "tax_mod").unwrap();
    let dur_pos = order.iter().position(|id| id == "durability_mod").unwrap();
    assert!(tax_pos < dur_pos);

    let mut cursor_idx = 0usize;
    let flush_events = |host: &mut ModHost, world: &mut World, idx: &mut usize| {
        let pending = world.events()[*idx..].to_vec();
        *idx = world.events().len();
        for ev in &pending {
            host.dispatch_event(ev, world).unwrap();
        }
    };

    // 1. Sect chat custom action -> only visible to a1 & a2, hidden from outsider.
    act(
        &mut w,
        &auth(a1),
        RequestId("chat-1".into()),
        WorldTick(1),
        0,
        PublicAction::Custom {
            mod_id: "sect_chat".into(),
            op: "say".into(),
            payload: "meet_at_gate".into(),
        },
    )
    .unwrap();
    flush_events(&mut host, &mut w, &mut cursor_idx);
    assert!(
        observe(&w, &auth(a2), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "sect_message" && e.detail == "meet_at_gate")
    );
    assert!(
        !observe(&w, &auth(outsider), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "sect_message")
    );

    // 2. Credit borrow custom action -> guild members see notification.
    act(
        &mut w,
        &auth(a1),
        RequestId("borrow-1".into()),
        WorldTick(2),
        0,
        PublicAction::Custom {
            mod_id: "credit_guild".into(),
            op: "borrow".into(),
            payload: "500".into(),
        },
    )
    .unwrap();
    flush_events(&mut host, &mut w, &mut cursor_idx);

    // 3. Transfer relic twice: durability 2 -> 1 -> 0 -> soft-removed automatically.
    act(
        &mut w,
        &auth(a1),
        RequestId("t1".into()),
        WorldTick(3),
        0,
        PublicAction::TransferEntity {
            entity_id: relic,
            to: a2,
        },
    )
    .unwrap();
    flush_events(&mut host, &mut w, &mut cursor_idx);
    assert_eq!(w.entities()[&relic].attributes["durability"], "1");
    assert_eq!(w.entities()[&relic].removed_tick, None);

    act(
        &mut w,
        &auth(a2),
        RequestId("t2".into()),
        WorldTick(4),
        0,
        PublicAction::TransferEntity {
            entity_id: relic,
            to: a1,
        },
    )
    .unwrap();
    flush_events(&mut host, &mut w, &mut cursor_idx);
    assert_eq!(w.entities()[&relic].attributes["durability"], "0");
    assert!(w.entities()[&relic].removed_tick.is_some());

    // 4. Attempting to transfer a broken (soft-removed) relic MUST be rejected.
    let broken_xfer = act(
        &mut w,
        &auth(a1),
        RequestId("t3-broken".into()),
        WorldTick(5),
        0,
        PublicAction::TransferEntity {
            entity_id: relic,
            to: a2,
        },
    )
    .unwrap();
    assert!(matches!(broken_xfer.status, ReceiptStatus::Rejected(_)));

    // 5. Run ticks: scripted rule skips soft-removed relic; core rejects direct mutation on removed entity.
    host.tick_all(WorldTick(6), &mut w).unwrap();
    assert!(!w.entities()[&relic].attributes.contains_key("weather"));
    assert!(w.set_entity_attr(relic, "hack", "1").is_err());
    // 4 sub-steps: vel 100->90->80->70->60, pos 0+100+90+80+70 = 340
    assert_eq!(w.entities()[&arrow].attributes["pos_x_mm"], "340");
    assert_eq!(w.entities()[&arrow].attributes["vel_x_mm"], "60");

    verify_world_invariants(&w).unwrap();
    w.state_digest()
}

#[test]
fn all_six_mods_interoperate_and_are_d1_deterministic() {
    let d1 = run_full_mod_world();
    let d2 = run_full_mod_world();
    assert_eq!(d1, d2);
}
