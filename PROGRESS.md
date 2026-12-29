# 星枢开发进度

> **历史资料补录**　[公开副本与删节说明](archive/README.md) 收录 57 份早期文件。仅补充档案，未更改送验实现或验收结论。

> **2026-12-26 项目归档**　项目已停止开发，以下记录保留供历史查阅。原有计划和整改建议均已暂停。项目状态以 [README](README.md) 和独立验收报告为准。

> **2026-12-26 独立验收 · 退回整改**　验收本地 `27c09b9..f0a4d65`。原测试 95/95 通过，另行隔离复验的 12 项反例均失败。公开裁决、待执行查重、信息隔离、金库授权、备份恢复与写者接管存在阻断项。M0–M9 整体及正式持久化尚未通过验收。见[验收报告、E01–E32 状态与复现用例](docs/acceptance-f0a4d65/README.md)。本次仅验收，未改实现。待明确授权后整改并复验。

## 工程交付原记录（以下为送验时自评）

**当前已完成 M0–M9 全部首版模块化基线，以及独立 SQLite 持久化适配器 `xingshu-store-sqlite`（全部本地提交，未推送）。**

本阶段交付为单机、单进程、无图形界面的 Rust 核心、解耦玩法规则包及 SQLite 原子持久化适配器。尚未接入网络传输服务、真实 LLM 推理端或官方图形客户端；相关未测项已在下表如实标明。

## 接手顺序

1. 阅读 [AGENTS.md](AGENTS.md) 和 [工程构建与开发约束 v1.1](docs/星枢工程构建与开发约束_v1.1.md)。
2. 阅读 [星枢底座方案 v1.5](docs/星枢底座方案_v1.5.md) 第 26.1–26.3 节和第 27 节。
3. 第三方接入或脚本开发阅读 [公开协议 0.1 开发者指南](docs/protocol-0.1-guide.md)。
4. 用 `git log -10 --oneline` 核对本地阶段提交时间线。

## 工具链与工程基线

- **Rust 工具链**：`rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)`（自 `1.96.0` 显式升级并完成全部回放摘要一致性复验）。
- **已实测平台**：`x86_64-pc-windows-gnu`（Linux 尚未实测，暂不宣称支持）。
- **工作区配置**：[Cargo.toml](Cargo.toml) 声明 `edition = "2024"`、`rust-version = "1.100.1"`，Release 启用 `lto = "thin"`、`codegen-units = 1`；已提交 [Cargo.lock](Cargo.lock)；[.gitignore](.gitignore) 忽略 `/target/`。
- **依赖策略**：`xingshu-core`、`xingshu-cli`、各玩法包与自主角色运行时保持零外部依赖；独立持久化适配器 [crates/xingshu-store-sqlite](crates/xingshu-store-sqlite/Cargo.toml) 引入 `rusqlite = "0.32"`（`bundled`），已锁定 [Cargo.lock](Cargo.lock) 并验证 `--offline` 离线构建与测试通过（E05）。

## 模块划分（M0–M9）

| Crate | 里程碑 | 职责 | 关键验收 |
|---|---|---|---|
| [crates/xingshu-core](crates/xingshu-core/Cargo.toml) | M0–M2 / M9 / E17 / E27 / E31 / E32 / 空间拓扑 / Mod 宿主 | 纯底座核心：标识、时钟（`TimeBridge` 单一严格构造 + 分段追赶 + `discard_pending_catchup`）、隔离 RNG、SHA-256 摘要（`hash_into` + `composite_state_digest`）、守恒账本、同刻序（含 `deterministic_tie_score`）、`World` 状态机（`replay`、多标签 `tags`、`parent_id` 无环层级归属、属性槽、软删除 + `remove_entity_with_cleanup`、`CancelTask` 归属校验、`ClaimLastUnit` 显式公共池注册、`TransferEntity`、`Custom` 动作、内嵌 `TaskBoard`）、纯整数 `ModifierSet` 修正栈（`modifier.rs`）、整数网格分桶 `SpatialGrid`（`spatial.rs`）、三态战争迷雾 `FogMemory`（`fog.rs`）、协议 0.1（`subscribe_with_limit`、`VisibilityTarget`）、差分轨迹、规则生效点（含开放 `params`）、级联熔断、因果链 `caused_by`、可中断可共享容量任务预约锁（`task.rs`）、整数空间拓扑、内容包依赖与互斥校验、薄 Mod 宿主（含 `before_action` 否决钩子与 `enqueue_checked` / `submit_immediate_checked`） | 36 个集成测试 |
| [crates/xingshu-cli](crates/xingshu-cli/Cargo.toml) | M0 / M1 / M2 / M7 | 无界面运行入口 `xingshu`（子命令：`empty`、`run-m0`、`replay-check`、`m1-demo`、`m2-diff`、`bench`、`check-path`），不依赖任何玩法包 | 1 个路径越界单元测试（E21） |
| [crates/xingshu-pack-farm](crates/xingshu-pack-farm/Cargo.toml) | M3 | 独立农田规则包：生长时间线、参考逐分钟对照、同刻冲突、世代号防旧定时器、修复窗口与终拒、版本化原子文件快照持久化，以及接入 `ModHost + World::ledger()` 的 `FarmMod` 适配器 | 5 个集成测试（含 5,748 组有序同刻对） |
| [crates/xingshu-agent](crates/xingshu-agent/Cargo.toml) | M4 | 独立自主角色运行时：仅通过 M1 公开协议 `observe`/`subscribe`/`act` 交互，含可替换 `DecisionPolicy` 与零依赖 `UtilityPolicy` | 2 个集成测试（1+10 NPC 离线推进、12 人全自主港口） |
| [crates/xingshu-pack-factory](crates/xingshu-pack-factory/Cargo.toml) | M5 | 独立区域与工厂规则包：区域容量隔离、双端中继原子扣费、矿脉守恒、最大余额法比例分配（`137`、`5:3:2` → `69/41/27`）、断供备用线切换 | 4 个集成测试（R47/R48/R50/R51） |
| [crates/xingshu-pack-econ](crates/xingshu-pack-econ/Cargo.toml) | M6 | 独立经济与组织规则包：快照权重投票与撤权/覆盖、多签去重（严格拒绝 `0` 阈值）与日限额防拆单、双案防超支冻结、解散先清债（资不抵债时按最大余额法公平比例清偿）再分配，以及直连 `World::ledger()` 的 `EconMod` 适配器 | 5 个集成测试（R15/R17/R18/R78） |
| [crates/xingshu-pack-recipe](crates/xingshu-pack-recipe/Cargo.toml) | 配方/炼丹 | 独立轻量转换规则包：整数质量守恒、温度等环境边界校验、原子消耗与产出/副产物 | 1 个集成测试 |
| [crates/xingshu-pack-contract](crates/xingshu-pack-contract/Cargo.toml) | 合同与委托 | 独立合同/委托规则包：有限授权额度/到期/撤权、双边托管合同履约与违约退还 | 2 个集成测试（R32/R37） |
| [crates/xingshu-pack-intel](crates/xingshu-pack-intel/Cargo.toml) | 情报传播 | 独立情报与消息规则包：`reveal_tick` 延迟、截信、转述跳数与篡改、接收投影隐藏真实性标记 | 1 个集成测试（R40） |
| [crates/xingshu-pack-flow](crates/xingshu-pack-flow/Cargo.toml) | 环境流场 | 独立轻量物理/流场扩散包：纯整数守恒、阀门通断、容量限流（零浮点） | 1 个集成测试（R34/R61） |
| [crates/xingshu-store-sqlite](crates/xingshu-store-sqlite/Cargo.toml) | 持久化 | 独立 SQLite 适配器（`rusqlite` bundled，schema v2）：WAL + FULL、`BEGIN IMMEDIATE` 单事务增量提交事件（无损保留 `visibility`/`meta`/`caused_by`）/回执/outbox、按 `(world_id, branch_id)` 隔离 `world_meta`、`PRAGMA integrity_check` 与版本拒载、迁移前备份校验、`verify_recovery` D2 恢复校验、`writer_lease` 写者租约防双写（E30） | 6 个集成测试（E11–E14、E22 D2、E30） |
| [crates/xingshu-api](crates/xingshu-api/Cargo.toml) | 可配置接口网关 | 服主/管理员可自定义 `ApiExposurePolicy`（含可配 `max_subscribe_batch: Option<usize>`）、`AccessControl`（`Owner` 强制全可见 + 只读/修改/再授权下放 + 严格防子管理员提权）、`DefenseGuard`（密钥身分组 RBAC、签名信封、一次性 `nonce` 防重放、Hashcash PoW 防洪泛、按刻限流，`0` 表示锁定停流 + `prune_before` 过期窗口清理），并输出 2D/3D 通用 JSON 视图 | 6 个集成测试 |
| [crates/xingshu-mcp](crates/xingshu-mcp/Cargo.toml) | 外部 MCP 薄壳 | 单向依赖 `xingshu-api` -> `xingshu-core` 的独立工具适配外壳（`tools/list` 按 `ApiExposurePolicy` 动态裁剪，`tools/call` 原样受网关策略与权限约束，不暴露内核特权） | 1 个集成测试 |
| [crates/xingshu-mod-demo](crates/xingshu-mod-demo/Cargo.toml) | 示例联动 Mod | 零改动内核的 7 类完整示范 Mod（`CreditGuildMod` / `TaxMod` / `SectChatMod` / `DurabilityMod` / `ScriptedRuleMod` / `BallisticsMod` / `StockSplitMod` 拆合股+碎股折现）及 `FarmMod + EconMod` 跨包统一账本联动验证 | 13 个端到端集成测试 |
| [crates/xingshu-pack-market](crates/xingshu-pack-market/Cargo.toml) | 现货/期货市场 | 零改动内核的独立金融市场 Mod：价格-时间优先 CLOB 订单簿（部分成交/撤单/原子防自成交）、限幅防插针标记价、保证金 `i128` 盈亏与保险基金穿仓强平瀑布 | 4 个集成测试 |
| [crates/xingshu-mod-diag](crates/xingshu-mod-diag/Cargo.toml) | 可选体检自检 Mod | 零改动内核、按需挂载的诊断 Mod：复用内核底线不变量检查，扫描墓碑实体占比、未命名空间裸属性键冲突风险、可配置事件增长预警 | 1 个集成测试 |
| [crates/xingshu-mod-map](crates/xingshu-mod-map/Cargo.toml) | 可选地图编辑 Mod | 零改动内核的无头地图编辑器、可选空间约束（`bounds`/`blocked_nodes`/`max_entities_per_node`）、多 Agent 协同 `WorldAtlas`（图层独立 `meters_per_unit` 比例尺、双向锚点配对与孤岛检测）及 JSON 导出 | 3 个集成测试 |
| [crates/xingshu-mod-bridge](crates/xingshu-mod-bridge/Cargo.toml) | 可选版本转义 Mod 雏形 | 零改动内核、按需挂载的外置桥接 Mod：显式转义旧版 `v0` 动作/资源/脚本名、`percent_delta` → `bps` 修正栈、`LegacyTimeConfigV0` 显式授权 `0 -> 1` 告警转换；硬拦特权旧指令（E28 红线），输出可审计 `TranslationReport` | 3 个集成测试 |

**文档、UI 预览与脚本**：
- [ui/index.html](ui/index.html)：零依赖 2D 交互式 UI 预览原型（切换 `Owner`/`Admin`/`Player`、服主策略开关、模拟调用开放/拦截动作、载入真实 `xingshu ui-snapshot` 导出 JSON）。
- [ui/sample_snapshot.json](ui/sample_snapshot.json)：由 `xingshu ui-snapshot` 真实导出的协议 `0.1` 快照样例。
- [docs/protocol-0.1-guide.md](docs/protocol-0.1-guide.md)：M8 公开协议 0.1 开发者指南与最小接入示例。
- [docs/benchmark-001.json](docs/benchmark-001.json)：M7 `Benchmark-001` Release 实测记录。
- [fixtures/m0_baseline.json](fixtures/m0_baseline.json)：M0 声明式基线参数。
- [scripts/check.ps1](scripts/check.ps1)：基于 `$PSScriptRoot` 相对路径的统一验证入口。

## 最终验证命令与结果

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
cargo test -p xingshu-core -p xingshu-cli --offline
cargo run --release --offline --bin xingshu -- bench
```

- **格式与静态检查**：`cargo fmt` 与 `clippy -D warnings` 全部通过（**零警告**）。
- **测试总计**：**95/95 通过**（18 个 crate：`xingshu-core` 36 + `xingshu-cli` 1 + `xingshu-api` 6 + `xingshu-mcp` 1 + `xingshu-mod-demo` 13 + `xingshu-pack-market` 4 + `xingshu-mod-diag` 1 + `xingshu-mod-map` 3 + `xingshu-mod-bridge` 3 + `xingshu-pack-farm` 5 + `xingshu-agent` 2 + `xingshu-pack-factory` 4 + `xingshu-pack-econ` 5 + `xingshu-pack-recipe` 1 + `xingshu-pack-contract` 2 + `xingshu-pack-intel` 1 + `xingshu-pack-flow` 1 + `xingshu-store-sqlite` 6）。
- **跨盘纯英文迁移与丢弃缓存重建（E01 / E02 / E04 / E05）**：已将源码与 `Cargo.lock` 复制到 `xingshu_e01_mig`（不含 `target/`），从子目录 `crates\xingshu-cli` 执行 `pwsh -File ../../scripts/check.ps1` 全部离线通过，7 组 M0 回放摘要逐位一致。
- **E18 解耦复验**：仅编译测试 `xingshu-core` + `xingshu-cli`（18/18 通过），完全不依赖农田、工厂、经济或自主角色包。
- **M7 Benchmark-001（Release 单机核心单步基准，非联网承载承诺）**：
  - `10` actors / `10` events：`0.094 ms`
  - `100` actors / `100` events：`0.269 ms`
  - `1,000` actors / `1,000` events：`2.543 ms`
  - `10,000` actors / `10,000` events：`27.619 ms`

## 工程验收 E01–E32 状态

| 状态 | 编号 | 证据或未测原因 |
|---|---|---|
| 通过 | E05 | 零外部依赖，`--offline` 构建、测试与运行均通过 |
| 通过（M0 & M4） | E06 | 无密钥/无模型服务下核心与 1+10 / 12 人自主角色持续推进 |
| 通过 | E07 | 无图形设备空世界推进并输出摘要 |
| 通过 | E08 | D1 重复运行摘要逐位一致（且跨 Rust `1.96.0` → `1.100.1` 一致） |
| 通过 | E09 | 交换入队顺序后裁决、事件流与摘要完全一致 |
| 通过（内存） | E10 | 顺序重试去重、同号异参 `Conflict`、控制代号校验；跨进程并发与 SQLite 持久化待复验 |
| 通过（SQLite & M3） | E11, E13 | `xingshu-store-sqlite` 单事务提交事件/回执/outbox、`PRAGMA integrity_check` 与版本不兼容拒载且不改原件 |
| 通过（M1/M3 内存） | E15 | `reveal_tick` 过滤与他人事实隔离，乱序 `reveal_tick` 不漏投 |
| 通过 | E16 | 守恒校验、`reserved <= owned`、冻结份额不可重复支用 |
| 通过（M0 & M9） | E18 | `xingshu-core` + `xingshu-cli` 脱离所有玩法包独立编译运行，`m9_standalone` 闭环通过 |
| 通过 | E20 | `diff_traces` 准确检出重复扣减、漏事件、字段篡改首个差异 |
| 通过（基础） | E21 | 拒绝绝对路径与 `..` 父目录越界；符号链接/目录联接专项用例待补 |
| 通过 | E23 | 队列、冻结、RNG 变动均改变摘要 |
| 通过 | E24 | `preview_random` 只读派生不消耗正式随机状态 |
| 通过 | E25 | 核心取消任务与农田世代号失效均阻断旧任务触发 |
| 通过（基础） | E26 | 拒绝不扣减且保留回执；复杂玩法失败成本按后续规则包细化 |
| 通过（M1） | E28 | `PublicAction` 与 `describe` 不暴露 `mint`/改钟/读档/全知查询/代码执行 |
| 通过（M1 内存） | E29 | 快照后插入不漏、错配游标返回 `resync_required`、撤权后旧流失效 |
| 待下一次接手验证 | E19 | 已更新本交接文档，待独立接手核对 |
| 通过（纯英文/跨盘） | E01, E02, E04 | 已在无 `target/` 缓存下跨盘迁移至 `xingshu_e01_mig` 并离线通过全部 38 项测试与 7 组回放（按用户决策不做非英文目录支持） |
| 通过（E27） | E27 | `rules.rs` 与 `e27_rules.rs` 验证规则生效点与在途义务锁定旧版本 |
| 通过（基础） | E12, E14 | 验证可恢复备份校验与多世界/分支隔离；正式旧版本→新版本 Schema 迁移脚本待首次升版时补充 |
| 通过（E17 / E32） | E17, E32 | `TimeBridge` 防时钟回拨与有界追赶；`CascadeGuard` 按深度/单刻预算熔断并支持显式恢复 |
| 通过（E31） | E31 | `pack.rs` 与 `e31_packs.rs` 验证重复 ID、缺失依赖、失效引用与循环依赖检出 |

## 本地 Git 提交规则与已知边界

- **只做本地提交，未经明确授权禁止 `git push`**：工作区含既有未跟踪历史文档，提交时始终精确指定文件，禁止 `git add .`。
- **已知边界**：当前状态与查重记录为内存模型（农田包为单记录原子文件快照），网络监听、认证限额、SQLite 多表事务和正式运营环境尚未搭建，切勿直接用于真实玩家生产环境。

## 用户确认的后续修订决策（优先于旧条款）

以下修订由用户明确指示补入计划，仅替代对应条款，已纳入后续开发与验收范围：

1. **不做非英文目录兼容支持**：为节约精力与算力，工程与构建工具仅承诺纯 ASCII 英文路径下的构建、迁移与缓存重建。对应调整 **E01** 验收范围（不再要求中文/含空格目录迁移，保留纯英文目录迁移与 **E04** 丢弃缓存重建）。
2. **开放自定义 UI 接入接口（2D / 3D 前端通用）**：在公开协议 `0.1`（`describe` / `observe` / `subscribe`）之上规划客户端无关的标准化只读数据与增量流接口（JSON 格式，可经本地 HTTP / WebSocket 或 stdio 接入），允许任意 2D/3D 自定义前端读取已授权且已到 `reveal_tick` 的世界信息；读取不得泄露秘密或消耗正式随机机会（E15、E24、E29）。
3. **非开放接口网络防御（允许引入密码学/加密货币式防御策略）**：
   - 非开放/管理/开发接口默认**零暴露**，与玩家协议物理/路由隔离（E28、R93）。
   - 计划对对外暴露边界引入**密码学签名鉴权（如 Ed25519/HMAC）、一次性 nonce 防重放、请求内容哈希绑定、限流与可选 PoW（Hashcash 风格）防洪泛**策略。仅复用成熟密码学原语，不强制引入独立区块链节点，保持单机可运行。
4. **公私钥身份鉴权与身分组权限隔离**：
   - 身份鉴权引入非对称“公钥 + 私钥”机制：调用方使用私钥对规范化请求（含世界/分支、请求号/nonce、载荷哈希）签名；服务端仅保存公钥及其绑定的**身分组（如 `Player`、`Observer`/`UI`、`Admin`）、`ActorId` 与权限范围**。
   - 通过密钥权限直接隔离不同身分组：普通玩家密钥仅可访问公开协议 `0.1`；只读前端密钥仅可读取授权视图与增量流；管理员密钥仅限受控管理入口且操作留痕（无明文密码、无隐藏万能账号，与 E28 / R93 对齐）。
5. **基建限制改为“可选附属契约/模块”（解耦硬件假设）**：
   - 早期针对单机、低算力、低负载、小内存、限流、非英文路径等设定的基建约束，源自“个人独立开服”的资源假设，不应硬编码进核心底座而束缚拥有顶级服务器资源的服主。
   - **分层原则**：将**正确性契约**（权威顺序、守恒、确定性回放、权限与获知时间隔离、特权留痕）保持为底座默认底线；将**基建资源与负载限制**（单机/多节点部署形态、限流阈值、队列/事件保留上限、追赶步长、模拟精度等）抽离为依附于基建模块的**可选附属契约/配置包（Optional Constraint Profile）**。低配服主按需挂载保守约束，高配服主可放宽或替换为高吞吐扩展模块，无需改动 `xingshu-core`。
6. **全局反向假设审计任务（必做）**：
   - 以“基建设计无意间约束了顶级服主”为范例，后续须安排**独立审计 Agent** 重新审视全部游戏内容设计、规则包与现有代码，主动寻找类似“把特定场景假设写死成全局硬约束”的反例（例如：固定上限、硬编码单机/单进程、写死速率或时间单位、隐式假定低算力/小规模、误将可选玩法约束塞进底座等）。
   - 审计产出须列出反例、影响范围、是否触及正确性底线及修正方案，用于**同步修正未来开发方向与既有实现**。
7. **Minecraft 式“薄内核 + 无限 Mod 生态”长期定位**：
   - `xingshu-core` 仅承载极薄的世界公理（时钟、标识、空间拓扑、确定性顺序、守恒账本、公开协议、内容包依赖校验）；
   - 所有既有 `xingshu-pack-*`（农田、工厂、经济、配方、合同、情报、流场）视作官方首批示范 Mod；
   - 对 Mod 创意、玩法种类与服主规模**不设人为上限**，底座仅守住“冲突/依赖可检出（E31）、顺序确定、守恒可追、存档可恢复”底线。
8. **Mod 命名冲突零源码改动原则（Namespace + Remap）**：
   - 两个独立好 Mod 因标签/导出符号/属性键撞车时，**禁止要求任一作者重写代码**；
   - 推荐由宿主/加载层自动施加 `<mod_id>:<key>` 命名空间隔离，并允许服主通过外部别名/重映射配置（Remap Table）解决 `mod_id` 或导出符号冲突，两方源码零改动即可共存。
9. **权威距离唯一基准与多图层比例尺自洽原则（A 代码 / B UI 公平性）**：
   - 所有地图构建与移动裁决统一锚定**唯一权威物理单位**（如 `1 基准单位 = 1 米` 与边权 `cost` = 标准移动 `WorldTick`）；
   - **比例尺（`meters_per_unit`）仅用于展示渲染与跨层换算**，严禁改变权威到达时间或距离判定；纯代码玩家与手动 UI 玩家提交同一移动指令、扣除同一 `cost`，确保绝对等价（对齐 R01 / R85）；
   - 若同时提供大世界层（如 `1:1000`）与城镇/室内层（如 `1:1`），跨层锚点（`MapPortal`）必须通过基准距离自洽校验，杜绝“走粗粒度层抄近路省 tick”漏洞，并向所有客户端明文导出 `meters_per_unit` 与边权 `cost`。
10. **不规则边界 / 弧度国境线与防 AI 计算漏洞偷渡原则**：
    - 视觉曲线由前端/编辑器自由绘制，**导出服务器时烘焙为离散归属分区（`country_id`）或纯整数几何**；常规移动仅做 `O(1)` 归属对比（`country(from) != country(to)`）与图拓扑显式 `open` 边校验，杜绝无归属缝隙；
    - 连续坐标移动 Mod 须执行**扫掠线段检测（`start -> end` 轨迹相交）**，全程使用 `i128` 整数叉积（零浮点舍入漏洞），且**擦边/共线一律保守拦截（Fail-Closed）**；
    - 配合 `DefenseGuard` 限流与信息最小化反馈，防止 AI 高频探测隐藏国境线或秘密关卡坐标。
11. **以纯整数 `Coord3` 坐标系作为地图规划基础（兼容 2D / 2.5D / 3D）**：
    - 统一以 [space.rs](crates/xingshu-core/src/space.rs) 的纯整数 `Coord3 { x: i64, y: i64, z: i64 }` 作为地图空间规划基准（零浮点，保跨平台 D4 确定性）；
    - **按需升维**：纯图拓扑 Mod 可忽略 `z`；2D 地图用 `z = 0`；常规 MMO 优先 2.5D（2D 分区 + 离散高度层：地下/地面/空域）；仅空战/体素/立体建造 Mod 按需启用完整 3D 分区与 `i128` 整数球/AABB/扫掠碰撞。
12. **借鉴 4X（群星 / 文明）的薄内核与 Mod 边界**：
    - 内核仅吸收通用原语：纯整数基点 `ModifierSet`（可溯源、带 `expire_tick`、`i128` 归约）与 `EntityRecord::parent_id`（无环层级归属）；
    - 具体 4X 玩法（科技/市政 DAG、地块邻接加成、外交好感账本、分支事件链、舰队蓝图模板）均留在独立 Mod，避免群星式后期 O(N²) 逐个体轮询与隐式黑盒修正。
13. **借鉴 RTS（锁步同步）的薄内核原语与反 APM 碾压原则**：
    - 内核补齐纯整数空间分桶 `SpatialGrid`（`div_euclid` 处理负坐标、确定性 AABB / Chebyshev / Manhattan 邻域查询）与三态战争迷雾 `FogMemory`（`Unexplored` / `Visible` / `ExploredStale` 陈旧记忆快照）；
    - 寻路/流场/避障/战斗/建造队列等留在独立 Mod，并由可选契约控制指令冷却/每刻预算，避免纯代码 AI 对手动 UI 玩家形成 APM 碾压。
14. **分层兼容策略与“版本转义 Mod”候选方案（待审计 Agent 决断）**：
    - **问题反思**：在 `0.x` 阶段全局追求“最大化向后兼容 + 最大化扩展性”容易提前产生双入口债（如 `TimeBridge::new` vs `try_new`、`World::enqueue` vs `ModHost::enqueue_checked`、`xingshu-mod-demo::modifier` vs `xingshu-core::ModifierSet`、`state_digest` vs `composite_state_digest`），并稀释内核正确性边界。
    - **分层方向**：内核公理与内部 API（`0.x`）倾向单一权威入口、敢于删旧留新；公开协议与正式存档依靠显式版本号 + 可验证迁移（E12 / E13）；玩法与基建策略保持高扩展、可插拔。
    - **候选方案——新旧版本转义 Mod（Version Bridge / Adapter Mod）**：参考 Minecraft 生态的 ViaVersion 等外置桥接思路，内核保持单一干净版本不背历史包袱，确有旧 Mod/旧脚本/旧协议兼容需求的服主按需挂载**可选转义 Mod**完成字段、动作与参数映射。
    - **待决事项**：交由后续独立**审计 Agent** 结合当前双入口清单与实际演进成本，决断是收敛删旧、保留兼容层，还是立项“新旧版本转义 Mod”外壳（硬约束：任何转义层均不得绕过守恒、权限、确定性与 `reveal_tick` 底线）。
15. **前置框架型 Mod 生态与开源魔改内核原则**：
    - 鼓励社区构建 Library / Framework Mod（前置框架 Mod）；无论多流行，在内核眼中仍与普通 Mod 权限平级，同样受守恒、确定性、`reveal_tick` 与 `before_action` 约束；
    - `xingshu-core` 不反向依赖任何社区框架 Mod；所有来源/属性/错误继续带 `<mod_id>:` 前缀以便归因；生态变大时可将 `depends_on` 升级为“ID + 语义版本范围”校验；
    - 尊重开源自由，允许魔改 `xingshu-core` 内核，但修改者必须诚实更新自己的 `core_version` / fork 标识（已纳入 `state_digest()`），防止混档与静默失步。
16. **开源署名、许可证双轨制与品牌隔离备忘（待正式开源前拍板）**：
    - 当前 [Cargo.toml](Cargo.toml) 暂为 `LicenseRef-Proprietary`；正式对外开源前，优先评估**双轨制**（内核防白嫖如 `AGPLv3` / 源码可见非商用协议，公开协议规范与 Mod SDK 采用 `Apache-2.0` / `MIT` 以保护 Mod 生态）；
    - 配套提供 `LICENSE` + `NOTICE`（强制保留原创署名与来源）及 `TRADEMARK.md`（代码可分叉，官方名称与 Logo 不共享，魔改分支须改名并注明基于星枢修改）；
    - 官方发布结合私钥签名、规范的 Git 时间线与 `core_version` 摘要锚点保留原创溯源证据。

## 后续建议（待明确指令后推进）

1. **WorldBox 专题研究（独立零基础分析）**：
   - **强制提示**：关于Worldbox的分析，不要根据已有内容做推断，强制从零开始分析。
   - 待专门排期，从零调研其沙盒分层（地形/生态/文明/外交/灾难/个体特质）、离线演化性能取舍及上帝视角与自主演化的边界。
2. 在 `xingshu-core` 或独立网关 crate 中实现**最小只读前端接入协议（2D/3D UI 通用 JSON 视图 + 增量流）**，配合**非开放接口隔离 + 签名/nonce/限流/PoW 防御层**及**公私钥身分组鉴权**验证。
3. 补齐**合同与有限授权委托**及**情报传播（截信/谎报/转述）**底层模块。
