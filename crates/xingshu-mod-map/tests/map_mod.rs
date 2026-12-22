use std::collections::BTreeSet;

use xingshu_core::{Coord3, EntityId, ModHost, NodeId, World, WorldConfig, WorldTick};
use xingshu_mod_map::{MapConstraints, MapEditorMod};

#[test]
fn map_constraints_enforce_bounds_blocked_nodes_capacity_and_routing() {
    let constraints = MapConstraints {
        bounds: Some((Coord3 { x: 0, y: 0, z: 0 }, Coord3 { x: 10, y: 10, z: 2 })),
        max_entities_per_node: Some(1),
        blocked_nodes: BTreeSet::from([NodeId(9)]),
    };
    let mut map = MapEditorMod::new(constraints);

    // Out-of-bounds rejected.
    assert!(
        map.add_node(NodeId(99), Coord3 { x: 11, y: 0, z: 0 })
            .is_err()
    );

    // Valid nodes and edges succeed.
    map.add_node(NodeId(1), Coord3 { x: 0, y: 0, z: 0 })
        .unwrap();
    map.add_node(NodeId(2), Coord3 { x: 5, y: 0, z: 0 })
        .unwrap();
    map.add_node(NodeId(9), Coord3 { x: 5, y: 5, z: 0 })
        .unwrap();
    map.connect(NodeId(1), NodeId(2), 5).unwrap();

    // Blocked node rejects placement.
    assert!(map.place_entity(EntityId(1), NodeId(9)).is_err());

    // Capacity 1 allows first entity, rejects second, allows moving first to node 2.
    map.place_entity(EntityId(1), NodeId(1)).unwrap();
    assert!(map.place_entity(EntityId(2), NodeId(1)).is_err());
    map.place_entity(EntityId(1), NodeId(2)).unwrap();
    // Node 1 is now free for entity 2.
    map.place_entity(EntityId(2), NodeId(1)).unwrap();

    // Closing edge breaks reachability cleanly.
    assert!(map.graph().is_reachable(NodeId(1), NodeId(2)));
    map.set_edge_open(NodeId(1), NodeId(2), false).unwrap();
    assert!(!map.graph().is_reachable(NodeId(1), NodeId(2)));

    let json = map.to_json();
    assert!(json.contains("\"nodes\":["));
    assert!(json.contains("\"open\":false"));

    // Attaches cleanly to `ModHost` without modifying core.
    let mut w = World::new_empty(WorldConfig::empty_default("map-world", 1));
    let mut host = ModHost::new();
    host.register(Box::new(map)).unwrap();
    host.finalize().unwrap();
    host.tick_all(WorldTick(1), &mut w).unwrap();
}

#[test]
fn unlimited_map_constraints_allow_large_coordinates_and_stacking() {
    let mut map = MapEditorMod::new(MapConstraints::unlimited());
    map.add_node(
        NodeId(1),
        Coord3 {
            x: 1_000_000,
            y: -500_000,
            z: 999,
        },
    )
    .unwrap();
    for id in 1..=5 {
        map.place_entity(EntityId(id), NodeId(1)).unwrap();
    }
    assert_eq!(map.graph().entity_node(EntityId(5)), Some(NodeId(1)));
}
