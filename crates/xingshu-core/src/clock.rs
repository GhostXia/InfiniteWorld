use crate::error::{CoreError, ErrorCode};

/// Discrete authoritative world time (abstract integer ticks, unit defined by ruleset).
/// Distinct from wall clock time and monotonic measurement clocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct WorldTick(pub u64);

/// Lawful reveal time at which an actor is permitted to learn about a fact/event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct RevealTick(pub u64);

/// Wall clock timestamp used strictly for external diagnostics. Excluded from state digests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct WallTimeMs(pub u64);

impl WorldTick {
    pub fn checked_add(self, delta: u64) -> Result<Self, CoreError> {
        self.0
            .checked_add(delta)
            .map(WorldTick)
            .ok_or_else(|| CoreError::new(ErrorCode::Overflow, "world tick overflow"))
    }
}
