use xingshu_core::{CascadeGuard, TimeBridge};

#[test]
fn e17_wall_clock_rollback_and_bounded_catchup() {
    let mut tb = TimeBridge::new(1000, 5, 10_000).unwrap();

    // Normal forward advance: 2.4s -> 2 ticks, 400ms remainder kept.
    assert_eq!(tb.poll(12_400), (2, false));
    // Another 0.6s -> 1 tick using preserved remainder.
    assert_eq!(tb.poll(13_000), (1, false));

    // Clock rolls back by 5 seconds -> 0 ticks, rollback flag true, state preserved.
    assert_eq!(tb.poll(8_000), (0, true));
    // Returns to 13.0s -> still 0 ticks (no double settlement).
    assert_eq!(tb.poll(13_000), (0, false));

    // Long hibernation (60s) -> clamped to max_catchup_ticks (5).
    assert_eq!(tb.poll(73_000), (5, false));
}

#[test]
fn e32_cascade_breaker_trips_on_depth_and_budget_and_recovers() {
    let mut guard = CascadeGuard::new(3, 2);
    guard.on_tick(10);

    assert!(guard.admit(1).is_ok());
    assert!(guard.admit(2).is_ok());
    // Third event on same tick exceeds per-tick budget (2) -> trips.
    assert!(guard.admit(1).is_err());
    assert!(guard.is_tripped());

    // Stays tripped even on next tick until explicitly recovered.
    guard.on_tick(11);
    assert!(guard.admit(0).is_err());

    // Explicit recovery restores operation.
    guard.reset_trip();
    assert!(!guard.is_tripped());
    // Depth > max_depth (3) trips immediately.
    assert!(guard.admit(4).is_err());
    assert!(guard.is_tripped());
}
