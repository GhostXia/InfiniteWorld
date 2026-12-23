use xingshu_core::ActorId;
use xingshu_pack_market::{MarginPosition, OrderBook, OrderSide, try_liquidate, update_mark_price};

#[test]
fn clob_matches_price_time_priority_partial_fill_and_cancel() {
    let mut book = OrderBook::new();
    let (s1, s2, b1) = (ActorId(1), ActorId(2), ActorId(3));

    let (id1, f1) = book.place_limit(s1, OrderSide::Sell, 100, 5).unwrap();
    let (id2, f2) = book.place_limit(s2, OrderSide::Sell, 100, 5).unwrap();
    assert!(f1.is_empty() && f2.is_empty());

    // Buy 7 @ 105: fills all 5 of s1 (earlier seq) + 2 of s2 at resting price 100.
    let (_, fills) = book.place_limit(b1, OrderSide::Buy, 105, 7).unwrap();
    assert_eq!(fills.len(), 2);
    assert_eq!(fills[0].sell_order_id, id1);
    assert_eq!(fills[0].qty, 5);
    assert_eq!(fills[0].price, 100);
    assert_eq!(fills[1].sell_order_id, id2);
    assert_eq!(fills[1].qty, 2);

    // Non-owner cannot cancel s2's remaining 3.
    assert!(book.cancel(id2, b1).is_err());
    assert_eq!(book.cancel(id2, s2).unwrap(), 3);
}

#[test]
fn clamped_mark_price_resists_single_trade_wick() {
    // Max 5% (500 bps) move per update: 1000 -> 1050 max even if someone prints 2000.
    assert_eq!(update_mark_price(1000, 2000, 500), 1050);
    assert_eq!(update_mark_price(1000, 100, 500), 950);
    assert_eq!(update_mark_price(1000, 1020, 500), 1020);
}

#[test]
fn margin_liquidation_waterfall_uses_insurance_fund_and_reports_bad_debt() {
    let pos = MarginPosition {
        actor: ActorId(1),
        size: 10,
        entry_price: 100,
        margin: 100,
    };
    let mut insurance = 40u64;

    // Healthy at price 98 (pnl = -20, eq = 80 > 50).
    assert!(try_liquidate(&pos, 98, 50, &mut insurance).is_none());

    // Severe crash to 85 (pnl = -150, eq = -50 -> deficit 50).
    // Insurance covers 40, leaving 10 explicitly reported as uncovered bad debt.
    let out = try_liquidate(&pos, 85, 50, &mut insurance).unwrap();
    assert_eq!(out.returned_to_actor, 0);
    assert_eq!(out.covered_by_insurance, 40);
    assert_eq!(out.uncovered_bad_debt, 10);
    assert_eq!(insurance, 0);
}

#[test]
fn clob_rejects_self_trade_atomically() {
    let mut book = OrderBook::new();
    let trader = ActorId(7);

    book.place_limit(trader, OrderSide::Sell, 100, 10).unwrap();
    // Same actor crossing own resting ask is rejected atomically.
    assert!(book.place_limit(trader, OrderSide::Buy, 100, 5).is_err());
    assert!(book.fills.is_empty());
}
