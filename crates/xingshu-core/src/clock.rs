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
    /// Legacy compatibility constructor clamping `0` inputs to `1`.
    /// Prefer [`Self::try_new`] when explicit rejection of `0` is desired.
    pub fn new(tick_duration_ms: u64, max_catchup_ticks: u64, start_wall_ms: u64) -> Self {
        Self {
            tick_duration_ms: tick_duration_ms.max(1),
            max_catchup_ticks: max_catchup_ticks.max(1),
            last_wall_ms: start_wall_ms,
            remainder_ms: 0,
        }
    }

    /// Strict constructor rejecting zero `tick_duration_ms` or `max_catchup_ticks`.
    pub fn try_new(
        tick_duration_ms: u64,
        max_catchup_ticks: u64,
        start_wall_ms: u64,
    ) -> Result<Self, CoreError> {
        if tick_duration_ms == 0 || max_catchup_ticks == 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "tick_duration_ms and max_catchup_ticks must be >= 1",
            ));
        }
        Ok(Self {
            tick_duration_ms,
            max_catchup_ticks,
            last_wall_ms: start_wall_ms,
            remainder_ms: 0,
        })
    }

    /// Explicitly drop any unconsumed offline catch-up backlog and jump the cursor to `observed_wall_ms`.
    pub fn discard_pending_catchup(&mut self, observed_wall_ms: u64) {
        if observed_wall_ms > self.last_wall_ms {
            self.last_wall_ms = observed_wall_ms;
        }
        self.remainder_ms = 0;
    }

    /// Given a newly observed wall time, return `(ticks_to_advance, rollback_detected)`.
    ///
    /// When elapsed time exceeds `max_catchup_ticks`, only one bounded segment is consumed
    /// and `last_wall_ms` advances strictly by that segment so subsequent polls catch up
    /// without silently dropping offline time.
    pub fn poll(&mut self, observed_wall_ms: u64) -> (u64, bool) {
        if observed_wall_ms < self.last_wall_ms {
            // Clock rolled back: never decrement ticks or re-settle past intervals.
            return (0, true);
        }
        let elapsed = observed_wall_ms - self.last_wall_ms;
        let total = self.remainder_ms.saturating_add(elapsed);
        let raw_ticks = total / self.tick_duration_ms;
        if raw_ticks > self.max_catchup_ticks {
            let consumed_ms = self.max_catchup_ticks.saturating_mul(self.tick_duration_ms);
            if consumed_ms >= self.remainder_ms {
                self.last_wall_ms = self
                    .last_wall_ms
                    .saturating_add(consumed_ms - self.remainder_ms);
                self.remainder_ms = 0;
            } else {
                self.remainder_ms -= consumed_ms;
            }
            (self.max_catchup_ticks, false)
        } else {
            self.last_wall_ms = observed_wall_ms;
            self.remainder_ms = total % self.tick_duration_ms;
            (raw_ticks, false)
        }
    }
}
