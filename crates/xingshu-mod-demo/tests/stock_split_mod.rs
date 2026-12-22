use xingshu_core::{ActorId, ResourceId};
use xingshu_mod_demo::StockSplitMod;

#[test]
fn forward_split_2_for_1_doubles_shares_with_zero_remainder() {
    let mut split = StockSplitMod::new(
        ResourceId("STK_V1".into()),
        ResourceId("STK_V2".into()),
        ResourceId("GOLD".into()),
        2,
        1,
        10,
    )
    .unwrap();

    let r = split.convert_actor(ActorId(1), 50).unwrap();
    assert_eq!(r.old_burned, 50);
    assert_eq!(r.new_minted, 100);
    assert_eq!(r.remainder_units, 0);
    assert_eq!(r.cash_in_lieu, 0);

    // Duplicate conversion for same actor in same window is rejected.
    assert!(split.convert_actor(ActorId(1), 50).is_err());
}

#[test]
fn reverse_split_1_for_3_pays_cash_in_lieu_for_fractional_shares() {
    let mut rev = StockSplitMod::new(
        ResourceId("STK_V1".into()),
        ResourceId("STK_V2".into()),
        ResourceId("GOLD".into()),
        1,
        3,
        10, // 10 GOLD per leftover fractional old share
    )
    .unwrap();

    // 5 old shares -> 1 new share + 2 remainder old shares -> 20 GOLD cash-in-lieu.
    let r = rev.convert_actor(ActorId(2), 5).unwrap();
    assert_eq!(r.old_burned, 5);
    assert_eq!(r.new_minted, 1);
    assert_eq!(r.remainder_units, 2);
    assert_eq!(r.cash_in_lieu, 20);

    // Reject zero ratios.
    assert!(
        StockSplitMod::new(
            ResourceId("A".into()),
            ResourceId("B".into()),
            ResourceId("C".into()),
            0,
            1,
            0
        )
        .is_err()
    );
}
