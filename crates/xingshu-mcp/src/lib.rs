//! Thin external MCP tool adapter shell wrapping `xingshu-api`.
//!
//! Dependency direction strictly points inward:
//! `xingshu-mcp` -> `xingshu-api` -> `xingshu-core`.
//!
//! AI clients connected via MCP receive zero privileged shortcuts: every call
//! passes through the same `ApiExposurePolicy` and `AccessControl` as humans
//! and 2D/3D custom UIs (E28, R85, R93).
//!
//! ponytail: Implements the core `tools/list` and `tools/call` dispatch surface
//! with zero external crates. Upgrade path: attach a stdio/SSE JSON-RPC transport
//! loop and full MCP schema negotiation inside this crate when wiring external AI hosts.

use xingshu_api::{ApiError, ApiErrorCode, ApiGateway};
use xingshu_core::{
    AuthContext, OpaqueCursor, PublicAction, RequestId, ResourceId, World, WorldTick,
};

/// Minimal MCP tool descriptor returned by `list_tools`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolSpec {
    pub name: &'static str,
    pub description: &'static str,
}

/// Typed representation of supported MCP tool invocations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpToolCall {
    Describe,
    Observe {
        resources: Vec<ResourceId>,
    },
    Subscribe {
        cursor: OpaqueCursor,
        limit: usize,
    },
    Act {
        request_id: RequestId,
        due_tick: WorldTick,
        priority: u32,
        action: PublicAction,
    },
}

/// JSON-friendly tool execution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolResult {
    pub is_error: bool,
    pub content_json: String,
}

impl McpToolResult {
    fn ok(json: String) -> Self {
        Self {
            is_error: false,
            content_json: json,
        }
    }

    fn err(code: ApiErrorCode, message: &str) -> Self {
        Self {
            is_error: true,
            content_json: format!(
                "{{\"error\":\"{}\",\"message\":\"{}\"}}",
                code.as_str(),
                message.replace('"', "\\\"")
            ),
        }
    }
}

/// Stateless MCP tool router strictly constrained by the provided `ApiGateway`.
pub struct McpAdapter<'a> {
    gateway: &'a ApiGateway,
}

impl<'a> McpAdapter<'a> {
    pub fn new(gateway: &'a ApiGateway) -> Self {
        Self { gateway }
    }

    /// Equivalent to MCP `tools/list`: exposes only tools permitted by `ApiExposurePolicy`.
    /// Privileged kernel/dev operations are never listed (E28).
    pub fn list_tools(&self) -> Vec<McpToolSpec> {
        let p = self.gateway.policy();
        let mut tools = Vec::new();
        if p.allow_describe {
            tools.push(McpToolSpec {
                name: "xingshu_describe",
                description: "Inspect protocol version and exposed public actions",
            });
        }
        if p.allow_observe_balances || p.allow_observe_entities || p.allow_observe_events {
            tools.push(McpToolSpec {
                name: "xingshu_observe",
                description: "Read authorized snapshot view filtered by reveal_tick and policy",
            });
        }
        if p.allow_subscribe && p.allow_observe_events {
            tools.push(McpToolSpec {
                name: "xingshu_subscribe",
                description: "Poll bounded incremental events after an opaque cursor",
            });
        }
        if !p.allowed_actions.is_empty() {
            tools.push(McpToolSpec {
                name: "xingshu_act",
                description: "Submit an allowlisted public action through authoritative validation",
            });
        }
        tools
    }

    /// Equivalent to MCP `tools/call`: forwards straight through `ApiGateway`.
    pub fn call_tool(
        &self,
        world: &mut World,
        auth: &AuthContext,
        call: McpToolCall,
    ) -> McpToolResult {
        let res: Result<String, ApiError> = match call {
            McpToolCall::Describe => self.gateway.describe(world, auth).map(|d| {
                let actions = d
                    .exposed_actions
                    .iter()
                    .map(|a| format!("\"{a}\""))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    "{{\"protocol\":\"{}\",\"world_id\":\"{}\",\"actions\":[{actions}]}}",
                    d.protocol_version, d.world_id
                )
            }),
            McpToolCall::Observe { resources } => self
                .gateway
                .observe_ui(world, auth, &resources)
                .map(|v| v.to_json()),
            McpToolCall::Subscribe { cursor, limit } => self
                .gateway
                .subscribe_ui(world, auth, &cursor, limit)
                .map(|(events, next, has_more)| {
                    format!(
                        "{{\"count\":{},\"next_reveal\":{},\"next_seq\":{},\"has_more\":{has_more}}}",
                        events.len(),
                        next.after_reveal_tick(),
                        next.after_seq()
                    )
                }),
            McpToolCall::Act {
                request_id,
                due_tick,
                priority,
                action,
            } => self
                .gateway
                .act(world, auth, request_id, due_tick, priority, action)
                .map(|r| {
                    format!(
                        "{{\"event_seq\":{},\"tick\":{},\"status\":\"{:?}\"}}",
                        r.event_seq.0, r.decided_tick.0, r.status
                    )
                }),
        };

        match res {
            Ok(json) => McpToolResult::ok(json),
            Err(e) => McpToolResult::err(e.code, &e.message),
        }
    }
}
