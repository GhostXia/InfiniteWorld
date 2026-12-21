use xingshu_pack_factory::{OreVein, RelayPipeline, ZoneGrid, allocate_proportional};

#[test]
fn r47_zone_capacity_no_cross_zone_borrowing() {
    let mut grid = ZoneGrid::new([(1, 100), (2, 100), (3, 100)]);
    grid.deploy(1, 60).unwrap();
    grid.deploy(2, 50).unwrap();
    grid.deploy(3, 40).unwrap();
    assert_eq!(grid.used(1) + grid.used(2) + grid.used(3), 150);

    // Zone 1 only has 40 left; requesting 45 fails even though zones 2 and 3 have headroom.
    assert!(grid.deploy(1, 45).is_err());
    assert_eq!(grid.used(1), 60);
    assert_eq!(grid.used(2), 50);
    assert_eq!(grid.used(3), 40);
}

#[test]
fn r48_dual_end_relay_is_atomic() {
    let mut grid = ZoneGrid::new([(1, 10), (2, 4)]);
    // Zone 2 cannot afford 5, so zone 1 must NOT be charged either.
    assert!(grid.establish_relay(1, 5, 2, 5).is_err());
    assert_eq!(grid.used(1), 0);
    assert_eq!(grid.used(2), 0);

    let mut grid_ok = ZoneGrid::new([(1, 10), (2, 10)]);
    grid_ok.establish_relay(1, 5, 2, 5).unwrap();
    assert_eq!(grid_ok.used(1), 5);
    assert_eq!(grid_ok.used(2), 5);
}

#[test]
fn r50_ore_vein_conservation_and_ratio_allocation() {
    let mut vein = OreVein::new(137);
    assert_eq!(vein.mine(65), 65);
    assert_eq!(vein.mine(65), 65);
    assert_eq!(vein.mine(65), 7);
    assert_eq!(vein.mine(10), 0);
    assert_eq!(vein.extracted, 137);
    assert_eq!(vein.remaining, 0);

    let split = allocate_proportional(137, &[5, 3, 2]).unwrap();
    assert_eq!(split, vec![69, 41, 27]);
    assert_eq!(split.iter().sum::<u64>(), 137);
}

#[test]
fn r51_outage_fallback_preserves_prior_history() {
    let mut pipe = RelayPipeline::new();
    // 2 minutes on primary (50/min), 1 minute outage (0), 1 minute on backup (30/min).
    assert_eq!(pipe.tick_output(50, 30), 50);
    assert_eq!(pipe.tick_output(50, 30), 50);
    pipe.primary_active = false;
    assert_eq!(pipe.tick_output(50, 30), 0);
    pipe.backup_active = true;
    assert_eq!(pipe.tick_output(50, 30), 30);

    assert_eq!(pipe.history, vec![50, 50, 0, 30]);
    assert_eq!(pipe.total_output(), 130);
}
