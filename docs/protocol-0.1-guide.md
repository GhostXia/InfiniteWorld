# 星枢公开协议 0.1 开发者指南（M8 草案）

本指南面向第三方脚本、客户端和自主角色开发者。只使用 `xingshu-core` 公开协议入口，不导入私有状态或任何游戏包模块（R85、R94）。

## 1. 版本与授权上下文

- 协议版本常量：`PROTOCOL_VERSION = "0.1"`（独立于底座程序版本 `0.1.0`）。
- 每次调用均需携带 `AuthContext`：
  - `world_id`: 目标世界标识
  - `branch_id`: 目标分支标识（默认 `"main"`）
  - `actor_id`: 永久角色标识
  - `control_token`: 当前控制代号（轮换后旧代号立即失效，返回 `unauthorized`）

## 2. 四类公开调用

| 调用 | 函数签名（`xingshu_core`） | 语义 |
|---|---|---|
| `Describe` | `describe(&world, &auth) -> Result<ProtocolDescriptor, ProtocolError>` | 查询协议版本、世界/分支及允许的公开动作（不包含 `mint`/改钟/读档/全知查询/代码执行，见 E28） |
| `Observe` | `observe(&world, &auth, &resources) -> Result<ObservationSnapshot, ProtocolError>` | 获取当前切点下本角色的余额、实体、已到 `reveal_tick` 的可见事件及绑定的不透明游标 `OpaqueCursor` |
| `Act` | `act(&mut world, &auth, req_id, due_tick, priority, PublicAction) -> Result<Receipt, ProtocolError>` | 通过权威提交入口执行公开动作，按 `(world, branch, actor, request_id)` 查重；同号异参返回 `Conflict` |
| `Subscribe` | `subscribe(&world, &auth, &cursor, limit) -> Result<SubscribeBatch, ProtocolError>` | 按 `(reveal_tick, event_seq)` 增量补发新可见事件，每次重验实时控制代号，每批上限 `MAX_SUBSCRIBE_BATCH = 64` |

## 3. 错误码与重连策略

- `unauthorized`：控制代号无效或已被撤权，停止继续使用旧会话或旧游标。
- `world_mismatch`：世界或分支不匹配，禁止跨世界提交。
- `resync_required`：游标绑定失配、被篡改或过期，必须重新调用 `observe` 获取新快照和游标。
- `invalid_input`：参数非法（如 `limit == 0` 或超过 `MAX_SUBSCRIBE_BATCH`）。

## 4. 最小接入流程（Rust 示例）

```rust
use xingshu_core::{
    ActorId, AuthContext, BranchId, ControlToken, PublicAction, RequestId, ResourceId,
    World, WorldConfig, WorldId, WorldTick, act, describe, observe, subscribe,
};

fn minimal_client_flow(world: &mut World, auth: &AuthContext, res: &ResourceId) {
    let _desc = describe(world, auth).expect("describe");
    let snap = observe(world, auth, std::slice::from_ref(res)).expect("observe");
    let _receipt = act(
        world,
        auth,
        RequestId("client-req-1".into()),
        world.now(),
        0,
        PublicAction::Reserve { resource: res.clone(), amount: 1 },
    )
    .expect("act");
    let _batch = subscribe(world, auth, &snap.cursor, 16).expect("subscribe");
}
```

## 5. 命令行验证入口

```powershell
cargo run --offline --bin xingshu -- m1-demo
cargo run --offline --bin xingshu -- m2-diff
cargo run --offline --bin xingshu -- replay-check --scenario all
```
