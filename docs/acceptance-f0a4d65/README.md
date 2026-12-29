# 星枢工程交付验收 · f0a4d65

**结论为退回整改。** 2026-12-26，按本地跟踪引用 `origin/main`（27c09b9）至 `main`（f0a4d65047436154693c4dda97db940b35f87e03）验收。共 55 个提交、119 个变更文件、18 个 crate。按提交范围归集，未根据作者名推断具体执行人。未拉取远端。开始时跟踪文件无改动，既有未跟踪资料排除在外。

[工程规范 v1.1](../星枢工程构建与开发约束_v1.1.md) 与 [架构 v1.5 §26–27](../星枢底座方案_v1.5.md) 为判据，采用进度中已确认的 ASCII 路径调整。认可可构建的模块原型及下列已验证子项。拒绝签收 M0–M9 整体完成、正式恢复及真实玩家接入。此次只验收，未改业务代码和原测试。

## 实测阻断项

下表每行都有独立断言。W 对应 [world.rs](world.rs)，仅为方便复用现有依赖，将世界和存储检查一起放进副本的 SQLite 集成测试。E 对应 [econ.rs](econ.rs)。行号指向所附用例。12 项均在断言处失败，属于定向反例，不能用其失败比例估计整个产品的缺陷率。

| 优先级及判据 | 最小复现与实测 | 根因与复验条件 |
|---|---|---|
| P0 · E16、R17 · E5 | 金库有 60，门槛为 2。仅角色 1 发起请求，7、8 没有授权或确认，按跨包示例分发事件后金库剩 20 | [EconMod 第 119 行](../../crates/xingshu-pack-econ/src/mod_adapter.rs#L119) 只统计载荷中不同编号。须核对同一提案上各自独立、有效的授权，未达门槛余额不变 |
| P0 · E10、R13、R17 · E57 | 同一事件投递两次，实收 40，日支出计 80，成功通知 2 条 | [第 161 行](../../crates/xingshu-pack-econ/src/mod_adapter.rs#L161) 将重试返回的 Applied 当作新成交。转账、额度及通知均须只生效一次 |
| P0 · E28、R93 · W103 | 世界时刻 0 预排第 5 刻任务。普通角色提交第 100 刻建实体，时钟直接到 100，中途账本已变更 | [act](../../crates/xingshu-core/src/protocol.rs#L333) 直达 [step_to](../../crates/xingshu-core/src/world.rs#L512)。未来意图只能按服务端规则排队或拒绝，推进权留给世界服 |
| P0 · E09、R09 · W168 | 同刻同优先级抢 1 份，交换公开调用顺序，角色 2、3 的余额从 [1,0] 变成 [0,1] | 每次调用立即结算。原测试先收齐再推进。公开路径也须按声明的同刻规则封窗裁决 |
| P0 · E10、R87 · W121 | 同一请求先排第 10 刻数量 1，再以第 5 刻数量 2 重提。返回 Ok(2)，实际入账 2 | [队列第 476 行](../../crates/xingshu-core/src/world.rs#L476) 用含到期时刻和优先级的排序键查重。待执行和已执行均须按请求身份绑定原业务内容 |
| P0 · §3.2、R07 · W159 | 已推进到第 10 刻，入队第 1 刻命令，推进至 11 后账簿出现早于 10 的新记录 | [第 545 行](../../crates/xingshu-core/src/world.rs#L545) 直接赋旧时刻。须拒绝或明确处理迟到命令，禁止倒签 |
| P0 · E30、R27 · W35 | 两个连接先后接管。旧令牌单查失败，旧连接提交却返回成功，新连接读到 1 条事件 | [commit_atomic](../../crates/xingshu-store-sqlite/src/lib.rs#L230) 未验证租约。实际写事务内校验代次，旧实例不得改写世界或投递状态 |
| P0 · E12、R10 · W53 | 源连接未关闭，提交 1 条事件并通过校验。备份函数成功，副本读到 0 条 | [第 438 行](../../crates/xingshu-store-sqlite/src/lib.rs#L438) 仅复制主文件，漏掉 WAL。用一致性快照并核对已确认事件、回执与恢复点 |
| P0 · E13 · W69 | 对 schema_version=99 的 SQLite 文件返回错误，但打开前后原件字节不同 | [open](../../crates/xingshu-store-sqlite/src/lib.rs#L114) 先设置 WAL、建表再查版本。既有文件应先只读校验，拒载不改原件 |
| P0 · E20、E22、R10 · W84 | 将持久事件的私有范围改成公开，读回数据已不同，verify_recovery 仍通过 | [TraceStep](../../crates/xingshu-core/src/contract.rs#L12) 略去 visibility、meta、caused_by。恢复校验须比较完整业务语义 |
| P0 · E15、R30、R86 · W145 | 只多插入一条他人未到期秘密，观察者下一条可见事件序号和游标从 (1,1) 变成 (2,2) | [observe](../../crates/xingshu-core/src/protocol.rs#L294) 透出全局序号。可推断隐藏活动，未读到正文。需要按授权流分配对外标识 |
| P0 · E29、R88 · W134 | 第 10 刻取得快照后补记获知刻为 9 的事实。新快照可见两条，旧游标增量为 0 条 | [subscribe_with_limit](../../crates/xingshu-core/src/protocol.rs#L382) 仅按获知刻和序号向后查。须拒绝非法回填或确保新投递不漏，必要时明确要求重同步 |

## 里程碑与证据边界

| 阶段及起始提交 | 本次判断 |
|---|---|
| M0 a26ced6、M1 fa7ceb0、M2 7e7d417 | 空世界、预排争用、已结算重试和指定差分样例通过。公开入口的裁决、时钟、待执行查重和投影失败。m1-demo 取消不存在的任务返回 Rejected(UnknownEntity)，仅演示拒绝和补发 |
| M3 2a7f41e | 四种成熟时间及 5,748 组同刻对有实测。生长、秘密通知、修复快照分别验证，未见两名调用者浇水、断渠、掉线重启后继续干预的完整链。农田 [store.rs](../../crates/xingshu-pack-farm/src/store.rs#L71) 先删旧档再改名，存在中断空窗 |
| M4 2658aa8 | 1+10 运行三轮。12 人港口第二轮由测试代码调用 set_goal 分配拒单或分享，未证明逐人自主探索、改目标与自由局 R02–R03 |
| M5 d443d83 | 分区、双端扣费、尾矿分配样例通过。R50 未验 42/23 竞争。R51 测试合计 130，未覆盖规定的 170 和 110。缺命令驱动的完整产线 |
| M6 ffd24cf 至 f0a4d65 | 独立投票、合同、清算和跨包转账有样例。最新跨包用例手工分发，再从头执行两次比核心摘要，未恢复 Mod 状态。原用例对多签不足的外层回执也断言 Applied。两项经济反例阻断验收 |
| M7 a37700e | 四档仅为逐人 Mint、单次推进。未测生产、集中失效、离线、订阅与轮询对照、冷热恢复、漏机会、最差等待及资源开销，R95 未通过 |
| M8、M9 00e5fe5 | 有协议草案和单个无工业核心测试。缺独立第三方仅凭文档接入的记录、可分发独立游戏与盲题结果。R12、R83、R94 未完成 |
| SQLite 774536e、be8fd7b、85c3e30、94cac8c | 可提交事件、调用者提供的回执和 outbox。D2 测试从测试内保留的授权与命令重新构造世界，再比摘要。未从库独立重建队列、授权、查重、随机和在途状态。未见 v1 到 v2 迁移验证 |
| 网关与 Mod | 94cac8c 的撤销归属、公共池和授权子集测试及 51f48f7 的回归均通过。DefenseGuard 源码注明离线替身，ApiGateway::act 直接使用协议，未串联独立 ACL、防御和 Mod 否决。可选模块的单测不能证明端到端强制执行 |

## 工程检查 E01–E32

“未测”表示缺少完整判据证据，列出的子项已检查。以下结果限本提交和单机环境。第 27 节其余未列为实测通过的场景均不签收，未做附录 C 全量发布验收。

| 结果 | 编号 | 证据与限制 |
|---|---|---|
| 通过 | E04、E06、E07、E08、E18 | 无原缓存的归档重建、无模型居民复审、空世界、M0 固定场景 D1、核心与 CLI 独立 37 项。E18 只确认无玩法包可运行 |
| 失败 | E09、E10、E12、E13、E15、E16、E20、E28、E29、E30 | 见反例。E16 金额加总守恒，但处分权错误 |
| 失败 | E11、E19、E22 | 缺独立恢复路径且未做四边界崩溃演练。原交接将 SQLite 同时列作已交付与未搭建，核心子集仍写 18 项。D2 漏检，D3 仅对照两种编译配置，未测调度和 D4 |
| 未测 | E01、E02、E03、E05 | 未做中断续建、原目录失效、跨盘和全新系统复原。Cargo 离线通过，未物理断网。默认 rustup 无工具链，临时选择本机已装版本，仓库只有 rust-version 最低版本声明，未精确锁定 |
| 未测 | E14、E17、E21 | 不同世界样例、时钟回拨分段、父目录及绝对路径通过。同世界多分支重试、迁移中途机会和真实链接越界未全测 |
| 未测 | E23、E24、E25、E26 | 队列、冻结、随机、预览、取消和拒绝子项通过。影响未来获知的事件未纳入世界摘要，未完整覆盖重启抽取、旧任务恢复及失败成本矩阵 |
| 未测 | E27、E31、E32 | 版本锁定、清单校验、熔断器有测试。缺真实在途订单跨版本、关包残留、熔断后其他角色机会与义务对照 |

## 实测记录和复跑

Windows x86_64-pc-windows-gnu，rustc 1.100.1 (20ddd0171)，cargo 1.100.1 (3acc79c0c)，已备齐锁定依赖。先从 Git 归档的干净副本执行下列原检查，再用另一份副本复现反例。两组相互隔离。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo test --locked --offline -p xingshu-core -p xingshu-cli
cargo run --locked --offline --bin xingshu -- empty --ticks 100
cargo run --locked --offline --bin xingshu -- run-m0 --scenario all
cargo run --locked --offline --bin xingshu -- replay-check --scenario all
cargo run --locked --offline --bin xingshu -- m1-demo
cargo run --locked --offline --bin xingshu -- m2-diff
cargo run --release --locked --offline --bin xingshu -- bench
```

格式和 Clippy 通过。原测试 95/95，核心与 CLI 子集 37/37，M0 两次各 7/7。m2-diff 定位索引 1。Release 两次和 Debug 一次四档摘要逐档相同，均与 [a37700e 的旧记录](../benchmark-001.json) 不同。期间摘要字段发生变化，跨提交不一致不能据此判定同版本失步。耗时为本机样本，不用于推算承载量。

| 角色数 | Release 两次耗时（ms） | 当前摘要前 12 位 |
|---:|---:|---|
| 10 | 0.209 / 0.068 | 027f00be6e23 |
| 100 | 0.981 / 0.270 | f3b19fa002c2 |
| 1,000 | 5.787 / 2.752 | 264135720f39 |
| 10,000 | 71.450 / 29.405 | 03319ab1b382 |

从项目根目录运行以下 PowerShell，每次使用新目录，避免复用数据库。当前版本应报告 2 + 10 项失败。整改后将归档版本替换为待验提交，先复跑原检查，再确认所有反例通过，并补做故障恢复和完整玩法链。

```powershell
$ErrorActionPreference = 'Stop'
$dir = "target/audit-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $dir | Out-Null
git archive --format=tar -o "$dir/source.tar" f0a4d65
if ($LASTEXITCODE) { throw 'git archive failed' }
tar -xf "$dir/source.tar" -C $dir
if ($LASTEXITCODE) { throw 'tar failed' }
Copy-Item docs/acceptance-f0a4d65/world.rs "$dir/crates/xingshu-store-sqlite/tests/acceptance.rs"
Copy-Item docs/acceptance-f0a4d65/econ.rs "$dir/crates/xingshu-pack-econ/tests/acceptance.rs"
Push-Location $dir
try {
    cargo test --locked --offline -p xingshu-store-sqlite -p xingshu-pack-econ --test acceptance --no-fail-fast
} finally { Pop-Location }
```
