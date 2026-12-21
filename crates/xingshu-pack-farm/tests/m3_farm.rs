use std::fs;
use std::path::PathBuf;

use xingshu_core::{
    ActorId, AuthContext, BranchId, ControlToken, RevealTick, World, WorldConfig, WorldId,
    WorldTick, observe, subscribe,
};
use xingshu_pack_farm::{
    FARM_SAVE_FORMAT_VERSION, FarmField, FarmSnapshot, FixResult, GrowthOutcome, GrowthRate,
    advance, reference_advance, resolve_simultaneous,
};

#[test]
fn r28_farm_timeline_cases_match_reference() {
    use GrowthRate::{Damaged, Normal, Stopped, Watered};

    let cases: &[(&[(u64, GrowthRate)], u64)] = &[
        (&[], 480),
        (&[(120, Watered)], 360),
        (&[(120, Watered), (180, Damaged)], 720),
        (&[(120, Watered), (180, Damaged), (240, Normal)], 480),
        (&[(120, Watered), (190, Damaged)], 700),
        (&[(120, Watered), (190, Damaged), (240, Normal)], 470),
        (&[(60, Stopped), (90, Normal)], 510),
        (&[(480, Stopped)], 480),
    ];

    for &(actions, expected_tick) in cases {
        let got = advance(actions, 1440).unwrap();
        let oracle = reference_advance(actions, 1440).unwrap();
        assert_eq!(got, oracle);
        assert_eq!(got, GrowthOutcome::Ripe(expected_tick));
    }

    assert_eq!(
        advance(&[(60, Stopped)], 1440).unwrap(),
        GrowthOutcome::Stopped
    );
    assert_eq!(
        advance(&[(60, Stopped), (120, Normal)], 90).unwrap(),
        GrowthOutcome::Pending
    );
    assert_eq!(
        advance(&[(60, Stopped), (1500, Normal)], 1440).unwrap(),
        GrowthOutcome::Pending
    );
    assert_eq!(
        advance(&[(60, Stopped), (1500, Normal)], 1920).unwrap(),
        GrowthOutcome::Ripe(1920)
    );
}

#[test]
fn r29_e25_simultaneous_ties_and_stale_timer_invalidation() {
    use GrowthRate::{Damaged, Normal, Stopped, Watered};
    let rates = [Stopped, Damaged, Normal, Watered];
    let mut checked = 0usize;

    for t in 1..480 {
        for &x in &rates {
            for &y in &rates {
                if x == y {
                    continue;
                }
                let actual = resolve_simultaneous(&[x, y]).unwrap();
                let expected = x.min(y);
                assert_eq!(actual, expected);
                assert_eq!(
                    advance(&[(t, actual)], 1440).unwrap(),
                    reference_advance(&[(t, expected)], 1440).unwrap()
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 5748);

    // Unresolved simultaneous duplicate tick must fail.
    assert!(advance(&[(180, Watered), (180, Damaged)], 1440).is_err());

    // After watering (120) and damaging (180), old 14:00 (360) maturity must NOT trigger.
    assert_eq!(
        advance(&[(120, Watered), (180, Damaged)], 360).unwrap(),
        GrowthOutcome::Pending
    );
}

#[test]
fn r30_e15_secret_sabotage_hidden_until_reveal_tick() {
    let mut w = World::new_empty(WorldConfig::empty_default("farm-secret", 30));
    w.grant_control(ActorId(1), ControlToken(1));
    let owner = AuthContext {
        world_id: WorldId("farm-secret".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };
    let snap = observe(&w, &owner, &[]).unwrap();
    w.record_delayed_fact(ActorId(1), RevealTick(240), "wilt", "canal sabotaged");
    w.record_delayed_fact(ActorId(1), RevealTick(300), "identity", "saboteur revealed");

    w.step_to(WorldTick(239)).unwrap();
    assert!(
        subscribe(&w, &owner, &snap.cursor, 10)
            .unwrap()
            .events
            .is_empty()
    );

    w.step_to(WorldTick(240)).unwrap();
    let b1 = subscribe(&w, &owner, &snap.cursor, 10).unwrap();
    assert_eq!(b1.events.len(), 1);
    assert_eq!(b1.events[0].kind, "wilt");

    w.step_to(WorldTick(300)).unwrap();
    let b2 = subscribe(&w, &owner, &b1.next_cursor, 10).unwrap();
    assert_eq!(b2.events.len(), 1);
    assert_eq!(b2.events[0].kind, "identity");
}

#[test]
fn r31_repair_window_final_refusal_and_conflict() {
    let mut f = FarmField::new(7, 0, true);
    assert_eq!(f.fix(240, "a", 7, false), FixResult::Denied);
    assert_eq!(f.fix(240, "a", 7, true), FixResult::Reject);

    // Restocking does not overturn final refusal on key "a".
    f.stock = 2;
    assert_eq!(f.fix(245, "a", 7, true), FixResult::Reject);
    assert_eq!(f.stock, 2);
    assert_eq!(f.fix(245, "a", 8, true), FixResult::Conflict);

    // New key succeeds; retry returns same receipt without double deduction.
    assert_eq!(f.fix(246, "b", 7, true), FixResult::Fixed);
    assert_eq!(f.fix(270, "b", 7, true), FixResult::Fixed);
    assert_eq!(f.stock, 1);

    // Window end boundary (255) is rejected.
    let mut g = FarmField::new(7, 1, true);
    assert_eq!(g.fix(255, "c", 7, true), FixResult::Reject);
    assert_eq!(g.stock, 1);
}

#[test]
fn e11_e12_e13_atomic_save_restore_and_corruption_rejection() {
    let dir: PathBuf = std::env::temp_dir().join("xingshu_m3_farm_store_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let save_path = dir.join("farm.save");

    let mut field = FarmField::new(7, 2, true);
    assert_eq!(field.fix(200, "req-fix", 7, true), FixResult::Fixed);

    let snap = FarmSnapshot {
        format_version: FARM_SAVE_FORMAT_VERSION,
        world_id: "farm-001".to_string(),
        rule_version: "m3-farm-1".to_string(),
        world_tick: 200,
        field,
    };
    snap.save_atomic(&save_path).unwrap();

    // Clean restore matches exactly.
    let loaded = FarmSnapshot::load_checked(&save_path).unwrap();
    assert_eq!(loaded, snap);

    // Corrupted file is rejected without rewriting the original file.
    let bad_path = dir.join("farm_corrupt.save");
    let raw = fs::read_to_string(&save_path).unwrap();
    let corrupted = raw.replace("stock=1", "stock=99");
    fs::write(&bad_path, &corrupted).unwrap();
    assert!(FarmSnapshot::load_checked(&bad_path).is_err());
    assert_eq!(fs::read_to_string(&bad_path).unwrap(), corrupted);

    // Incompatible format version with valid checksum is rejected.
    let compat_path = dir.join("farm_v99.save");
    let mut future = snap.clone();
    future.format_version = 99;
    future.save_atomic(&compat_path).unwrap();
    assert!(FarmSnapshot::load_checked(&compat_path).is_err());

    let _ = fs::remove_dir_all(&dir);
}
