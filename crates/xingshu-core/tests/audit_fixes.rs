use std::collections::BTreeMap;

use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, CoreError, EntityId, ErrorCode,
    ModHost, ModModule, PackManifest, RequestId, ResourceId, RuleVersionEntry, World, WorldConfig,
    WorldId, WorldTick, deterministic_tie_score,
};

struct CurfewVetoMod;

impl ModModule for CurfewVetoMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "curfew_veto".into(),
            version: "0.1.0".into(),
            ..Default::default()
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn before_action(&self, cmd: &Command, _world: &World) -> Result<(), CoreError> {
        if cmd.due_tick.0 >= 22 {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                "curfew blocks actions after tick 22",
            ));
        }
        Ok(())
    }
}

#[test]
fn audit_fixes_shared_task_lock_veto_hook_rule_params_and_tie_score() {
    let mut w = World::new_empty(WorldConfig::empty_default("audit-fixes", 7));
    let (a1, a2, a3) = (ActorId(1), ActorId(2), ActorId(3));
    let table = EntityId(10);

    // 1. Embedded TaskBoard with shared capacity (2 seats) changes World::state_digest().
    let d0 = w.state_digest();
    let t1 = w
        .tasks_mut()
        .create_with_capacity(a1, Some(table), "sit", 2)
        .unwrap();
    let _t2 = w
        .tasks_mut()
        .create_with_capacity(a2, Some(table), "sit", 2)
        .unwrap();
    assert!(
        w.tasks_mut()
            .create_with_capacity(a3, Some(table), "sit", 2)
            .is_err()
    );
    assert_eq!(w.tasks().holders(table).len(), 2);
    assert_ne!(d0, w.state_digest());
    w.tasks_mut().complete(t1, a1).unwrap();
    assert_eq!(w.tasks().holders(table), vec![a2]);

    // 2. ModHost `before_action` veto hook rejects curfew-violating command.
    let mut host = ModHost::new();
    host.register(Box::new(CurfewVetoMod)).unwrap();
    host.finalize().unwrap();
    let make_cmd = |tick| Command {
        world_id: WorldId("audit-fixes".into()),
        branch_id: BranchId("main".into()),
        actor_id: a1,
        control_token: ControlToken(1),
        request_id: RequestId(format!("r-{tick}")),
        due_tick: WorldTick(tick),
        priority: 0,
        payload: ActionPayload::Reserve {
            resource: ResourceId("gold".into()),
            amount: 1,
        },
    };
    assert!(host.check_before_action(&make_cmd(20), &w).is_ok());
    assert!(host.check_before_action(&make_cmd(22), &w).is_err());

    // 3. RuleVersionEntry supports arbitrary Mod params.
    let entry = RuleVersionEntry {
        version: "r1".into(),
        effective_tick: WorldTick(0),
        fee_bps: 100,
        params: BTreeMap::from([("farm:growth_mult".into(), "2".into())]),
    };
    assert_eq!(entry.params["farm:growth_mult"], "2");

    // 4. Deterministic seeded tie-break score is reproducible and distinct across actors.
    let s1a = deterministic_tie_score(42, WorldTick(10), a1, "bid");
    let s1b = deterministic_tie_score(42, WorldTick(10), a1, "bid");
    let s2 = deterministic_tie_score(42, WorldTick(10), a2, "bid");
    assert_eq!(s1a, s1b);
    assert_ne!(s1a, s2);
}
