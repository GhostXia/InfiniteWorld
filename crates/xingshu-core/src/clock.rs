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

/// Bridges external wall-clock observations to discrete authoritative world ticks (E17).
///
/// - Rejects/clamps wall-clock rollback so already-settled ticks never repeat.
/// - Caps per-update catch-up so long hibernation advances in bounded segments
///   preserving mid-course intervention windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeBridge {
    pub tick_duration_ms: u64,
    pub max_catchup_ticks: u64,
    last_wall_ms: u64,
    remainder_ms: u64,
}

impl TimeBridge {
    pub fn new(tick_duration_ms: u64, max_catchup_ticks: u64, start_wall_ms: u64) -> Self {
        Self {
            tick_duration_ms: tick_duration_ms.max(1),
            max_catchup_ticks: max_catchup_ticks.max(1),
            last_wall_ms: start_wall_ms,
            remainder_ms: 0,
        }
    }

    /// Given a newly observed wall time, return `(ticks_to_advance, rollback_detected)`.
    pub fn poll(&mut self, observed_wall_ms: u64) -> (u64, bool) {
        if observed_wall_ms < self.last_wall_ms {
            // Clock rolled back: never decrement ticks or re-settle past intervals.
            return (0, true);
        }
        let elapsed = observed_wall_ms - self.last_wall_ms;
        self.last_wall_ms = observed_wall_ms;
        let total = self.remainder_ms.saturating_add(elapsed);
        let raw_ticks = total / self.tick_duration_ms;
        if raw_ticks > self.max_catchup_ticks {
            // Advance only up to the segment cap; drop excess remainder? No: preserve
            // the wall-clock boundary cleanly so next poll doesn't burst infinitely.
            self.remainder_ms = 0;
            (self.max_catchup_ticks, false)
        } else {
            self.remainder_ms = total % self.tick_duration_ms;
            (raw_ticks, false)
        }
    }
}
