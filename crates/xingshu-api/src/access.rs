//! Role-based visibility & delegatable read/modify permissions for `xingshu-api`.
//!
//! - `Owner` forcibly sees all world content (bypassing visibility filters).
//! - `Owner` decides exactly what `Admin` and `Player` actors may see or hide.
//! - `Owner` may delegate read-only, modify, and (optionally) delegation rights.

use std::collections::{BTreeMap, BTreeSet};

use xingshu_core::{ActorId, ResourceId};

use crate::{ApiError, ApiErrorCode};

/// User tier / role group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UserRole {
    Player,
    Admin,
    Owner,
}

/// Fine-grained visibility scope controlled by the server owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityScope {
    pub see_balances: bool,
    pub see_entities: bool,
    pub see_events: bool,
    /// When true, actor may observe other actors' records (always forced true for `Owner`).
    pub see_all_actors: bool,
    /// Optional resource allowlist (`None` = all resources allowed by role).
    pub allowed_resources: Option<BTreeSet<ResourceId>>,
}

impl VisibilityScope {
    /// Full visibility forced for `Owner`.
    pub fn owner_all() -> Self {
        Self {
            see_balances: true,
            see_entities: true,
            see_events: true,
            see_all_actors: true,
            allowed_resources: None,
        }
    }

    /// Standard actor-scoped visibility (no cross-actor leak).
    pub fn self_default() -> Self {
        Self {
            see_balances: true,
            see_entities: true,
            see_events: true,
            see_all_actors: false,
            allowed_resources: None,
        }
    }

    /// Completely hidden scope until the owner opts in.
    pub fn hidden() -> Self {
        Self {
            see_balances: false,
            see_entities: false,
            see_events: false,
            see_all_actors: false,
            allowed_resources: Some(BTreeSet::new()),
        }
    }
}

/// Delegatable read/modify permission grant for a non-owner actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorPermission {
    pub role: UserRole,
    pub can_read: bool,
    pub can_modify: bool,
    /// Allows an `Admin` to sub-delegate non-owner permissions if explicitly granted by `Owner`.
    pub can_delegate: bool,
    pub visibility: VisibilityScope,
}

impl ActorPermission {
    pub fn readonly(role: UserRole, visibility: VisibilityScope) -> Self {
        Self {
            role,
            can_read: true,
            can_modify: false,
            can_delegate: false,
            visibility,
        }
    }

    pub fn read_write(role: UserRole, visibility: VisibilityScope) -> Self {
        Self {
            role,
            can_read: true,
            can_modify: true,
            can_delegate: false,
            visibility,
        }
    }
}

/// Registry enforcing owner-forced full visibility and explicit permission delegation.
#[derive(Debug, Clone, Default)]
pub struct AccessControl {
    owner_actors: BTreeSet<ActorId>,
    grants: BTreeMap<ActorId, ActorPermission>,
}

impl AccessControl {
    pub fn new(owner_actors: impl IntoIterator<Item = ActorId>) -> Self {
        Self {
            owner_actors: owner_actors.into_iter().collect(),
            grants: BTreeMap::new(),
        }
    }

    pub fn is_owner(&self, actor: ActorId) -> bool {
        self.owner_actors.contains(&actor)
    }

    /// Grant or update permissions for `target`.
    /// Only `Owner` or an `Admin` explicitly granted `can_delegate` may call this.
    /// Non-owners can never grant `Owner` role or escalate beyond their own rights.
    pub fn set_permission(
        &mut self,
        grantor: ActorId,
        target: ActorId,
        perm: ActorPermission,
    ) -> Result<(), ApiError> {
        let grantor_is_owner = self.is_owner(grantor);
        let grantor_can_delegate = grantor_is_owner
            || self
                .grants
                .get(&grantor)
                .is_some_and(|g| g.role == UserRole::Admin && g.can_delegate);
        if !grantor_can_delegate {
            return Err(ApiError {
                code: ApiErrorCode::ForbiddenByPolicy,
                message: "caller is not authorized to grant permissions".into(),
            });
        }
        if perm.role == UserRole::Owner {
            return Err(ApiError {
                code: ApiErrorCode::ForbiddenByPolicy,
                message: "cannot delegate Owner role via AccessControl".into(),
            });
        }
        if !grantor_is_owner && self.is_owner(target) {
            return Err(ApiError {
                code: ApiErrorCode::ForbiddenByPolicy,
                message: "non-owner cannot modify an Owner's permissions".into(),
            });
        }
        if !grantor_is_owner && perm.can_delegate {
            return Err(ApiError {
                code: ApiErrorCode::ForbiddenByPolicy,
                message: "only Owner may grant delegation rights".into(),
            });
        }
        if !grantor_is_owner {
            let g = self.grants.get(&grantor).ok_or_else(|| ApiError {
                code: ApiErrorCode::ForbiddenByPolicy,
                message: "missing grantor permission record".into(),
            })?;
            if (perm.can_read && !g.can_read)
                || (perm.can_modify && !g.can_modify)
                || (perm.visibility.see_balances && !g.visibility.see_balances)
                || (perm.visibility.see_entities && !g.visibility.see_entities)
                || (perm.visibility.see_events && !g.visibility.see_events)
                || (perm.visibility.see_all_actors && !g.visibility.see_all_actors)
            {
                return Err(ApiError {
                    code: ApiErrorCode::ForbiddenByPolicy,
                    message: "cannot escalate permissions beyond grantor's own scope".into(),
                });
            }
            if let Some(allowed) = &g.visibility.allowed_resources {
                match &perm.visibility.allowed_resources {
                    None => {
                        return Err(ApiError {
                            code: ApiErrorCode::ForbiddenByPolicy,
                            message: "cannot widen restricted resource visibility to all resources"
                                .into(),
                        });
                    }
                    Some(sub) if !sub.is_subset(allowed) => {
                        return Err(ApiError {
                            code: ApiErrorCode::ForbiddenByPolicy,
                            message: "cannot grant visibility to resources outside grantor's scope"
                                .into(),
                        });
                    }
                    Some(_) => {}
                }
            }
        }
        self.grants.insert(target, perm);
        Ok(())
    }

    /// Effective visibility for `actor`: `Owner` always sees everything.
    pub fn effective_visibility(&self, actor: ActorId) -> VisibilityScope {
        if self.is_owner(actor) {
            return VisibilityScope::owner_all();
        }
        self.grants
            .get(&actor)
            .map_or_else(VisibilityScope::hidden, |g| g.visibility.clone())
    }

    pub fn can_read(&self, actor: ActorId) -> bool {
        self.is_owner(actor) || self.grants.get(&actor).is_some_and(|g| g.can_read)
    }

    pub fn can_modify(&self, actor: ActorId) -> bool {
        self.is_owner(actor) || self.grants.get(&actor).is_some_and(|g| g.can_modify)
    }
}
