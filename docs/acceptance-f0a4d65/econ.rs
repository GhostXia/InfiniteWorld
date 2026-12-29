use xingshu_core::*;
use xingshu_pack_econ::EconMod;

#[test]
fn payout_needs_independent_approvals() {
    let mut w = World::new_empty(WorldConfig::empty_default("audit", 1));
    let res = ResourceId("grain".into());
    let a = AuthContext {
        world_id: w.config().world_id.clone(),
        branch_id: w.config().branch_id.clone(),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };
    w.grant_control(a.actor_id, a.control_token);
    w.grant_control(ActorId(9), ControlToken(9));
    let r = w.submit_immediate(Command {
        world_id: a.world_id.clone(),
        branch_id: a.branch_id.clone(),
        actor_id: ActorId(9),
        control_token: ControlToken(9),
        request_id: RequestId("init".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(9),
            resource: res.clone(),
            amount: 60,
        },
    });
    assert_eq!(r.status, ReceiptStatus::Applied);
    let mut host = ModHost::new();
    host.register(Box::new(
        EconMod::new(ActorId(9), ControlToken(9), res.clone(), 50, 2, 100).unwrap(),
    ))
    .unwrap();
    host.finalize().unwrap();
    let r = act(
        &mut w,
        &a,
        RequestId("pay".into()),
        WorldTick(0),
        0,
        PublicAction::Custom {
            mod_id: "xingshu-pack-econ".into(),
            op: "payout".into(),
            payload: "to=1,amt=40,signers=7|8".into(),
        },
    );
    if matches!(r, Ok(r) if r.status == ReceiptStatus::Applied) {
        let event = w.events().last().unwrap().clone();
        let _ = host.dispatch_event(&event, &mut w);
    }
    assert_eq!(w.ledger().balance(ActorId(9), &res).owned, 60);
}

#[test]
fn duplicate_notification_is_idempotent() {
    let mut w = World::new_empty(WorldConfig::empty_default("audit", 1));
    let res = ResourceId("grain".into());
    let mut econ = EconMod::new(ActorId(9), ControlToken(9), res.clone(), 100, 2, 100).unwrap();
    w.grant_control(ActorId(9), ControlToken(9));
    let mut cmd = Command {
        world_id: w.config().world_id.clone(),
        branch_id: w.config().branch_id.clone(),
        actor_id: ActorId(9),
        control_token: ControlToken(9),
        request_id: RequestId("seed".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(9),
            resource: res.clone(),
            amount: 100,
        },
    };
    w.submit_immediate(cmd.clone());
    cmd.request_id = RequestId("pay".into());
    cmd.payload = ActionPayload::Custom {
        mod_id: "xingshu-pack-econ".into(),
        op: "payout".into(),
        payload: "to=1,amt=40,signers=1|2".into(),
    };
    w.submit_immediate(cmd);
    let ev = w.events().last().unwrap().clone();
    econ.on_event(&ev, &mut w).unwrap();
    econ.on_event(&ev, &mut w).unwrap();
    let notices = w
        .events()
        .iter()
        .filter(|e| e.kind == "econ:payout_executed")
        .count();
    assert_eq!(
        (
            w.ledger().balance(ActorId(1), &res).owned,
            econ.daily_spent,
            notices
        ),
        (40, 40, 1)
    );
}
