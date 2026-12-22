use std::collections::BTreeSet;

use xingshu_api::{ApiErrorCode, ApiExposurePolicy, ApiGateway};
use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, EntityId, PublicAction,
    ReceiptStatus, RequestId, ResourceId, World, WorldConfig, WorldId, WorldTick,
};

fn setup_world() -> (World, AuthContext, ResourceId, ResourceId) {
    let gold = ResourceId("gold".into());
    let secret_ore = ResourceId("secret_ore".into());
    let mut w = World::new_empty(WorldConfig::empty_default("api-world", 1));
    w.grant_control(ActorId(1), ControlToken(1));
    w.grant_control(ActorId(2), ControlToken(1));
    for (req, res, amt) in [("m1", &gold, 50), ("m2", &secret_ore, 20)] {
        let _ = w.submit_immediate(Command {
            world_id: WorldId("api-world".into()),
            branch_id: BranchId("main".into()),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId(req.into()),
            due_tick: WorldTick(0),
            priority: 0,
            payload: ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: amt,
            },
        });
    }
    let auth = AuthContext {
        world_id: WorldId("api-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };
    (w, auth, gold, secret_ore)
}

#[test]
fn owner_policy_controls_exposed_actions_and_ui_resources() {
    let (mut w, auth, gold, secret_ore) = setup_world();

    // Readonly UI preset blocks `act` while allowing JSON snapshot reads.
    let mut gw = ApiGateway::new(ApiExposurePolicy::readonly_ui());
    let err = gw
        .act(
            &mut w,
            &auth,
            RequestId("r-blocked".into()),
            WorldTick(1),
            0,
            PublicAction::Reserve {
                resource: gold.clone(),
                amount: 5,
            },
        )
        .unwrap_err();
    assert_eq!(err.code, ApiErrorCode::ForbiddenByPolicy);

    // Owner customizes policy: only expose `gold` balance & `spawn_entity` action; hide events.
    let mut custom = ApiExposurePolicy::readonly_ui();
    custom.allow_observe_events = false;
    custom.allow_action("spawn_entity");
    custom.visible_resources = Some(BTreeSet::from([gold.clone()]));
    gw.set_policy(custom);

    let desc = gw.describe(&w, &auth).unwrap();
    assert_eq!(desc.exposed_actions, vec!["spawn_entity"]);
    assert!(!desc.allow_observe_events);

    // Allowed action succeeds.
    let r = gw
        .act(
            &mut w,
            &auth,
            RequestId("spawn-1".into()),
            WorldTick(1),
            0,
            PublicAction::SpawnEntity {
                entity_id: EntityId(7),
                tag: "tower".into(),
            },
        )
        .unwrap();
    assert_eq!(r.status, ReceiptStatus::Applied);

    // Disallowed action rejected.
    assert_eq!(
        gw.act(
            &mut w,
            &auth,
            RequestId("t-denied".into()),
            WorldTick(2),
            0,
            PublicAction::Transfer {
                to: ActorId(2),
                resource: gold.clone(),
                amount: 1,
            },
        )
        .unwrap_err()
        .code,
        ApiErrorCode::ForbiddenByPolicy
    );

    // UI snapshot includes only `gold` (not `secret_ore`), entities, and hides events.
    let view = gw.observe_ui(&w, &auth, &[gold, secret_ore]).unwrap();
    assert_eq!(view.balances.len(), 1);
    assert_eq!(view.balances[0].0.0, "gold");
    assert_eq!(view.entities.len(), 1);
    assert!(view.events.is_empty());

    let json = view.to_json();
    assert!(json.contains("\"resource\":\"gold\""));
    assert!(!json.contains("secret_ore"));
    assert!(json.contains("\"tag\":\"tower\""));

    // Subscribe is blocked because owner disabled `allow_observe_events`.
    assert_eq!(
        gw.subscribe_ui(&w, &auth, &view.cursor, 10)
            .unwrap_err()
            .code,
        ApiErrorCode::ForbiddenByPolicy
    );
}

#[test]
fn deny_all_policy_blocks_describe_and_actions() {
    let (mut w, auth, gold, _) = setup_world();
    let gw = ApiGateway::new(ApiExposurePolicy::deny_all());
    assert_eq!(
        gw.describe(&w, &auth).unwrap_err().code,
        ApiErrorCode::ForbiddenByPolicy
    );
    assert_eq!(
        gw.act(
            &mut w,
            &auth,
            RequestId("x".into()),
            WorldTick(1),
            0,
            PublicAction::Reserve {
                resource: gold,
                amount: 1,
            },
        )
        .unwrap_err()
        .code,
        ApiErrorCode::ForbiddenByPolicy
    );
}

#[test]
fn owner_can_configure_unlimited_subscribe_batch() {
    let (w, auth, gold, _) = setup_world();
    let mut policy = ApiExposurePolicy::readonly_ui();
    let gw_default = ApiGateway::new(policy.clone());
    let view = gw_default.observe_ui(&w, &auth, &[gold]).unwrap();

    // Default cap (64) rejects limit 128.
    assert_eq!(
        gw_default
            .subscribe_ui(&w, &auth, &view.cursor, 128)
            .unwrap_err()
            .code,
        ApiErrorCode::ForbiddenByPolicy
    );

    // Owner opting out of the cap (`None`) allows large batches via `subscribe_with_limit`.
    policy.max_subscribe_batch = None;
    let gw_unlimited = ApiGateway::new(policy);
    assert!(
        gw_unlimited
            .subscribe_ui(&w, &auth, &view.cursor, 128)
            .is_ok()
    );
}
