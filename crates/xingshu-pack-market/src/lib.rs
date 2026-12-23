//! Independent spot/futures market Mod (zero changes to `xingshu-core`).
//!
//! Provides pure-integer deterministic market primitives:
//! 1. Price-time priority Central Limit Order Book (`OrderBook`) with partial fills & cancels.
//! 2. Deviation-clamped `mark_price` updater to resist tiny malicious wick liquidations.
//! 3. Margin positions with signed `i128` PnL and insurance-fund liquidation waterfall.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use xingshu_core::{ActorId, CoreError, ErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitOrder {
    pub id: u64,
    pub actor: ActorId,
    pub side: OrderSide,
    pub price: u64,
    pub remaining: u64,
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeFill {
    pub buy_order_id: u64,
    pub sell_order_id: u64,
    pub buyer: ActorId,
    pub seller: ActorId,
    pub price: u64,
    pub qty: u64,
}

/// Deterministic price-time priority CLOB.
#[derive(Debug, Default)]
pub struct OrderBook {
    next_id: u64,
    next_seq: u64,
    /// Bids sorted by highest price first, then earliest seq.
    bids: BTreeMap<(Reverse<u64>, u64), LimitOrder>,
    /// Asks sorted by lowest price first, then earliest seq.
    asks: BTreeMap<(u64, u64), LimitOrder>,
    pub fills: Vec<TradeFill>,
}

impl OrderBook {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            next_seq: 1,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            fills: Vec::new(),
        }
    }

    pub fn place_limit(
        &mut self,
        actor: ActorId,
        side: OrderSide,
        price: u64,
        qty: u64,
    ) -> Result<(u64, Vec<TradeFill>), CoreError> {
        if price == 0 || qty == 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "order price and qty must be > 0",
            ));
        }
        // Atomic self-trade prevention (anti-wash-trading): reject before mutating book.
        let would_self_trade = match side {
            OrderSide::Buy => self
                .asks
                .iter()
                .take_while(|&(&(ask_price, _), _)| ask_price <= price)
                .any(|(_, resting)| resting.actor == actor),
            OrderSide::Sell => self
                .bids
                .iter()
                .take_while(|&(&(Reverse(bid_price), _), _)| bid_price >= price)
                .any(|(_, resting)| resting.actor == actor),
        };
        if would_self_trade {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "self-trade rejected (wash trading forbidden)",
            ));
        }
        let id = self.next_id;
        let seq = self.next_seq;
        self.next_id += 1;
        self.next_seq += 1;

        let mut incoming = LimitOrder {
            id,
            actor,
            side,
            price,
            remaining: qty,
            seq,
        };
        let mut matched = Vec::new();

        match side {
            OrderSide::Buy => {
                while incoming.remaining > 0 {
                    let Some((&(ask_price, _), _)) = self.asks.first_key_value() else {
                        break;
                    };
                    if ask_price > incoming.price {
                        break;
                    }
                    let (key, mut resting) = self.asks.pop_first().expect("checked non-empty");
                    let fill_qty = incoming.remaining.min(resting.remaining);
                    incoming.remaining -= fill_qty;
                    resting.remaining -= fill_qty;
                    let fill = TradeFill {
                        buy_order_id: incoming.id,
                        sell_order_id: resting.id,
                        buyer: incoming.actor,
                        seller: resting.actor,
                        price: resting.price,
                        qty: fill_qty,
                    };
                    self.fills.push(fill.clone());
                    matched.push(fill);
                    if resting.remaining > 0 {
                        self.asks.insert(key, resting);
                    }
                }
                if incoming.remaining > 0 {
                    self.bids
                        .insert((Reverse(incoming.price), incoming.seq), incoming);
                }
            }
            OrderSide::Sell => {
                while incoming.remaining > 0 {
                    let Some((&(Reverse(bid_price), _), _)) = self.bids.first_key_value() else {
                        break;
                    };
                    if bid_price < incoming.price {
                        break;
                    }
                    let (key, mut resting) = self.bids.pop_first().expect("checked non-empty");
                    let fill_qty = incoming.remaining.min(resting.remaining);
                    incoming.remaining -= fill_qty;
                    resting.remaining -= fill_qty;
                    let fill = TradeFill {
                        buy_order_id: resting.id,
                        sell_order_id: incoming.id,
                        buyer: resting.actor,
                        seller: incoming.actor,
                        price: resting.price,
                        qty: fill_qty,
                    };
                    self.fills.push(fill.clone());
                    matched.push(fill);
                    if resting.remaining > 0 {
                        self.bids.insert(key, resting);
                    }
                }
                if incoming.remaining > 0 {
                    self.asks.insert((incoming.price, incoming.seq), incoming);
                }
            }
        }

        Ok((id, matched))
    }

    /// Cancel an active resting order by ID, returning its unfilled quantity if found.
    pub fn cancel(&mut self, order_id: u64, caller: ActorId) -> Result<u64, CoreError> {
        if let Some(key) = self
            .bids
            .iter()
            .find(|(_, o)| o.id == order_id)
            .map(|(k, _)| *k)
        {
            if self.bids[&key].actor != caller {
                return Err(CoreError::new(ErrorCode::Unauthorized, "not order owner"));
            }
            return Ok(self.bids.remove(&key).expect("exists").remaining);
        }
        if let Some(key) = self
            .asks
            .iter()
            .find(|(_, o)| o.id == order_id)
            .map(|(k, _)| *k)
        {
            if self.asks[&key].actor != caller {
                return Err(CoreError::new(ErrorCode::Unauthorized, "not order owner"));
            }
            return Ok(self.asks.remove(&key).expect("exists").remaining);
        }
        Err(CoreError::new(
            ErrorCode::UnknownEntity,
            format!("order {order_id} not found"),
        ))
    }
}

/// Update `mark_price` clamped to `±max_deviation_bps` per tick to resist malicious wicks.
pub fn update_mark_price(current: u64, trade_price: u64, max_deviation_bps: u64) -> u64 {
    if current == 0 {
        return trade_price;
    }
    let max_delta = (u128::from(current) * u128::from(max_deviation_bps) / 10_000) as u64;
    let upper = current.saturating_add(max_delta);
    let lower = current.saturating_sub(max_delta);
    trade_price.clamp(lower, upper)
}

/// Margin position using signed size (`+long` / `-short`) and pure integer accounting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarginPosition {
    pub actor: ActorId,
    pub size: i64,
    pub entry_price: u64,
    pub margin: u64,
}

impl MarginPosition {
    pub fn unrealized_pnl(&self, mark_price: u64) -> i128 {
        i128::from(self.size) * (i128::from(mark_price) - i128::from(self.entry_price))
    }

    pub fn equity(&self, mark_price: u64) -> i128 {
        i128::from(self.margin) + self.unrealized_pnl(mark_price)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidationOutcome {
    pub returned_to_actor: u64,
    pub covered_by_insurance: u64,
    pub uncovered_bad_debt: u64,
}

/// Liquidate `pos` if `equity <= maintenance_margin`.
/// Waterfall: trader margin -> `insurance_fund` -> reported `uncovered_bad_debt` (never silent).
pub fn try_liquidate(
    pos: &MarginPosition,
    mark_price: u64,
    maintenance_margin: i128,
    insurance_fund: &mut u64,
) -> Option<LiquidationOutcome> {
    let eq = pos.equity(mark_price);
    if eq > maintenance_margin {
        return None;
    }
    if eq >= 0 {
        Some(LiquidationOutcome {
            returned_to_actor: eq as u64,
            covered_by_insurance: 0,
            uncovered_bad_debt: 0,
        })
    } else {
        let deficit = (-eq) as u64;
        let covered = deficit.min(*insurance_fund);
        *insurance_fund -= covered;
        let uncovered = deficit - covered;
        Some(LiquidationOutcome {
            returned_to_actor: 0,
            covered_by_insurance: covered,
            uncovered_bad_debt: uncovered,
        })
    }
}
