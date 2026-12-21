use xingshu_core::{Coord3, EntityId, NodeId, TopologyGraph};

#[test]
fn r42_space_connectivity_block_and_shortest_path() {
    let mut g = TopologyGraph::new();
    let (n1, n2, n3, n4) = (NodeId(1), NodeId(2), NodeId(3), NodeId(4));
    g.add_node(n1, Coord3 { x: 0, y: 0, z: 0 }).unwrap();
    g.add_node(n2, Coord3 { x: 1, y: 0, z: 0 }).unwrap();
    g.add_node(n3, Coord3 { x: 2, y: 0, z: 0 }).unwrap();
    g.add_node(n4, Coord3 { x: 1, y: 2, z: 0 }).unwrap();

    assert_eq!(g.coord(n1).unwrap().manhattan(g.coord(n4).unwrap()), 3);

    // Direct fast route: 1 -> 2 -> 3 (cost 2 + 2 = 4).
    // Detour route: 1 -> 4 -> 3 (cost 5 + 5 = 10).
    g.connect(n1, n2, 2).unwrap();
    g.connect(n2, n3, 2).unwrap();
    g.connect(n1, n4, 5).unwrap();
    g.connect(n4, n3, 5).unwrap();

    g.place_entity(EntityId(10), n1).unwrap();
    assert_eq!(g.entity_node(EntityId(10)), Some(n1));
    assert_eq!(g.shortest_cost(n1, n3), Some(4));

    // Cut primary edge -> reroutes deterministically via detour (10).
    g.set_edge_open(n1, n2, false).unwrap();
    assert!(g.is_reachable(n1, n3));
    assert_eq!(g.shortest_cost(n1, n3), Some(10));

    // Cut detour -> unreachable.
    g.set_edge_open(n1, n4, false).unwrap();
    assert!(!g.is_reachable(n1, n3));
    assert_eq!(g.shortest_cost(n1, n3), None);
}
