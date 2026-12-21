use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, RequestId, ResourceId, World,
    WorldConfig, WorldId, WorldTick, diff_traces, extract_trace, verify_world_invariants,
};

fn build_sample_world() -> World {
    let res = ResourceId("credit".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("m2-sample", 2026));
    w.grant_control(ActorId(1), ControlToken(1));
    w.grant_control(ActorId(2), ControlToken(1));

    let cmds = [
        Command {
            world_id: WorldId("m2-sample".to_string()),
            branch_id: BranchId("main".to_string()),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId("m1".to_string()),
            due_tick: WorldTick(0),
            priority: 0,
            payload: ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 100,
            },
        },
        Command {
            world_id: WorldId("m2-sample".to_string()),
            branch_id: BranchId("main".to_string()),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId("t1".to_string()),
            due_tick: WorldTick(5),
            priority: 0,
            payload: ActionPayload::Transfer {
                to: ActorId(2),
                resource: res.clone(),
                amount: 25,
            },
        },
        Command {
            world_id: WorldId("m2-sample".to_string()),
            branch_id: BranchId("main".to_string()),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId("t2".to_string()),
            due_tick: WorldTick(10),
            priority: 0,
            payload: ActionPayload::Transfer {
                to: ActorId(2),
                resource: res,
                amount: 10,
            },
        },
    ];
    for c in cmds {
        w.enqueue(c).unwrap();
    }
    w.step_to(WorldTick(20)).unwrap();
    w
}

#[test]
fn e20_identical_traces_and_invariants_pass() {
    let w1 = build_sample_world();
    let w2 = build_sample_world();
    verify_world_invariants(&w1).unwrap();
    verify_world_invariants(&w2).unwrap();
    assert_eq!(diff_traces(&extract_trace(&w1), &extract_trace(&w2)), None);
}

#[test]
fn e20_detects_injected_duplicate_deduction_at_first_diff() {
    let base = extract_trace(&build_sample_world());
    let mut faulty = base.clone();
    // Inject a duplicate transfer right after index 1.
    faulty.insert(2, base[1].clone());

    let diff = diff_traces(&base, &faulty).expect("duplicate deduction must be detected");
    assert_eq!(diff.index, 2);
    assert!(diff.reason.contains("event_seq mismatch"));
}

#[test]
fn e20_detects_missing_event_at_first_diff() {
    let base = extract_trace(&build_sample_world());
    let mut faulty = base.clone();
    faulty.remove(1);

    let diff = diff_traces(&base, &faulty).expect("missing event must be detected");
    assert_eq!(diff.index, 1);
    assert!(diff.reason.contains("event_seq mismatch"));
}

#[test]
fn e20_detects_missing_trailing_event_and_field_tampering() {
    let base = extract_trace(&build_sample_world());
    let short = &base[..base.len() - 1];
    let tail_diff = diff_traces(&base, short).expect("missing tail event must be detected");
    assert_eq!(tail_diff.index, base.len() - 1);
    assert!(tail_diff.reason.contains("missing event"));

    let mut tampered = base.clone();
    tampered[2].detail = "from=actor:1 to=actor:2 res=credit amt=99".to_string();
    let field_diff = diff_traces(&base, &tampered).expect("tampered detail must be detected");
    assert_eq!(field_diff.index, 2);
    assert!(field_diff.reason.contains("detail mismatch"));
}
