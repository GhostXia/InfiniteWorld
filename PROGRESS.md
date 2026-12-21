# 星枢开发进度

**当前已完成 M0 世界核心（`a26ced6`）、M1 协议层草案 0.1（`fa7ceb0`）、M2 契约与差分验证（`7e7d417`）、M3 独立农田规则包（`2a7f41e`）与 M4 自主角色（全部本地提交，未推送）。** 尚未接入 M5 区域与工厂、SQLite 多表事务后端、网络传输或图形界面。

## 接手顺序

1. 阅读 [AGENTS.md](AGENTS.md) 和 [工程构建与开发约束 v1.1](docs/星枢工程构建与开发约束_v1.1.md)。
2. 阅读 [星枢底座方案 v1.5](docs/星枢底座方案_v1.5.md) 第 26.1–26.3 节和第 27 节。架构基线保持 v1.5，底座程序 v0.1.0，协议 0.1 仍为草案。
3. 核对本页的授权边界、工作区现状、模块结构与最近验证结果。旧版方案及外部游戏操作记录仅供参考。

## 已完成与模块结构

### 工具链与工程基线

- **Rust 工具链**：`rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)`（已由 `1.96.0` 显式升级并完成回归校验），已实测平台为 `x86_64-pc-windows-gnu`（Linux 尚未实测，暂不宣称支持）。
- **版本固定**：[Cargo.toml](Cargo.toml) 声明 `edition = "2024"`、`rust-version = "1.100.1"`；已生成 [Cargo.lock](Cargo.lock)；[.gitignore](.gitignore) 已忽略 `/target/`。
- **零外部依赖决策**：M0 核心与 CLI 仅使用 Rust 标准库，避免联网拉取依赖并保证 [E05] 离线构建与测试开箱即用。配置夹具使用 JSON（[fixtures/m0_baseline.json](fixtures/m0_baseline.json)），待 M1/M3 需要再按需引入 `serde`/SQLite。
- **摘要算法决策**：`xingshu-core/src/digest.rs` 内置纯 Rust SHA-256（已通过 `"abc"` 标准向量核对），用于固定字段顺序与小端编码的状态摘要，排除现实时间、机器名、路径和缓存。

### 模块划分

- [crates/xingshu-core](crates/xingshu-core/Cargo.toml)：纯底座核心库（不含 World-001 业务内容）
  - `id.rs`：稳定不透明标识（`WorldId`、`BranchId`、`ActorId`、`EntityId`、`ResourceId`、`EventSeq`、`RequestId`、`ControlToken`、`RequestKey`）。
  - `clock.rs`：分离的 `WorldTick`、`RevealTick`、`WallTimeMs`（后者不进入摘要）及溢出检查。
  - `rng.rs`：`DeterministicRng`（SplitMix64）及只读派生采样 `peek_derived`（观察/预览不消耗正式随机状态）。
  - `digest.rs`：`CanonicalHasher`（纯 Rust SHA-256，长度前缀 UTF-8 编码）。
  - `resource.rs`：`ResourceLedger` 区分 `owned`/`reserved`/`available`，逐笔记录 `LedgerEntry`，提供 `MutationMeta` 公共变更上下文与 `verify_conservation()` 守恒检查。
  - `event.rs`：`ActionPayload`（含规范化哈希）、`BusinessEvent`、`Receipt`/`ReceiptStatus`、`EventOrderKey`（`(due_tick, priority, actor_id, request_id)` 决定同刻顺序）。
  - `command.rs`：`Command` 命令信封及 `request_key()`。
  - `world.rs`：`World` 单进程权威状态机（入队校验、控制代号、按 `(world, branch, actor, request_id)` 查重与 `Conflict` 拒绝、`step_to` 按序推进、延迟任务取消校验、`state_digest()`、`has_valid_control`、`record_delayed_fact` 开发态辅助）。
  - `protocol.rs`（M1，协议草案 `0.1`）：四类公开调用 `describe` / `observe` / `act` / `subscribe`、`PublicAction`（隔离 `Mint`/改钟/读档/全知查询/代码执行）、按 `(reveal_tick, event_seq)` 排序的不透明游标 `OpaqueCursor`（防止晚到高序号事件跳过早先延迟事实）、撤权即停旧游标。
  - `contract.rs`（M2）：`TraceStep`、`TraceDiff`、`extract_trace`、`diff_traces`（定位重复扣减/漏事件/字段篡改的首个差异）与 `verify_world_invariants`（守恒、`event_seq` 连续性、时间单调性）。
  - `error.rs`：稳定错误码 `ErrorCode` 与 `CoreError`。
- [crates/xingshu-pack-farm](crates/xingshu-pack-farm/Cargo.toml)：独立可插拔农田规则包（M3，**不侵入 `xingshu-core`**，验证 E18 分离）
  - `model.rs`：生长时间线（`GrowthRate`/`advance`/`reference_advance`/`resolve_simultaneous`），覆盖 v1.5 附录 A 与 R28–R29；世代号防旧成熟任务误触发（E25）。
  - `repair.rs`：修复动作与幂等回执（窗口 `[180, 255)`、`Denied` 不留回执、`Reject` 终局不因补货改变、异参 `Conflict`）。
  - `store.rs`：版本化原子文件快照持久化（临时文件 + `sync_all` + 替换 + SHA-256 校验和，损坏/不兼容拒载且不改原件）；`ponytail:` 注明跨模块事务需升级 SQLite。
  - [tests/m3_farm.rs](crates/xingshu-pack-farm/tests/m3_farm.rs)：M3 验收测试（5 个，含 5,748 组同刻冲突有序对与原子持久化/损坏拒载）。
- [crates/xingshu-agent](crates/xingshu-agent/Cargo.toml)：独立自主角色运行时（M4，**仅通过 M1 公开协议交互**，无上帝视角）
  - `lib.rs`：`AgentGoal`、`AgentMemory`（角色私有）、`DecisionPolicy` 可替换决策接口、`UtilityPolicy`（零外部模型依赖，验证 E06）、`AutonomousAgent`（严格通过 `observe`/`subscribe`/`act` 运行并按周期复审）。
  - [tests/m4_agents.rs](crates/xingshu-agent/tests/m4_agents.rs)：M4 验收测试（2 个：1 玩家 + 10 NPC 离线持续运行、12 人全自主港口变目标与拒单及确定性重放）。
- [crates/xingshu-cli](crates/xingshu-cli/Cargo.toml)：无界面运行入口 `xingshu`（不依赖 `xingshu-pack-farm` 或 `xingshu-agent`）
  - `paths.rs`：相对路径边界校验 `resolve_under_root`（拒绝绝对路径、`..` 与越界符号链接）。
  - `scenarios.rs`：M0 固定验证场景（`empty`、`contention`、`swap-order`、`retry-dedup`、`conservation`、`rng-isolation`、`deferred-cancel`）。
  - `main.rs`：子命令 `empty`、`run-m0`、`replay-check`、`m1-demo`、`m2-diff`、`check-path`，输出 JSON。
- [scripts/check.ps1](scripts/check.ps1)：基于 `$PSScriptRoot` 相对路径的统一验证入口（可从任意子目录调用）。
- [fixtures/m0_baseline.json](fixtures/m0_baseline.json)：M0 场景声明式基线参数。
- [crates/xingshu-core/tests/m0_acceptance.rs](crates/xingshu-core/tests/m0_acceptance.rs)：M0 核心集成验收测试（8 个）。
- [crates/xingshu-core/tests/m1_protocol.rs](crates/xingshu-core/tests/m1_protocol.rs)：M1 协议集成验收测试（4 个，含 E15/E28/E29 与乱序 `reveal_tick` 游标回归）。
- [crates/xingshu-core/tests/m2_contracts.rs](crates/xingshu-core/tests/m2_contracts.rs)：M2 契约与差分验证测试（4 个，含 E20 故障注入定位首个差异）。

## 实际命令与验证结果

已从仓库根目录及子目录 `crates/xingshu-cli` 执行以下命令（**零警告、全部通过**）：

```powershell
# 统一相对路径入口（从 crates/xingshu-cli 调用）
pwsh -File ../../scripts/check.ps1
```

等价分步命令：

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
cargo run --offline --bin xingshu -- run-m0 --scenario all
cargo run --offline --bin xingshu -- replay-check --scenario all
```

### 实测结果摘要

- 单元测试（`xingshu-cli`）：1 passed, 0 failed (`paths::tests::e21_rejects_parent_traversal_and_absolute_paths`)。
- 集成测试（`xingshu-core/tests/m0_acceptance.rs`）：8 passed, 0 failed：
  - `sha256_known_vector_abc`
  - `e07_e18_empty_world_advances_without_content`
  - `e08_e09_swap_enqueue_order_and_d1_replay_match`
  - `e10_dedup_conflict_and_control_token`
  - `e16_e26_conservation_reserve_and_rejection`
  - `e23_digest_detects_queue_reserve_and_rng_changes`
  - `e24_preview_rng_does_not_affect_authoritative_state`
  - `e25_cancelled_deferred_task_does_not_fire`
- 集成测试（`xingshu-core/tests/m1_protocol.rs`）：4 passed, 0 failed：
  - `e28_describe_excludes_privileged_ops`
  - `e15_hidden_and_other_actor_facts_do_not_leak_before_reveal`
  - `e15_e29_delayed_event_not_skipped_by_later_immediate_event`
  - `e29_act_dedup_cursor_resync_and_token_revocation`
- 集成测试（`xingshu-core/tests/m2_contracts.rs`）：4 passed, 0 failed：
  - `e20_identical_traces_and_invariants_pass`
  - `e20_detects_injected_duplicate_deduction_at_first_diff`
  - `e20_detects_missing_event_at_first_diff`
  - `e20_detects_missing_trailing_event_and_field_tampering`
- 集成测试（`xingshu-pack-farm/tests/m3_farm.rs`）：5 passed, 0 failed（0.24s）：
  - `r28_farm_timeline_cases_match_reference`
  - `r29_e25_simultaneous_ties_and_stale_timer_invalidation`（含 5,748 组有序同刻冲突对照）
  - `r30_e15_secret_sabotage_hidden_until_reveal_tick`
  - `r31_repair_window_final_refusal_and_conflict`
  - `e11_e12_e13_atomic_save_restore_and_corruption_rejection`
- 集成测试（`xingshu-agent/tests/m4_agents.rs`）：2 passed, 0 failed：
  - `e06_r04_one_player_and_ten_npcs_run_without_player_online`
  - `r02_r03_e08_twelve_autonomous_port_actors_deterministic`
- E18 分离验证：`cargo test -p xingshu-core -p xingshu-cli --offline` 独立编译运行通过。
- CLI `m2-diff`：通过（`{"clean_match":true,"fault_detected":true,"first_diff_index":1}`）。
- CLI `m1-demo`：通过（`{"protocol":"0.1","actions":7,"act_status":"Applied","before_reveal":1,"after_reveal":1,"digest":"da0f2bae84a40d85c866f6dacf954e14fb17632e109891e4c1bf94ff555bf0ad"}`）。
- CLI `run-m0 --scenario all` 与 `replay-check --scenario all`：7/7 场景 `passed: true`，两次 D1 重放摘要完全一致（且与 M0 基线 `a26ced6` 逐位一致）：
  - `empty`: `a36be9f17af1e5d5899b70aa890033a97045c689fa1aec527d90857f76033541`
  - `swap-order`: `9058deb37e0a8251aa7a8cb363f2fec931f2029d50377ce2e581ed7669ee2587` (`forward_eq_reverse=true events_eq=true`)
  - `retry-dedup`: `ddb3ab9f382ec2a793964538bc468567aa284c45120c4b6c17b6195cccd225df`
  - `conservation`: `7a4bb333a7e5425b721f57cb128409f47b29d70266598c418b57febc6e2e4608`
  - `rng-isolation`: `187f06008f20b931fbcbeabfeed8e6bc97b571e30262da3d5f21b1bb03a8a131`
  - `deferred-cancel`: `b7ee9fed46412786477243f9393351b5b6ba33a6a6eabbc038a3775a2856206a`

## 工程验收 E01–E32 状态

| 状态 | 编号 | 证据或未测原因 |
|---|---|---|
| 通过 | E05 | `cargo test --workspace --offline` 与 `cargo run --offline` 通过（零外部依赖） |
| 通过（M0 & M4） | E06 | 无密钥/无模型服务时核心推进；M4 验证 1 玩家 + 10 NPC 与 12 人全自主港口居民均有持续决策机会 |
| 通过 | E07 | `xingshu empty` / `e07_e18_empty_world_advances_without_content` 无图形设备运行通过 |
| 通过 | E08 | D1 重复运行与 `replay-check --scenario all` 摘要一致 |
| 通过 | E09 | `e08_e09_swap_enqueue_order_and_d1_replay_match` 与 `swap-order` 通过 |
| 通过（内存） | E10 | `e10_dedup_conflict_and_control_token` 与 `retry-dedup` 通过；并发与持久化后待复验 |
| 通过（M0） | E16 | `e16_e26_conservation_reserve_and_rejection` 与 `conservation` 通过 |
| 通过（M0） | E18 | 空世界无 World-001 依赖；M9 独立包待复验 |
| 通过（基础） | E21 | `paths::tests::e21_rejects_parent_traversal_and_absolute_paths` 通过；符号链接/目录联接专项用例待补 |
| 通过 | E23 | `e23_digest_detects_queue_reserve_and_rng_changes` 通过 |
| 通过 | E24 | `e24_preview_rng_does_not_affect_authoritative_state` 与 `rng-isolation` 通过 |
| 通过 | E25 | `e25_cancelled_deferred_task_does_not_fire` 与 `deferred-cancel` 通过 |
| 通过（基础） | E26 | `InsufficientAvailable` 拒绝不扣减且保留回执；事务回滚与玩法失败成本待后续模块扩展 |
| 通过（M1 内存） | E15 | `m1_protocol.rs` 验证未到 `reveal_tick` 及他人事实不可见、不推进游标；M3 农田秘密破坏待复验 |
| 通过（M1） | E28 | `PublicAction` 与 `describe` 不暴露 `mint`/改钟/读档/全知查询/代码执行 |
| 通过（M1 内存） | E29 | `m1_protocol.rs` 验证快照后插入不遗漏、乱序 `reveal_tick` 不跳过、错配游标返回 `resync_required`、撤权后旧流失效 |
| 通过（M2） | E20 | `m2_contracts.rs` 与 `xingshu m2-diff` 验证正常轨迹一致，注入重复扣减/漏事件/字段篡改能定位首个差异 |
| 未测 | E01–E04 | 尚未执行“构建中途暂停→迁移含中文和空格目录/跨盘→丢弃缓存重建→干净环境复验” |
| 通过（M3 农田包） | E11, E13 | `store.rs` 原子写入/恢复一致，损坏或不兼容存档明确报错且原件未改写；正式 SQLite 多表事务待后续接入 |
| 未测 | E12, E14 | 旧档跨版本迁移路径与多世界持久化隔离待接入 SQLite 后验证 |
| 未测 | E17 | 尚未接入现实时间与休眠追赶策略 |
| 待下一次接手验证 | E19 | 本次已更新交接文档，待独立接手者验证 |
| 未测 | E22, E27, E30–E32 | 对应 D2–D4 跨环境对照、规则升级、多实例接管、内容包加载及事件级联尚未实现 |

## 已知限制与工作区说明

- **内存演练限制**（见 `world.rs` 内 `ponytail:` 注释）：当前 `World` 全量状态、查重表和事件均保存在内存中，**不承诺崩溃恢复**。升级路径为 M3 接入 SQLite 同一事务写入状态变更、回执与待投递记录。
- **Git 状态**：按阶段本地提交备份（默认不执行 `git push`）。已完成 `a26ced6`（M0）、`fa7ceb0`（M1）、`7e7d417`（M2）、`2a7f41e`（M3）；M4 提交见 `git log -1`。工作区中仍有既有未跟踪的历史文档/资料，提交时切勿整目录盲目 `git add .`。
- **尚未实测平台与策略**：Linux 平台、现实时间追赶策略、并发网络入口均未实现/未测。

## 后续建议（待明确指令后推进）

1. 按工程约束先补做 E01/E04 迁移与丢弃缓存重建验证（可选，或随 M1 一并执行）。
2. 进入 **M1 协议层**：新增最小模块或 crate 实现四类调用（Describe/Observe/Act/Subscribe）、角色可见性投影（`reveal_tick` 过滤）、不透明增量游标、命令行脚本样例与 E15/E28/E29 验证。
3. 进入 **M2 契约与验证**：加入差分轨迹对比与故障注入回归（故意注入重复扣减检出首个差异，验证 E20）。
4. 进入 **M3 农田与持久化**：接入 SQLite 原子事务、存档版本与损坏拒载（E11–E13）、浇水/断渠/秘密破坏时间线验收。
