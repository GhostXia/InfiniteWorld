use xingshu_core::ActorId;
use xingshu_pack_econ::{Ballot, Treasury};

#[test]
fn r15_ballot_counts_each_voter_once_and_supports_override_and_revoke() {
    let a1 = ActorId(1);
    let a2 = ActorId(2);
    let a3 = ActorId(3);
    let outsider = ActorId(99);

    let mut ballot = Ballot::new([(a1, 10), (a2, 5), (a3, 3)]);
    assert!(ballot.cast(outsider, true).is_err());

    ballot.cast(a1, true).unwrap();
    // Override same voter -> replaces, never doubles weight.
    ballot.cast(a1, false).unwrap();
    ballot.cast(a2, true).unwrap();
    ballot.cast(a3, true).unwrap();
    // Revoke before close removes a3's vote completely.
    ballot.revoke(a3).unwrap();

    let (yes, no) = ballot.close();
    assert_eq!((yes, no), (5, 10));
    assert!(ballot.cast(a3, true).is_err());
}

#[test]
fn r17_multisig_dedup_and_daily_cap_block_split_orders() {
    let mut t = Treasury::new(200, 100, 2).unwrap();
    let a1 = ActorId(1);
    let a2 = ActorId(2);

    // Duplicate signer counts as 1 -> rejected.
    assert!(t.payout(40, &[a1, a1]).is_err());
    assert_eq!(t.balance, 200);

    // Two valid payouts totaling 100 succeed.
    t.payout(60, &[a1, a2]).unwrap();
    t.payout(40, &[a1, a2]).unwrap();
    assert_eq!(t.daily_spent, 100);
    assert_eq!(t.balance, 100);

    // Third split order exceeds daily cap -> rejected.
    assert!(t.payout(1, &[a1, a2]).is_err());
    assert_eq!(t.balance, 100);
}

#[test]
fn r78_dual_proposal_overspend_prevented() {
    let mut t = Treasury::new(100, 200, 1).unwrap();
    t.reserve_proposal(80).unwrap();
    assert_eq!(t.available(), 20);
    assert!(t.reserve_proposal(80).is_err());
    assert_eq!(t.reserved, 80);
}

#[test]
fn r18_dissolution_pays_debts_before_remainder() {
    let mut t = Treasury::new(100, 200, 1).unwrap();
    t.debts.insert(ActorId(10), 40);
    t.debts.insert(ActorId(11), 25);

    let (paid, remainder) = t.dissolve();
    assert_eq!(paid.get(&ActorId(10)).copied(), Some(40));
    assert_eq!(paid.get(&ActorId(11)).copied(), Some(25));
    assert_eq!(remainder, 35);
    assert_eq!(t.balance, 0);
}

#[test]
fn insolvent_dissolution_allocates_proportionally_and_rejects_zero_multisig() {
    assert!(Treasury::new(100, 100, 0).is_err());

    // Balance 100 vs total debts 200 (ActorId(1) owed 100, ActorId(2) owed 100):
    // Fair proportional payout is 50/50, NOT 100/0 favoring smaller ActorId.
    let mut t = Treasury::new(100, 200, 1).unwrap();
    t.debts.insert(ActorId(1), 100);
    t.debts.insert(ActorId(2), 100);

    let (paid, remainder) = t.dissolve();
    assert_eq!(paid.get(&ActorId(1)).copied(), Some(50));
    assert_eq!(paid.get(&ActorId(2)).copied(), Some(50));
    assert_eq!(remainder, 0);
    assert_eq!(t.balance, 0);
}
