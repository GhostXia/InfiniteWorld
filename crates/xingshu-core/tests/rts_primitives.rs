use xingshu_core::{
    ActorId, CanonicalHasher, CellKey, Coord3, EntityId, FogMemory, SpatialGrid, VisibilityState,
    WorldTick,
};

#[test]
fn spatial_grid_handles_negative_coords_moves_and_radius_queries() {
    assert!(SpatialGrid::new(0).is_err());
    assert!(SpatialGrid::new(-5).is_err());

    let mut grid = SpatialGrid::new(10).unwrap();
    // Negative coordinate Euclidean cell division: -1 belongs to cell -1, not 0.
    assert_eq!(
        grid.cell_for(Coord3 { x: -1, y: 0, z: 0 }),
        CellKey {
            cx: -1,
            cy: 0,
            cz: 0
        }
    );

    grid.upsert(EntityId(1), Coord3 { x: -2, y: 0, z: 0 });
    grid.upsert(EntityId(2), Coord3 { x: 2, y: 2, z: 0 });
    grid.upsert(EntityId(3), Coord3 { x: 25, y: 0, z: 0 });

    assert_eq!(
        grid.query_radius_chebyshev(Coord3 { x: 0, y: 0, z: 0 }, 3),
        vec![EntityId(1), EntityId(2)]
    );
    assert_eq!(
        grid.query_radius_manhattan(Coord3 { x: 0, y: 0, z: 0 }, 3),
        vec![EntityId(1)]
    );

    let mut h1 = CanonicalHasher::new();
    grid.hash_into(&mut h1);

    // Move EntityId(3) near origin and remove EntityId(1).
    grid.upsert(EntityId(3), Coord3 { x: 1, y: 1, z: 0 });
    grid.remove(EntityId(1));

    assert_eq!(
        grid.entities_in_cell(CellKey {
            cx: -1,
            cy: 0,
            cz: 0
        }),
        Vec::<EntityId>::new()
    );
    assert_eq!(
        grid.query_radius_manhattan(Coord3 { x: 0, y: 0, z: 0 }, 3),
        vec![EntityId(3)]
    );

    let mut h2 = CanonicalHasher::new();
    grid.hash_into(&mut h2);
    assert_ne!(h1.finalize_hex(), h2.finalize_hex());
}

#[test]
fn fog_memory_tracks_three_states_and_isolates_actors() {
    let mut fog = FogMemory::new();
    let scout = ActorId(1);
    let rival = ActorId(2);
    let enemy_base = EntityId(99);
    let pos = Coord3 {
        x: 120,
        y: -40,
        z: 0,
    };

    assert_eq!(fog.state_of(scout, enemy_base), VisibilityState::Unexplored);
    assert_eq!(fog.state_of(rival, enemy_base), VisibilityState::Unexplored);

    fog.mark_visible(scout, enemy_base, pos, "barracks_lvl1", WorldTick(10));
    assert_eq!(fog.state_of(rival, enemy_base), VisibilityState::Unexplored);
    match fog.state_of(scout, enemy_base) {
        VisibilityState::Visible(rec) => {
            assert_eq!(rec.last_seen_tick, WorldTick(10));
            assert_eq!(rec.last_pos, pos);
            assert_eq!(rec.summary, "barracks_lvl1");
        }
        other => panic!("expected Visible, got {other:?}"),
    }

    // Leaving sight preserves stale memory snapshot.
    fog.mark_lost_sight(scout, enemy_base);
    match fog.state_of(scout, enemy_base) {
        VisibilityState::ExploredStale(rec) => {
            assert_eq!(rec.last_seen_tick, WorldTick(10));
            assert_eq!(rec.summary, "barracks_lvl1");
        }
        other => panic!("expected ExploredStale, got {other:?}"),
    }

    assert_eq!(fog.known_entities(scout).len(), 1);
    assert!(fog.known_entities(rival).is_empty());

    // Digest changes when state is forgotten.
    let mut h1 = CanonicalHasher::new();
    fog.hash_into(&mut h1);
    fog.forget(scout, enemy_base);
    assert_eq!(fog.state_of(scout, enemy_base), VisibilityState::Unexplored);
    let mut h2 = CanonicalHasher::new();
    fog.hash_into(&mut h2);
    assert_ne!(h1.finalize_hex(), h2.finalize_hex());
}
