//! Deterministic spatial coordinates and graph topology primitives (R42).
//!
//! Uses pure integer coordinates and sorted `BTreeMap` adjacency lists so
//! connectivity, distances, and shortest paths are completely deterministic across
//! platforms without floating-point drift (D4).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

use crate::error::{CoreError, ErrorCode};
use crate::id::EntityId;

/// Opaque topological node identifier (plot, room, relay junction, tile, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u64);

/// Integer 3D coordinate usable by both 2D (`z = 0`) and 3D custom UIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Coord3 {
    pub x: i64,
    pub y: i64,
    pub z: i64,
}

impl Coord3 {
    pub fn manhattan(self, other: Self) -> u64 {
        self.x.abs_diff(other.x) + self.y.abs_diff(other.y) + self.z.abs_diff(other.z)
    }
}

/// Directed edge with non-negative travel/flow cost and open/blocked state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub to: NodeId,
    pub cost: u64,
    pub open: bool,
}

/// Deterministic spatial topology graph tracking node positions, edges, and entity placement.
#[derive(Debug, Clone, Default)]
pub struct TopologyGraph {
    nodes: BTreeMap<NodeId, Coord3>,
    edges: BTreeMap<NodeId, Vec<Edge>>,
    placements: BTreeMap<EntityId, NodeId>,
}

impl TopologyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_node(&mut self, id: NodeId, coord: Coord3) -> Result<(), CoreError> {
        if self.nodes.contains_key(&id) {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("node {} already exists", id.0),
            ));
        }
        self.nodes.insert(id, coord);
        self.edges.entry(id).or_default();
        Ok(())
    }

    pub fn coord(&self, id: NodeId) -> Option<Coord3> {
        self.nodes.get(&id).copied()
    }

    pub fn connect(&mut self, from: NodeId, to: NodeId, cost: u64) -> Result<(), CoreError> {
        if !self.nodes.contains_key(&from) || !self.nodes.contains_key(&to) {
            return Err(CoreError::new(
                ErrorCode::UnknownEntity,
                format!("cannot connect missing node {} -> {}", from.0, to.0),
            ));
        }
        let list = self.edges.entry(from).or_default();
        if let Some(existing) = list.iter_mut().find(|e| e.to == to) {
            existing.cost = cost;
            existing.open = true;
        } else {
            list.push(Edge {
                to,
                cost,
                open: true,
            });
            list.sort_by_key(|e| e.to);
        }
        Ok(())
    }

    /// Open or block an existing edge (e.g., canal cut / bridge repair / firewall toggle).
    pub fn set_edge_open(&mut self, from: NodeId, to: NodeId, open: bool) -> Result<(), CoreError> {
        let edge = self
            .edges
            .get_mut(&from)
            .and_then(|list| list.iter_mut().find(|e| e.to == to))
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!("edge {} -> {} not found", from.0, to.0),
                )
            })?;
        edge.open = open;
        Ok(())
    }

    pub fn place_entity(&mut self, entity: EntityId, node: NodeId) -> Result<(), CoreError> {
        if !self.nodes.contains_key(&node) {
            return Err(CoreError::new(
                ErrorCode::UnknownEntity,
                format!(
                    "cannot place entity {} on missing node {}",
                    entity.0, node.0
                ),
            ));
        }
        self.placements.insert(entity, node);
        Ok(())
    }

    pub fn entity_node(&self, entity: EntityId) -> Option<NodeId> {
        self.placements.get(&entity).copied()
    }

    /// Deterministic BFS reachability over currently open edges.
    pub fn is_reachable(&self, start: NodeId, target: NodeId) -> bool {
        if !self.nodes.contains_key(&start) || !self.nodes.contains_key(&target) {
            return false;
        }
        let mut visited = BTreeSet::new();
        let mut q = VecDeque::new();
        visited.insert(start);
        q.push_back(start);
        while let Some(cur) = q.pop_front() {
            if cur == target {
                return true;
            }
            if let Some(adj) = self.edges.get(&cur) {
                for e in adj {
                    if e.open && visited.insert(e.to) {
                        q.push_back(e.to);
                    }
                }
            }
        }
        false
    }

    /// Deterministic Dijkstra shortest-path cost over open edges.
    /// Ties break strictly by `(cost, node_id)`.
    pub fn shortest_cost(&self, start: NodeId, target: NodeId) -> Option<u64> {
        if !self.nodes.contains_key(&start) || !self.nodes.contains_key(&target) {
            return None;
        }
        let mut dist: BTreeMap<NodeId, u64> = BTreeMap::new();
        let mut heap: BinaryHeap<Reverse<(u64, NodeId)>> = BinaryHeap::new();
        dist.insert(start, 0);
        heap.push(Reverse((0, start)));

        while let Some(Reverse((cost, cur))) = heap.pop() {
            if cur == target {
                return Some(cost);
            }
            if dist.get(&cur).copied().is_some_and(|best| cost > best) {
                continue;
            }
            if let Some(adj) = self.edges.get(&cur) {
                for e in adj {
                    if !e.open {
                        continue;
                    }
                    let next = cost.saturating_add(e.cost);
                    if dist.get(&e.to).copied().is_none_or(|best| next < best) {
                        dist.insert(e.to, next);
                        heap.push(Reverse((next, e.to)));
                    }
                }
            }
        }
        None
    }
}
