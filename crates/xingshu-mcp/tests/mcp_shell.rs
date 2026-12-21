use xingshu_api::{ApiExposurePolicy, ApiGateway};
use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, PublicAction, RequestId,
    ResourceId, World, WorldConfig, WorldId, WorldTick,
};
use xingshu_mcp::{McpAdapter, McpToolCall};

#[test]
fn mcp_shell_respects_exposure_policy_and_never_exposes_kernel_ops() {
    let gold = ResourceId("gold".into());
    let mut w = World::new_empty(WorldConfig::empty_default("mcp-world", 1));
    w.grant_control(ActorId(1), ControlToken(1));
    let _ = w.submit_immediate(Command {
        world_id: WorldId("mcp-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("seed".into()),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: gold.clone(),
            amount: 20,
        },
    });
    let auth = AuthContext {
        world_id: WorldId("mcp-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };

    // Read-only policy hides `xingshu_act` from tools/list AND blocks `call_tool(Act)`.
    let ro_gw = ApiGateway::new(ApiExposurePolicy::readonly_ui());
    let ro_mcp = McpAdapter::new(&ro_gw);
    let ro_names: Vec<&str> = ro_mcp.list_tools().into_iter().map(|t| t.name).collect();
    assert!(ro_names.contains(&"xingshu_describe"));
    assert!(ro_names.contains(&"xingshu_observe"));
    assert!(!ro_names.contains(&"xingshu_act"));

    let denied = ro_mcp.call_tool(
        &mut w,
        &auth,
        McpToolCall::Act {
            request_id: RequestId("r1".into()),
            due_tick: WorldTick(1),
            priority: 0,
            action: PublicAction::Reserve {
                resource: gold.clone(),
                amount: 5,
            },
        },
    );
    assert!(denied.is_error);
    assert!(denied.content_json.contains("forbidden_by_policy"));

    // Player policy lists all 4 safe tools and allows `xingshu_act`.
    let rw_gw = ApiGateway::new(ApiExposurePolicy::player_default());
    let rw_mcp = McpAdapter::new(&rw_gw);
    assert_eq!(rw_mcp.list_tools().len(), 4);

    let obs = rw_mcp.call_tool(
        &mut w,
        &auth,
        McpToolCall::Observe {
            resources: vec![gold.clone()],
        },
    );
    assert!(!obs.is_error);
    assert!(obs.content_json.contains("\"owned\":20"));

    let acted = rw_mcp.call_tool(
        &mut w,
        &auth,
        McpToolCall::Act {
            request_id: RequestId("r2".into()),
            due_tick: WorldTick(1),
            priority: 0,
            action: PublicAction::Reserve {
                resource: gold,
                amount: 5,
            },
        },
    );
    assert!(!acted.is_error);
    assert!(acted.content_json.contains("Applied"));
}
