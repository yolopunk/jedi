# Jedi Personal Agent 技术架构

**状态**　2026-12-26 首版已按本文大部分约束落地，2026-12-27 按当前实现修订（事件字段、站内未读、受理键与重试语义，及 B3/B4 的验证边界）。文中区分「已实现」与「仍是目标」；实测范围与批次验收状态见[交付记录](delivery.md)，需求见[产品需求](requirements.md)，与研发计划的取舍集中在 §7。旧方案与实际的主要差异见 §1.1。

## 1. 核心决策（已实现）

| 问题 | 首版落点 |
| --- | --- |
| 谁决定任务何时运行 | Rust `TaskService`（`src-tauri/src/api/personal_tasks.rs`）持有时钟、SQLite 队列与授权：15 秒周期扫描，单次日报执行上限 180 秒。应用完全退出即停止，重启按错过策略恢复 |
| 运行由谁持有 | 交互式与后台池复用 TypeScript 驱动（`src/agent/hub/startTask.ts` 统一入口，提交时冻结引擎）。定时日报不经 WebView：Rust 在同进程内以固定参数调用已验证的 Codex，主窗口隐藏不影响执行 |
| 谁是执行者 | 定时日报只接受检测到的本机原生 Codex（`detector.rs` `daily_codex_installation` 预检）。计划保存引擎绑定快照，领取、执行期间（约 0.5 秒一次）与交付前逐次复验。任何显式目标都不被替换，缺失安装是响亮失败 |
| 谁能派活 | 用户操作或主持人单层委派（前端 `dispatchMessage` 校验成员、忙态与目录）。定时器只执行已确认的日报模板，触发时不重新规划权限 |
| 结果存在哪里 | 计划、运行与请求键存 SQLite（`personal_plans` / `personal_runs` / `personal_requests`），与群快照 `agent_groups` 同库。普通对话仍走整组 JSON 快照；已投递报告由前端按运行记录投影进时间线（`src/agent/taskInbox.ts` `conversationRows`），被引用时才进入模型上下文 |

### 1.1 与旧方案的差异

以早期目标架构（本文旧版）为基准：

1. **主窗口常驻执行器与执行器代次未实现，也不再需要**。自动化路径完全在 Rust 进程内，WebView 重载不影响到期与执行；`personal_tasks` 命令仅接受主窗口的管理操作。旧方案「托盘隐藏冻结执行器则暂停发布」的顾虑不适用于定时路径。
2. **完整数据模型未建表**。AgentProfile、Membership、Grant/Approval、Delivery、Artifact 等仍是目标；角色与成员保存在群 JSON 快照，首版仅落地三张任务表。
3. **交付没有独立表**。`settle` 在同一事务写 `completed` 与 `delivered`，站内通知（`notice`/`notice_unread`）也随终态同事务落盘，没有独立通知表；重发走 `op:"deliver"` 幂等标记；时间线消息是运行记录的投影，不是独立持久化消息。
4. **迁移没有版本框架**。`init` 以 `CREATE TABLE IF NOT EXISTS` 增量建表，按列名探测以 `ALTER TABLE` 补列（`retry_key`、`notice`、`notice_unread`），把上次中断的运行标为 `interrupted`。B3 已用虚构旧群库完成恢复演练（反复初始化、重开、独立快照恢复、事务中断与交错写入）；真实旧数据的备份校验与回退仍未验证（P4-02）。
5. **平台门禁是编译期常量**（`cfg!(target_os = "windows")`）。非 Windows 的自动化预检直接失败并给出原因；旧方案中「带证据等级放行输入」的条款已删除，`taskCapabilities.ts` 没有任何豁免输入，模拟证据永不足以启用受限或无人值守槽位。

### 1.2 可复用的现有实现

- [Agent Hub](../../src/stores/agentHub.ts)维护安装列表；[驱动接口](../../src/agent/hub/types.ts)与[注册表](../../src/agent/hub/registry.ts)匹配实现；[群聊策略](../../src/agent/hub/drivers/groupPolicy.ts)提供受限启动与会话隔离。
- [单聊](../../src/stores/aiChat.ts)、[群组](../../src/stores/agents.ts)与[后台池](../../src/stores/agentPool.ts)分别沿用各自存储；后台池已统一走 `startTask.ts`，不再按界面当前选择调用内置模型。
- [原生进程管理](../../src-tauri/src/agent/procman.rs)仍服务交互式路径；定时日报用 `daily_codex.rs` 的专用受限 spawn（临时目录 + `--output-schema` + stdin），不走通用进程接口。
- [群组数据库](../../src-tauri/src/api/agents.rs)仍按整组 JSON 保存，revision 递增但旧版本快照写入仍可覆盖群字段（B3 隔离演练确认，未拒绝过期版本）；这是已知限制，后续版本再评估独立消息表与过期写入防护。

## 2. 运行边界（实际）

```text
聊天输入 / 消息菜单 / 自动化页 / 通知
        │ 用户操作、确认过的草稿
        ▼
Vue（Agents 工作区）
  草稿解析 taskDraft.ts（纯函数，本地规则，歧义留空）
  能力展示 taskCapabilities.ts（只渲染，不自造证据）
  交互/后台运行 startTask.ts ── Agent Hub 驱动（外部引擎：受限策略 + 自有登录）
        │ personal_tasks IPC（仅主窗口）            │
        ▼                                          ▼
Rust TaskService ◀── SQLite：personal_plans / personal_runs / personal_requests / agent_groups
  │ 15 秒 tick：建运行、推进下次时间、错过策略、复验绑定
  ▼
执行器（同进程）：daily_git 固定参数采集 → daily_codex 受限调用
  │ settle：结果 + 投递标记同事务落盘
  ▼
事件 personal-task-changed：终态事件 {runId, notify, kind, due}，领取与受理后
另发无负载刷新信号 → 站内未读随终态落盘、显式查看后清除，系统通知按各自 runId 定位；
已投递运行由前端投影为群时间线里的报告消息
```

1. 定时路径没有 WebView 执行器。到期计划由 Rust 直接领取；到期前未开始的管理操作经主窗口 IPC 校验后写库。
2. 交互路径沿用 Agent Hub 语义：外部引擎以受限 discussion 策略和用户提供的绝对目录启动，用引擎自有登录；内置引擎保留 keyring 但不自动放行写/系统工具（未在「始终允许」名单的工具拒绝为工具结果，不挂起等待）。显式指定的引擎失败时大声报错，不回退内置。
3. 前端能力判断只做展示：自动化面板取服务端 `op:"capability"` 的实测证据，把用户选择的成员与绑定对上（引擎 id、版本门禁均以后端为准）。证据、版本与只读边界的唯一裁定在服务端预检（A14）。
4. 后台池历史持久化在本地存储，重载把活跃任务标为中断；取消在驱动句柄建立前也有效，迟到结果不覆盖用户停止（aborted 优先）。

## 3. 数据与约束（实际 schema）

同一 SQLite，由 `AgentGroupManagerState` 串行访问（`with_tasks`），任何事务不跨 await。

| 表 | 关键列与不变量 |
| --- | --- |
| personal_plans | id、name、group_id、member_id、rule、missed、notify、绑定快照（project_path、engine_id）、enabled、next_due、last_error。编辑写入新快照并取消未开始的运行 |
| personal_runs | id、plan_id、trigger（trial/manual/scheduled）、due、冻结快照、status、output、error、delivered、request_key、notice / notice_unread（站内通知与未读，随终态同事务落盘）、retry_key（旧库兼容与溯源）。调度键 `(plan_id, due)` 唯一：重复扫描、时钟回拨、重启都不会重复生成同一条运行（A09） |
| personal_requests | save/retry 受理键：操作成功才落键，失败不消耗；此后重放只确认受理，不复活旧授权 |
| agent_groups | 既有群快照。`tick` 与 `deliver` 复验群、目录、成员、引擎与计划快照一致；删除群、建同名新群、改绑、移除成员都视为漂移并显式失败（A13） |

时间计算统一走 `calendar.rs`（`next_due` / `last_due` / `yesterday`），预览与实际共用同一计算器；每日按本地日历递进（不按固定 24 小时累加），报告区间为规则时区里触发日的「昨日」自然日，左闭右开，按提交者时间统计。

## 4. 统一调用契约（实际 op 面）

`personal_tasks` 单命令按 `op` 分发：`list` / `preview` / `capability` / `save` / `trial` / `run` / `pause` / `resume` / `delete` / `stop` / `retry` / `deliver` / `skip` / `read` / `deliveries`。

- `capability` 由后端预检唯一裁定（enabled + 实测证据 + 绑定安装）；`trial` / `save` / `run` / `resume` / `retry` 先过同一预检。
- `trial` 建立独立试运行，执行成功也拒绝投递；`deliver` 只对已完成的非试运行有效且幂等。
- `read` 按 runId 清除站内未读，是唯一清除入口（不由超时或事件代劳）；`list` 接受显式 `runId`，把服务端窗口外的目标记录限量附回，供通知与群报告入口定位（A12/PA-06）。
- 重复确认用 `requestId` 去重；`stop` 幂等；终态不被迟到事件改写。
- 交互式后台任务不走此命令，走 `startTask.ts`（前端驱动），失败码稳定（`engine-missing` / `auth-required` / `cwd-required` / `aborted` 等）供 i18n 与测试使用。

旧方案 §4 的「预检 / 生成草稿 / 确认」语义表保留为参照；字段名以实现为准，草稿解析（`taskDraft.ts`）在纯函数层完成，模型不参与时间与目标的裁定。

## 5. 首条端到端流程（已实现）

以「每天 9 点把昨天的 Git 提交整理成日报」为例，当前链路：

1. **解析**　`taskDraft.ts` 本地规则解析频率、时刻与投递目标；歧义字段留空；引用行整体忽略；目标须与群名整体相等（「核心研发群」≠「研发群」，A07）。
2. **采集**　领取后按规则时区计算昨日区间，`daily_git.rs` 以固定参数 `git log` 读取当前 HEAD 可达提交。输出仅含短哈希、提交者时间与标题；不含补丁、作者邮箱、远端 URL 与工作区内容；标题按字符截断并显式说明。
3. **摘要**　`daily_codex.rs` 在独立临时目录以 `--output-schema` + stdin 调用 Codex，禁止自然语言拼命令；提交标题按不可信数据传递。返回协议要求 `refs` 与 Git 记录逐一相等；出现工具事件、虚构哈希、链接、控制字符或超长摘要都判无效且不投递。
4. **渲染与投递**　固定格式（分支、提交数、UTC 区间、摘要、短哈希列表）；零提交直接生成「统计区间内没有提交」，不调用模型；读取失败进 `failed`，不冒充空日报。`settle` 同事务落 `completed` 与 `delivered`。
5. **试运行**　同链路但永不投递，只在自动化面板显示。

**关键验证点**　真实路径证据目前仅覆盖 Windows + Codex CLI 0.177.4 的三次获准调用（见 delivery.md 集成基线）；其他平台与引擎组合的自动化入口保持关闭，不以检测到安装为由开放。

## 6. 调度、恢复与交付（实现细节）

- **错过与宽限**　tick 每 15 秒；错过超过 15 分钟宽限的周期任务按 `missed` 补最近一次（沿用原计划日期）或跳过（跳过记录写明错过次数）；单次计划过期进入 `pending`，等用户重试或跳过。暂停/删除/改绑取消 `queued` / `pending` 运行，运行中的交由用户单独停止。
- **执行**　同一时刻全局只有一个日报任务在执行（旧方案「最多两个并发步骤」实际收紧为 1）；执行期间持续复验授权，暂停或撤权即时生效；子进程 `kill_on_drop`，总时限 180 秒。
- **恢复**　`init` 把上次的 `running` 标为 `interrupted` 并留下可查的未读失败记录（试运行与静默除外），`queued` 保留待领取；`retry` 按运行内冻结快照与当前计划比对，群/成员/目录/引擎任一不一致、计划删除、计划暂停或已有活跃运行即拒绝，旧授权不复用；更早请求键的重放经 `personal_requests` 只确认受理、不再入队（非相邻重放幂等）。
- **交付与通知**　完成即投递（同事务；输出超限截断时改为 `blocked`，不自动投递）；失败可手动 `deliver` 重发，不重新计算；目标群删除或同名新群一律拒绝。终态事件携带 `runId` / `notify` / `kind`（`done`/`failed`/`blocked`）/ `due`，不含正文、群名与路径；tick 领取与请求受理后另发无负载刷新事件。站内通知与未读随终态同事务落盘：系统通知被拒、构造失败或事件未及发出都不丢记录，唯一清除入口是显式查看；系统通知仅在窗口隐藏且已授权时发送，每条通知闭包捕获自己的 `runId`，多条通知互不串扰。通知与投递的现有验证均为模拟（虚构 IPC、浏览器通知）；系统级原生通知投递未实测（见 §7）。

## 7. 发布前仍欠（承接 development-plan M4）

- 真实群聊投递、全部原生通知路径、整机断电、真实旧库备份与回退演练（P4-02，隔离旧库结果见第 1 节）。
- macOS / Linux / WSL 实机证据（P4-03）；未验证平台自动化保持关闭。
- 验收清单 A01–A17 逐项复核与放行（清单见 delivery.md「放行前仍须核实」）。
- 群 JSON 快照的长期容量与并发写是已知限制，后续版本再评估独立消息表与授权模型。
