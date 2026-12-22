use xingshu_core::{Coord3, NodeId};
use xingshu_mod_map::{MapConstraints, MapPortal, WorldAtlas};

#[test]
fn multi_agent_atlas_validates_scales_node_ids_and_portals() {
    let mut atlas = WorldAtlas::new("world");

    // Reject zero scale.
    assert!(
        atlas
            .add_layer("bad", 0, MapConstraints::unlimited())
            .is_err()
    );

    // Agent 1 builds "world" layer (1 unit = 1000m) using NodeId(1).
    let world = atlas
        .add_layer("world", 1000, MapConstraints::unlimited())
        .unwrap();
    world
        .editor
        .add_node(NodeId(1), Coord3 { x: 5, y: 8, z: 0 })
        .unwrap();

    // Agent 2 builds "town_north" layer (1 unit = 1m) ALSO using NodeId(1) — zero collision!
    let town = atlas
        .add_layer("town_north", 1, MapConstraints::unlimited())
        .unwrap();
    town.editor
        .add_node(NodeId(1), Coord3 { x: 0, y: 0, z: 0 })
        .unwrap();
    town.editor
        .add_node(NodeId(2), Coord3 { x: 120, y: 0, z: 0 })
        .unwrap();
    town.editor.connect(NodeId(1), NodeId(2), 120).unwrap();

    // Before portal: town_north is an isolated island -> rejected.
    assert!(atlas.validate().is_err());

    // Add valid bidirectional portal between world:1 and town_north:1.
    atlas.add_bidirectional_portal("north_gate", "world", NodeId(1), "town_north", NodeId(1), 5);
    atlas.validate().unwrap();

    let json = atlas.to_json();
    assert!(json.contains("\"meters_per_unit\":1000"));
    assert!(json.contains("\"meters_per_unit\":1"));
    assert!(json.contains("\"north_gate_fwd\""));

    // One-way orphan portal -> rejected.
    let mut orphan = atlas.clone();
    orphan.add_portal(MapPortal {
        name: "one_way_trap".into(),
        from_layer: "world".into(),
        from_node: NodeId(1),
        to_layer: "town_north".into(),
        to_node: NodeId(2),
        travel_cost: 5,
        open: true,
    });
    assert!(orphan.validate().is_err());

    // Portal pointing to non-existent node -> rejected.
    let mut missing_node = atlas;
    missing_node.add_bidirectional_portal(
        "broken",
        "world",
        NodeId(1),
        "town_north",
        NodeId(999),
        5,
    );
    assert!(missing_node.validate().is_err());
}
