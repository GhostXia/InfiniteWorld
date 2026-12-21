//! Farm growth timeline matching v1.5 Appendix A and R28–R29.
//!
//! Completely decoupled from `xingshu-core` (E18). Removing this crate leaves
//! empty worlds and core simulation unaffected.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use xingshu_core::{CoreError, ErrorCode};

/// Maturity target in growth units starting at 08:00 (tick 0).
pub const MATURITY_UNITS: u64 = 960;

/// Growth rates with fixed simultaneous-action precedence:
/// Stopped (0) < Damaged (1) < Normal (2) < Watered (3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum GrowthRate {
    Stopped = 0,
    Damaged = 1,
    Normal = 2,
    Watered = 3,
}

impl GrowthRate {
    pub fn value(self) -> u64 {
        self as u64
    }

    pub fn from_u8(v: u8) -> Result<Self, CoreError> {
        match v {
            0 => Ok(GrowthRate::Stopped),
            1 => Ok(GrowthRate::Damaged),
            2 => Ok(GrowthRate::Normal),
            3 => Ok(GrowthRate::Watered),
            _ => Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("unknown growth rate: {v}"),
            )),
        }
    }
}

/// Resolve simultaneous actions at the same tick by fixed rule precedence.
pub fn resolve_simultaneous(actions: &[GrowthRate]) -> Result<GrowthRate, CoreError> {
    actions
        .iter()
        .copied()
        .min()
        .ok_or_else(|| CoreError::new(ErrorCode::InvalidInput, "empty simultaneous action set"))
}

/// Scheduled maturity outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrowthOutcome {
    Ripe(u64),
    Pending,
    Stopped,
}

/// Queue entry ordered by `(tick, kind, version, rate)`.
/// `kind = 0` checks maturity timer; `kind = 1` applies a rate change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct QueueItem {
    tick: u64,
    kind: u8,
    version: u64,
    rate: GrowthRate,
}

/// Event-driven farm advancement matching v1.5 Appendix A `advance()`.
/// Uses generation tokens (`version`) so stale maturity timers never fire after
/// damage or rate changes (E25, R29).
pub fn advance(changes: &[(u64, GrowthRate)], horizon: u64) -> Result<GrowthOutcome, CoreError> {
    let mut queue: BinaryHeap<Reverse<QueueItem>> = BinaryHeap::new();
    queue.push(Reverse(QueueItem {
        tick: 480,
        kind: 0,
        version: 0,
        rate: GrowthRate::Stopped,
    }));

    let mut last_tick: Option<u64> = None;
    for &(at, rate) in changes {
        if let Some(prev) = last_tick
            && at <= prev
        {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "resolve simultaneous actions before advancing",
            ));
        }
        last_tick = Some(at);
        queue.push(Reverse(QueueItem {
            tick: at,
            kind: 1,
            version: 0,
            rate,
        }));
    }

    let mut now = 0u64;
    let mut units = 0u64;
    let mut rate = GrowthRate::Normal;
    let mut generation = 0u64;

    while let Some(&Reverse(item)) = queue.peek() {
        if item.tick > horizon {
            break;
        }
        queue.pop();
        if item.kind == 0 && item.version != generation {
            // Stale maturity timer invalidated by an intervening action (E25, R29).
            continue;
        }
        units = units.saturating_add(item.tick.saturating_sub(now) * rate.value());
        now = item.tick;
        if units >= MATURITY_UNITS {
            return Ok(GrowthOutcome::Ripe(item.tick));
        }
        rate = item.rate;
        generation += 1;
        let r = rate.value();
        if r > 0 {
            let remaining = MATURITY_UNITS - units;
            let eta = item.tick + remaining.div_ceil(r);
            queue.push(Reverse(QueueItem {
                tick: eta,
                kind: 0,
                version: generation,
                rate: GrowthRate::Stopped,
            }));
        }
    }

    let resumes = queue
        .iter()
        .any(|Reverse(it)| it.kind == 1 && it.rate.value() > 0);
    Ok(if rate.value() > 0 || resumes {
        GrowthOutcome::Pending
    } else {
        GrowthOutcome::Stopped
    })
}

/// Independent tick-by-tick reference oracle matching v1.5 Appendix A `reference()`.
pub fn reference_advance(
    changes: &[(u64, GrowthRate)],
    horizon: u64,
) -> Result<GrowthOutcome, CoreError> {
    let mut schedule = std::collections::BTreeMap::new();
    for &(at, rate) in changes {
        if schedule.insert(at, rate).is_some() {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "ambiguous schedule: duplicate tick",
            ));
        }
    }
    let mut units = 0u64;
    let mut rate = GrowthRate::Normal;
    for t in 0..=horizon {
        if units >= MATURITY_UNITS {
            return Ok(GrowthOutcome::Ripe(t));
        }
        if let Some(&new_rate) = schedule.get(&t) {
            rate = new_rate;
        }
        units += rate.value();
    }
    let pending = rate.value() > 0 || schedule.iter().any(|(&t, &r)| t > horizon && r.value() > 0);
    Ok(if pending {
        GrowthOutcome::Pending
    } else {
        GrowthOutcome::Stopped
    })
}
