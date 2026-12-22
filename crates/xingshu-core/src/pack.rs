//! Content pack manifest & dependency validation (E31).
//!
//! Validates duplicate pack/export IDs, missing dependencies, invalid references,
//! and forbidden dependency cycles via deterministic topological sorting.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{CoreError, ErrorCode};

/// Declarative metadata for a pluggable rule/content pack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackManifest {
    pub id: String,
    pub version: String,
    pub depends_on: Vec<String>,
    pub exports: Vec<String>,
    pub references: Vec<String>,
    /// Pack IDs that cannot coexist cleanly with this pack (checked symmetrically).
    pub incompatible_with: Vec<String>,
}

/// Validate a set of content packs and return a deterministic load order (E31).
pub fn validate_and_order_packs(packs: &[PackManifest]) -> Result<Vec<String>, CoreError> {
    let mut by_id: BTreeMap<&str, &PackManifest> = BTreeMap::new();
    let mut exported: BTreeSet<&str> = BTreeSet::new();

    // 1. Check duplicate pack IDs and duplicate export IDs.
    for p in packs {
        if by_id.insert(p.id.as_str(), p).is_some() {
            return Err(CoreError::new(
                ErrorCode::DuplicateId,
                format!("duplicate pack id '{}'", p.id),
            ));
        }
        for sym in &p.exports {
            if !exported.insert(sym.as_str()) {
                return Err(CoreError::new(
                    ErrorCode::DuplicateId,
                    format!("duplicate exported symbol '{sym}' in pack '{}'", p.id),
                ));
            }
        }
    }

    // 2. Check missing dependencies, dangling references, and incompatible packs.
    for p in packs {
        for conflict_id in &p.incompatible_with {
            if by_id.contains_key(conflict_id.as_str()) {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "pack '{}' is incompatible with active pack '{conflict_id}'",
                        p.id
                    ),
                ));
            }
        }
        for dep in &p.depends_on {
            if !by_id.contains_key(dep.as_str()) {
                return Err(CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!("pack '{}' depends on missing pack '{dep}'", p.id),
                ));
            }
        }
        for r in &p.references {
            if !exported.contains(r.as_str()) {
                return Err(CoreError::new(
                    ErrorCode::UnknownEntity,
                    format!("pack '{}' references missing symbol '{r}'", p.id),
                ));
            }
        }
    }

    // 3. Deterministic Kahn topological sort to detect dependency cycles.
    let mut in_deg: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (&id, p) in &by_id {
        in_deg.entry(id).or_insert(0);
        for dep in &p.depends_on {
            *in_deg.entry(id).or_insert(0) += 1;
            dependents.entry(dep.as_str()).or_default().push(id);
        }
    }

    let mut ready: BTreeSet<&str> = in_deg
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut order = Vec::with_capacity(by_id.len());

    while let Some(&id) = ready.first() {
        ready.remove(id);
        order.push(id.to_string());
        if let Some(children) = dependents.get(id) {
            for &child in children {
                let d = in_deg.get_mut(child).expect("child exists");
                *d -= 1;
                if *d == 0 {
                    ready.insert(child);
                }
            }
        }
    }

    if order.len() != by_id.len() {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "forbidden dependency cycle detected among content packs",
        ));
    }

    Ok(order)
}
