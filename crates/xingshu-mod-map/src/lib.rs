//! Optional headless map editor & spatial constraint Mod (zero changes to `xingshu-core`).
//!
//! Wraps `xingshu_core::TopologyGraph` with optional, owner-configurable constraints
//! (bounding box, blocked nodes, per-node entity capacity) and exports a plain JSON
//! representation usable by any 2D/3D frontend or external editor.

pub mod atlas;

pub use atlas::{MapLayer, MapPortal, WorldAtlas};

use std::collections::{BTreeMap, BTreeSet};

use xingshu_core::{
    Coord3, CoreError, EntityId, ErrorCode, ModModule, NodeId, PackManifest, TopologyGraph, World,
    WorldTick,
};

/// Optional spatial constraints (`None` = unconstrained / infinite world).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapConstraints {
    /// Inclusive `(min, max)` integer coordinate bounds.
    pub bounds: Option<(Coord3, Coord3)>,
    /// Maximum number of entities allowed simultaneously on one node.
    pub max_entities_per_node: Option<usize>,
    /// Nodes where entity placement is forbidden (walls, abyss, restricted zones).
    pub blocked_nodes: BTreeSet<NodeId>,
}

impl MapConstraints {
    pub fn unlimited() -> Self {
        Self::default()
    }

    fn allows_coord(&self, c: Coord3) -> bool {
        match self.bounds {
            None => true,
            Some((min, max)) => {
                c.x >= min.x
                    && c.x <= max.x
                    && c.y >= min.y
                    && c.y <= max.y
                    && c.z >= min.z
                    && c.z <= max.z
            }
        }
    }
}

/// Headless map editor Mod managing topology, optional constraints, and JSON export.
#[derive(Debug, Clone)]
pub struct MapEditorMod {
    pub constraints: MapConstraints,
    graph: TopologyGraph,
    node_list: Vec<NodeId>,
    edge_list: Vec<(NodeId, NodeId, u64, bool)>,
    node_occupants: BTreeMap<NodeId, BTreeSet<EntityId>>,
}

impl MapEditorMod {
    pub fn new(constraints: MapConstraints) -> Self {
        Self {
            constraints,
            graph: TopologyGraph::new(),
            node_list: Vec::new(),
            edge_list: Vec::new(),
            node_occupants: BTreeMap::new(),
        }
    }

    pub fn graph(&self) -> &TopologyGraph {
        &self.graph
    }

    pub fn add_node(&mut self, id: NodeId, coord: Coord3) -> Result<(), CoreError> {
        if !self.constraints.allows_coord(coord) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "node {} coord ({},{},{}) outside map bounds",
                    id.0, coord.x, coord.y, coord.z
                ),
            ));
        }
        self.graph.add_node(id, coord)?;
        self.node_list.push(id);
        self.node_list.sort();
        Ok(())
    }

    pub fn connect(&mut self, from: NodeId, to: NodeId, cost: u64) -> Result<(), CoreError> {
        self.graph.connect(from, to, cost)?;
        if let Some(e) = self
            .edge_list
            .iter_mut()
            .find(|(f, t, _, _)| *f == from && *t == to)
        {
            e.2 = cost;
            e.3 = true;
        } else {
            self.edge_list.push((from, to, cost, true));
            self.edge_list.sort_by_key(|&(f, t, _, _)| (f, t));
        }
        Ok(())
    }

    pub fn set_edge_open(&mut self, from: NodeId, to: NodeId, open: bool) -> Result<(), CoreError> {
        self.graph.set_edge_open(from, to, open)?;
        if let Some(e) = self
            .edge_list
            .iter_mut()
            .find(|(f, t, _, _)| *f == from && *t == to)
        {
            e.3 = open;
        }
        Ok(())
    }

    /// Place or move `entity` onto `node`, enforcing blocked-node and capacity constraints.
    pub fn place_entity(&mut self, entity: EntityId, node: NodeId) -> Result<(), CoreError> {
        if self.constraints.blocked_nodes.contains(&node) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("node {} is blocked by map constraints", node.0),
            ));
        }
        let already_here = self.graph.entity_node(entity) == Some(node);
        if !already_here
            && let Some(cap) = self.constraints.max_entities_per_node
            && self.node_occupants.get(&node).map_or(0, BTreeSet::len) >= cap
        {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                format!("node {} reached entity capacity {cap}", node.0),
            ));
        }
        let prev = self.graph.entity_node(entity);
        self.graph.place_entity(entity, node)?;
        if let Some(old_node) = prev
            && let Some(set) = self.node_occupants.get_mut(&old_node)
        {
            set.remove(&entity);
        }
        self.node_occupants.entry(node).or_default().insert(entity);
        Ok(())
    }

    /// Export map nodes, edges, and placements as plain JSON for any 2D/3D editor or UI.
    pub fn to_json(&self) -> String {
        let nodes = self
            .node_list
            .iter()
            .filter_map(|&id| {
                self.graph.coord(id).map(|c| {
                    format!(
                        "{{\"id\":{},\"x\":{},\"y\":{},\"z\":{}}}",
                        id.0, c.x, c.y, c.z
                    )
                })
            })
            .collect::<Vec<_>>()
            .join(",");
        let edges = self
            .edge_list
            .iter()
            .map(|&(f, t, cost, open)| {
                format!(
                    "{{\"from\":{},\"to\":{},\"cost\":{cost},\"open\":{open}}}",
                    f.0, t.0
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"nodes\":[{nodes}],\"edges\":[{edges}]}}")
    }
}

impl ModModule for MapEditorMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "map_editor".into(),
            version: "0.1.0".into(),
            exports: vec!["map_topology".into()],
            ..Default::default()
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }
}
