//! Lightweight deterministic integer flow / diffusion pack (R34, R61).
//!
//! Models water, pressure, heat, power, or toxin propagation across discrete
//! graph nodes using pure integer conservation (zero floating-point drift, D4).
//! Completely decoupled from `xingshu-core` (E18).

use std::collections::BTreeMap;

use xingshu_core::NodeId;

/// Directed flow pipe with capacity limit and open/closed valve state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pipe {
    pub from: NodeId,
    pub to: NodeId,
    pub capacity: u64,
    pub open: bool,
}

/// Discrete conserving flow field over integer node levels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowField {
    levels: BTreeMap<NodeId, u64>,
    pipes: Vec<Pipe>,
}

impl FlowField {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_level(&mut self, node: NodeId, amount: u64) {
        self.levels.insert(node, amount);
    }

    pub fn level(&self, node: NodeId) -> u64 {
        self.levels.get(&node).copied().unwrap_or(0)
    }

    pub fn total_mass(&self) -> u64 {
        self.levels.values().copied().sum()
    }

    pub fn add_pipe(&mut self, from: NodeId, to: NodeId, capacity: u64, open: bool) {
        self.pipes.push(Pipe {
            from,
            to,
            capacity,
            open,
        });
        self.pipes.sort_by_key(|p| (p.from, p.to));
    }

    pub fn set_pipe_open(&mut self, from: NodeId, to: NodeId, open: bool) {
        for p in &mut self.pipes {
            if p.from == from && p.to == to {
                p.open = open;
            }
        }
    }

    /// Execute one deterministic, strictly mass-conserving equalization step.
    ///
    /// For each open pipe `(u -> v)` where `level(u) > level(v)`, transfers
    /// `min((level(u) - level(v)) / 2, capacity)` from `u` to `v`.
    pub fn step(&mut self) {
        let mut next = self.levels.clone();
        for pipe in &self.pipes {
            if !pipe.open {
                continue;
            }
            let src = next.get(&pipe.from).copied().unwrap_or(0);
            let dst = next.get(&pipe.to).copied().unwrap_or(0);
            if src > dst {
                let flow = ((src - dst) / 2).min(pipe.capacity);
                if flow > 0 {
                    *next.entry(pipe.from).or_insert(0) -= flow;
                    *next.entry(pipe.to).or_insert(0) += flow;
                }
            }
        }
        debug_assert_eq!(
            self.total_mass(),
            next.values().copied().sum::<u64>(),
            "flow step must strictly conserve mass"
        );
        self.levels = next;
    }
}
