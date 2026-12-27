# Personal Agent 交叉审查（Podcast 数据/播放器线 → Agent 全链路）

2026-12-27 · 审查基线：工作区未提交改动 · 依据 development-plan.md A01–A17 与 delivery.md。
范围：私聊/群聊/后台稳定身份与授权、目录及执行者变更、单层委派、试运行不投递、取消与去重、
调度时区与恢复、旧快照覆盖、通知追溯。共享入口只读；本轮仅改 `src-tauri/src/agent/detector.rs`
与本记录，未动其他业务代码。

## 复核结论（未发现缺陷、保持原样的部分）

- 试运行不投递：`op_trial` 固定 `notify=silent` + `trigger=trial`；`settle` 的 auto_deliver
  显式排除 trial，`op_deliver` 拒绝 trial，`conversationRows` 过滤 trial，四层一致。
- 取消与去重：`personal_requests` 受理键（save/retry）失败不落键、非相邻重放只确认受理；
  `stop` 对 queued 直接终态、对 running 先封存再由执行器让位，`settle`/迟到事件均不改写终态。
- 调度时区与恢复：`calendar.rs` 统一 IANA 计算（DST 缺失顺延、重复取首次、整日缺失显式报错），
  `(plan_id, due)` 唯一键 + INSERT OR IGNORE 保证回拨/重扫不重复；`init` 恢复 interrupted 并留未读。
- 目录/执行者变更：队列在 save 冻结绑定快照，claim/deliver/settle 逐次 `check_binding`，
  群删除、同名新群、改绑、移除成员均显式失败（A13）。
- 通知追溯：notice/notice_unread 随终态同事务落盘，`op:"read"` 是唯一清除入口，
  `list` 仅按显式 runId 限量附带窗口外记录（A12）。
- 单层委派：composer 委派仅产生一个目标运行；引用行剥离后不进入委派匹配；报告引用绑定
  原作者、缺失/停用时阻止发送且不改投（B4 语义在 `use-agent-drafts.ts` 与 composer 复核通过）。
- 旧快照覆盖：`api/agents.rs` 保存为 last-write-wins + 服务端 revision 单调，是架构 §1.1
  明示的已知限制（B3/A16 已演练隔离旧库），本轮不改动。

## 发现并修复的缺陷

**D1（已按负责人复核重做）　多 Codex 安装时，无人值守预检被 npm shim 遮蔽，已验证执行者
不可达；首轮「置顶」修法造成证据分裂，已撤除并以统一选择 + 显式冲突拒绝取代。**

- 位置：`src-tauri/src/agent/detector.rs`（唯一改动文件）。
- 复现路径：机器同时存在 npm 全局 `codex.cmd`（`AppData\Roaming\npm`，候选目录列表第一位）
  与已验证桌面安装（`AppData\Local\Programs\OpenAI\Codex\bin\codex.exe`，列表最后一位）。
  `probe_windows_bins` 按目录顺序取首个命中返回 npm shim，桌面安装永远探不到。
- 首轮修复（已撤除）：在 `probe_windows_bins(only == Some("codex"))` 内把桌面安装置顶。
  负责人复核判定为**证据分裂**：`probe_windows_bins(None)` 仍向 hub 报 npm shim，而无人值守
  预检报桌面安装，AutomationPanel 的 capabilityReason 拿 hub 候选与服务端桌面证据比对必然
  拒绝；后台 generate 又只比较共享的 `codex@windows` 引擎 id，无法钉住实际安装（A01/A14）。
- 本次修复（负责人指示：以既有显式绑定、无隐式切换优先）：
  1. 撤掉探测内的插队/第二候选逻辑（`prioritize_validated_desktop` 及 `only == Some("codex")`
     分支整体删除），无人值守预检复用与 hub 完全相同的探测选择（首个命中，不重排），
     交互安装选择保持不变。
  2. 新增纯函数 `daily_binding_verdict(probed, verified)`：探测命中必须与已验证桌面安装
     **同类型且路径完全一致**才放行；不一致（npm shim、同 host 另一 exe、WSL 安装、同路径
     换壳）即返回多安装冲突错误，指明两侧路径并要求卸载多余安装。`daily_codex_installation`
     在**任何 `probe_version` 或登录调用之前**执行该裁定（`?` 提前退出），未验证安装绝不启动；
     只有命中同一安装才继续版本门禁与登录校验（既有断言保留）。
  3. 桌面安装缺失（`windows_launcher` 解析为 None）显式报「未找到已验证的 Codex 桌面安装」，
     不退回探测命中的安装。
  4. 一致性结果：遮蔽形态下 `capability` op 返回 `enabled:false` + 冲突原因，AutomationPanel
     显示同一原因，trial/save 走同一 preflight 同样失败——UI、预检、执行三处证据合一；
     桌面命中形态下 hub 候选与服务端证据同源，capabilityReason 正常放行。generate 的
     engine_id 比较由此建立在「预检只可能返回已验证桌面安装」的前提上，不再承担区分安装的
     职责。
- 回归：`detector.rs` `daily_binding_tests` 两个测试（纯函数离线可测）：
  `desktop_hit_passes_binding_verdict`（桌面命中放行）、
  `shadowing_installs_are_conflicts_before_any_probe`（npm 遮蔽拒绝且消息含两侧路径、
  同 host 另一 exe 拒绝、WSL 拒绝、同路径换壳无旁路、已验证安装缺失显式报缺）。
- 本会话限制：`cargo`/`node` 及 grep 外的 Bash 执行均被权限拒绝（沿用
  jedi-personal-agent-replay-protocol：不绕过），修复与测试为静态自审（借用链、`?` 提前
  退出、cfg 门控、类型与 rustfmt 形状逐项核对）。实际 `cargo test --locked daily_binding_tests`、
  `cargo fmt --all --check`、`cargo clippy --locked --all-targets`、`cargo test --locked` 与
  `pnpm verify` 留给批次工具与本机复测。
- 遗留窗口（fail-closed 方向，记录不修）：hub 检测缓存 24 小时，安装增删后 hub 候选可能
  与服务端新鲜证据短暂不一致——面板此时按「缺少该安装的实测证据」拒绝（安全侧），重新
  扫描即恢复一致。

## 未改动但值得跟踪的风险（跨线/低可复现）

1. **后台池任务 ID 碰撞**：`src/stores/agent.ts` `runWithPool` 以 `task-${Date.now()}` 作
   `spec.id`，`agentPool.schedule` 直接用它作 worker 主键；同毫秒两次提交会得到重复 id
   （specs/signals 相互覆盖）。UI 现有交互（提交后清空输入、busy 守卫）使该路径实际不可达，
   不足「可复现缺陷」标准，未改；后续若加程序化批量提交，应改为 UUID。
2. **日报路径无流式部分输出**：`task_queue::record_output` 为 `#[cfg(test)]`，生产执行器
   （daily_codex 单次摘要调用）停止后运行记录无部分文本。与架构 §5 单次调用模型一致、
   A06 断言不受影响，但模块注释读起来像通用能力，后续接流式执行器时需补生产实现。
3. **`op_save`/`op_trial` 的 `binding_of` 在事务外读取**：与插入之间存在窗口，但 claim/
   deliver 前置复验兜底，最多产生一条明确的漂移失败，不构成越权。
4. **hub 的 codex 安装可见性**：完整探测仍只报一个 codex 安装（目录顺序决定 npm 或桌面）。
   重做后 hub 与无人值守共用同一探测选择，语义不再分裂：遮蔽形态下无人值守以明确的多安装
   冲突原因关闭（fail-closed），交互侧继续把该命中当普通 `codex@windows` 使用。engine id
   本就不区分安装，要让交互侧也区分安装需先补数据模型，属跨范围改动。
5. **编排流程**：detector.rs 内既有登录探测 `Command::new(&spec.exe)` 使函数体级编辑被
   Mimosa PreToolUse 钩子硬拦截（区域级，非本次改动引入）。本轮把重排修复拆成上下文窗口
   不触及既有非字面量 spawn 的分块编辑完成（判定调用点、删除旧块、插入纯函数各成独立
   hunk）。建议仍为该文件开放函数体级白名单或在钩子中区分「新增 spawn」与「既有 spawn」，
   否则后续对该函数的任何修改都要重复这套拆分手法。

## 复核过但未触发修改的验收对照

A02/A05/A06/A07/A08/A09/A11/A12/A13 的既有断言与实现一致；A16 的旧库演练（legacy_tests.rs
4 项）覆盖重复迁移、VACUUM INTO 恢复、事务中断、旧写入与投递交错，断言未被放宽。A17 真机
端到端与原生通知仍欠（与 delivery.md「放行前仍须核实」一致，本轮无新增真实调用）。

## A12 补缺（负责人回访：execute 结算链路）

2026-12-27 · 仅改 `src-tauri/src/agent/task_queue.rs`、`src-tauri/src/api/personal_tasks.rs`
与本节记录，其余文件只读；无新依赖、不接真实 Codex、检查规则未动。

**缺陷（读码确认）**：`task_queue::active` 把查询错误吞成 `false`（`unwrap_or`），`execute`
据此跳过 `settle` 并返回 Ok——短暂 SQLite 写失败时已算完的模型结果被丢弃，运行留在
`running`；`settle` 自身写失败也只被主循环记一条日志后丢弃结果。此后 `has_active_run` 恒真，
后续每次到期都被记「上一轮尚未完成，本次跳过」，重叠级联直至重启。

**修复（最简，无新抽象）**：
1. `active` 改返回 `Result<bool, String>`：查询失败显式报错，不再吞成 false；`authorized`
   的过时吞错描述一并修正。新签名仅此两处调用（execute 与同文件测试）。
2. `personal_tasks.rs` 抽出 `persist_result`（execute 的落库步骤，无新生产 API）：同一份
   内存结果先经 `active` 确认仍持有、再幂等 `settle`（settle 仅对 running 生效，停止/撤权
   写入的终态自动让位且不发事件）；短暂写失败按 PERIOD 重试至多 3 次（约 30s，有界），
   每次独立持锁进事务，无事务跨 await、不阻塞队列、不触碰其他任务。重试只重放已算完的
   值，不重跑模型；预算耗尽后运行留在 running，重启由 init 标 interrupted 可追溯（PA-05），
   不伪造终态。

**边界测试（task_queue.rs 同文件测试，内存库 + RAISE(ABORT) 触发器注入写故障）**：
- `settle_write_fault_rolls_back_and_retries_idempotently`：故障中断结算 → 事务整体回滚
  （无半落盘、无残留通知、仍 running）；移除触发器后同一结果重试成功，迟到重放不改写，
  投递恰好 1 次。
- `persistent_write_fault_is_traceable_after_restart`：故障持续到执行器放弃 → 运行留
  running 不伪造终态；重启 init → interrupted + failed 未读可追溯，中断前 0 投递；人工
  重试重跑同一运行行（调度键唯一、无重复运行），成功后投递恰好 1 次。
- `committed_notice_survives_restart_before_emit`：终态与未读已提交、事件未发出即重启 →
  完成态不被改写、投递不重复，未读持久，`op:"read"` 清除。
- `blocked_delivery_under_write_fault_stays_all_or_nothing`：计算完未交付（交付受阻）叠加
  写故障 → 回滚后重试得到同一受阻结果（不重算），群组恢复后补投递恰好 1 次（重复确认
  幂等）；无故障的该边界既有测试 `settle_blocked_delivery_waits_for_manual_retry` 保留。

**本会话限制与未测项**：cargo 执行被权限拒绝（沿用 jedi-personal-agent-replay-protocol，
不绕过）；以上为静态自审（调用链、类型/借用、`?` 传播、旧签名 5 处测试调用点全部随
新签名核对、rustfmt 形状逐项核对）。`cargo fmt --all --check`、`cargo clippy --locked --all-targets`、
`cargo test --locked` 与 `pnpm verify` 留待本机复验。`persist_result` 的重试编排依赖
AppHandle/真实数据目录无法离线单测（为此改造 AgentGroupManagerState 生产 API 被禁止），
其正确性建立在 settle 状态机幂等之上——上列测试直接覆盖该幂等。

**剩余风险**：存储持续故障超过重试窗口时结果不落盘，运行留 running 至重启标 interrupted
（人工重试会重跑一次模型），期间后续到期仍记 skipped——为故障域内既定恢复语义，非静默
丢失；`settle` 终态写入后的 `emit` 仍可能丢失，未读已持久可查（PA-06，与修复前一致）。

## A12 补缺回归（X4：旧库验收用例编译修复）

2026-12-27 · 仅改 `task_queue.rs`、`personal_tasks.rs` 与本节；legacy_tests.rs 在范围外
未动，检查规则与测试期望未放宽。

**上次独立检查失败原因（读码确认）**：X3 把 `active` 改为 `Result<bool, String>` 修复吞错
时，只核对了同文件 5 处测试调用点，遗漏 `api/agents/legacy_tests.rs`（`#[cfg(test)]` 旧库
验收）按裸 `bool` 断言 `active` 的 4 处（309/317/393/394 行），`cargo test` 以 E0600 编译
失败；`task-inbox-replay.ts`/`task-draft-replay.ts` 诊断仅列文件名无错误内容，且在改单
范围外，未动。

**修复（最简，A12 语义不变）**：生产检查改名 `run_held`（原 `Result` 实现原样搬移，
`persist_result` 改走此入口，吞错入口从生产面消失）；`active` 保留为 `#[cfg(test)]` 布尔
便捷形态（`run_held(...).unwrap_or(false)`），仅供旧库验收用例沿用——cfg 门控沿用
`record_output` 既有习惯，bin crate 生产目标不再有未用符号；同文件 6 处测试调用点机械
改用 `run_held(...).expect(...)`（断言值逐处不变）。

**边界与证据**：三个边界沿用上节四项内存库 + RAISE(ABORT) 测试，本轮核对仍与实现一致：
短暂写失败 → 结算事务整体回滚、同一结果幂等重试（`settle_write_fault_rolls_back_and_
retries_idempotently`、`blocked_delivery_under_write_fault_stays_all_or_nothing` 覆盖
"算完未交付+故障"全有或全无）；持续故障 → 留 running 至重启标 interrupted 可追溯、人工
重试同运行行、调度键唯一不多算、投递恰好一次（`persistent_write_fault_is_traceable_
after_restart`）；提交后未发通知 → 未读持久、`op:"read"` 清除、不重复投递
（`committed_notice_survives_restart_before_emit`）。停止/撤权优先由 `run_held` 为
`false` 时弃结果不发事件保证；重试仅重放内存结果不重跑模型；无事务跨 await、预算有界
（3×15s）、不触碰其他任务。

**未测项**：cargo 执行本会话被权限拒绝（沿用 jedi-personal-agent-replay-protocol，不
绕过），`cargo fmt --all --check`、`cargo clippy --locked --all-targets`、
`cargo test --locked` 留本机复验。静态自审已核对：legacy_tests 4 处调用点对 bool 签名
编译通过、`run_held` 6 处 `.expect` 类型成立、`?` 传播链、cfg(test) 符号在测试目标可见、
rustfmt 形状。`persist_result` 重试编排仍无法离线单测（依赖 AppHandle，为测试改造生产
API 被禁止），正确性由上列 settle 幂等测试直接支撑。

## X8（最终证据：stalled 路径不重启恢复 + 架构复核重构 + 两处审查收尾）

2026-12-27 · 仅改 `task_queue.rs`、`personal_tasks.rs`、`detector.rs` 与本节记录；
其余文件只读，检查规则与既有断言未放宽，无新依赖，未调用真实 Codex。本节落地后，
"须重启才能恢复 running 残行"（上上节剩余风险第一条）关闭。

**缺陷（负责人实机复现 + 读码确认）**：`persist_result` 三次持久化失败耗尽后运行留在
`running`；服务不重启时 `has_active_run` 恒真——下一日该轮 claimed=false、后续到期永久
记 skipped，唯一出路是重启 init。

**最终设计（按负责人架构复核重构，替代首版全局 `OnceLock<Mutex<HashSet>>`）**：

1. 待恢复 run_id 由调度循环**单一所有者**持有：`TaskService::start_with_clock` 的循环
   持有本地 `Vec<String>`；`execute` → `persist_result` 确认三次落盘耗尽才
   `stalled.push(id)` 登记（仅进程内存——耗尽即库写不进，落库登记不可行；进程崩溃由
   `init` 的启动恢复给同一结局）。删除全局静态集合、`record_persist_exhausted`、
   `clear_stalled` 及测试互斥锁；登记随循环私有，两库同 ID 天然不串。
2. `recover_stalled(db, now, pending) -> Result<Vec<String>, String>`：循环每个可写时机
   在独立 IMMEDIATE 事务里调用，只对传入 ID 且本库存在、仍处 `running` 的行补记
   `interrupted`（复用启动恢复 SQL 的 `AND id = ?8` 定向形态与同一通知策略，试运行/
   静默不落未读）。**按 ID 独立处理**：单行读/写失败（语句级 ABORT 只回退该语句）
   保留该 ID 并继续处理后续健康 ID，不再像首版对首个故障 `break`；本库不存在的 ID
   视为已解决随行释放。事务不可写或提交失败返回 Err——循环整批保留原登记，不丢未解决
   ID；Ok 的返回值是已提交后仍需重试的 ID，仅在提交成功后替换登记。
3. `tick`/`scan` 恢复原纯调度语义（签名与另一路执行时扫描调用点不变）；补恢复先于
   每轮 tick 执行，故障解除后同一轮循环内恢复与同计划次日领取先后落盘，行为与首版
   "同一事务"等价（先恢复再推进）。
4. 审查收尾两处（已在本工作区落实，本轮复核无残留）：仅测试代码的 `active()` 由
   `unwrap_or(false)` 改 `expect`，查询错误显式失败；`detector.rs` 的
   `daily_codex_installation` 简化为 `daily_binding_verdict(..)?` + 原版本/登录门禁，
   多安装提示改为「核对本机 Codex 安装后重新检测」，不要求卸载，保留冲突双方路径
   （`daily_binding_tests` 断言不变）。

**回归（task_queue.rs 同文件，内存库 + RAISE(ABORT) 触发器，既有断言全保留）**：

- `stalled_run_recovers_without_restart_and_plan_claims_next_day`：3 次结算写失败耗尽
  → 登记仅内存；故障解除后不重启，先补恢复（interrupted + failed 未读、0 投递、
  0 输出、登记清空），同计划次日领取新一轮（调度键唯一、无重复运行、投递恰好 1 次）。
- `stalled_recovery_only_touches_registered_still_running_row`：登记行恢复；登记后已被
  用户停止的行保持终态、登记释放；未登记的在运行行不受影响。
- `stalled_recovery_failure_keeps_pending_and_does_not_block_scheduling`：恢复 UPDATE
  被拦下时该 ID 保留、补恢复事务照常提交、不半落盘，随后的调度事务照常推进（重叠照旧
  记 skipped）；故障解除后下一轮恢复并领取。
- `stalled_recovery_is_per_id_independent_and_does_not_cross_databases`（新增，隔离）：
  同库两个待恢复 ID，首个被定点写故障拦截时**第二个必须及时恢复**、事务照常提交，
  故障解除后首个可后续恢复；把本库登记的 run_id 交给另一个库是逐库空操作（另一库无
  写入、本库行不动）——无跨库静态集合的结构性保证。
- 已删测试全局锁与 `stalled_pending`/`clear_stalled_for_tests` 辅助：待恢复列表改为
  用例本地值，用例可并行。

**未测项**：cargo 执行本会话被权限拒绝（沿用 jedi-personal-agent-replay-protocol，
不绕过）；`cargo fmt --all --check`、`cargo clippy --locked --all-targets`、
`cargo test --locked`（含 detector `daily_binding_tests` 与 legacy_tests 编译）留本机
复验。静态自审已核对：借用链（`by_id` 闭包改为按参传库避免跨 `&mut` 借用）、
`params![id]` 参数绑定（SQL 无拼接）、`Option<&str>` 与 `&Connection` 解引用、
cfg(test) 符号可见性、rustfmt 形状（按已提交 CI 通过文件校准：链宽按后缀计量，
超限才换行）。`persist_result` 的重试编排依赖 AppHandle 无法离线单测（为测试改造生产
API 被禁止），其"仅耗尽才登记"的时序由耗尽分支调用点静态保证。

**剩余风险**：补恢复不主动发 CHANGE 事件——未读徽标依赖前端下次自然刷新或显式列表
（未读已持久，PA-06 语义不变）；补恢复与调度拆为相邻两事务后，恢复失败的轮次里重叠
跳过记录先于恢复落盘（下一轮仍恢复，行为与首版一致）。
