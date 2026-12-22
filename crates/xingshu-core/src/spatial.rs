//! Deterministic pure-integer spatial cell bucketing over [`Coord3`].
//!
//! Designed for RTS/MMO proximity, vision, AOE, and flow-field candidate queries
//! without floating-point math or O(N^2) full-world scans.

use std::collections::{BTreeMap, BTreeSet};

use crate::digest::CanonicalHasher;
use crate::error::{CoreError, ErrorCode};
use crate::id::EntityId;
use crate::space::Coord3;

/// Integer cell coordinate computed via Euclidean division (`div_euclid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CellKey {
    pub cx: i64,
    pub cy: i64,
    pub cz: i64,
}

/// Deterministic uniform spatial grid keyed by pure-integer [`CellKey`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpatialGrid {
    cell_size: i64,
    positions: BTreeMap<EntityId, Coord3>,
    cells: BTreeMap<CellKey, BTreeSet<EntityId>>,
}

impl SpatialGrid {
    pub fn new(cell_size: i64) -> Result<Self, CoreError> {
        if cell_size <= 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "cell_size must be positive",
            ));
        }
        Ok(Self {
            cell_size,
            positions: BTreeMap::new(),
            cells: BTreeMap::new(),
        })
    }

    pub fn cell_size(&self) -> i64 {
        self.cell_size
    }

    pub fn len(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn cell_for(&self, pos: Coord3) -> CellKey {
        CellKey {
            cx: pos.x.div_euclid(self.cell_size),
            cy: pos.y.div_euclid(self.cell_size),
            cz: pos.z.div_euclid(self.cell_size),
        }
    }

    pub fn position_of(&self, entity_id: EntityId) -> Option<Coord3> {
        self.positions.get(&entity_id).copied()
    }

    /// Insert or move an entity to `pos`, updating cell membership cleanly.
    pub fn upsert(&mut self, entity_id: EntityId, pos: Coord3) {
        let new_cell = self.cell_for(pos);
        if let Some(old_pos) = self.positions.insert(entity_id, pos) {
            let old_cell = self.cell_for(old_pos);
            if old_cell != new_cell {
                self.remove_from_cell(old_cell, entity_id);
            }
        }
        self.cells.entry(new_cell).or_default().insert(entity_id);
    }

    pub fn remove(&mut self, entity_id: EntityId) -> Option<Coord3> {
        let old_pos = self.positions.remove(&entity_id)?;
        let old_cell = self.cell_for(old_pos);
        self.remove_from_cell(old_cell, entity_id);
        Some(old_pos)
    }

    fn remove_from_cell(&mut self, cell: CellKey, entity_id: EntityId) {
        if let Some(bucket) = self.cells.get_mut(&cell) {
            bucket.remove(&entity_id);
            if bucket.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }

    /// Return entities currently inside `cell`, sorted by [`EntityId`].
    pub fn entities_in_cell(&self, cell: CellKey) -> Vec<EntityId> {
        self.cells
            .get(&cell)
            .map(|b| b.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Deterministically return all entities within the inclusive integer box `[min, max]`.
    pub fn query_aabb(&self, min: Coord3, max: Coord3) -> Vec<EntityId> {
        if min.x > max.x || min.y > max.y || min.z > max.z {
            return Vec::new();
        }
        let cmin = self.cell_for(min);
        let cmax = self.cell_for(max);
        let mut found = BTreeSet::new();
        for cx in cmin.cx..=cmax.cx {
            for cy in cmin.cy..=cmax.cy {
                for cz in cmin.cz..=cmax.cz {
                    if let Some(bucket) = self.cells.get(&CellKey { cx, cy, cz }) {
                        for &eid in bucket {
                            if let Some(p) = self.positions.get(&eid)
                                && p.x >= min.x
                                && p.x <= max.x
                                && p.y >= min.y
                                && p.y <= max.y
                                && p.z >= min.z
                                && p.z <= max.z
                            {
                                found.insert(eid);
                            }
                        }
                    }
                }
            }
        }
        found.into_iter().collect()
    }

    /// Deterministically return all entities within Chebyshev radius `r` (`max(|dx|,|dy|,|dz|) <= r`).
    pub fn query_radius_chebyshev(&self, center: Coord3, radius: u64) -> Vec<EntityId> {
        let r = radius.min(i64::MAX as u64) as i64;
        let min = Coord3 {
            x: center.x.saturating_sub(r),
            y: center.y.saturating_sub(r),
            z: center.z.saturating_sub(r),
        };
        let max = Coord3 {
            x: center.x.saturating_add(r),
            y: center.y.saturating_add(r),
            z: center.z.saturating_add(r),
        };
        self.query_aabb(min, max)
    }

    /// Deterministically return all entities within Manhattan radius `r` (`|dx|+|dy|+|dz| <= r`).
    pub fn query_radius_manhattan(&self, center: Coord3, radius: u64) -> Vec<EntityId> {
        self.query_radius_chebyshev(center, radius)
            .into_iter()
            .filter(|eid| {
                self.positions
                    .get(eid)
                    .is_some_and(|p| p.manhattan(center) <= radius)
            })
            .collect()
    }

    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_i64(self.cell_size);
        h.update_u64(self.positions.len() as u64);
        for (eid, pos) in &self.positions {
            h.update_u64(eid.0);
            h.update_i64(pos.x);
            h.update_i64(pos.y);
            h.update_i64(pos.z);
        }
    }
}
