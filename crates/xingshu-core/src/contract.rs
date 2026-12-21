//! M2 contract verification and differential trace comparison (E20, R92).
//!
//! Provides invariant checks and deterministic first-difference localization
//! for comparing baseline and candidate/optimized event traces.

use crate::error::{CoreError, ErrorCode};
use crate::event::BusinessEvent;
use crate::world::World;

/// Minimal comparable projection of a committed business event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStep {
    pub event_seq: u64,
    pub world_tick: u64,
    pub reveal_tick: u64,
    pub actor_id: u64,
    pub request_id: String,
    pub kind: String,
    pub detail: String,
}

impl From<&BusinessEvent> for TraceStep {
    fn from(ev: &BusinessEvent) -> Self {
        Self {
            event_seq: ev.event_seq.0,
            world_tick: ev.world_tick.0,
            reveal_tick: ev.reveal_tick.0,
            actor_id: ev.actor_id.0,
            request_id: ev.request_id.0.clone(),
            kind: ev.kind.clone(),
            detail: ev.detail.clone(),
        }
    }
}

/// Describes the exact first divergence between a baseline and candidate trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceDiff {
    pub index: usize,
    pub reason: String,
    pub baseline: Option<TraceStep>,
    pub candidate: Option<TraceStep>,
}

/// Extract the authoritative business trace from a world.
pub fn extract_trace(world: &World) -> Vec<TraceStep> {
    world.events().iter().map(TraceStep::from).collect()
}

/// Compare two event traces and return the first divergence, if any (E20).
/// Detects duplicate deductions, missing events, reordering, and field tampering.
pub fn diff_traces(baseline: &[TraceStep], candidate: &[TraceStep]) -> Option<TraceDiff> {
    let common = baseline.len().min(candidate.len());
    for i in 0..common {
        let b = &baseline[i];
        let c = &candidate[i];
        if b != c {
            let reason = if b.event_seq != c.event_seq {
                format!(
                    "event_seq mismatch at index {i}: baseline={} candidate={}",
                    b.event_seq, c.event_seq
                )
            } else if b.world_tick != c.world_tick || b.reveal_tick != c.reveal_tick {
                format!(
                    "clock mismatch at index {i}: baseline=({},{}) candidate=({},{})",
                    b.world_tick, b.reveal_tick, c.world_tick, c.reveal_tick
                )
            } else if b.actor_id != c.actor_id || b.request_id != c.request_id {
                format!(
                    "identity mismatch at index {i}: baseline=({},{}) candidate=({},{})",
                    b.actor_id, b.request_id, c.actor_id, c.request_id
                )
            } else if b.kind != c.kind {
                format!(
                    "kind mismatch at index {i}: baseline={} candidate={}",
                    b.kind, c.kind
                )
            } else {
                format!(
                    "detail mismatch at index {i}: baseline='{}' candidate='{}'",
                    b.detail, c.detail
                )
            };
            return Some(TraceDiff {
                index: i,
                reason,
                baseline: Some(b.clone()),
                candidate: Some(c.clone()),
            });
        }
    }
    if baseline.len() != candidate.len() {
        let reason = if candidate.len() < baseline.len() {
            format!(
                "missing event at index {common}: baseline_len={} candidate_len={}",
                baseline.len(),
                candidate.len()
            )
        } else {
            format!(
                "extra/duplicate event at index {common}: baseline_len={} candidate_len={}",
                baseline.len(),
                candidate.len()
            )
        };
        return Some(TraceDiff {
            index: common,
            reason,
            baseline: baseline.get(common).cloned(),
            candidate: candidate.get(common).cloned(),
        });
    }
    None
}

/// Verify core world invariants:
/// 1. Resource ledger conservation and `reserved <= owned` (E16).
/// 2. Event sequence numbers are strictly contiguous starting at 1.
/// 3. Event world ticks are monotonically non-decreasing.
pub fn verify_world_invariants(world: &World) -> Result<(), CoreError> {
    world.ledger().verify_conservation()?;
    let mut prev_tick = 0u64;
    for (idx, ev) in world.events().iter().enumerate() {
        let expected_seq = (idx as u64) + 1;
        if ev.event_seq.0 != expected_seq {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "non-contiguous event_seq at index {idx}: expected {expected_seq}, got {}",
                    ev.event_seq.0
                ),
            ));
        }
        if ev.world_tick.0 < prev_tick {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "event world_tick went backwards at seq {}: {} < {prev_tick}",
                    ev.event_seq.0, ev.world_tick.0
                ),
            ));
        }
        prev_tick = ev.world_tick.0;
    }
    Ok(())
}
