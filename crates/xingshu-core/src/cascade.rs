//! Bounded event cascade circuit-breaker (E32, R14).
//!
//! Tracks re-trigger depth and per-tick event budget so runaway reactive loops
//! are isolated cleanly without starving other actors or existing obligations.

use crate::error::{CoreError, ErrorCode};

/// Deterministic per-tick cascade budget tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CascadeGuard {
    pub max_depth: u32,
    pub max_events_per_tick: u32,
    current_tick: u64,
    events_in_tick: u32,
    tripped: bool,
}

impl CascadeGuard {
    pub fn new(max_depth: u32, max_events_per_tick: u32) -> Self {
        Self {
            max_depth,
            max_events_per_tick,
            current_tick: 0,
            events_in_tick: 0,
            tripped: false,
        }
    }

    pub fn is_tripped(&self) -> bool {
        self.tripped
    }

    /// Reset per-tick counters when the world advances to a new tick.
    /// Does NOT auto-clear an explicit trip until `reset_trip()` is called.
    pub fn on_tick(&mut self, tick: u64) {
        if tick != self.current_tick {
            self.current_tick = tick;
            self.events_in_tick = 0;
        }
    }

    /// Clear a tripped state once the operator/rule confirms recovery.
    pub fn reset_trip(&mut self) {
        self.tripped = false;
        self.events_in_tick = 0;
    }

    /// Validate whether a triggered cascade event at `depth` may proceed.
    /// Trips the breaker if depth or per-tick budget is exceeded.
    pub fn admit(&mut self, depth: u32) -> Result<(), CoreError> {
        if self.tripped {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "cascade breaker is tripped; recovery required",
            ));
        }
        if depth > self.max_depth {
            self.tripped = true;
            return Err(CoreError::new(
                ErrorCode::Overflow,
                format!("cascade depth limit exceeded: {depth} > {}", self.max_depth),
            ));
        }
        if self.events_in_tick >= self.max_events_per_tick {
            self.tripped = true;
            return Err(CoreError::new(
                ErrorCode::Overflow,
                format!(
                    "cascade per-tick budget exceeded: {} >= {}",
                    self.events_in_tick, self.max_events_per_tick
                ),
            ));
        }
        self.events_in_tick += 1;
        Ok(())
    }
}
