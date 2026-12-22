use xingshu_core::{InFlightObligation, RuleSchedule, RuleVersionEntry, WorldTick};

#[test]
fn e27_in_flight_obligation_keeps_pinned_rule_across_upgrade() {
    let schedule = RuleSchedule::new(vec![
        RuleVersionEntry {
            version: "r1".to_string(),
            effective_tick: WorldTick(0),
            fee_bps: 100, // 1%
            params: Default::default(),
        },
        RuleVersionEntry {
            version: "r2".to_string(),
            effective_tick: WorldTick(100),
            fee_bps: 500, // 5%
            params: Default::default(),
        },
    ])
    .unwrap();

    // Created before upgrade (tick 80 -> r1, 1% fee).
    let old_order =
        InFlightObligation::create("order-old", WorldTick(80), 1000, &schedule).unwrap();
    // Created after upgrade (tick 100 -> r2, 5% fee).
    let new_order =
        InFlightObligation::create("order-new", WorldTick(100), 1000, &schedule).unwrap();

    assert_eq!(old_order.pinned_rule_version, "r1");
    assert_eq!(new_order.pinned_rule_version, "r2");
    assert_eq!(old_order.settle_fee(&schedule).unwrap(), 10);
    assert_eq!(new_order.settle_fee(&schedule).unwrap(), 50);

    // Rejects unordered/duplicate effective ticks.
    assert!(
        RuleSchedule::new(vec![
            RuleVersionEntry {
                version: "a".into(),
                effective_tick: WorldTick(10),
                fee_bps: 100,
                params: Default::default(),
            },
            RuleVersionEntry {
                version: "b".into(),
                effective_tick: WorldTick(10),
                fee_bps: 200,
                params: Default::default(),
            },
        ])
        .is_err()
    );
}
