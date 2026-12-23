use std::collections::BTreeSet;

use xingshu_api::{AccessControl, ActorPermission, ApiErrorCode, UserRole, VisibilityScope};
use xingshu_core::{ActorId, ResourceId};

#[test]
fn owner_sees_all_and_delegates_read_modify_to_admin_and_player() {
    let owner = ActorId(1);
    let admin = ActorId(2);
    let player = ActorId(3);
    let gold = ResourceId("gold".into());

    let mut acl = AccessControl::new([owner]);

    // Owner forcibly sees everything and may read & modify.
    assert!(acl.can_read(owner));
    assert!(acl.can_modify(owner));
    assert_eq!(
        acl.effective_visibility(owner),
        VisibilityScope::owner_all()
    );

    // Unlisted actors default to hidden and cannot read/modify.
    assert!(!acl.can_read(player));
    assert!(!acl.can_modify(player));
    assert_eq!(acl.effective_visibility(player), VisibilityScope::hidden());

    // Owner delegates Admin read+modify+delegate rights with cross-actor visibility.
    let mut admin_perm = ActorPermission::read_write(
        UserRole::Admin,
        VisibilityScope {
            see_balances: true,
            see_entities: true,
            see_events: true,
            see_all_actors: true,
            allowed_resources: None,
        },
    );
    admin_perm.can_delegate = true;
    acl.set_permission(owner, admin, admin_perm).unwrap();
    assert!(acl.can_read(admin));
    assert!(acl.can_modify(admin));
    assert!(acl.effective_visibility(admin).see_all_actors);

    // Admin grants Player read-only access restricted to `gold`.
    let player_vis = VisibilityScope {
        see_balances: true,
        see_entities: false,
        see_events: false,
        see_all_actors: false,
        allowed_resources: Some(BTreeSet::from([gold.clone()])),
    };
    acl.set_permission(
        admin,
        player,
        ActorPermission::readonly(UserRole::Player, player_vis),
    )
    .unwrap();
    assert!(acl.can_read(player));
    assert!(!acl.can_modify(player));
    assert_eq!(
        acl.effective_visibility(player).allowed_resources,
        Some(BTreeSet::from([gold]))
    );

    // Player cannot self-escalate; Admin cannot grant Owner or sub-delegation rights.
    assert_eq!(
        acl.set_permission(
            player,
            player,
            ActorPermission::read_write(UserRole::Player, VisibilityScope::self_default())
        )
        .unwrap_err()
        .code,
        ApiErrorCode::ForbiddenByPolicy
    );
    assert_eq!(
        acl.set_permission(
            admin,
            player,
            ActorPermission::readonly(UserRole::Owner, VisibilityScope::owner_all())
        )
        .unwrap_err()
        .code,
        ApiErrorCode::ForbiddenByPolicy
    );
    let mut bad_del = ActorPermission::readonly(UserRole::Admin, VisibilityScope::self_default());
    bad_del.can_delegate = true;
    assert_eq!(
        acl.set_permission(admin, player, bad_del).unwrap_err().code,
        ApiErrorCode::ForbiddenByPolicy
    );
}

#[test]
fn p0_4_readonly_delegating_admin_cannot_escalate_modify_or_visibility() {
    let owner = ActorId(1);
    let ro_admin = ActorId(2);
    let target = ActorId(3);
    let gold = ResourceId("gold".into());
    let secret = ResourceId("secret".into());

    let mut acl = AccessControl::new([owner]);

    // Owner creates a read-only Admin limited to `gold`, with delegation enabled.
    let mut ro_perm = ActorPermission::readonly(
        UserRole::Admin,
        VisibilityScope {
            see_balances: true,
            see_entities: false,
            see_events: false,
            see_all_actors: false,
            allowed_resources: Some(BTreeSet::from([gold.clone()])),
        },
    );
    ro_perm.can_delegate = true;
    acl.set_permission(owner, ro_admin, ro_perm).unwrap();

    // Escalation 1: cannot grant `can_modify = true` when grantor is read-only.
    let try_write = ActorPermission::read_write(
        UserRole::Player,
        VisibilityScope {
            see_balances: true,
            see_entities: false,
            see_events: false,
            see_all_actors: false,
            allowed_resources: Some(BTreeSet::from([gold.clone()])),
        },
    );
    assert_eq!(
        acl.set_permission(ro_admin, target, try_write)
            .unwrap_err()
            .code,
        ApiErrorCode::ForbiddenByPolicy
    );

    // Escalation 2: cannot grant `see_all_actors = true` or `see_entities = true`.
    let try_wide_vis = ActorPermission::readonly(
        UserRole::Player,
        VisibilityScope {
            see_balances: true,
            see_entities: true,
            see_events: false,
            see_all_actors: true,
            allowed_resources: Some(BTreeSet::from([gold.clone()])),
        },
    );
    assert_eq!(
        acl.set_permission(ro_admin, target, try_wide_vis)
            .unwrap_err()
            .code,
        ApiErrorCode::ForbiddenByPolicy
    );

    // Escalation 3: cannot widen `allowed_resources` to `None` or include `secret`.
    let try_secret = ActorPermission::readonly(
        UserRole::Player,
        VisibilityScope {
            see_balances: true,
            see_entities: false,
            see_events: false,
            see_all_actors: false,
            allowed_resources: Some(BTreeSet::from([gold.clone(), secret])),
        },
    );
    assert_eq!(
        acl.set_permission(ro_admin, target, try_secret)
            .unwrap_err()
            .code,
        ApiErrorCode::ForbiddenByPolicy
    );

    // Legitimate sub-delegation within grantor's exact subset succeeds.
    let valid_sub = ActorPermission::readonly(
        UserRole::Player,
        VisibilityScope {
            see_balances: true,
            see_entities: false,
            see_events: false,
            see_all_actors: false,
            allowed_resources: Some(BTreeSet::from([gold])),
        },
    );
    acl.set_permission(ro_admin, target, valid_sub).unwrap();
    assert!(acl.can_read(target));
    assert!(!acl.can_modify(target));
}
