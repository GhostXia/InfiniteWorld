//! Multi-layer MMO atlas supporting distinct integer scales (`meters_per_unit`)
//! and validated bidirectional cross-layer portals for multi-Agent collaboration.

use std::collections::{BTreeMap, BTreeSet};

use xingshu_core::{CoreError, ErrorCode, NodeId};

use crate::{MapConstraints, MapEditorMod};

/// Single map layer with its own namespace (`layer_id`) and canonical integer scale.
#[derive(Debug, Clone)]
pub struct MapLayer {
    pub layer_id: String,
    /// Canonical physical meters represented by 1 coordinate unit in this layer (must be > 0).
    pub meters_per_unit: u64,
    pub editor: MapEditorMod,
}

/// Directed cross-layer portal connecting `(from_layer, from_node)` to `(to_layer, to_node)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapPortal {
    pub name: String,
    pub from_layer: String,
    pub from_node: NodeId,
    pub to_layer: String,
    pub to_node: NodeId,
    /// Authoritative travel cost in canonical ticks.
    pub travel_cost: u64,
    pub open: bool,
}

/// Multi-layer atlas enforcing collaborative invariants across independent Agents.
#[derive(Debug, Clone, Default)]
pub struct WorldAtlas {
    pub root_layer: String,
    layers: BTreeMap<String, MapLayer>,
    portals: Vec<MapPortal>,
}

impl WorldAtlas {
    pub fn new(root_layer: impl Into<String>) -> Self {
        Self {
            root_layer: root_layer.into(),
            layers: BTreeMap::new(),
            portals: Vec::new(),
        }
    }

    pub fn add_layer(
        &mut self,
        layer_id: impl Into<String>,
        meters_per_unit: u64,
        constraints: MapConstraints,
    ) -> Result<&mut MapLayer, CoreError> {
        if meters_per_unit == 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "meters_per_unit must be > 0",
            ));
        }
        let id = layer_id.into();
        if self.layers.contains_key(&id) {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("layer '{id}' already exists"),
            ));
        }
        self.layers.insert(
            id.clone(),
            MapLayer {
                layer_id: id.clone(),
                meters_per_unit,
                editor: MapEditorMod::new(constraints),
            },
        );
        Ok(self.layers.get_mut(&id).expect("just inserted"))
    }

    pub fn layer_mut(&mut self, layer_id: &str) -> Option<&mut MapLayer> {
        self.layers.get_mut(layer_id)
    }

    pub fn layer(&self, layer_id: &str) -> Option<&MapLayer> {
        self.layers.get(layer_id)
    }

    pub fn add_portal(&mut self, portal: MapPortal) {
        self.portals.push(portal);
    }

    /// Convenience helper registering both `a -> b` and `b -> a` with identical cost.
    pub fn add_bidirectional_portal(
        &mut self,
        name: impl Into<String>,
        layer_a: impl Into<String>,
        node_a: NodeId,
        layer_b: impl Into<String>,
        node_b: NodeId,
        travel_cost: u64,
    ) {
        let name = name.into();
        let la = layer_a.into();
        let lb = layer_b.into();
        self.portals.push(MapPortal {
            name: format!("{name}_fwd"),
            from_layer: la.clone(),
            from_node: node_a,
            to_layer: lb.clone(),
            to_node: node_b,
            travel_cost,
            open: true,
        });
        self.portals.push(MapPortal {
            name: format!("{name}_rev"),
            from_layer: lb,
            from_node: node_b,
            to_layer: la,
            to_node: node_a,
            travel_cost,
            open: true,
        });
    }

    /// Validate multi-agent atlas integrity:
    /// 1. Root layer exists.
    /// 2. Every portal's endpoints exist in their respective layers.
    /// 3. Every portal has a matching reverse portal (no one-way traps).
    /// 4. Every non-root layer has at least one incoming portal (no island towns).
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.layers.contains_key(&self.root_layer) {
            return Err(CoreError::new(
                ErrorCode::UnknownEntity,
                format!("root layer '{}' not found", self.root_layer),
            ));
        }

        let mut links: BTreeSet<(&str, NodeId, &str, NodeId)> = BTreeSet::new();
        let mut reachable_layers: BTreeSet<&str> = BTreeSet::new();
        reachable_layers.insert(self.root_layer.as_str());

        for p in &self.portals {
            let from_layer = self.layers.get(&p.from_layer).ok_or_else(|| {
                CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!(
                        "portal '{}' references missing from_layer '{}'",
                        p.name, p.from_layer
                    ),
                )
            })?;
            let to_layer = self.layers.get(&p.to_layer).ok_or_else(|| {
                CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!(
                        "portal '{}' references missing to_layer '{}'",
                        p.name, p.to_layer
                    ),
                )
            })?;
            if from_layer.editor.graph().coord(p.from_node).is_none() {
                return Err(CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!(
                        "portal '{}' missing from_node {} in layer '{}'",
                        p.name, p.from_node.0, p.from_layer
                    ),
                ));
            }
            if to_layer.editor.graph().coord(p.to_node).is_none() {
                return Err(CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!(
                        "portal '{}' missing to_node {} in layer '{}'",
                        p.name, p.to_node.0, p.to_layer
                    ),
                ));
            }
            links.insert((
                p.from_layer.as_str(),
                p.from_node,
                p.to_layer.as_str(),
                p.to_node,
            ));
            if p.open {
                reachable_layers.insert(p.to_layer.as_str());
            }
        }

        for p in &self.portals {
            let rev = (
                p.to_layer.as_str(),
                p.to_node,
                p.from_layer.as_str(),
                p.from_node,
            );
            if !links.contains(&rev) {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "one-way orphan portal '{}': missing reverse link ({}, {}) -> ({}, {})",
                        p.name, p.to_layer, p.to_node.0, p.from_layer, p.from_node.0
                    ),
                ));
            }
        }

        for layer_id in self.layers.keys() {
            if !reachable_layers.contains(layer_id.as_str()) {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("isolated island layer '{layer_id}' has no incoming open portal"),
                ));
            }
        }
        Ok(())
    }

    /// Export atlas layer scales and portals as JSON for code clients and 2D/3D UIs.
    pub fn to_json(&self) -> String {
        let layers = self
            .layers
            .values()
            .map(|l| {
                format!(
                    "{{\"layer_id\":\"{}\",\"meters_per_unit\":{},\"map\":{}}}",
                    l.layer_id,
                    l.meters_per_unit,
                    l.editor.to_json()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let portals = self
            .portals
            .iter()
            .map(|p| {
                format!(
                    "{{\"name\":\"{}\",\"from_layer\":\"{}\",\"from_node\":{},\"to_layer\":\"{}\",\"to_node\":{},\"travel_cost\":{},\"open\":{}}}",
                    p.name,
                    p.from_layer,
                    p.from_node.0,
                    p.to_layer,
                    p.to_node.0,
                    p.travel_cost,
                    p.open
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"root_layer\":\"{}\",\"layers\":[{layers}],\"portals\":[{portals}]}}",
            self.root_layer
        )
    }
}
