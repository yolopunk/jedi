//! 个人任务定时队列（P3-03）：持久化的计划、运行与交付状态机。
//!
//! 职责与边界（docs/personal-agent/architecture.md §调度恢复与交付）：
//! - Rust 持有时钟与队列：所有入口显式传入 `now`（UTC 秒），可注入模拟时钟；
//!   模块自身不派生进程、不访问网络，权限为只读语义。
//! - 表结构：`personal_plans`（计划定义 + 绑定快照）、`personal_runs`（运行记录，
//!   含每次执行的冻结快照）。调度键 `(plan_id, due)` 唯一，配合事务扫描保证
//!   重复扫描、时钟回拨、重启都不会重复生成同一条运行（A09）。
//! - 每次领取（[`tick`]）和交付（`op:"deliver"`）都复验 `agent_groups.payload`
//!   中群项目与成员绑定，并同计划/运行里冻结的快照比对：群被删除、建同名新群、
//!   改绑项目、移除/停用成员、换引擎都视为漂移并显式失败（A13、PA-05）。
//! - 引擎静态约束：仅接受当前平台原生（非 WSL）Codex 成员 `codex@<host>`；
//!   引擎安装与版本的实际验证由上层执行器在领取后完成。
//! - 时间计算统一走 [`crate::agent::calendar`] 的 `next_due`/`last_due`/`yesterday`
//!   （预览与实际共用同一计算器）；本模块只做调度编排，不重复实现时区换算。
//! - 约定签名：`next_due`/`last_due` 均为 `(&ScheduleRule, i64) -> Result<Option<i64>, String>`
//!   （分别返回严格晚于/不晚于给定 UTC 秒的最近触发时刻）；`yesterday` 为
//!   `(&ScheduleRule, i64) -> Result<(i64, i64), String>`，返回按规则时区计算的
//!   前一个自然日 `[start, end)`（左闭右开，UTC 秒）。
//!
//! 运行状态机（与前端约定的字符串字面量保持一致）：
//! `queued → running → completed | failed`；`queued/pending → stopped | skipped`；
//! `running` 中断（应用重启，或结算写入耗尽后调度循环补记，见 [`recover_stalled`]）
//! → `interrupted`；终态不再被迟到事件改写。
//! 试运行（trigger=`trial`）只进任务中心预览，[`settle`] 成功后也拒绝投递。
//!
//! 授权边界：暂停/删除/改绑都会取消该计划尚未开始的运行（`queued`/`pending`），
//! 正在运行的交由用户单独停止；重试按运行内快照与当前计划比对，计划编辑或
//! 删除后旧授权不能经重试复用。`save`/`retry` 的受理键落 `personal_requests`
//! （操作成功才落键，失败不消耗）：无论计划后来改绑多少次、被删除或重试多少
//! 轮，更早请求键的重放都只确认已受理、不再改变状态，旧授权无从复活；其余
//! 操作天然幂等（终态不改写），`trial`/`run` 沿用运行行上持久的 `request_key`。
//!
//! 上层集成方式：启动时 [`init`] 建表并恢复中断；定时器周期调用 [`tick`] 领取
//! [`Job`] 并驱动执行器，结束后 [`settle`] 写回结果（`auto_deliver=true` 时
//! 投递与完成同事务落盘），前端操作统一走 [`request`]。

use crate::agent::calendar::{last_due, next_due, yesterday, ScheduleRule};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

/// 站内通知种类（`personal_runs.notice`，A12/PA-06）：空串表示无需通知。
/// 空串以外只可能是 `done`（已投递）/`failed`（执行异常）/`blocked`（已算完
/// 但交付受阻），与前端 `Run.notice` 字面量逐字对齐。
mod notice_kind {
  pub const DONE: &str = "done";
  pub const FAILED: &str = "failed";
  pub const BLOCKED: &str = "blocked";
}

use notice_kind::{BLOCKED, DONE, FAILED as NOTICE_FAILED};

/// 运行状态与触发类型字面量（与前端类型逐字对齐，禁止自由拼写）。
mod status {
  pub const QUEUED: &str = "queued";
  pub const RUNNING: &str = "running";
  pub const COMPLETED: &str = "completed";
  pub const FAILED: &str = "failed";
  pub const STOPPED: &str = "stopped";
  pub const SKIPPED: &str = "skipped";
  pub const INTERRUPTED: &str = "interrupted";
  pub const PENDING: &str = "pending";

  pub const TRIAL: &str = "trial";
  pub const MANUAL: &str = "manual";
  pub const SCHEDULED: &str = "scheduled";
}

use status::{
  COMPLETED, FAILED, INTERRUPTED, MANUAL, PENDING, QUEUED, RUNNING, SCHEDULED as TRIGGER_SCHEDULED,
  SKIPPED, STOPPED, TRIAL,
};

/// 标识字段上限（与群组库 `MAX_ID_BYTES` 对齐）。
const ID_MAX: usize = 256;
const NAME_MAX: usize = 256;
const REQUEST_KEY_MAX: usize = 256;
/// 规则 JSON 存储上限；正常规则远小于此，超限视为构造异常。
const RULE_MAX: usize = 4096;
/// 输出按字符数设上限（SQLite `length(TEXT)` 返回字符数）。
const OUTPUT_MAX_CHARS: i64 = 1_000_000;
/// `list` 返回的最近运行条数上限，防止任务中心被历史拖垮。
const LIST_RUNS_LIMIT: i64 = 200;
/// 触发宽限：晚于该窗口仍未触发的时刻按"错过/过期"处理，而不是立即执行。
/// 主窗口隐藏时调度器持续运行，正常到期只会落后几个扫描周期。
const TICK_GRACE: i64 = 15 * 60;
/// 错过次数统计上限，避免极端时钟跳变下死循环。
const MISSED_COUNT_CAP: u32 = 100;

const PLAN_COLS: &str = "id, name, group_id, member_id, rule, missed, notify, \
     project_path, engine_id, enabled, next_due, last_error";
const RUN_COLS: &str = "id, plan_id, name, group_id, member_id, project_path, engine_id, \
     rule, notify, due, trigger_type, status, output, error, delivered, stop_requested, \
     finished_at, retry_key, notice, notice_unread";

const PLAN_DDL: &str = "
CREATE TABLE IF NOT EXISTS personal_plans (
  id TEXT PRIMARY KEY NOT NULL,
  name TEXT NOT NULL,
  group_id TEXT NOT NULL,
  member_id TEXT NOT NULL,
  rule TEXT NOT NULL,
  missed TEXT NOT NULL,
  notify TEXT NOT NULL,
  project_path TEXT NOT NULL,
  engine_id TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  next_due INTEGER,
  last_error TEXT,
  request_key TEXT UNIQUE,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_personal_plans_enabled_due
  ON personal_plans(enabled, next_due);";

const RUN_DDL: &str = "
CREATE TABLE IF NOT EXISTS personal_runs (
  id TEXT PRIMARY KEY NOT NULL,
  plan_id TEXT,
  name TEXT NOT NULL,
  group_id TEXT NOT NULL,
  member_id TEXT NOT NULL,
  project_path TEXT NOT NULL,
  engine_id TEXT NOT NULL,
  rule TEXT NOT NULL,
  notify TEXT NOT NULL,
  due INTEGER NOT NULL,
  trigger_type TEXT NOT NULL CHECK (trigger_type IN ('trial', 'manual', 'scheduled')),
  status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'failed',
    'stopped', 'skipped', 'interrupted', 'pending')),
  output TEXT NOT NULL DEFAULT '',
  error TEXT NOT NULL DEFAULT '',
  delivered INTEGER NOT NULL DEFAULT 0 CHECK (delivered IN (0, 1)),
  stop_requested INTEGER NOT NULL DEFAULT 0 CHECK (stop_requested IN (0, 1)),
  request_key TEXT UNIQUE,
-- 最近一次重试请求键（受理判定在 personal_requests；此列保留旧库兼容与溯源）。
  retry_key TEXT,
-- 站内通知（A12/PA-06）：kind 随终态同事务落盘，通知失败或进程崩溃后仍可查；
-- unread 只由前端显式查看该记录后按 runId 清除。
  notice TEXT NOT NULL DEFAULT '' CHECK (notice IN ('', 'done', 'failed', 'blocked')),
  notice_unread INTEGER NOT NULL DEFAULT 0 CHECK (notice_unread IN (0, 1)),
  created_at INTEGER NOT NULL,
  started_at INTEGER,
  finished_at INTEGER
);
-- 调度键：同一计划同一触发时刻只允许一条记录（运行或跳过记录）。
CREATE UNIQUE INDEX IF NOT EXISTS idx_personal_runs_schedule_key
  ON personal_runs(plan_id, due) WHERE trigger_type = 'scheduled';
CREATE INDEX IF NOT EXISTS idx_personal_runs_claim
  ON personal_runs(status, stop_requested, due, created_at);
CREATE INDEX IF NOT EXISTS idx_personal_runs_recent
  ON personal_runs(created_at DESC, id ASC);";

/// 受理键记录（A08）：`scope` 为操作名（当前 `save`/`retry`），键在其内唯一。
/// 只在操作被受理的同一事务里插入，失败不落键（原请求可重发）；旧库由
/// [`init`] 补建。
const REQUEST_DDL: &str = "
CREATE TABLE IF NOT EXISTS personal_requests (
  scope TEXT NOT NULL,
  request_key TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (scope, request_key)
);";

/// 交给执行器的一次任务。`start`/`end` 是按规则时区计算的昨日区间
/// `[start, end)`（UTC 秒，左闭右开），`due` 为本次触发的计划时刻。
#[derive(Debug, Clone, Serialize)]
pub struct Job {
  pub id: String,
  pub project_path: String,
  pub engine_id: String,
  pub start: i64,
  pub end: i64,
  pub due: i64,
  pub notify: String,
}

/// 结算产生的站内通知（A12/PA-06）：与运行终态同一事务落盘，系统通知被拒或
/// 进程在事件发出前崩溃时，任务中心仍能按 runId 追溯未读记录。`kind` 为空串
/// 或 `notice_kind` 模块中的 `done`/`failed`/`blocked`；`notify` 表示是否弹出
/// 提示。事件数据只含 runId 与该状态，不携带群名、报告正文或项目路径。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notice {
  pub kind: &'static str,
  pub notify: bool,
}

/// 计划输入（与前端 `Plan` 同构；Rust 字段 snake_case，serde 输出 camelCase）。
/// `rule` 即日历约定的 `ScheduleRule`，由 [`crate::agent::calendar`] 定义并校验。
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
  pub id: String,
  pub name: String,
  pub group_id: String,
  pub member_id: String,
  pub rule: ScheduleRule,
  pub missed: String,
  pub notify: String,
}

#[derive(Debug, Clone)]
struct PlanRow {
  id: String,
  name: String,
  group_id: String,
  member_id: String,
  rule: String,
  missed: String,
  notify: String,
  project_path: String,
  engine_id: String,
  enabled: bool,
  next_due: Option<i64>,
  last_error: Option<String>,
}

#[derive(Debug, Clone)]
struct RunRow {
  id: String,
  plan_id: Option<String>,
  name: String,
  group_id: String,
  member_id: String,
  project_path: String,
  engine_id: String,
  rule: String,
  notify: String,
  due: i64,
  trigger: String,
  status: String,
  output: String,
  error: String,
  delivered: bool,
  stop_requested: bool,
  finished_at: Option<i64>,
  retry_key: Option<String>,
  notice: String,
  notice_unread: bool,
}

/// 启动恢复与持久化耗尽补恢复共用的 UPDATE（PA-05/A12）：仍处 `running` 的行
/// 标为 `interrupted`；非试运行且非静默计划留下失败未读，试运行与静默不动
/// 通知。补恢复形态追加 `AND id = ?8`，只处理登记过的单行。
const RECOVER_RUNNING_SQL: &str = "
UPDATE personal_runs
   SET status = ?2, error = ?3, finished_at = ?4,
       notice = CASE WHEN trigger_type != ?5 AND notify != ?6 THEN ?7 ELSE notice END,
       notice_unread = CASE WHEN trigger_type != ?5 AND notify != ?6 THEN 1 ELSE notice_unread END
 WHERE status = ?1";

/// 补恢复写入的失败原因（与重启中断的文案区分，可追溯来源是持久化耗尽）。
const STALLED_ERROR: &str = "运行结果写入多次失败，结果未确定，请人工核对后重试";

/// 将仍处 `running` 的行恢复为可追溯 `interrupted`：`id` 为 `None` 时全量
/// （启动恢复），`Some` 时只动该行（调度循环补恢复）。返回改写行数。
fn recover_running(
  db: &Connection,
  now: i64,
  error: &str,
  id: Option<&str>,
) -> Result<usize, String> {
  let fail = |e: rusqlite::Error| format!("恢复中断运行失败: {e}");
  match id {
    Some(id) => db
      .execute(
        &format!("{RECOVER_RUNNING_SQL} AND id = ?8"),
        rusqlite::params![
          RUNNING,
          INTERRUPTED,
          error,
          now,
          TRIAL,
          "silent",
          NOTICE_FAILED,
          id
        ],
      )
      .map_err(fail),
    None => db
      .execute(
        RECOVER_RUNNING_SQL,
        rusqlite::params![
          RUNNING,
          INTERRUPTED,
          error,
          now,
          TRIAL,
          "silent",
          NOTICE_FAILED
        ],
      )
      .map_err(fail),
  }
}

/// 持久化耗尽（结算写入重试全部失败）的补恢复，由调度循环单一所有者调用：
/// 待恢复 run_id 由 [`crate::api::personal_tasks::TaskService`] 的循环以本地
/// 列表持有（进程内存——走到登记这一步说明库写不进，落库登记不可行；进程
/// 若重启，[`init`] 的启动恢复会给仍处 running 的行同样的可追溯中断）。每个
/// 可写时机把整批 ID 传入本函数：只对本库存在且仍处 running 的行补记
/// interrupted（与启动恢复同一 SQL 与通知策略，PA-05/A12）。按 ID 独立处理，
/// 单行读/写失败保留该 ID 并继续处理后续健康 ID，不阻塞、不半落盘；本库不
/// 存在的 run_id 视为已解决（登记随行释放，不会串到另一库）。事务不可写或
/// 提交失败返回 Err，调用方原样保留全部待恢复 ID，不丢未解决项。返回事务
/// 已提交后仍需重试的 ID。
pub fn recover_stalled(
  db: &mut Connection,
  now: i64,
  pending: Vec<String>,
) -> Result<Vec<String>, String> {
  let tx = immediate(db)?;
  let mut unresolved = Vec::new();
  for id in pending {
    let exists = exists_scalar(
      &tx,
      "SELECT 1 FROM personal_runs WHERE id = ?1 LIMIT 1",
      rusqlite::params![id],
    );
    match exists {
      Ok(false) => continue,
      // 读不动：保留该 ID，下一可写时机再试。
      Err(_) => {
        unresolved.push(id);
        continue;
      }
      Ok(true) => {}
    }
    if recover_running(&tx, now, STALLED_ERROR, Some(id.as_str())).is_err() {
      // 单行写不动（语句级失败只回退该语句）：保留该 ID，继续处理后续。
      unresolved.push(id);
    }
  }
  tx.commit()
    .map_err(|e| format!("提交补恢复事务失败: {e}"))?;
  Ok(unresolved)
}

/// 启动初始化：建表并恢复中断。重复调用幂等。
///
/// 只创建本模块自己的表，不触碰 `agent_groups`——该表可能尚未建好（首次安装
/// 还没有任何群组），绑定复验会在实际使用时再给出明确失败。
/// 恢复语义（PA-05）：上次会话遗留的 `running` 一律标为 `interrupted`，不自动
/// 重做；`queued` 保留待领取，`pending` 等待用户决定。
pub fn init(db: &mut Connection, now: i64) -> Result<(), String> {
  let tx = immediate(db)?;
  tx.execute_batch(PLAN_DDL)
    .map_err(|e| format!("初始化个人计划表失败: {e}"))?;
  tx.execute_batch(RUN_DDL)
    .map_err(|e| format!("初始化个人运行表失败: {e}"))?;
  tx.execute_batch(REQUEST_DDL)
    .map_err(|e| format!("初始化受理键表失败: {e}"))?;
  // 旧库补列：retry_key 支撑同请求重试幂等（A08）；notice/notice_unread 支撑
  // 站内未读与受阻可查（A12/PA-06）。列名是本模块内的固定字面量，非外部输入。
  for (column, ddl) in [
    (
      "retry_key",
      "ALTER TABLE personal_runs ADD COLUMN retry_key TEXT",
    ),
    (
      "notice",
      "ALTER TABLE personal_runs ADD COLUMN notice TEXT NOT NULL DEFAULT ''",
    ),
    (
      "notice_unread",
      "ALTER TABLE personal_runs ADD COLUMN notice_unread INTEGER NOT NULL DEFAULT 0",
    ),
  ] {
    let has_column: i64 = tx
      .query_row(
        "SELECT COUNT(*) FROM pragma_table_info('personal_runs') WHERE name = ?1",
        [column],
        |row| row.get(0),
      )
      .map_err(|e| format!("检查运行表结构失败: {e}"))?;
    if has_column == 0 {
      tx.execute(ddl, [])
        .map_err(|e| format!("迁移运行表失败: {e}"))?;
    }
  }
  // 恢复语义（PA-05/A12）：重启打断的运行标为中断并留下可查的未读失败记录；
  // 试运行与静默计划不产生通知。持久化耗尽的行不重启也能得到同样的补记，
  // 由调度循环在下一可写时机执行（[`recover_stalled`]）。
  recover_running(
    &tx,
    now,
    "应用重启时正在执行，结果未确定，请人工核对后重试",
    None,
  )?;
  tx.commit().map_err(|e| format!("提交恢复事务失败: {e}"))
}

/// 前端统一入口：`payload.op` 分派。
///
/// - `{op:"preview", rule}` → 未来三次触发时刻（UTC 秒数组，一次性规则最多一个）
/// - `{op:"list"[, runId]}` → `{plans, runs}`，plans 附带 `enabled/nextDue/issue`；
///   `runId` 为用户显式定位的单条记录（通知/群报告入口），窗口外仅附带这一条
/// - `{op:"save"|"trial", plan, requestId}` → 创建计划 / 试运行（试运行不保存计划）
/// - `{op:"pause"|"resume"|"delete"|"run", id:planId, requestId}` → 计划级操作
/// - `{op:"stop"|"retry"|"deliver"|"skip", id:runId, requestId}` → 运行级操作
/// - `{op:"read", id:runId}` → 清除该运行的站内未读（显式查看，按 runId 幂等）
///
/// 除 `preview`/`list` 外都在 IMMEDIATE 事务里执行；写操作对同一 `requestId`
/// 幂等（重复确认只生效一次，A08）。
pub fn request(db: &mut Connection, payload: Value, now: i64) -> Result<Value, String> {
  let op = payload
    .get("op")
    .and_then(Value::as_str)
    .ok_or_else(|| "缺少 op".to_string())?;
  match op {
    "preview" => op_preview(
      payload.get("rule").ok_or_else(|| "缺少 rule".to_string())?,
      now,
    ),
    "list" => op_list(db, &payload),
    "deliveries" => deliveries(db, payload["groupId"].as_str().ok_or("缺少群组")?),
    "save" => op_save(db, &payload, now),
    "trial" => op_trial(db, &payload, now),
    "pause" => op_pause(db, &payload, now),
    "resume" => op_resume(db, &payload, now),
    "delete" => op_delete(db, &payload, now),
    "run" => op_run(db, &payload, now),
    "stop" => op_stop(db, &payload, now),
    "retry" => op_retry(db, &payload, now),
    "deliver" => op_deliver(db, &payload, now),
    "skip" => op_skip(db, &payload, now),
    "read" => op_read(db, &payload),
    other => Err(format!("未知的操作: {other}")),
  }
}

fn op_preview(rule: &Value, now: i64) -> Result<Value, String> {
  let rule: ScheduleRule =
    serde_json::from_value(rule.clone()).map_err(|e| format!("规则数据无效: {e}"))?;
  let mut times = Vec::new();
  let mut cursor = now;
  for _ in 0..3 {
    match next_due(&rule, cursor)? {
      Some(t) => {
        times.push(t);
        cursor = t;
      }
      None => break,
    }
  }
  Ok(json!(times))
}

fn op_list(db: &Connection, payload: &Value) -> Result<Value, String> {
  // 显式 runId 是通知/群报告入口定位旧记录的唯一通道：只校验、只附带这一条，
  // 参数化单行查询，不提供任何窗口外批量捞取（A12/PA-06）。
  let explicit = payload.get("runId").and_then(Value::as_str);
  if let Some(id) = explicit {
    bounded_text(id, ID_MAX, "运行")?;
  }
  let mut stmt = db
    .prepare(&format!(
      "SELECT {PLAN_COLS} FROM personal_plans ORDER BY created_at ASC, id ASC"
    ))
    .map_err(|e| format!("查询计划列表失败: {e}"))?;
  let plans: Vec<PlanRow> = stmt
    .query_map([], read_plan)
    .map_err(|e| format!("查询计划列表失败: {e}"))?
    .collect::<Result<_, _>>()
    .map_err(|e| format!("读取计划列表失败: {e}"))?;

  // 同一群组只读一次 payload，再逐计划比对绑定快照。
  let mut groups: HashMap<String, Option<Value>> = HashMap::new();
  let mut plan_views = Vec::with_capacity(plans.len());
  for plan in &plans {
    let group = match groups.get(&plan.group_id) {
      Some(cached) => cached.clone(),
      None => {
        let loaded = group_payload(db, &plan.group_id)?;
        groups.insert(plan.group_id.clone(), loaded.clone());
        loaded
      }
    };
    let rule: Value = serde_json::from_str(&plan.rule).map_err(|e| format!("解析规则失败: {e}"))?;
    let issue = plan_issue(group.as_ref(), plan).or_else(|| plan.last_error.clone());
    plan_views.push(json!({
      "id": plan.id,
      "name": plan.name,
      "groupId": plan.group_id,
      "memberId": plan.member_id,
      "rule": rule,
      "missed": plan.missed,
      "notify": plan.notify,
      "enabled": plan.enabled,
      "nextDue": plan.next_due,
      "issue": issue,
    }));
  }

  let mut stmt = db
    .prepare(&format!(
      "SELECT {RUN_COLS} FROM personal_runs ORDER BY created_at DESC, id ASC LIMIT {LIST_RUNS_LIMIT}"
    ))
    .map_err(|e| format!("查询运行列表失败: {e}"))?;
  let mut runs: Vec<Value> = stmt
    .query_map([], read_run)
    .map_err(|e| format!("查询运行列表失败: {e}"))?
    .map(|row| row.map(|run| run_view(&run)))
    .collect::<Result<_, _>>()
    .map_err(|e| format!("读取运行列表失败: {e}"))?;
  // 窗口外的显式请求记录按最旧位置补在末尾：限量一条，前端按 id 钉住展示。
  if let Some(id) = explicit.filter(|id| !runs.iter().any(|run| run["id"] == *id)) {
    if let Some(run) = run_by_id(db, id)? {
      runs.push(run_view(&run));
    }
  }
  Ok(json!({ "plans": plan_views, "runs": runs }))
}

fn run_view(run: &RunRow) -> Value {
  json!({
    "id": run.id,
    "planId": run.plan_id,
    "groupId": run.group_id,
    "memberId": run.member_id,
    "name": run.name,
    "due": run.due,
    "status": run.status,
    "trigger": run.trigger,
    "output": run.output,
    "error": run.error,
    "delivered": run.delivered, "finishedAt":run.finished_at,
    "notice": run.notice, "noticeUnread": run.notice_unread,
  })
}

fn deliveries(db: &Connection, group_id: &str) -> Result<Value, String> {
  bounded_text(group_id, ID_MAX, "群组")?;
  let mut stmt = db
    .prepare(&format!(
      "SELECT {RUN_COLS} FROM personal_runs
    WHERE group_id=?1 AND status='completed' AND trigger_type!='trial' AND delivered=1
    ORDER BY finished_at DESC,id ASC LIMIT {LIST_RUNS_LIMIT}"
    ))
    .map_err(|e| e.to_string())?;
  let rows = stmt
    .query_map([group_id], read_run)
    .map_err(|e| e.to_string())?
    .map(|row| row.map(|r| run_view(&r)))
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())?;
  Ok(Value::Array(rows))
}

fn op_save(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  let key = request_key(payload)?;
  let (plan, rule_value) = parse_plan(payload)?;
  validate_plan(&plan, true)?;
  // 保存前先验证规则可计算，并拒绝完全过期的一次性规则（PA-04：过去时间需澄清）。
  // 规则内部的格式问题（HH:mm、IANA 时区、weekdays 范围）由日历计算器裁决。
  let next = next_due(&plan.rule, now)?;
  if next.is_none() {
    return Err("触发时间已过期或规则没有有效触发时刻，请调整规则".to_string());
  }
  // 冻结当前绑定快照；群组尚未初始化或绑定不合法时明确失败。
  let (project, engine) = binding_of(db, &plan.group_id, &plan.member_id)?;
  native_codex_engine(&engine)?;

  let tx = immediate(db)?;
  // 受理键以 personal_requests 为准：计划被改绑多次或删除后，旧键重放仍命中，
  // 不会覆盖新绑定、解除暂停或复活计划；plan.request_key 保留为旧库行的兼容命中。
  if request_accepted(&tx, "save", key)? || plan_key_exists(&tx, key)? {
    // 重复确认（同一 requestId）只创建一份计划。
    return Ok(Value::Null);
  }
  if payload.get("replace").and_then(Value::as_bool) == Some(true) {
    // 改绑只影响未来触发；正在执行的运行按领取时的授权走完，排队中的旧
    // 授权取消并记录原因，不能再被执行或重试复用。
    if has_running_run(&tx, &plan.id)? {
      return Err("请先停止正在执行的运行".into());
    }
    let changed = tx
      .execute(
        "UPDATE personal_plans SET name=?2,group_id=?3,member_id=?4,rule=?5,
      missed=?6,notify=?7,project_path=?8,engine_id=?9,enabled=1,next_due=?10,last_error=NULL,
      request_key=?11,updated_at=?12 WHERE id=?1",
        rusqlite::params![
          plan.id,
          plan.name,
          plan.group_id,
          plan.member_id,
          rule_json(&rule_value)?,
          plan.missed,
          plan.notify,
          project,
          engine,
          next,
          key,
          now
        ],
      )
      .map_err(|e| e.to_string())?;
    if changed != 1 {
      return Err("原计划已删除".into());
    }
    tx.execute(
      "UPDATE personal_runs SET status='stopped',error='计划已调整',finished_at=?2
        WHERE plan_id=?1 AND status IN ('queued', 'pending')",
      rusqlite::params![plan.id, now],
    )
    .map_err(|e| e.to_string())?;
    record_request(&tx, "save", key, now)?;
    tx.commit().map_err(|e| e.to_string())?;
    return Ok(Value::Null);
  }
  if plan_id_exists(&tx, &plan.id)? {
    return Err("计划 ID 已存在".to_string());
  }
  tx.execute(
    "INSERT INTO personal_plans (id, name, group_id, member_id, rule, missed, notify,
       project_path, engine_id, enabled, next_due, last_error, request_key, created_at, updated_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, NULL, ?11, ?12, ?12)",
    rusqlite::params![
      plan.id,
      plan.name,
      plan.group_id,
      plan.member_id,
      rule_json(&rule_value)?,
      plan.missed,
      plan.notify,
      project,
      engine,
      next,
      key,
      now,
    ],
  )
  .map_err(|e| format!("保存计划失败: {e}"))?;
  record_request(&tx, "save", key, now)?;
  tx.commit().map_err(|e| format!("提交计划保存失败: {e}"))?;
  Ok(Value::Null)
}

fn op_trial(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  let key = request_key(payload)?;
  let (plan, rule_value) = parse_plan(payload)?;
  // 试运行不落计划：ID 允许为占位；一次性规则即使已过期也允许试运行。
  validate_plan(&plan, false)?;
  rule_kind(&rule_value)?;
  next_due(&plan.rule, now)?;
  let (project, engine) = binding_of(db, &plan.group_id, &plan.member_id)?;
  native_codex_engine(&engine)?;

  let tx = immediate(db)?;
  if let Some(id) = tx
    .query_row(
      "SELECT id FROM personal_runs WHERE request_key=?1 AND trigger_type='trial'",
      [key],
      |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| e.to_string())?
  {
    return Ok(json!(id));
  }
  let rule_text = rule_json(&rule_value)?;
  let seed = ActionRunSeed {
    plan_id: None,
    name: &plan.name,
    group_id: &plan.group_id,
    member_id: &plan.member_id,
    project_path: &project,
    engine_id: &engine,
    rule: &rule_text,
    notify: "silent",
    due: now,
    trigger: TRIAL,
    request_key: key,
    created_at: now,
  };
  let id = insert_action_run(&tx, &seed)?;
  tx.commit().map_err(|e| format!("提交试运行失败: {e}"))?;
  Ok(json!(id))
}

fn op_pause(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  // 暂停阻止未开始的自动执行（PA-04/A11）：排队与待决定的运行一并取消；
  // 已领取的运行不属于自动执行，由用户单独停止。
  tx.execute(
    "UPDATE personal_runs SET status = ?2, error = ?3, finished_at = ?4
     WHERE plan_id = ?1 AND status IN ('queued', 'pending')",
    rusqlite::params![id, STOPPED, "计划已暂停，未开始的运行已取消", now],
  )
  .map_err(|e| format!("取消计划运行失败: {e}"))?;
  let changed = tx
    .execute(
      "UPDATE personal_plans SET enabled = 0, next_due = NULL, last_error = NULL, updated_at = ?2
       WHERE id = ?1",
      rusqlite::params![id, now],
    )
    .map_err(|e| format!("暂停计划失败: {e}"))?;
  if changed == 0 {
    return Err("计划不存在".to_string());
  }
  tx.commit().map_err(|e| format!("提交暂停失败: {e}"))?;
  Ok(Value::Null)
}

fn op_resume(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(plan) = plan_by_id(&tx, id)? else {
    return Err("计划不存在".to_string());
  };
  let rule: ScheduleRule =
    serde_json::from_str(&plan.rule).map_err(|e| format!("规则数据无效: {e}"))?;
  check_binding(
    &tx,
    &plan.group_id,
    &plan.member_id,
    &plan.project_path,
    &plan.engine_id,
  )?;
  // 恢复从下一个未来时刻开始，暂停期间不积攒欠账（PA-05）。
  let next = next_due(&rule, now)?.ok_or("一次性触发时间已过，请重新设置")?;
  tx.execute(
    "UPDATE personal_plans SET enabled = 1, next_due = ?2, last_error = NULL, updated_at = ?3
     WHERE id = ?1",
    rusqlite::params![id, next, now],
  )
  .map_err(|e| format!("恢复计划失败: {e}"))?;
  tx.commit().map_err(|e| format!("提交恢复失败: {e}"))?;
  Ok(Value::Null)
}

fn op_delete(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  // 未开始的运行随计划取消；已领取的运行自然走完并保留记录，已交付历史不动（PA-04）。
  tx.execute(
    "UPDATE personal_runs SET status = ?2, error = ?3, finished_at = ?4
     WHERE plan_id = ?1 AND status IN ('queued', 'pending')",
    rusqlite::params![id, STOPPED, "计划已删除，未开始的运行已取消", now],
  )
  .map_err(|e| format!("取消计划运行失败: {e}"))?;
  let deleted = tx
    .execute(
      "DELETE FROM personal_plans WHERE id = ?1",
      rusqlite::params![id],
    )
    .map_err(|e| format!("删除计划失败: {e}"))?;
  if deleted == 0 {
    return Err("计划不存在".to_string());
  }
  tx.commit().map_err(|e| format!("提交删除失败: {e}"))?;
  Ok(Value::Null)
}

fn op_run(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  let key = request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(plan) = plan_by_id(&tx, id)? else {
    return Err("计划不存在".to_string());
  };
  if run_key_exists(&tx, key)? {
    // 同一 requestId 的重复请求幂等。
    return Ok(Value::Null);
  }
  if !plan.enabled {
    return Err("计划已暂停，无法立即运行".to_string());
  }
  if has_active_run(&tx, id)? {
    return Err("该计划已有执行中的运行，请等待完成或先停止".to_string());
  }
  let seed = ActionRunSeed {
    plan_id: Some(&plan.id),
    name: &plan.name,
    group_id: &plan.group_id,
    member_id: &plan.member_id,
    project_path: &plan.project_path,
    engine_id: &plan.engine_id,
    rule: &plan.rule,
    notify: &plan.notify,
    due: now,
    trigger: MANUAL,
    request_key: key,
    created_at: now,
  };
  insert_action_run(&tx, &seed)?;
  tx.commit().map_err(|e| format!("提交立即运行失败: {e}"))?;
  Ok(Value::Null)
}

fn op_stop(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(run) = run_by_id(&tx, id)? else {
    return Err("运行不存在".to_string());
  };
  match run.status.as_str() {
    // 排队/待决定：直接取消。
    QUEUED | PENDING => {
      tx.execute(
        "UPDATE personal_runs SET status = ?2, error = '用户停止', finished_at = ?3 WHERE id = ?1",
        rusqlite::params![id, STOPPED, now],
      )
      .map_err(|e| format!("停止运行失败: {e}"))?;
    }
    // 先封存终态，再由执行器观察并取消进程，迟到输出无权覆盖。
    RUNNING => {
      tx.execute(
        "UPDATE personal_runs SET status='stopped',error='用户停止',finished_at=?2,stop_requested=1 WHERE id=?1",
        rusqlite::params![id,now],
      )
      .map_err(|e| format!("标记停止失败: {e}"))?;
    }
    // 终态：已结束的停止请求幂等，不改写终态（A06）。
    _ => {}
  }
  tx.commit().map_err(|e| format!("提交停止失败: {e}"))?;
  Ok(Value::Null)
}

fn op_retry(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  let key = request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(run) = run_by_id(&tx, id)? else {
    return Err("运行不存在".to_string());
  };
  // 受理键以 personal_requests 为准：更早的键在后续换键重试都失败后重放，
  // 只确认已受理、不再入队（非相邻重放幂等）；retry_key 保留为旧库行的兼容命中。
  if request_accepted(&tx, "retry", key)? || run.retry_key.as_deref() == Some(key) {
    // 同一请求键的重试已受理（重复确认幂等，A08）；其结果见运行当前状态。
    return Ok(Value::Null);
  }
  match run.status.as_str() {
    FAILED | STOPPED | INTERRUPTED | PENDING | SKIPPED => {}
    QUEUED | RUNNING => return Err("运行已在排队或执行中".to_string()),
    COMPLETED => return Err("运行已完成，重发结果请使用 deliver".to_string()),
    other => return Err(format!("运行状态 {other} 不可重试")),
  }
  if let Some(plan_id) = run.plan_id.as_deref() {
    let plan = plan_by_id(&tx, plan_id)?.ok_or("计划已删除，不能重试")?;
    if plan.group_id != run.group_id
      || plan.member_id != run.member_id
      || plan.project_path != run.project_path
      || plan.engine_id != run.engine_id
    {
      return Err("原计划授权已变更，请重新确认".into());
    }
    if !plan.enabled {
      return Err("计划已暂停，请先恢复再重试".into());
    }
    if has_active_run(&tx, plan_id)? {
      return Err("该计划已有执行中的运行，请等待完成或先停止".to_string());
    }
  }
  tx.execute(
    "UPDATE personal_runs SET status = 'queued', error = '', delivered = 0,
       stop_requested = 0, finished_at = NULL, retry_key = ?2 WHERE id = ?1",
    rusqlite::params![id, key],
  )
  .map_err(|e| format!("重试运行失败: {e}"))?;
  record_request(&tx, "retry", key, now)?;
  tx.commit().map_err(|e| format!("提交重试失败: {e}"))?;
  Ok(Value::Null)
}

fn op_deliver(db: &mut Connection, payload: &Value, _now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(run) = run_by_id(&tx, id)? else {
    return Err("运行不存在".to_string());
  };
  if run.trigger == TRIAL {
    // 试运行结果只在确认界面预览，永不进入群时间线（PA-04）。
    return Err("试运行结果不投递".to_string());
  }
  if run.status != COMPLETED {
    return Err("运行未完成，无法投递".to_string());
  }
  if run.delivered {
    // 重复的交付确认幂等：同一运行在群里只有一条消息（A12）。
    return Ok(Value::Null);
  }
  // 交付前最后一次复验绑定（A13）：群被删、同名新群、改绑都阻断投递。
  check_binding(
    &tx,
    &run.group_id,
    &run.member_id,
    &run.project_path,
    &run.engine_id,
  )?;
  tx.execute(
    "UPDATE personal_runs SET delivered = 1 WHERE id = ?1",
    rusqlite::params![id],
  )
  .map_err(|e| format!("标记投递失败: {e}"))?;
  tx.commit().map_err(|e| format!("提交投递失败: {e}"))?;
  Ok(Value::Null)
}

fn op_skip(db: &mut Connection, payload: &Value, now: i64) -> Result<Value, String> {
  request_key(payload)?;
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  let Some(run) = run_by_id(&tx, id)? else {
    return Err("运行不存在".to_string());
  };
  match run.status.as_str() {
    PENDING | QUEUED => {
      tx.execute(
        "UPDATE personal_runs SET status = ?2, error = '用户跳过', finished_at = ?3 WHERE id = ?1",
        rusqlite::params![id, SKIPPED, now],
      )
      .map_err(|e| format!("跳过运行失败: {e}"))?;
    }
    RUNNING => return Err("运行正在执行，请先停止".to_string()),
    _ => return Err("运行已结束，无法跳过".to_string()),
  }
  tx.commit().map_err(|e| format!("提交跳过失败: {e}"))?;
  Ok(Value::Null)
}

/// 显式查看对应运行记录后清除站内未读（A12/PA-06）。按 runId 幂等：重复读取、
/// 未读记录不存在都不改状态；这是唯一清除入口，不由超时或事件代劳。
fn op_read(db: &mut Connection, payload: &Value) -> Result<Value, String> {
  let id = op_id(payload)?;
  let tx = immediate(db)?;
  tx.execute(
    "UPDATE personal_runs SET notice_unread = 0 WHERE id = ?1 AND notice_unread != 0",
    rusqlite::params![id],
  )
  .map_err(|e| format!("标记已读失败: {e}"))?;
  tx.commit().map_err(|e| format!("提交已读失败: {e}"))?;
  Ok(Value::Null)
}

/// 调度心跳：推进到期计划，不领取任务。持久化耗尽的补恢复由调度循环在
/// 独立事务先行（[`recover_stalled`]），本函数保持纯调度语义。
pub fn scan(db: &mut Connection, now: i64) -> Result<(), String> {
  let tx = immediate(db)?;
  schedule_due_plans(&tx, now)?;
  tx.commit().map_err(|e| e.to_string())?;
  Ok(())
}

/// 调度心跳：在同一 IMMEDIATE 事务里推进到期计划，再原子领取一个任务。
///
/// 领取前复验绑定与昨日区间；不满足的运行直接标 `failed`（原因可见）并继续
/// 尝试下一个候选，忙时/失败都不悄悄丢请求。返回 `None` 表示当前没有可执行任务。
pub fn tick(db: &mut Connection, now: i64) -> Result<Option<Job>, String> {
  let tx = immediate(db)?;
  schedule_due_plans(&tx, now)?;

  loop {
    let candidate: Option<RunRow> = {
      let mut stmt = tx
        .prepare(&format!(
          "SELECT {RUN_COLS} FROM personal_runs
           WHERE status = 'queued' AND stop_requested = 0
           ORDER BY due ASC, created_at ASC, id ASC LIMIT 1"
        ))
        .map_err(|e| format!("查询待领取运行失败: {e}"))?;
      stmt
        .query_row([], read_run)
        .optional()
        .map_err(|e| format!("查询待领取运行失败: {e}"))?
    };
    let Some(run) = candidate else {
      tx.commit().map_err(|e| format!("提交调度事务失败: {e}"))?;
      return Ok(None);
    };
    match validate_claim(&tx, &run) {
      Ok(job) => {
        let changed = tx
          .execute(
            "UPDATE personal_runs SET status = 'running', started_at = ?2
             WHERE id = ?1 AND status = 'queued'",
            rusqlite::params![run.id, now],
          )
          .map_err(|e| format!("领取运行失败: {e}"))?;
        if changed != 1 {
          return Err("领取运行失败：状态已变化".to_string());
        }
        tx.commit().map_err(|e| format!("提交调度事务失败: {e}"))?;
        return Ok(Some(job));
      }
      Err(reason) => {
        // 领取被拒（群组删除/同名新群/成员停用/引擎漂移）也是终局失败：
        // 非静默运行留下未读记录，任务中心按 runId 可查（A12/PA-06）。
        tx.execute(
          "UPDATE personal_runs SET status = 'failed', error = ?2, finished_at = ?3,
             notice = CASE WHEN notify != ?4 AND trigger_type != ?5 THEN ?6 ELSE notice END,
             notice_unread = CASE WHEN notify != ?4 AND trigger_type != ?5 THEN 1 ELSE notice_unread END
           WHERE id = ?1",
          rusqlite::params![run.id, reason, now, "silent", TRIAL, NOTICE_FAILED],
        )
        .map_err(|e| format!("记录领取失败原因: {e}"))?;
      }
    }
  }
}

/// 执行结果回写。仅对 `running` 生效；终态与未领取的迟到事件一律幂等忽略。
///
/// `Ok(output)` → `completed`（`auto_deliver=true` 时绑定复验与投递标记在同一
/// 事务落盘，计算完成即交付一次，A12）；
/// `Err(reason)` → 用户已请求停止则 `stopped`（保留已记录的部分输出），否则 `failed`。
///
/// 返回值是随终态同事务落盘的站内通知（A12/PA-06）：试运行与静默不产生通知，
/// 用户主动停止不提示；执行异常记 `failed`；已算完但未投递（绑定漂移、同名
/// 新群、输出截断）记 `blocked`；已投递的成功仅在"每次通知"下记 `done`。
/// 上层据此发事件，通知发送失败或进程崩溃不影响已落盘的未读可查。
pub fn settle(
  db: &mut Connection,
  id: &str,
  result: Result<String, String>,
  auto_deliver: bool,
) -> Result<Notice, String> {
  let now = Utc::now().timestamp();
  let tx = immediate(db)?;
  let Some(run) = run_by_id(&tx, id)? else {
    return Err("运行不存在".to_string());
  };
  if run.status != RUNNING {
    // 终态不可被迟到事件改写；未领取（queued）说明该事件不属于本次领取。
    return Ok(Notice::default());
  }
  // 用户主动停止、试运行与静默计划一律不提示（PA-04/PA-06）。
  let quiet = run.stop_requested || run.trigger == TRIAL || run.notify == "silent";
  let notice_of = |kind: &'static str| Notice {
    kind,
    notify: !kind.is_empty(),
  };
  let unread = |kind: &str| i64::from(!kind.is_empty());
  match result {
    Ok(output) => {
      let (output, capped) = cap_output(&output);
      let mut error = if capped {
        "输出超出上限，已截断".to_string()
      } else {
        String::new()
      };
      let mut delivered = false;
      if auto_deliver && run.trigger != TRIAL && !capped {
        match check_binding(
          &tx,
          &run.group_id,
          &run.member_id,
          &run.project_path,
          &run.engine_id,
        ) {
          Ok(()) => delivered = true,
          Err(reason) => error = reason,
        }
      }
      let kind = if quiet {
        ""
      } else if delivered {
        if run.notify == "always" {
          DONE
        } else {
          ""
        }
      } else {
        BLOCKED
      };
      tx.execute(
        "UPDATE personal_runs SET status = 'completed', output = ?2, error = ?3, finished_at = ?4, delivered = ?5, notice = ?6, notice_unread = ?7
         WHERE id = ?1",
        rusqlite::params![id, output, error, now, delivered, kind, unread(kind)],
      )
      .map_err(|e| format!("写入运行结果失败: {e}"))?;
      tx.commit().map_err(|e| format!("提交运行结束失败: {e}"))?;
      Ok(notice_of(kind))
    }
    Err(reason) => {
      let status = if run.stop_requested { STOPPED } else { FAILED };
      let kind = if quiet { "" } else { NOTICE_FAILED };
      tx.execute(
        "UPDATE personal_runs SET status = ?2, error = ?3, finished_at = ?4, notice = ?5, notice_unread = ?6 WHERE id = ?1",
        rusqlite::params![id, status, reason, now, kind, unread(kind)],
      )
      .map_err(|e| format!("写入运行失败原因: {e}"))?;
      tx.commit().map_err(|e| format!("提交运行结束失败: {e}"))?;
      Ok(notice_of(kind))
    }
  }
}

/// 执行器在流式过程中追加部分输出（用户停止后可保留，A06）。
/// 超出上限或运行不在执行中时显式失败。
#[cfg(test)]
fn record_output(db: &Connection, id: &str, chunk: &str) -> Result<(), String> {
  if chunk.is_empty() {
    return Ok(());
  }
  let changed = db
    .execute(
      "UPDATE personal_runs SET output = output || ?2
       WHERE id = ?1 AND status = 'running' AND length(output) + length(?2) <= ?3",
      rusqlite::params![id, chunk, OUTPUT_MAX_CHARS],
    )
    .map_err(|e| format!("记录部分输出失败: {e}"))?;
  if changed == 1 {
    return Ok(());
  }
  let Some(run) = run_by_id(db, id).map_err(|e| format!("查询运行失败: {e}"))? else {
    return Err("运行不存在".to_string());
  };
  if run.status != RUNNING {
    Err("运行不在执行中，无法记录输出".to_string())
  } else {
    Err("输出超出上限，无法记录".to_string())
  }
}

/// 执行器是否仍持有该运行（已领取且未被请求停止）。
/// 查询失败显式报错、由上层按错误路径处置（走结算的失败分支），不吞错。
pub fn authorized(db: &Connection, id: &str) -> Result<(), String> {
  let run = run_by_id(db, id)?.ok_or("运行不存在")?;
  if run.status != RUNNING || run.stop_requested {
    return Err("任务已停止".into());
  }
  check_binding(
    db,
    &run.group_id,
    &run.member_id,
    &run.project_path,
    &run.engine_id,
  )
}

/// 执行器是否仍持有该运行（已领取且未被请求停止）。
/// 查询失败显式报错、由上层幂等重试；吞成 `false` 会让执行器跳过结算并把
/// 已算完的结果留在 `running`，后续到期全部被按重叠跳过（A12 补缺）。
pub fn run_held(db: &Connection, id: &str) -> Result<bool, String> {
  db.query_row(
    "SELECT 1 FROM personal_runs WHERE id = ?1 AND status = 'running' AND stop_requested = 0",
    rusqlite::params![id],
    |row| row.get::<_, i64>(0),
  )
  .optional()
  .map(|found| found.is_some())
  .map_err(|e| format!("查询运行状态失败: {e}"))
}

/// [`run_held`] 的布尔便捷形态：仅供按裸 `bool` 断言持有状态的旧库验收用例
/// （`api/agents/legacy_tests.rs`）沿用；查询失败 `expect` 显式失败，不把错误
/// 当"未持有"吞掉。生产执行路径一律走 [`run_held`]——在那条链路上吞错会跳过
/// 结算，把已算完的结果留在 `running`，后续到期全部被按重叠跳过（A12）。
#[cfg(test)]
pub fn active(db: &Connection, id: &str) -> bool {
  run_held(db, id).expect("查询运行持有状态失败")
}

// ---------------------------------------------------------------------------
// 调度
// ---------------------------------------------------------------------------

/// 单个计划的到期处理结果：先纯计算，再由调用方统一落库（SQL 失败整体回滚）。
struct ScheduleOutcome {
  next_due: Option<i64>,
  runs: Vec<ScheduledRun>,
}

struct ScheduledRun {
  due: i64,
  status: &'static str,
  error: String,
}

fn schedule_due_plans(db: &Connection, now: i64) -> Result<(), String> {
  let mut stmt = db
    .prepare(&format!(
      "SELECT {PLAN_COLS} FROM personal_plans
       WHERE enabled = 1 AND next_due IS NOT NULL AND next_due <= ?1
       ORDER BY next_due ASC, id ASC"
    ))
    .map_err(|e| format!("查询到期计划失败: {e}"))?;
  let due_plans: Vec<PlanRow> = stmt
    .query_map(rusqlite::params![now], read_plan)
    .map_err(|e| format!("查询到期计划失败: {e}"))?
    .collect::<Result<_, _>>()
    .map_err(|e| format!("读取到期计划失败: {e}"))?;

  for plan in &due_plans {
    match plan_outcome(db, plan, now) {
      Ok(outcome) => {
        for run in &outcome.runs {
          insert_scheduled_run(db, plan, run, now)?;
        }
        db.execute(
          "UPDATE personal_plans SET next_due = ?2, last_error = NULL, updated_at = ?3
           WHERE id = ?1",
          rusqlite::params![plan.id, outcome.next_due, now],
        )
        .map_err(|e| format!("推进计划时间失败: {e}"))?;
      }
      // 单个计划的计算失败只停掉该计划的推进并记录原因，不阻塞其他计划。
      Err(reason) => {
        db.execute(
          "UPDATE personal_plans SET next_due = NULL, last_error = ?2, updated_at = ?3
           WHERE id = ?1",
          rusqlite::params![plan.id, reason, now],
        )
        .map_err(|e| format!("记录计划错误失败: {e}"))?;
      }
    }
  }
  Ok(())
}

/// 纯计算一次到期处理（读取活跃运行除外）。任何失败都会停用该计划的推进。
fn plan_outcome(db: &Connection, plan: &PlanRow, now: i64) -> Result<ScheduleOutcome, String> {
  let rule_value: Value =
    serde_json::from_str(&plan.rule).map_err(|e| format!("规则数据无效: {e}"))?;
  let rule: ScheduleRule =
    serde_json::from_value(rule_value.clone()).map_err(|e| format!("规则数据无效: {e}"))?;
  let kind = rule_kind(&rule_value)?;
  let stored = plan
    .next_due
    .ok_or_else(|| "内部错误：缺少 next_due".to_string())?;

  let active = has_active_run(db, &plan.id)?;
  let outcome = if kind == "once" {
    let run = if active {
      ScheduledRun {
        due: stored,
        status: SKIPPED,
        error: "上一轮尚未完成，本次跳过".to_string(),
      }
    } else if stored < now - TICK_GRACE {
      // 单次过期：进入待决定，等待用户补跑或跳过（PA-05/A11）。
      ScheduledRun {
        due: stored,
        status: PENDING,
        error: "触发时间已过期，等待确认是否补跑".to_string(),
      }
    } else {
      ScheduledRun {
        due: stored,
        status: QUEUED,
        error: String::new(),
      }
    };
    ScheduleOutcome {
      next_due: None,
      runs: vec![run],
    }
  } else {
    // 周期计划：以最近的错过时刻为基准（补最近一次或合并跳过）。
    let occurrence = last_due(&rule, now)?.ok_or_else(|| "无法计算最近的错过时刻".to_string())?;
    if occurrence > now {
      return Err("日历计算异常：错过时刻晚于当前时间".to_string());
    }
    if occurrence < stored {
      return Err("日历计算异常：错过时刻早于计划时间".to_string());
    }
    let run = if active {
      ScheduledRun {
        due: occurrence,
        status: SKIPPED,
        error: "上一轮尚未完成，本次跳过".to_string(),
      }
    } else if plan.missed == "skip" && occurrence < now - TICK_GRACE {
      let missed = count_missed(&rule, stored, occurrence)?;
      ScheduledRun {
        due: occurrence,
        status: SKIPPED,
        error: format!("错过 {missed} 次已跳过"),
      }
    } else {
      // 按时到期，或错过策略 latest：补最近一次，沿用原计划日期。
      ScheduledRun {
        due: occurrence,
        status: QUEUED,
        error: String::new(),
      }
    };
    let next = next_due(&rule, occurrence)?;
    if next.is_some_and(|t| t <= occurrence) {
      return Err("日历计算异常：next_due 未前进".to_string());
    }
    ScheduleOutcome {
      next_due: next,
      runs: vec![run],
    }
  };
  Ok(outcome)
}

/// 统计 `[from, occurrence]` 内错过的次数（向前回溯，带上限）。
fn count_missed(rule: &ScheduleRule, from: i64, occurrence: i64) -> Result<u32, String> {
  let mut count: u32 = 1;
  let mut cursor = occurrence;
  while count < MISSED_COUNT_CAP {
    let prev = match last_due(rule, cursor.saturating_sub(1))? {
      Some(prev) if prev >= from => prev,
      _ => break,
    };
    count += 1;
    cursor = prev;
  }
  Ok(count)
}

fn insert_scheduled_run(
  db: &Connection,
  plan: &PlanRow,
  run: &ScheduledRun,
  now: i64,
) -> Result<(), String> {
  // 调度键冲突（重复扫描/重启重放）时静默跳过，仅推进时间。
  db.execute(
    "INSERT OR IGNORE INTO personal_runs (id, plan_id, name, group_id, member_id,
       project_path, engine_id, rule, notify, due, trigger_type, status, output, error,
       delivered, stop_requested, request_key, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, '', ?13, 0, 0, NULL, ?14)",
    rusqlite::params![
      Uuid::new_v4().to_string(),
      plan.id,
      plan.name,
      plan.group_id,
      plan.member_id,
      plan.project_path,
      plan.engine_id,
      plan.rule,
      plan.notify,
      run.due,
      TRIGGER_SCHEDULED,
      run.status,
      run.error,
      now,
    ],
  )
  .map_err(|e| format!("写入调度运行失败: {e}"))?;
  Ok(())
}

fn validate_claim(db: &Connection, run: &RunRow) -> Result<Job, String> {
  // 领取前复验绑定（防漂移、防同名新群），再按规则时区取昨日区间。
  check_binding(
    db,
    &run.group_id,
    &run.member_id,
    &run.project_path,
    &run.engine_id,
  )?;
  let rule: ScheduleRule =
    serde_json::from_str(&run.rule).map_err(|e| format!("运行规则数据无效: {e}"))?;
  let (start, end) = yesterday(&rule, run.due)?;
  Ok(Job {
    id: run.id.clone(),
    project_path: run.project_path.clone(),
    engine_id: run.engine_id.clone(),
    start,
    end,
    due: run.due,
    notify: run.notify.clone(),
  })
}

// ---------------------------------------------------------------------------
// 绑定与校验
// ---------------------------------------------------------------------------

/// 读取群组 payload；`agent_groups` 表不存在或群组缺失都返回 `Ok(None)`。
fn group_payload(db: &Connection, group_id: &str) -> Result<Option<Value>, String> {
  let table: Option<String> = db
    .query_row(
      "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'agent_groups'",
      [],
      |row| row.get(0),
    )
    .optional()
    .map_err(|e| format!("查询群组表失败: {e}"))?;
  if table.is_none() {
    return Ok(None);
  }
  let payload: Option<String> = db
    .query_row(
      "SELECT payload FROM agent_groups WHERE id = ?1",
      rusqlite::params![group_id],
      |row| row.get(0),
    )
    .optional()
    .map_err(|e| format!("查询群组数据失败: {e}"))?;
  payload
    .map(|text| serde_json::from_str(&text).map_err(|e| format!("解析群组数据失败: {e}")))
    .transpose()
}

/// 从群组 payload 提取项目与成员引擎绑定；`Err` 描述不能执行的原因。
fn binding_from(group: &Value, member_id: &str) -> Result<(String, String), String> {
  let project = group
    .get("projectPath")
    .and_then(Value::as_str)
    .unwrap_or_default();
  if project.trim().is_empty() {
    return Err("群组未绑定项目".to_string());
  }
  let member = group
    .get("members")
    .and_then(Value::as_array)
    .and_then(|members| {
      members
        .iter()
        .find(|m| m.get("id").and_then(Value::as_str) == Some(member_id))
    });
  let Some(member) = member else {
    return Err("成员已移除".to_string());
  };
  if member.get("enabled").and_then(Value::as_bool) != Some(true) || member["removed"] == true {
    return Err("成员已停用".to_string());
  }
  let engine = member
    .get("engineId")
    .and_then(Value::as_str)
    .unwrap_or_default();
  if engine.trim().is_empty() {
    return Err("成员引擎绑定无效".to_string());
  }
  Ok((project.to_string(), engine.to_string()))
}

/// 保存/试运行时的绑定复验（返回冻结快照）。
fn binding_of(
  db: &Connection,
  group_id: &str,
  member_id: &str,
) -> Result<(String, String), String> {
  let group = group_payload(db, group_id)?.ok_or_else(|| "群组已删除或数据不可用".to_string())?;
  binding_from(&group, member_id)
}

/// 执行/交付时的绑定复验：当前 payload 必须与冻结快照一致，且引擎仍是
/// 当前平台原生 Codex。
fn check_binding(
  db: &Connection,
  group_id: &str,
  member_id: &str,
  want_project: &str,
  want_engine: &str,
) -> Result<(), String> {
  let group = group_payload(db, group_id)?.ok_or_else(|| "群组已删除或数据不可用".to_string())?;
  let (project, engine) = binding_from(&group, member_id)?;
  if project != want_project {
    return Err("群组项目绑定已变化，需要重新确认计划".to_string());
  }
  if engine != want_engine {
    return Err("成员引擎绑定已变化，需要重新确认计划".to_string());
  }
  native_codex_engine(want_engine)
}

/// 列表页的绑定漂移提示（不改动任何状态）。
fn plan_issue(group: Option<&Value>, plan: &PlanRow) -> Option<String> {
  let Some(group) = group else {
    return Some("群组已删除或数据不可用".to_string());
  };
  match binding_from(group, &plan.member_id) {
    Err(reason) => Some(reason),
    Ok((project, engine)) => {
      if project != plan.project_path {
        Some("群组项目绑定已变化，需要重新确认计划".to_string())
      } else if engine != plan.engine_id {
        Some("成员引擎绑定已变化，需要重新确认计划".to_string())
      } else {
        None
      }
    }
  }
}

/// 仅接受当前平台原生（非 WSL）Codex：`codex@<windows|macos|linux>`。
/// 引擎安装位置与版本的实际验证由上层执行器负责。
fn native_codex_engine(engine_id: &str) -> Result<(), String> {
  let host = platform_host()?;
  if engine_id == format!("codex@{host}") {
    Ok(())
  } else {
    Err("定时任务仅支持当前平台原生（非 WSL）Codex 成员".to_string())
  }
}

fn platform_host() -> Result<&'static str, String> {
  let host = if cfg!(target_os = "windows") {
    "windows"
  } else if cfg!(target_os = "macos") {
    "macos"
  } else if cfg!(target_os = "linux") {
    "linux"
  } else {
    return Err("当前平台暂不支持个人定时任务".to_string());
  };
  Ok(host)
}

// ---------------------------------------------------------------------------
// 输入解析与小工具
// ---------------------------------------------------------------------------

fn parse_plan(payload: &Value) -> Result<(Plan, Value), String> {
  let plan_value = payload
    .get("plan")
    .cloned()
    .ok_or_else(|| "缺少 plan".to_string())?;
  let plan: Plan =
    serde_json::from_value(plan_value.clone()).map_err(|e| format!("计划数据无效: {e}"))?;
  let rule_value = plan_value
    .get("rule")
    .cloned()
    .ok_or_else(|| "缺少 rule".to_string())?;
  Ok((plan, rule_value))
}

/// 规则种类白名单（调度只区分一次性/周期；其余校验交给日历计算器）。
fn rule_kind(rule: &Value) -> Result<String, String> {
  let kind = rule
    .get("kind")
    .and_then(Value::as_str)
    .ok_or_else(|| "规则缺少 kind".to_string())?;
  match kind {
    "once" | "daily" | "weekdays" | "weekly" => Ok(kind.to_string()),
    other => Err(format!("未知的规则类型: {other}")),
  }
}

fn validate_plan(plan: &Plan, require_id: bool) -> Result<(), String> {
  if require_id {
    bounded_text(&plan.id, ID_MAX, "计划 ID")?;
  }
  bounded_text(&plan.name, NAME_MAX, "计划名称")?;
  bounded_text(&plan.group_id, ID_MAX, "群组 ID")?;
  bounded_text(&plan.member_id, ID_MAX, "成员 ID")?;
  if !matches!(plan.missed.as_str(), "latest" | "skip") {
    return Err("missed 仅支持 latest 或 skip".to_string());
  }
  if !matches!(plan.notify.as_str(), "always" | "failure" | "silent") {
    return Err("notify 仅支持 always、failure 或 silent".to_string());
  }
  Ok(())
}

fn bounded_text(value: &str, max: usize, label: &str) -> Result<(), String> {
  if value.trim().is_empty() {
    Err(format!("{label} 不能为空"))
  } else if value.contains('\0') {
    Err(format!("{label} 不能包含空字符"))
  } else if value.len() > max {
    Err(format!("{label} 超过 {max} 字节"))
  } else {
    Ok(())
  }
}

/// 校验并取出请求键（保存/试运行/立即运行用它做幂等去重；其余操作仅校验格式）。
fn request_key(payload: &Value) -> Result<&str, String> {
  let key = payload
    .get("requestId")
    .and_then(Value::as_str)
    .ok_or_else(|| "缺少 requestId".to_string())?;
  if key.trim().is_empty() || key.contains('\0') || key.len() > REQUEST_KEY_MAX {
    return Err("requestId 无效".to_string());
  }
  Ok(key)
}

fn op_id(payload: &Value) -> Result<&str, String> {
  let id = payload
    .get("id")
    .and_then(Value::as_str)
    .ok_or_else(|| "缺少 id".to_string())?;
  if id.trim().is_empty() || id.contains('\0') || id.len() > ID_MAX {
    return Err("id 无效".to_string());
  }
  Ok(id)
}

fn rule_json(rule: &Value) -> Result<String, String> {
  let text = serde_json::to_string(rule).map_err(|e| format!("序列化规则失败: {e}"))?;
  if text.len() > RULE_MAX {
    return Err("规则数据超过上限".to_string());
  }
  Ok(text)
}

fn cap_output(output: &str) -> (String, bool) {
  let length = output.chars().count() as i64;
  if length <= OUTPUT_MAX_CHARS {
    return (output.to_string(), false);
  }
  (
    output.chars().take(OUTPUT_MAX_CHARS as usize).collect(),
    true,
  )
}

fn immediate(db: &mut Connection) -> Result<rusqlite::Transaction<'_>, String> {
  db.transaction_with_behavior(TransactionBehavior::Immediate)
    .map_err(|e| format!("开始事务失败: {e}"))
}

// ---------------------------------------------------------------------------
// 行读取与写入
// ---------------------------------------------------------------------------

fn read_plan(row: &rusqlite::Row<'_>) -> rusqlite::Result<PlanRow> {
  Ok(PlanRow {
    id: row.get(0)?,
    name: row.get(1)?,
    group_id: row.get(2)?,
    member_id: row.get(3)?,
    rule: row.get(4)?,
    missed: row.get(5)?,
    notify: row.get(6)?,
    project_path: row.get(7)?,
    engine_id: row.get(8)?,
    enabled: row.get::<_, i64>(9)? != 0,
    next_due: row.get(10)?,
    last_error: row.get(11)?,
  })
}

fn read_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRow> {
  Ok(RunRow {
    id: row.get(0)?,
    plan_id: row.get(1)?,
    name: row.get(2)?,
    group_id: row.get(3)?,
    member_id: row.get(4)?,
    project_path: row.get(5)?,
    engine_id: row.get(6)?,
    rule: row.get(7)?,
    notify: row.get(8)?,
    due: row.get(9)?,
    trigger: row.get(10)?,
    status: row.get(11)?,
    output: row.get(12)?,
    error: row.get(13)?,
    delivered: row.get::<_, i64>(14)? != 0,
    stop_requested: row.get::<_, i64>(15)? != 0,
    finished_at: row.get(16)?,
    retry_key: row.get(17)?,
    notice: row.get(18)?,
    notice_unread: row.get::<_, i64>(19)? != 0,
  })
}

fn plan_by_id(db: &Connection, id: &str) -> Result<Option<PlanRow>, String> {
  db.query_row(
    &format!("SELECT {PLAN_COLS} FROM personal_plans WHERE id = ?1"),
    rusqlite::params![id],
    read_plan,
  )
  .optional()
  .map_err(|e| format!("查询计划失败: {e}"))
}

fn run_by_id(db: &Connection, id: &str) -> Result<Option<RunRow>, String> {
  db.query_row(
    &format!("SELECT {RUN_COLS} FROM personal_runs WHERE id = ?1"),
    rusqlite::params![id],
    read_run,
  )
  .optional()
  .map_err(|e| format!("查询运行失败: {e}"))
}

fn exists_scalar(
  db: &Connection,
  sql: &str,
  params: impl rusqlite::Params,
) -> Result<bool, String> {
  db.query_row(sql, params, |row| row.get::<_, i64>(0))
    .optional()
    .map(|found| found.is_some())
    .map_err(|e| format!("查询失败: {e}"))
}

/// 受理键查询：同一操作（`scope`）下请求键已被受理过即为命中。
fn request_accepted(db: &Connection, scope: &str, key: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_requests WHERE scope = ?1 AND request_key = ?2 LIMIT 1",
    rusqlite::params![scope, key],
  )
}

/// 受理键落库：只在操作被受理的同一事务里调用；与去重查询同事务，无插入冲突。
fn record_request(db: &Connection, scope: &str, key: &str, now: i64) -> Result<(), String> {
  db.execute(
    "INSERT INTO personal_requests (scope, request_key, created_at) VALUES (?1, ?2, ?3)",
    rusqlite::params![scope, key, now],
  )
  .map_err(|e| format!("记录受理键失败: {e}"))?;
  Ok(())
}

fn plan_key_exists(db: &Connection, key: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_plans WHERE request_key = ?1 LIMIT 1",
    rusqlite::params![key],
  )
}

fn plan_id_exists(db: &Connection, id: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_plans WHERE id = ?1 LIMIT 1",
    rusqlite::params![id],
  )
}

fn run_key_exists(db: &Connection, key: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_runs WHERE request_key = ?1 AND trigger_type = 'manual' LIMIT 1",
    rusqlite::params![key],
  )
}

fn has_active_run(db: &Connection, plan_id: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_runs WHERE plan_id = ?1 AND status IN ('queued', 'running') LIMIT 1",
    rusqlite::params![plan_id],
  )
}

/// 改绑/删除区分对待：正在执行的运行不能无声越过，排队的直接取消。
fn has_running_run(db: &Connection, plan_id: &str) -> Result<bool, String> {
  exists_scalar(
    db,
    "SELECT 1 FROM personal_runs WHERE plan_id = ?1 AND status = 'running' LIMIT 1",
    rusqlite::params![plan_id],
  )
}

/// 手动运行/试运行的插入种子（快照字段在创建时冻结）。
struct ActionRunSeed<'a> {
  plan_id: Option<&'a str>,
  name: &'a str,
  group_id: &'a str,
  member_id: &'a str,
  project_path: &'a str,
  engine_id: &'a str,
  rule: &'a str,
  notify: &'a str,
  due: i64,
  trigger: &'a str,
  request_key: &'a str,
  created_at: i64,
}

fn insert_action_run(db: &Connection, seed: &ActionRunSeed<'_>) -> Result<String, String> {
  let id = Uuid::new_v4().to_string();
  db.execute(
    "INSERT INTO personal_runs (id, plan_id, name, group_id, member_id, project_path,
       engine_id, rule, notify, due, trigger_type, status, output, error, delivered,
       stop_requested, request_key, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'queued', '', '', 0, 0, ?12, ?13)",
    rusqlite::params![
      id,
      seed.plan_id,
      seed.name,
      seed.group_id,
      seed.member_id,
      seed.project_path,
      seed.engine_id,
      seed.rule,
      seed.notify,
      seed.due,
      seed.trigger,
      seed.request_key,
      seed.created_at,
    ],
  )
  .map_err(|e| format!("写入运行失败: {e}"))?;
  Ok(id)
}

#[cfg(test)]
mod tests {
  use super::*;
  use chrono::TimeZone;
  use serde_json::json;

  /// 基准时刻：2026-12-26T02:00:00Z（上海时间 10:00）。
  const NOW: i64 = 1_798_250_400;

  fn ts(y: i32, m: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
    chrono::Utc
      .with_ymd_and_hms(y, m, d, h, mi, s)
      .single()
      .expect("合法时间戳")
      .timestamp()
  }

  /// Asia/Shanghai 固定 UTC+8（无夏令时），便于构造可预期的期望值。
  fn sh(y: i32, m: u32, d: u32, h: u32, mi: u32) -> i64 {
    ts(y, m, d, h, mi, 0) - 8 * 3600
  }

  fn codex_engine() -> String {
    format!("codex@{}", platform_host().expect("测试平台支持定时任务"))
  }

  fn fresh_db() -> Connection {
    let mut db = Connection::open_in_memory().expect("内存数据库");
    init(&mut db, NOW).expect("初始化");
    db
  }

  fn seed_group(db: &Connection, group: &Value) {
    db.execute_batch(
      "CREATE TABLE IF NOT EXISTS agent_groups (
         id TEXT PRIMARY KEY NOT NULL,
         updated_at TEXT NOT NULL,
         revision INTEGER NOT NULL,
         payload TEXT NOT NULL
       );",
    )
    .expect("建群组表");
    db.execute(
      "INSERT OR REPLACE INTO agent_groups (id, updated_at, revision, payload)
       VALUES (?1, 'x', 1, ?2)",
      rusqlite::params![
        group["id"].as_str().unwrap(),
        serde_json::to_string(group).unwrap()
      ],
    )
    .expect("写入群组");
  }

  fn default_group(engine: &str, enabled: bool) -> Value {
    json!({
      "id": "g1",
      "name": "研发群",
      "projectPath": "E:/workspace/jedi",
      "executionMode": "discussion",
      "createdAt": "2026-12-26T00:00:00Z",
      "updatedAt": "2026-12-26T00:00:00Z",
      "members": [
        { "id": "m1", "engineId": engine, "name": "Codex", "role": "", "enabled": enabled }
      ]
    })
  }

  fn seeded_db() -> Connection {
    let db = fresh_db();
    seed_group(&db, &default_group(&codex_engine(), true));
    db
  }

  fn daily_rule(time: &str) -> Value {
    json!({ "kind": "daily", "time": time, "timezone": "Asia/Shanghai", "weekdays": [], "date": null })
  }

  fn once_rule(date: &str, time: &str) -> Value {
    json!({ "kind": "once", "time": time, "timezone": "Asia/Shanghai", "weekdays": [], "date": date })
  }

  fn plan_json(rule: Value, missed: &str) -> Value {
    json!({
      "id": format!("plan-{}", Uuid::new_v4()),
      "name": "每日工作日报",
      "groupId": "g1",
      "memberId": "m1",
      "rule": rule,
      "missed": missed,
      "notify": "silent",
    })
  }

  fn save(db: &mut Connection, plan: Value, request_id: &str, now: i64) -> Result<Value, String> {
    request(
      db,
      json!({ "op": "save", "plan": plan, "requestId": request_id }),
      now,
    )
  }

  fn save_daily(db: &mut Connection, request: &str, now: i64) -> Result<Value, String> {
    save(db, plan_json(daily_rule("09:00"), "latest"), request, now)
  }

  fn plan_rows(db: &Connection) -> Vec<PlanRow> {
    let mut stmt = db
      .prepare(&format!("SELECT {PLAN_COLS} FROM personal_plans"))
      .unwrap();
    stmt
      .query_map([], read_plan)
      .unwrap()
      .collect::<Result<Vec<_>, _>>()
      .unwrap()
  }

  fn run_rows(db: &Connection) -> Vec<RunRow> {
    let mut stmt = db
      .prepare(&format!("SELECT {RUN_COLS} FROM personal_runs"))
      .unwrap();
    stmt
      .query_map([], read_run)
      .unwrap()
      .collect::<Result<Vec<_>, _>>()
      .unwrap()
  }

  /// 走前端同一入口取运行视图（含 notice/noticeUnread）。
  fn list_runs(db: &mut Connection) -> Vec<Value> {
    let value = request(db, json!({ "op": "list" }), NOW).expect("查询运行列表");
    value["runs"].as_array().expect("运行数组").clone()
  }

  #[test]
  fn base_timestamp_matches_documented_now() {
    assert_eq!(NOW, ts(2026, 12, 26, 2, 0, 0));
  }

  #[test]
  fn preview_returns_three_daily_occurrences() {
    let views = request(
      &mut fresh_db(),
      json!({ "op": "preview", "rule": daily_rule("09:00") }),
      NOW,
    )
    .expect("预览成功");
    assert_eq!(
      views,
      json!([
        sh(2026, 12, 27, 9, 0),
        sh(2026, 12, 28, 9, 0),
        sh(2026, 12, 29, 9, 0)
      ])
    );
  }

  #[test]
  fn preview_once_shows_single_and_past_is_empty() {
    let future = request(
      &mut fresh_db(),
      json!({ "op": "preview", "rule": once_rule("2026-12-27", "09:00") }),
      NOW,
    )
    .expect("预览成功");
    assert_eq!(future, json!([sh(2026, 12, 27, 9, 0)]));

    let past = request(
      &mut fresh_db(),
      json!({ "op": "preview", "rule": once_rule("2026-12-26", "09:00") }),
      NOW,
    )
    .expect("预览成功");
    assert_eq!(past, json!([]));
  }

  #[test]
  fn save_then_list_with_binding_and_no_issue() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");

    let listed = request(&mut db, json!({ "op": "list" }), NOW).expect("列表成功");
    let plans = listed["plans"].as_array().expect("plans 数组");
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0]["enabled"], json!(true));
    assert_eq!(plans[0]["nextDue"], json!(sh(2026, 12, 27, 9, 0)));
    assert_eq!(plans[0]["issue"], json!(null));
    assert!(listed["runs"].as_array().expect("runs 数组").is_empty());
  }

  #[test]
  fn save_is_idempotent_on_request_key() {
    let mut db = seeded_db();
    let plan = plan_json(daily_rule("09:00"), "latest");
    save(&mut db, plan.clone(), "r1", NOW).expect("首次保存");
    let again = save(&mut db, plan, "r1", NOW).expect("重复确认幂等");
    assert_eq!(again, Value::Null);
    assert_eq!(plan_rows(&db).len(), 1);

    // 同一 ID 不同 requestId 视为冲突。
    let first = plan_json(daily_rule("09:00"), "latest");
    let mut fixed_id = first.clone();
    fixed_id["id"] = json!("plan-fixed");
    save(&mut db, fixed_id, "r2", NOW).expect("以固定 ID 保存");
    let mut dup = first;
    dup["id"] = json!("plan-fixed");
    assert!(save(&mut db, dup, "r3", NOW).is_err());
    assert_eq!(plan_rows(&db).len(), 2);
  }

  #[test]
  fn save_rejects_bad_rules_and_bindings() {
    let mut db = seeded_db();

    // 过期的一次性规则。
    let err = save(
      &mut db,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r1",
      NOW,
    )
    .expect_err("过期规则被拒");
    assert!(err.contains("已过期"), "实际错误: {err}");

    // 未知规则类型。
    let bad = json!({ "kind": "monthly", "time": "09:00", "timezone": "Asia/Shanghai", "weekdays": [], "date": null });
    assert!(save(&mut db, plan_json(bad, "latest"), "r2", NOW).is_err());

    // WSL / 其他引擎 / builtin 不允许。
    for engine in ["codex@wsl:Arch", "claude@windows", "builtin"] {
      let mut db = fresh_db();
      seed_group(&db, &default_group(engine, true));
      let err =
        save(&mut db, plan_json(daily_rule("09:00"), "latest"), "r3", NOW).expect_err("引擎被拒");
      assert!(err.contains("Codex"), "实际错误: {err}");
    }

    // 成员被停用。
    let mut disabled = fresh_db();
    seed_group(&disabled, &default_group(&codex_engine(), false));
    assert!(save(
      &mut disabled,
      plan_json(daily_rule("09:00"), "latest"),
      "r4",
      NOW
    )
    .expect_err("停用成员被拒")
    .contains("停用"));

    // 成员不存在。
    let mut no_member = fresh_db();
    seed_group(&no_member, &default_group(&codex_engine(), true));
    let mut other = plan_json(daily_rule("09:00"), "latest");
    other["memberId"] = json!("m2");
    assert!(save(&mut no_member, other, "r5", NOW)
      .expect_err("缺成员被拒")
      .contains("移除"));

    // 群组不存在（agent_groups 表尚未建）。
    let mut no_group = fresh_db();
    assert!(save(
      &mut no_group,
      plan_json(daily_rule("09:00"), "latest"),
      "r6",
      NOW
    )
    .expect_err("缺群组被拒")
    .contains("群组"));

    // 非法 missed / notify。
    let mut db = seeded_db();
    assert!(save(&mut db, plan_json(daily_rule("09:00"), "random"), "r7", NOW).is_err());
    let mut bad_notify = plan_json(daily_rule("09:00"), "latest");
    bad_notify["notify"] = json!("never");
    assert!(save(&mut db, bad_notify, "r8", NOW).is_err());
  }

  #[test]
  fn tick_claims_scheduled_run_and_advances_next_due() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");

    // 到期：12-27 09:00 上海时间；tick 晚 5 秒仍在宽限内 → 正常执行。
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取成功").expect("有任务");
    assert_eq!(job.due, due);
    // 昨日区间：上海 12-26 00:00 → 12-27 00:00。
    assert_eq!(job.start, sh(2026, 12, 26, 0, 0));
    assert_eq!(job.end, sh(2026, 12, 27, 0, 0));
    assert_eq!(job.project_path, "E:/workspace/jedi");
    assert_eq!(job.engine_id, codex_engine());
    assert_eq!(job.notify, "silent");
    assert!(run_held(&db, &job.id).expect("查询运行状态"));

    // 下一时间已推进。
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 28, 9, 0)));

    // 完成并交付。
    settle(&mut db, &job.id, Ok("日报正文".into()), false).expect("完成");
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      due + 10,
    )
    .expect("投递成功");
    let runs = run_rows(&db);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, COMPLETED);
    assert!(runs[0].delivered);
    assert_eq!(runs[0].output, "日报正文");
  }

  #[test]
  fn tick_is_dedup_across_repeated_scans() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    // 同一时刻连续两次扫描：第一次领取后，第二次不再生成新运行。
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");
    assert!(tick(&mut db, due + 6).expect("再次扫描").is_none());
    // 完成后回拨一小时再经过同一时刻，不能靠“仍在运行”来阻止重复领取。
    settle(&mut db, &job.id, Ok("日报正文".into()), false).expect("完成");
    assert!(tick(&mut db, due - 3600).expect("时钟回拨").is_none());
    assert!(tick(&mut db, due + 10).expect("再次到达同一时刻").is_none());
    assert_eq!(run_rows(&db).len(), 1);
    assert_eq!(plan_rows(&db)[0].next_due, Some(sh(2026, 12, 28, 9, 0)));
  }

  #[test]
  fn overlap_creates_skipped_record() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    // 上轮未完成时再次到期 → 记录跳过，不并发执行（A11）。
    let next_due = sh(2026, 12, 28, 9, 0);
    assert!(tick(&mut db, next_due + 5).expect("扫描成功").is_none());
    let runs = run_rows(&db);
    assert_eq!(runs.len(), 2);
    let skipped = runs
      .iter()
      .find(|r| r.status == SKIPPED)
      .expect("有跳过记录");
    assert_eq!(skipped.due, next_due);
    assert!(skipped.error.contains("跳过"));
    // 原运行仍在执行。
    assert!(run_held(&db, &job.id).expect("查询运行状态"));
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 29, 9, 0)));
  }

  #[test]
  fn missed_latest_compensates_most_recent_occurrence() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    // 应用离线三天后唤醒：只补最近一次（12-30），不追前几天的欠账。
    let now = sh(2026, 12, 30, 10, 0);
    let job = tick(&mut db, now).expect("领取").expect("有任务");
    assert_eq!(job.due, sh(2026, 12, 30, 9, 0));
    // 补跑沿用原计划日期：区间为 12-29。
    assert_eq!(job.start, sh(2026, 12, 29, 0, 0));
    assert_eq!(job.end, sh(2026, 12, 30, 0, 0));
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 31, 9, 0)));
  }

  #[test]
  fn missed_skip_records_merged_count() {
    let mut db = fresh_db();
    seed_group(&db, &default_group(&codex_engine(), true));
    save(&mut db, plan_json(daily_rule("09:00"), "skip"), "r1", NOW).expect("保存成功");
    let now = sh(2026, 12, 30, 10, 0);
    assert!(tick(&mut db, now).expect("扫描成功").is_none());
    let runs = run_rows(&db);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, SKIPPED);
    assert_eq!(runs[0].due, sh(2026, 12, 30, 9, 0));
    assert!(
      runs[0].error.contains("错过 4 次"),
      "实际: {}",
      runs[0].error
    );
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 31, 9, 0)));
  }

  #[test]
  fn once_expired_becomes_pending_then_retry() {
    let mut db = seeded_db();
    // 在触发前保存，随后应用离线 9 小时。
    save(
      &mut db,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r1",
      sh(2026, 12, 25, 9, 0),
    )
    .expect("保存成功");

    let now = sh(2026, 12, 26, 18, 0);
    assert!(tick(&mut db, now).expect("扫描成功").is_none());
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, PENDING);
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, None);

    // 补跑确认 → 排队执行。
    request(
      &mut db,
      json!({ "op": "retry", "id": runs[0].id, "requestId": "x1" }),
      now,
    )
    .expect("补跑成功");
    let job = tick(&mut db, now + 1).expect("领取").expect("有任务");
    assert_eq!(job.due, sh(2026, 12, 26, 9, 0));
    settle(&mut db, &job.id, Ok("补跑日报".into()), false).expect("完成");
  }

  #[test]
  fn once_expired_can_be_skipped_and_queued_stopped() {
    let mut db = seeded_db();
    save(
      &mut db,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r1",
      sh(2026, 12, 25, 9, 0),
    )
    .expect("保存成功");
    let now = sh(2026, 12, 26, 18, 0);
    tick(&mut db, now).expect("扫描成功");
    let runs = run_rows(&db);
    let run = &runs[0];

    request(
      &mut db,
      json!({ "op": "skip", "id": run.id, "requestId": "x1" }),
      now + 1,
    )
    .expect("跳过成功");
    assert_eq!(run_rows(&db)[0].status, SKIPPED);
    // 终态后的跳过被拒。
    assert!(request(
      &mut db,
      json!({ "op": "skip", "id": run.id, "requestId": "x2" }),
      now + 2
    )
    .is_err());

    // 宽限内排队的单次运行可被停止。
    let mut db2 = seeded_db();
    save(
      &mut db2,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r2",
      sh(2026, 12, 25, 9, 0),
    )
    .expect("保存成功");
    schedule_due_plans(&db2, sh(2026, 12, 26, 9, 0) + 5).expect("扫描成功");
    let runs2 = run_rows(&db2);
    let run2 = &runs2[0];
    assert_eq!(run2.status, QUEUED);
    request(
      &mut db2,
      json!({ "op": "stop", "id": run2.id, "requestId": "x3" }),
      sh(2026, 12, 26, 9, 0) + 6,
    )
    .expect("停止成功");
    assert_eq!(run_rows(&db2)[0].status, STOPPED);
  }

  #[test]
  fn pause_blocks_and_resume_recomputes() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    request(
      &mut db,
      json!({ "op": "pause", "requestId":"invalid", "id": "plan-unknown" }),
      NOW,
    )
    .expect_err("未知计划");

    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "pause", "id": plan_id, "requestId":"pause" }),
      NOW,
    )
    .expect("暂停成功");
    assert!(tick(&mut db, sh(2026, 12, 28, 9, 5))
      .expect("扫描成功")
      .is_none());
    assert!(run_rows(&db).is_empty());
    let listed = request(&mut db, json!({ "op": "list" }), NOW).expect("列表");
    assert_eq!(listed["plans"][0]["enabled"], json!(false));
    assert_eq!(listed["plans"][0]["nextDue"], json!(null));

    // 恢复从下一个未来时刻开始。
    request(
      &mut db,
      json!({ "op": "resume", "id": plan_id, "requestId":"resume" }),
      sh(2026, 12, 28, 10, 0),
    )
    .expect("恢复成功");
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 29, 9, 0)));
    assert!(plans[0].enabled);
  }

  #[test]
  fn manual_run_is_immediate_and_does_not_touch_schedule() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();

    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    // 同 requestId 幂等。
    assert!(request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW
    )
    .is_ok());
    assert_eq!(run_rows(&db).len(), 1);
    let plans = plan_rows(&db);
    assert_eq!(plans[0].next_due, Some(sh(2026, 12, 27, 9, 0)));

    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    assert_eq!(job.due, NOW);
    // 执行中不允许再次立即运行。
    assert!(request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m2" }),
      NOW + 2
    )
    .is_err());
    settle(&mut db, &job.id, Ok("手动日报".into()), false).expect("完成");
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      NOW + 3,
    )
    .expect("投递成功");
  }

  #[test]
  fn trial_runs_and_never_delivers() {
    let mut db = seeded_db();
    let plan = plan_json(daily_rule("09:00"), "latest");
    request(
      &mut db,
      json!({ "op": "trial", "plan": plan.clone(), "requestId": "t1" }),
      NOW,
    )
    .expect("试运行");
    // 重复确认只保留一次。
    request(
      &mut db,
      json!({ "op": "trial", "plan": plan, "requestId": "t1" }),
      NOW,
    )
    .expect("幂等");
    assert_eq!(run_rows(&db).len(), 1);
    assert!(plan_rows(&db).is_empty());

    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Ok("试运行日报".into()), false).expect("完成");
    assert!(request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      NOW + 2
    )
    .expect_err("试运行不投递")
    .contains("试运行"));
    let runs = run_rows(&db);
    assert!(!runs[0].delivered);
    assert_eq!(runs[0].trigger, TRIAL);
    assert_eq!(runs[0].status, COMPLETED);
  }

  #[test]
  fn stop_running_preserves_partial_output() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");

    record_output(&db, &job.id, "部分输出：").expect("记录成功");
    request(
      &mut db,
      json!({ "op": "stop", "id": job.id, "requestId": "s1" }),
      NOW + 2,
    )
    .expect("停止请求成功");
    assert!(!run_held(&db, &job.id).expect("查询运行状态"));
    settle(&mut db, &job.id, Err("用户停止".into()), false).expect("终态写入");
    let runs = run_rows(&db);
    let run = &runs[0];
    assert_eq!(run.status, STOPPED);
    assert_eq!(run.output, "部分输出：");
    assert!(!run.delivered);
    // 迟到事件不再改写终态。
    settle(&mut db, &job.id, Ok("迟到的完整输出".into()), false).expect("幂等");
    assert_eq!(run_rows(&db)[0].output, "部分输出：");
    assert!(request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      NOW + 3
    )
    .is_err());
  }

  #[test]
  fn settle_is_idempotent_for_late_events() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Ok("最终输出".into()), false).expect("完成");
    // 迟到的失败事件不覆盖完成态。
    settle(&mut db, &job.id, Err("迟到的错误".into()), false).expect("幂等");
    let runs = run_rows(&db);
    let run = &runs[0];
    assert_eq!(run.status, COMPLETED);
    assert_eq!(run.output, "最终输出");
    assert!(run.error.is_empty());
  }

  #[test]
  fn init_recovers_interrupted_runs() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    record_output(&db, &job.id, "崩溃前的输出").expect("记录成功");

    // 重启：运行中的任务标记中断，不自动重做（PA-05）。
    init(&mut db, NOW + 100).expect("再次初始化");
    let runs = run_rows(&db);
    let run = &runs[0];
    assert_eq!(run.status, INTERRUPTED);
    assert_eq!(run.output, "崩溃前的输出");
    assert!(!run_held(&db, &job.id).expect("查询运行状态"));

    // 人工核对后可重试。
    request(
      &mut db,
      json!({ "op": "retry", "id": job.id, "requestId": "x1" }),
      NOW + 101,
    )
    .expect("重试成功");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
  }

  #[test]
  fn claim_fails_on_binding_drift() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    // 项目绑定漂移：领取时显式失败，而不是静默用新路径执行。
    let drifted = json!({
      "id": "g1", "name": "研发群", "projectPath": "E:/other/project",
      "executionMode": "discussion",
      "members": [{ "id": "m1", "engineId": codex_engine(), "name": "Codex", "enabled": true }]
    });
    db.execute(
      "UPDATE agent_groups SET payload = ?1 WHERE id = 'g1'",
      rusqlite::params![serde_json::to_string(&drifted).unwrap()],
    )
    .unwrap();
    let due = sh(2026, 12, 27, 9, 0);
    assert!(tick(&mut db, due + 5).expect("扫描成功").is_none());
    let runs = run_rows(&db);
    let run = &runs[0];
    assert_eq!(run.status, FAILED);
    assert!(run.error.contains("绑定已变化"), "实际: {}", run.error);

    // 绑定正常的新环境可以正常领取。
    let mut db2 = seeded_db();
    save_daily(&mut db2, "r1", NOW).expect("保存成功");
    let job = tick(&mut db2, due + 5).expect("领取").expect("有任务");
    assert_eq!(job.due, due);
  }

  #[test]
  fn deliver_blocked_by_deleted_group_and_same_name_new_group() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Ok("日报".into()), false).expect("完成");

    // 群被删除（或尚未初始化）时阻断投递。
    db.execute("DELETE FROM agent_groups WHERE id = 'g1'", [])
      .unwrap();
    let err = request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      NOW + 2,
    )
    .expect_err("删除群阻断投递");
    assert!(err.contains("群组"), "实际: {err}");

    // 建同名新群（不同 ID）依然阻断（A13）。
    let mut renamed = default_group(&codex_engine(), true);
    renamed["id"] = json!("g2-new");
    seed_group(&db, &renamed);
    assert!(request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d2" }),
      NOW + 3
    )
    .expect_err("同名新群阻断投递")
    .contains("群组"));

    // 原群恢复后投递成功且幂等。
    seed_group(&db, &default_group(&codex_engine(), true));
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d3" }),
      NOW + 4,
    )
    .expect("投递成功");
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d4" }),
      NOW + 5,
    )
    .expect("重复投递幂等");
  }

  #[test]
  fn delete_plan_cancels_queued_and_keeps_history() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");

    request(
      &mut db,
      json!({ "op": "delete", "id": plan_id, "requestId":"delete" }),
      NOW + 1,
    )
    .expect("删除成功");
    assert!(plan_rows(&db).is_empty());
    let runs = run_rows(&db);
    let run = &runs[0];
    assert_eq!(run.status, STOPPED);
    assert!(run.error.contains("计划已删除"));
    // 删除不存在的计划报错。
    assert!(request(
      &mut db,
      json!({ "op": "delete", "id": plan_id, "requestId":"delete" }),
      NOW + 2
    )
    .is_err());
  }

  /// A08：删除后旧保存请求重放不得复活已删除计划；新键重建是合法新确认。
  #[test]
  fn delete_then_replayed_save_does_not_revive() {
    let mut db = seeded_db();
    let plan = plan_json(daily_rule("09:00"), "latest");
    save(&mut db, plan.clone(), "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "delete", "id": plan_id, "requestId": "d1" }),
      NOW + 1,
    )
    .expect("删除成功");
    assert!(plan_rows(&db).is_empty());

    let replayed = save(&mut db, plan, "r1", NOW + 2).expect("旧保存请求重放幂等");
    assert_eq!(replayed, Value::Null);
    assert!(plan_rows(&db).is_empty());
    assert!(run_rows(&db).is_empty());

    // 换新请求键可以重建计划（用户主动重新确认），不受旧键记录影响。
    save(
      &mut db,
      plan_json(daily_rule("09:00"), "latest"),
      "r9",
      NOW + 3,
    )
    .expect("新键重建成功");
    assert_eq!(plan_rows(&db).len(), 1);
  }

  #[test]
  fn tick_ignores_future_due_and_claims_oldest_first() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    // 时钟回拨/未到期：无任务、无运行记录。
    assert!(tick(&mut db, NOW + 1).expect("扫描成功").is_none());
    assert!(run_rows(&db).is_empty());

    // 两个试运行（不同 requestId、不同创建时刻），先创建的先领取。
    let plan = plan_json(daily_rule("09:00"), "latest");
    request(
      &mut db,
      json!({ "op": "trial", "plan": plan.clone(), "requestId": "t1" }),
      NOW,
    )
    .expect("试运行1");
    request(
      &mut db,
      json!({ "op": "trial", "plan": plan, "requestId": "t2" }),
      NOW + 60,
    )
    .expect("试运行2");
    let first = tick(&mut db, NOW + 61).expect("领取").expect("有任务");
    assert_eq!(first.due, NOW);
    let second = tick(&mut db, NOW + 62).expect("领取").expect("有任务");
    assert_eq!(second.due, NOW + 60);
    assert!(tick(&mut db, NOW + 63).expect("再次扫描").is_none());
  }

  #[test]
  fn list_flags_binding_issues() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    // 成员停用 → 列表给出 issue。
    seed_group(&db, &default_group(&codex_engine(), false));
    let listed = request(&mut db, json!({ "op": "list" }), NOW).expect("列表");
    assert_eq!(listed["plans"][0]["issue"], json!("成员已停用"));

    // 项目漂移 → 列表给出 issue。
    let mut drifted = default_group(&codex_engine(), true);
    drifted["projectPath"] = json!("E:/elsewhere");
    seed_group(&db, &drifted);
    let listed = request(&mut db, json!({ "op": "list" }), NOW).expect("列表");
    assert_eq!(
      listed["plans"][0]["issue"],
      json!("群组项目绑定已变化，需要重新确认计划")
    );
  }

  #[test]
  fn init_tolerates_missing_agent_groups_table() {
    // fresh_db 在没有任何群组表时初始化成功；此时保存/试运行在绑定复验处显式失败。
    let mut db = fresh_db();
    assert!(plan_rows(&db).is_empty());
    let err = request(
      &mut db,
      json!({ "op": "trial", "plan": plan_json(daily_rule("09:00"), "latest"), "requestId": "t1" }),
      NOW,
    )
    .expect_err("缺群组被拒");
    assert!(err.contains("群组"), "实际: {err}");
  }

  #[test]
  fn request_rejects_unknown_ops_and_missing_fields() {
    let mut db = seeded_db();
    assert!(request(&mut db, json!({ "op": "magic" }), NOW).is_err());
    assert!(request(
      &mut db,
      json!({ "op": "save", "plan": plan_json(daily_rule("09:00"), "latest") }),
      NOW
    )
    .is_err());
    assert!(request(&mut db, json!({ "op": "pause", "id": "" }), NOW).is_err());
    let listed = request(&mut db, json!({ "op": "list" }), NOW).expect("列表成功");
    assert_eq!(listed["plans"], json!([]));
    assert_eq!(listed["runs"], json!([]));
  }

  #[test]
  fn once_in_grace_runs_directly() {
    let mut db = seeded_db();
    save(
      &mut db,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r1",
      sh(2026, 12, 25, 9, 0),
    )
    .expect("保存成功");
    // 晚 5 分钟仍在宽限内：直接执行而不是询问。
    let job = tick(&mut db, sh(2026, 12, 26, 9, 5))
      .expect("领取")
      .expect("有任务");
    assert_eq!(job.due, sh(2026, 12, 26, 9, 0));
    assert_eq!(job.start, sh(2026, 12, 25, 0, 0));
    assert_eq!(job.end, sh(2026, 12, 26, 0, 0));
  }

  #[test]
  fn record_output_rejects_when_not_running() {
    let db = seeded_db();
    assert!(record_output(&db, "missing", "x").is_err());
  }

  /// A12：自动完成并只投递一次，计算完成与投递标记同事务落盘。
  #[test]
  fn settle_auto_delivers_once_and_replays_are_idempotent() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    settle(&mut db, &job.id, Ok("日报".into()), true).expect("结算成功");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, COMPLETED);
    assert!(runs[0].delivered);
    assert!(runs[0].error.is_empty());

    // 迟到重算与重复交付确认都幂等：群时间线只有一条。
    settle(&mut db, &job.id, Ok("迟到的重算".into()), true).expect("幂等");
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      due + 6,
    )
    .expect("重复交付幂等");
    let runs = run_rows(&db);
    assert_eq!(runs[0].output, "日报");
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 7,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1);
  }

  /// A12/A13：交付边界被阻断时保留已完成计算，恢复后只补投递、不重算。
  #[test]
  fn settle_blocked_delivery_waits_for_manual_retry() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    db.execute("DELETE FROM agent_groups WHERE id = 'g1'", [])
      .unwrap();
    settle(&mut db, &job.id, Ok("日报".into()), true).expect("结算成功");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, COMPLETED);
    assert!(!runs[0].delivered);
    assert!(runs[0].error.contains("群组"), "实际: {}", runs[0].error);

    seed_group(&db, &default_group(&codex_engine(), true));
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      due + 6,
    )
    .expect("补投递成功");
    let runs = run_rows(&db);
    assert!(runs[0].delivered);
    assert_eq!(runs[0].output, "日报");
  }

  /// A12/PA-06：通知与站内未读随终态同事务落盘；仅显式查看（op:"read"）
  /// 按 runId 幂等清除，通知发送失败或崩溃后重启仍可查。
  #[test]
  fn settle_records_unread_notice_until_explicit_read() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("结算成功");
    assert_eq!(
      notice,
      Notice {
        kind: DONE,
        notify: true
      }
    );
    let runs = list_runs(&mut db);
    assert_eq!(runs[0]["notice"], DONE);
    assert!(runs[0]["noticeUnread"].as_bool().expect("未读布尔"));

    // 显式查看清除未读；重复读取与不存在的运行都幂等，不改状态。
    request(&mut db, json!({ "op": "read", "id": job.id }), due + 6).expect("已读");
    request(&mut db, json!({ "op": "read", "id": job.id }), due + 7).expect("重复已读幂等");
    request(&mut db, json!({ "op": "read", "id": "missing" }), due + 8).expect("未知运行幂等");
    let runs = list_runs(&mut db);
    assert_eq!(runs[0]["notice"], DONE);
    assert_eq!(runs[0]["noticeUnread"], json!(false));
  }

  /// A12/PA-06：超出 list 窗口（200 条）的旧记录只在用户显式携带该 runId 时
  /// 附带一条；未读状态随记录返回，read 按同一 runId 清除——通知入口定位的
  /// 运行与标记已读的目标始终一致。超长或未知 runId 不放大窗口。
  #[test]
  fn list_appends_only_explicitly_requested_old_run() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    // 逐日推进 210 次扫描，生成超过窗口上限的运行记录（每轮恰好一条）。
    let first_due = sh(2026, 12, 27, 9, 0);
    for day in 0..210 {
      scan(&mut db, first_due + day * 86_400).expect("扫描成功");
    }
    let all = run_rows(&db);
    assert!(all.len() > LIST_RUNS_LIMIT as usize);
    let oldest = all
      .iter()
      .min_by_key(|run| run.due)
      .expect("有运行记录")
      .id
      .clone();

    let listed = list_runs(&mut db);
    assert_eq!(listed.len(), LIST_RUNS_LIMIT as usize);
    assert!(listed.iter().all(|run| run["id"] != json!(oldest.as_str())));

    // 模拟窗口外旧记录带站内未读：显式列表附带它并如实返回未读状态。
    db.execute(
      "UPDATE personal_runs SET notice_unread = 1 WHERE id = ?1",
      rusqlite::params![oldest],
    )
    .expect("标记旧记录未读");
    let value = request(
      &mut db,
      json!({ "op": "list", "runId": oldest.as_str() }),
      NOW,
    )
    .expect("显式列表成功");
    let runs = value["runs"].as_array().expect("运行数组");
    assert_eq!(runs.len(), LIST_RUNS_LIMIT as usize + 1);
    let target = runs
      .iter()
      .find(|run| run["id"] == json!(oldest.as_str()))
      .expect("附带窗口外旧记录");
    assert_eq!(target["noticeUnread"], json!(true));

    // 按同一 runId 显式查看清除未读；再次显式列表核对一致。
    request(&mut db, json!({ "op": "read", "id": oldest.as_str() }), NOW).expect("旧记录已读");
    let value = request(
      &mut db,
      json!({ "op": "list", "runId": oldest.as_str() }),
      NOW,
    )
    .expect("复查列表成功");
    let target = value["runs"]
      .as_array()
      .expect("运行数组")
      .iter()
      .find(|run| run["id"] == json!(oldest.as_str()))
      .expect("附带窗口外旧记录");
    assert_eq!(target["noticeUnread"], json!(false));

    // 超长 runId 拒绝；未知 runId 只是无附带，不报错也不放大窗口。
    let oversized = "x".repeat(300);
    assert!(
      request(&mut db, json!({ "op": "list", "runId": oversized }), NOW).is_err(),
      "超长 runId 应被拒绝"
    );
    let value =
      request(&mut db, json!({ "op": "list", "runId": "missing" }), NOW).expect("未知 runId 幂等");
    assert_eq!(
      value["runs"].as_array().expect("运行数组").len(),
      LIST_RUNS_LIMIT as usize
    );
  }

  /// A12/PA-06：通知模式逐项落盘——静默与试运行永不通知；仅异常通知下成功
  /// 不提示、执行失败记 failed、交付受阻记 blocked（输出保留，重试不重算）。
  #[test]
  fn notice_modes_follow_plan_and_blocked_delivery_is_traced() {
    // 库一：静默计划成败都不产生通知；试运行永不通知（种子固定 silent，
    // 即使草稿选了每次通知）。
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");
    let notice = settle(&mut db, &job.id, Err("执行失败".into()), true).expect("落盘");
    assert_eq!(notice, Notice::default());

    let mut trial_plan = plan_json(daily_rule("09:00"), "latest");
    trial_plan["notify"] = json!("always");
    let trial_id = request(
      &mut db,
      json!({ "op": "trial", "plan": trial_plan, "requestId": "t9" }),
      NOW,
    )
    .expect("试运行")
    .as_str()
    .expect("返回运行 ID")
    .to_string();
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    assert_eq!(job.id, trial_id);
    let notice = settle(&mut db, &job.id, Ok("试运行日报".into()), true).expect("落盘");
    assert_eq!(notice, Notice::default());
    let runs = list_runs(&mut db);
    assert!(
      runs.iter().all(|r| r["notice"] == json!("")),
      "静默与试运行都不落通知"
    );

    // 库二：仅异常通知。执行失败 → failed 未读；已投递成功 → 无通知；
    // 领取后删除群组模拟交付受阻（A13）→ completed + blocked 未读，报告
    // 保留，补投递不重算。
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("failure");
    save(&mut db, plan, "r2", NOW).expect("保存成功");
    let failed_due = sh(2026, 12, 28, 9, 0);
    let job = tick(&mut db, failed_due + 5)
      .expect("领取")
      .expect("有任务");
    let notice = settle(&mut db, &job.id, Err("引擎登录已失效".into()), true).expect("落盘");
    assert_eq!(
      notice,
      Notice {
        kind: NOTICE_FAILED,
        notify: true
      }
    );
    let runs = list_runs(&mut db);
    let failed = runs
      .iter()
      .find(|r| r["notice"] == NOTICE_FAILED)
      .expect("有 failed 记录");
    assert_eq!(failed["noticeUnread"], json!(true));

    let ok_due = sh(2026, 12, 29, 9, 0);
    let job = tick(&mut db, ok_due + 5).expect("领取").expect("有任务");
    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("落盘");
    assert_eq!(notice, Notice::default());

    // 领取后再删群组：结算时绑定复验失败 → completed + blocked 未读。
    let blocked_due = sh(2026, 12, 30, 9, 0);
    let job = tick(&mut db, blocked_due + 5)
      .expect("领取")
      .expect("有任务");
    db.execute("DELETE FROM agent_groups WHERE id = 'g1'", [])
      .unwrap();
    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("落盘");
    assert_eq!(
      notice,
      Notice {
        kind: BLOCKED,
        notify: true
      }
    );
    let runs = list_runs(&mut db);
    let blocked = runs
      .iter()
      .find(|r| r["notice"] == BLOCKED)
      .expect("有 blocked 记录");
    assert_eq!(blocked["noticeUnread"], json!(true));
    assert_eq!(blocked["delivered"], json!(false));
    assert_eq!(blocked["output"], "日报");
    // 恢复群组后补投递：只改投递标记，输出原样保留（不重算）。
    seed_group(&db, &default_group(&codex_engine(), true));
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d9" }),
      blocked_due + 6,
    )
    .expect("补投递成功");
    assert_eq!(
      run_by_id(&db, &job.id).expect("查询").expect("存在").output,
      "日报"
    );
  }

  /// A12/PA-06：进程重启把运行中标为中断，并留下可查的未读失败记录；
  /// 静默计划中断不留未读。
  #[test]
  fn init_interrupted_leaves_traceable_unread() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");
    let silent_plan = plan_json(daily_rule("09:00"), "latest");
    save(&mut db, silent_plan, "r2", NOW).expect("保存成功");
    let silent_job = tick(&mut db, due + 6).expect("领取").expect("有任务");

    init(&mut db, due + 7).expect("重启恢复");
    let runs = list_runs(&mut db);
    let interrupted = runs
      .iter()
      .find(|r| r["id"] == job.id.as_str())
      .expect("中断记录");
    assert_eq!(interrupted["status"], INTERRUPTED);
    assert_eq!(interrupted["notice"], NOTICE_FAILED);
    assert_eq!(interrupted["noticeUnread"], json!(true));
    let silent = runs
      .iter()
      .find(|r| r["id"] == silent_job.id.as_str())
      .expect("静默记录");
    assert_eq!(silent["status"], INTERRUPTED);
    assert_eq!(silent["notice"], json!(""));
    assert_eq!(silent["noticeUnread"], json!(false));
  }

  /// A12/PA-06：领取时绑定复验被拒（群组删除等）也留下可查的未读失败记录。
  #[test]
  fn claim_rejection_leaves_traceable_unread() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    db.execute("DELETE FROM agent_groups WHERE id = 'g1'", [])
      .unwrap();
    assert!(tick(&mut db, due + 5).expect("扫描成功").is_none());
    let runs = list_runs(&mut db);
    assert_eq!(runs[0]["status"], FAILED);
    assert!(runs[0]["error"]
      .as_str()
      .expect("错误原因")
      .contains("群组"));
    assert_eq!(runs[0]["notice"], NOTICE_FAILED);
    assert_eq!(runs[0]["noticeUnread"], json!(true));
    // 显式查看后清除，与结算路径共用同一入口。
    request(
      &mut db,
      json!({ "op": "read", "id": runs[0]["id"] }),
      due + 6,
    )
    .expect("已读");
    assert_eq!(list_runs(&mut db)[0]["noticeUnread"], json!(false));
  }

  /// 试运行走同一条自动结算路径也不得投递。
  #[test]
  fn trial_auto_complete_never_delivers() {
    let mut db = seeded_db();
    let plan = plan_json(daily_rule("09:00"), "latest");
    request(
      &mut db,
      json!({ "op": "trial", "plan": plan, "requestId": "t1" }),
      NOW,
    )
    .expect("试运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Ok("试运行日报".into()), true).expect("结算成功");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, COMPLETED);
    assert!(!runs[0].delivered);
    assert!(runs[0].error.is_empty());
    assert!(request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      NOW + 2
    )
    .is_err());
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      NOW + 3,
    )
    .expect("查询投递");
    assert!(delivered.as_array().expect("数组").is_empty());
  }

  /// A06/A12：用户停止后的迟到成功不得改写终态或触发投递。
  #[test]
  fn stopped_run_ignores_late_success_and_never_delivers() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    record_output(&db, &job.id, "部分输出：").expect("记录成功");
    request(
      &mut db,
      json!({ "op": "stop", "id": job.id, "requestId": "s1" }),
      NOW + 2,
    )
    .expect("停止");
    settle(&mut db, &job.id, Ok("迟到的完整日报".into()), true).expect("幂等");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, STOPPED);
    assert_eq!(runs[0].output, "部分输出：");
    assert!(!runs[0].delivered);
  }

  /// A08：同请求重试幂等；换键在排队中被拒，避免双击重复执行。
  #[test]
  fn retry_same_request_is_idempotent() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Err("首次失败".into()), false).expect("失败落盘");

    let retry = |key: &str, db: &mut Connection| {
      request(
        db,
        json!({ "op": "retry", "id": job.id.clone(), "requestId": key }),
        NOW + 2,
      )
    };
    retry("x1", &mut db).expect("首次重试");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
    retry("x1", &mut db).expect("同键重放幂等");
    assert!(retry("x2", &mut db).is_err());
    assert_eq!(run_rows(&db).len(), 1);

    // 第二次失败后：旧键重放只确认已受理（不重新排队），新键允许再次重试。
    let job2 = tick(&mut db, NOW + 3).expect("领取").expect("有任务");
    settle(&mut db, &job2.id, Err("再次失败".into()), false).expect("失败落盘");
    retry("x1", &mut db).expect("旧键重放不改变状态");
    assert_eq!(run_rows(&db)[0].status, FAILED);
    retry("x2", &mut db).expect("新键重试");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
  }

  /// A08：非相邻重放——x1、x2 先后各失败一轮后，重放更早的 x1 也不得再次入队。
  #[test]
  fn retry_nonadjacent_replay_never_requeues() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Err("第一次失败".into()), false).expect("落盘");
    let run_id = job.id.clone();

    let retry = |key: &str, db: &mut Connection| {
      request(
        db,
        json!({ "op": "retry", "id": run_id.clone(), "requestId": key }),
        NOW + 2,
      )
    };
    retry("x1", &mut db).expect("重试1受理");
    let job1 = tick(&mut db, NOW + 3).expect("领取").expect("有任务");
    settle(&mut db, &job1.id, Err("第二次失败".into()), false).expect("落盘");
    retry("x2", &mut db).expect("重试2受理");
    let job2 = tick(&mut db, NOW + 4).expect("领取").expect("有任务");
    settle(&mut db, &job2.id, Err("第三次失败".into()), false).expect("落盘");

    // x1、x2 均已受理并被后续执行消耗：重放只确认受理，状态保持失败。
    retry("x1", &mut db).expect("旧键重放幂等");
    assert_eq!(run_rows(&db)[0].status, FAILED);
    retry("x2", &mut db).expect("旧键重放幂等");
    assert_eq!(run_rows(&db)[0].status, FAILED);
    assert!(
      tick(&mut db, NOW + 5).expect("扫描成功").is_none(),
      "失败状态不得被旧键重放重新领取"
    );
    assert_eq!(run_rows(&db).len(), 1);

    // 新键仍可正常重试，队列未被旧键重放污染。
    retry("x3", &mut db).expect("新键重试");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
  }

  /// A11：暂停取消尚未开始的运行（排队与待决定），不追补；运行中的由用户单独停止。
  #[test]
  fn pause_cancels_queued_and_pending_runs() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();

    let due = sh(2026, 12, 27, 9, 0);
    schedule_due_plans(&db, due + 5).expect("扫描成功");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
    request(
      &mut db,
      json!({ "op": "pause", "id": plan_id, "requestId": "p1" }),
      due + 6,
    )
    .expect("暂停成功");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, STOPPED);
    assert!(runs[0].error.contains("已暂停"), "实际: {}", runs[0].error);
    assert!(tick(&mut db, due + 7).expect("扫描成功").is_none());

    // 恢复从下一个未来时刻开始，被取消的这次不补。
    request(
      &mut db,
      json!({ "op": "resume", "id": plan_id, "requestId": "r1" }),
      sh(2026, 12, 27, 10, 0),
    )
    .expect("恢复成功");
    assert_eq!(plan_rows(&db)[0].next_due, Some(sh(2026, 12, 28, 9, 0)));

    // 过期待决定的单次运行同样随暂停取消。
    let mut db2 = seeded_db();
    save(
      &mut db2,
      plan_json(once_rule("2026-12-26", "09:00"), "latest"),
      "r1",
      sh(2026, 12, 25, 9, 0),
    )
    .expect("保存成功");
    let late = sh(2026, 12, 26, 18, 0);
    tick(&mut db2, late).expect("扫描成功");
    assert_eq!(run_rows(&db2)[0].status, PENDING);
    let once_plan = plan_rows(&db2)[0].id.clone();
    request(
      &mut db2,
      json!({ "op": "pause", "id": once_plan, "requestId": "p2" }),
      late + 1,
    )
    .expect("暂停成功");
    assert_eq!(run_rows(&db2)[0].status, STOPPED);
  }

  #[test]
  fn pause_leaves_running_to_individual_stop() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    let job = tick(&mut db, NOW + 1).expect("领取").expect("有任务");

    request(
      &mut db,
      json!({ "op": "pause", "id": plan_id, "requestId": "p1" }),
      NOW + 2,
    )
    .expect("暂停成功");
    assert!(run_held(&db, &job.id).expect("查询运行状态"));
    assert_eq!(run_rows(&db)[0].status, RUNNING);

    // 暂停期间重试被拒；恢复后才能重新排队。
    assert!(request(
      &mut db,
      json!({ "op": "retry", "id": job.id, "requestId": "x1" }),
      NOW + 3
    )
    .is_err());
    request(
      &mut db,
      json!({ "op": "stop", "id": job.id, "requestId": "s1" }),
      NOW + 4,
    )
    .expect("用户单独停止");
    assert_eq!(run_rows(&db)[0].status, STOPPED);

    request(
      &mut db,
      json!({ "op": "resume", "id": plan_id, "requestId": "r1" }),
      sh(2026, 12, 27, 10, 0),
    )
    .expect("恢复成功");
    request(
      &mut db,
      json!({ "op": "retry", "id": job.id, "requestId": "x2" }),
      sh(2026, 12, 27, 10, 1),
    )
    .expect("恢复后可重试");
    assert_eq!(run_rows(&db)[0].status, QUEUED);
  }

  /// 旧授权不可在编辑后通过重试复用：改绑取消排队运行，重试被快照比对拒绝。
  #[test]
  fn replace_edit_cancels_queued_and_blocks_old_retry() {
    let mut db = fresh_db();
    let engine = codex_engine();
    seed_group(
      &db,
      &json!({
        "id": "g1", "name": "研发群", "projectPath": "E:/workspace/jedi",
        "executionMode": "discussion",
        "members": [
          { "id": "m1", "engineId": engine, "name": "Codex", "enabled": true },
          { "id": "m2", "engineId": engine, "name": "Codex 二号", "enabled": true }
        ]
      }),
    );
    save(&mut db, plan_json(daily_rule("09:00"), "latest"), "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m1" }),
      NOW,
    )
    .expect("立即运行");
    assert_eq!(run_rows(&db)[0].status, QUEUED);

    let mut edited = plan_json(daily_rule("09:00"), "latest");
    edited["id"] = json!(plan_id.clone());
    edited["memberId"] = json!("m2");
    request(
      &mut db,
      json!({ "op": "save", "replace": true, "plan": edited, "requestId": "r2" }),
      NOW + 1,
    )
    .expect("改绑成功");
    let runs = run_rows(&db);
    assert_eq!(runs[0].status, STOPPED);
    assert!(
      runs[0].error.contains("计划已调整"),
      "实际: {}",
      runs[0].error
    );
    assert_eq!(plan_rows(&db)[0].member_id, "m2");

    let err = request(
      &mut db,
      json!({ "op": "retry", "id": runs[0].id, "requestId": "x1" }),
      NOW + 2,
    )
    .expect_err("旧授权不可重试");
    assert!(err.contains("授权已变更"), "实际: {err}");

    // 新授权下正常执行并自动投递。
    request(
      &mut db,
      json!({ "op": "run", "id": plan_id, "requestId": "m3" }),
      NOW + 3,
    )
    .expect("新授权立即运行");
    let job = tick(&mut db, NOW + 4).expect("领取").expect("有任务");
    settle(&mut db, &job.id, Ok("新成员日报".into()), true).expect("结算成功");
    let runs = run_rows(&db);
    let new_run = runs.iter().find(|r| r.id == job.id).expect("新运行");
    assert!(new_run.delivered);
  }

  /// A08：改绑 A→B 后重放旧 A 请求，不得覆盖 B 绑定，也不得重启已暂停计划。
  #[test]
  fn replace_replay_keeps_newest_binding_and_stays_paused() {
    let mut db = fresh_db();
    let engine = codex_engine();
    seed_group(
      &db,
      &json!({
        "id": "g1", "name": "研发群", "projectPath": "E:/workspace/jedi",
        "executionMode": "discussion",
        "members": [
          { "id": "m1", "engineId": engine, "name": "Codex", "enabled": true },
          { "id": "m2", "engineId": engine, "name": "Codex 二号", "enabled": true }
        ]
      }),
    );
    save(&mut db, plan_json(daily_rule("09:00"), "latest"), "r1", NOW).expect("保存成功");
    let plan_id = plan_rows(&db)[0].id.clone();

    let mut edit_a = plan_json(daily_rule("09:00"), "latest");
    edit_a["id"] = json!(plan_id.clone());
    edit_a["memberId"] = json!("m2");
    request(
      &mut db,
      json!({ "op": "save", "replace": true, "plan": edit_a.clone(), "requestId": "e1" }),
      NOW + 1,
    )
    .expect("改绑成 A");
    assert_eq!(plan_rows(&db)[0].member_id, "m2");

    let mut edit_b = plan_json(daily_rule("09:00"), "latest");
    edit_b["id"] = json!(plan_id.clone());
    edit_b["memberId"] = json!("m1");
    request(
      &mut db,
      json!({ "op": "save", "replace": true, "plan": edit_b, "requestId": "e2" }),
      NOW + 2,
    )
    .expect("改绑成 B");
    assert_eq!(plan_rows(&db)[0].member_id, "m1");

    request(
      &mut db,
      json!({ "op": "pause", "id": plan_id, "requestId": "p1" }),
      NOW + 3,
    )
    .expect("暂停成功");

    // 旧 A 请求重放：命中受理键即返回，绑定、暂停状态与下次触发时间原样保留。
    let replayed = request(
      &mut db,
      json!({ "op": "save", "replace": true, "plan": edit_a, "requestId": "e1" }),
      NOW + 4,
    )
    .expect("旧改绑请求重放幂等");
    assert_eq!(replayed, Value::Null);
    let plans = plan_rows(&db);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].member_id, "m1");
    assert!(!plans[0].enabled);
    assert_eq!(plans[0].next_due, None);
  }

  #[test]
  fn init_migration_adds_retry_key_to_legacy_tables() {
    let mut db = Connection::open_in_memory().expect("内存数据库");
    // 显式用不含 retry_key 的旧表结构建表，验证 init 补列且不破坏既有行。
    db.execute_batch(
      "CREATE TABLE personal_runs (
         id TEXT PRIMARY KEY NOT NULL,
         plan_id TEXT,
         name TEXT NOT NULL,
         group_id TEXT NOT NULL,
         member_id TEXT NOT NULL,
         project_path TEXT NOT NULL,
         engine_id TEXT NOT NULL,
         rule TEXT NOT NULL,
         notify TEXT NOT NULL,
         due INTEGER NOT NULL,
         trigger_type TEXT NOT NULL CHECK (trigger_type IN ('trial', 'manual', 'scheduled')),
         status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'failed',
           'stopped', 'skipped', 'interrupted', 'pending')),
         output TEXT NOT NULL DEFAULT '',
         error TEXT NOT NULL DEFAULT '',
         delivered INTEGER NOT NULL DEFAULT 0 CHECK (delivered IN (0, 1)),
         stop_requested INTEGER NOT NULL DEFAULT 0 CHECK (stop_requested IN (0, 1)),
         request_key TEXT UNIQUE,
         created_at INTEGER NOT NULL,
         started_at INTEGER,
         finished_at INTEGER
       );",
    )
    .expect("建旧表");
    db.execute(
      "INSERT INTO personal_runs (id, plan_id, name, group_id, member_id, project_path,
         engine_id, rule, notify, due, trigger_type, status, request_key, created_at)
       VALUES ('legacy', NULL, '旧运行', 'g1', 'm1', 'p', 'e', '{}', 'silent', 1,
         'manual', 'failed', NULL, 1)",
      [],
    )
    .expect("写入旧行");
    init(&mut db, NOW).expect("迁移成功");
    let runs = run_rows(&db);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].retry_key, None);
    assert_eq!(runs[0].status, FAILED);
  }

  /// A12 补缺：结算事务被写故障（RAISE(ABORT) 触发器）中断时整体回滚——
  /// 运行保持 running、无部分落盘；故障恢复后用同一份已算完的结果幂等重试
  /// （不重跑模型），终态与投递恰好落一次，迟到的结果重放不改写。
  #[test]
  fn settle_write_fault_rolls_back_and_retries_idempotently() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    // 模拟短暂写故障：终态 UPDATE 一律语句级中止，整个事务回滚。
    db.execute_batch(
      "CREATE TRIGGER fault_abort_settle BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'completed'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
    )
    .expect("注入写故障");
    assert!(
      settle(&mut db, &job.id, Ok("日报".into()), true).is_err(),
      "写故障应显式报错"
    );
    let run = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(run.status, RUNNING, "故障后不得部分落盘");
    assert!(!run.delivered);
    assert_eq!(run.notice, "", "回滚后不得残留通知");
    assert!(
      run_held(&db, &job.id).expect("查询运行状态"),
      "运行仍归执行器持有"
    );

    // 故障恢复：同一份内存结果重试即成功，随后再重放也不改写、不重复投递。
    db.execute_batch("DROP TRIGGER fault_abort_settle;")
      .expect("移除写故障");
    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("重试落盘");
    assert_eq!(
      notice,
      Notice {
        kind: DONE,
        notify: true
      }
    );
    settle(&mut db, &job.id, Ok("迟到的重放".into()), true).expect("重放幂等");
    let run = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(run.status, COMPLETED);
    assert_eq!(run.output, "日报", "重放不得改写已落盘结果");
    assert!(run.delivered);
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 6,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1, "只投递一次");
  }

  /// A12 补缺：写故障持续到执行器放弃（重试多次仍失败）时运行留在 running，
  /// 不伪造终态；重启后 init 恢复为可追溯的中断记录（含未读），中断前从未
  /// 投递；人工重试重跑同一运行行——调度键唯一（不多算）、成功后只投一次
  /// （不多投）。
  #[test]
  fn persistent_write_fault_is_traceable_after_restart() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    db.execute_batch(
      "CREATE TRIGGER fault_abort_settle BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'completed'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
    )
    .expect("注入写故障");
    assert!(settle(&mut db, &job.id, Ok("日报".into()), true).is_err());
    assert!(
      settle(&mut db, &job.id, Ok("日报".into()), true).is_err(),
      "幂等重试同样失败，不得吞错"
    );
    assert_eq!(
      run_by_id(&db, &job.id).expect("查询").expect("存在").status,
      RUNNING
    );

    // 执行器放弃后应用重启：标为中断并留下可查的未读失败记录（PA-05/A12）。
    db.execute_batch("DROP TRIGGER fault_abort_settle;")
      .expect("移除写故障");
    init(&mut db, due + 60).expect("重启恢复");
    let run = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(run.status, INTERRUPTED);
    assert!(run.error.contains("重启"), "实际: {}", run.error);
    assert_eq!(run.notice, NOTICE_FAILED);
    assert!(run.notice_unread);
    assert!(!run.delivered);
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 61,
    )
    .expect("查询投递");
    assert!(
      delivered.as_array().expect("数组").is_empty(),
      "中断前不得投递"
    );

    // 人工核对后重试：同一运行行重跑，不新建重复运行，成功后投递恰好一次。
    request(
      &mut db,
      json!({ "op": "retry", "id": job.id, "requestId": "x1" }),
      due + 62,
    )
    .expect("重试受理");
    let rerun = tick(&mut db, due + 63).expect("领取").expect("有任务");
    assert_eq!(rerun.id, job.id, "同一运行重跑");
    settle(&mut db, &job.id, Ok("重跑日报".into()), true).expect("落盘");
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 64,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1, "只投递一次");
    assert_eq!(run_rows(&db).len(), 1, "调度键唯一，无重复运行");
  }

  /// A12 补缺：终态与未读已提交、事件未发出即重启——完成与投递是持久事实，
  /// 不被恢复逻辑改写或重复投递；未读记录持久可查，显式查看后清除。
  #[test]
  fn committed_notice_survives_restart_before_emit() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");
    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("结算成功");
    assert_eq!(
      notice,
      Notice {
        kind: DONE,
        notify: true
      }
    );

    // 事件发出前"崩溃"重启：完成态不标中断，投递不重复，未读仍在。
    init(&mut db, due + 60).expect("重启");
    let run = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(run.status, COMPLETED);
    assert!(run.delivered);
    assert_eq!(run.notice, DONE);
    assert!(run.notice_unread, "未读随终态持久，事件丢失仍可查");
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 61,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1, "不重复投递");

    request(&mut db, json!({ "op": "read", "id": job.id }), due + 62).expect("已读");
    assert!(
      !run_by_id(&db, &job.id)
        .expect("查询")
        .expect("存在")
        .notice_unread
    );
  }

  /// A12 补缺：计算完成但交付受阻时叠加写故障——事务整体回滚，不得出现
  /// "已完成但受阻原因/通知半落盘"的中间态；故障恢复后重试得到同一受阻
  /// 结果（不重算），群组恢复后手动补投递恰好一次。
  #[test]
  fn blocked_delivery_under_write_fault_stays_all_or_nothing() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("failure");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");
    db.execute("DELETE FROM agent_groups WHERE id = 'g1'", [])
      .expect("删除群组");

    db.execute_batch(
      "CREATE TRIGGER fault_abort_settle BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'completed'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
    )
    .expect("注入写故障");
    assert!(settle(&mut db, &job.id, Ok("日报".into()), true).is_err());
    db.execute_batch("DROP TRIGGER fault_abort_settle;")
      .expect("移除写故障");

    let notice = settle(&mut db, &job.id, Ok("日报".into()), true).expect("重试落盘");
    assert_eq!(
      notice,
      Notice {
        kind: BLOCKED,
        notify: true
      }
    );
    let run = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(run.status, COMPLETED);
    assert!(!run.delivered);
    assert_eq!(run.output, "日报", "同一份结果重试，不重算");
    assert!(run.error.contains("群组"), "实际: {}", run.error);

    // 群组恢复后补投递恰好一次，重复确认幂等。
    seed_group(&db, &default_group(&codex_engine(), true));
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d1" }),
      due + 6,
    )
    .expect("补投递");
    request(
      &mut db,
      json!({ "op": "deliver", "id": job.id, "requestId": "d2" }),
      due + 7,
    )
    .expect("重复补投递幂等");
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      due + 8,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1);
  }

  /// A12 补缺：结算写入持续失败（执行器重试预算耗尽）后不重启——执行器把
  /// run_id 登记进调度循环持有的待恢复列表，故障解除后调度循环先补恢复（仍
  /// running 的行补记为可追溯 interrupted 并留失败未读，不投递、不重算、无
  /// 重复运行），随后的调度事务同计划次日即可正常领取。
  #[test]
  fn stalled_run_recovers_without_restart_and_plan_claims_next_day() {
    let mut db = seeded_db();
    let mut plan = plan_json(daily_rule("09:00"), "latest");
    plan["notify"] = json!("always");
    save(&mut db, plan, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    // 模拟持久化耗尽：写故障下结算重试 3 次全部失败，运行留在 running；
    // 执行器预算耗尽后登记待恢复（persist_result 的耗尽路径，仅内存列表）。
    db.execute_batch(
      "CREATE TRIGGER fault_abort_settle BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'completed'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
    )
    .expect("注入写故障");
    for _ in 0..3 {
      assert!(
        settle(&mut db, &job.id, Ok("日报".into()), true).is_err(),
        "写故障应显式报错"
      );
    }
    assert_eq!(
      run_by_id(&db, &job.id).expect("查询").expect("存在").status,
      RUNNING
    );
    let stalled = vec![job.id.clone()];

    // 故障解除，不重启：调度循环先补恢复，登记随成功提交释放。
    db.execute_batch("DROP TRIGGER fault_abort_settle;")
      .expect("移除写故障");
    let next_due = sh(2026, 12, 28, 9, 0);
    let remaining = recover_stalled(&mut db, next_due + 5, stalled).expect("补恢复提交");
    assert!(remaining.is_empty(), "恢复成功不再保留登记");

    // 释放的计划同一轮即可领取：新一轮是新运行行，不重算旧运行。
    let rerun = tick(&mut db, next_due + 5)
      .expect("领取")
      .expect("故障解除后同计划次日可领取");
    assert_eq!(rerun.due, next_due);
    assert_ne!(rerun.id, job.id, "不重算旧运行：新一轮是新运行行");

    let stale = run_by_id(&db, &job.id).expect("查询").expect("存在");
    assert_eq!(stale.status, INTERRUPTED);
    assert!(stale.error.contains("写入"), "实际: {}", stale.error);
    assert_eq!(stale.notice, NOTICE_FAILED);
    assert!(stale.notice_unread);
    assert!(!stale.delivered, "未落盘的旧结果不得投递");
    assert_eq!(stale.output, "", "不得把丢失的结果当作已算完");

    // 新一轮正常结算投递恰好一次；调度键唯一，无重复运行。
    settle(&mut db, &rerun.id, Ok("次日日报".into()), true).expect("结算成功");
    let delivered = request(
      &mut db,
      json!({ "op": "deliveries", "groupId": "g1" }),
      next_due + 6,
    )
    .expect("查询投递");
    assert_eq!(delivered.as_array().expect("数组").len(), 1, "只投递一次");
    assert_eq!(run_rows(&db).len(), 2);
    assert!(tick(&mut db, next_due + 7).expect("再次扫描").is_none());
  }

  /// A12 补缺：补恢复只动登记过且仍 running 的行——用户已停止的行保持终态
  /// （登记随行释放），其他计划正常在跑的行不受影响。
  #[test]
  fn stalled_recovery_only_touches_registered_still_running_row() {
    let mut db = seeded_db();
    for name in ["A", "B", "C"] {
      let mut plan = plan_json(daily_rule("09:00"), "latest");
      plan["name"] = json!(name);
      save(&mut db, plan, name, NOW).expect("保存成功");
    }
    let due = sh(2026, 12, 27, 9, 0);
    let job_a = tick(&mut db, due + 1).expect("领取").expect("A");
    let job_b = tick(&mut db, due + 2).expect("领取").expect("B");
    let job_c = tick(&mut db, due + 3).expect("领取").expect("C");

    // A 持久化耗尽并登记；B 登记后被用户停止（终态）；C 正常执行中未登记。
    let stalled = vec![job_a.id.clone(), job_b.id.clone()];
    request(
      &mut db,
      json!({ "op": "stop", "id": job_b.id, "requestId": "s1" }),
      due + 4,
    )
    .expect("用户停止 B");

    let remaining = recover_stalled(&mut db, due + 5, stalled).expect("补恢复提交");
    assert!(remaining.is_empty(), "终态行的登记随行释放");
    let by_id = |id: &str| run_by_id(&db, id).expect("查询").expect("存在");
    assert_eq!(
      by_id(&job_a.id).status,
      INTERRUPTED,
      "登记且仍 running 的行补记中断"
    );
    assert_eq!(by_id(&job_b.id).status, STOPPED, "终态行不被补恢复改写");
    assert_eq!(by_id(&job_c.id).status, RUNNING, "未登记的在运行行不受影响");
    assert!(run_held(&db, &job_c.id).expect("查询运行状态"));
  }

  /// A12 补缺：单行恢复写不动时按 ID 保留登记（事务照常提交，不半落盘），
  /// 随后的调度事务照常推进（重叠照旧记跳过）；故障解除后下一轮恢复并领取。
  #[test]
  fn stalled_recovery_failure_keeps_pending_and_does_not_block_scheduling() {
    let mut db = seeded_db();
    save_daily(&mut db, "r1", NOW).expect("保存成功");
    let due = sh(2026, 12, 27, 9, 0);
    let job = tick(&mut db, due + 5).expect("领取").expect("有任务");

    // 恢复 UPDATE 也被写故障拦下：该 ID 保留，补恢复事务本身照常提交。
    db.execute_batch(
      "CREATE TRIGGER fault_abort_recover BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'interrupted'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
    )
    .expect("注入恢复故障");
    let next_due = sh(2026, 12, 28, 9, 0);
    let pending =
      recover_stalled(&mut db, next_due + 5, vec![job.id.clone()]).expect("补恢复事务照常提交");
    assert_eq!(pending, vec![job.id.clone()], "登记保留等下一次可写");
    assert_eq!(
      run_by_id(&db, &job.id).expect("查询").expect("存在").status,
      RUNNING,
      "恢复失败不得半落盘"
    );

    // 调度是独立事务，不因补恢复失败停摆：重叠照旧记跳过。
    assert!(tick(&mut db, next_due + 5).expect("调度照常").is_none());
    let skipped = run_rows(&db)
      .into_iter()
      .find(|r| r.status == SKIPPED)
      .expect("重叠照旧记跳过");
    assert_eq!(skipped.due, next_due);

    // 故障解除：下一轮先补恢复，同计划当轮即可领取。
    db.execute_batch("DROP TRIGGER fault_abort_recover;")
      .expect("移除恢复故障");
    let third = sh(2026, 12, 29, 9, 0);
    let pending = recover_stalled(&mut db, third + 5, pending).expect("补恢复提交");
    assert!(pending.is_empty());
    let rerun = tick(&mut db, third + 5)
      .expect("领取")
      .expect("恢复后可领取");
    assert_ne!(rerun.id, job.id);
    assert_eq!(
      run_by_id(&db, &job.id).expect("查询").expect("存在").status,
      INTERRUPTED
    );
  }

  /// A12 补缺（架构复核）：补恢复按 ID 独立、按库隔离——同一库两个待恢复
  /// ID，首个被持续注入写故障时第二个必须及时恢复，故障解除后首个可后续
  /// 恢复；把本库登记的 run_id 交给另一个库的补恢复是逐库空操作，不改动
  /// 本库、不产生残留（待恢复列表由各调度循环独立持有，无跨库静态集合）。
  #[test]
  fn stalled_recovery_is_per_id_independent_and_does_not_cross_databases() {
    let mut db = seeded_db();
    for name in ["A", "B"] {
      let mut plan = plan_json(daily_rule("09:00"), "latest");
      plan["name"] = json!(name);
      save(&mut db, plan, name, NOW).expect("保存成功");
    }
    let due = sh(2026, 12, 27, 9, 0);
    let job_a = tick(&mut db, due + 1).expect("领取").expect("A");
    let job_b = tick(&mut db, due + 2).expect("领取").expect("B");
    let now = due + 3;

    // 首个 ID 的恢复 UPDATE 被定点写故障拦下：该 ID 保留，第二个 ID 照常恢复。
    db.execute_batch(&format!(
      "CREATE TRIGGER fault_abort_first BEFORE UPDATE ON personal_runs
       WHEN NEW.status = 'interrupted' AND NEW.id = '{}'
       BEGIN SELECT RAISE(ABORT, '模拟写失败'); END;",
      job_a.id
    ))
    .expect("注入首个 ID 的恢复故障");
    let remaining = recover_stalled(&mut db, now, vec![job_a.id.clone(), job_b.id.clone()])
      .expect("补恢复事务照常提交");
    assert_eq!(
      remaining,
      vec![job_a.id.clone()],
      "故障 ID 保留，不挡健康 ID"
    );
    let by_id = |db: &Connection, id: &str| run_by_id(db, id).expect("查询").expect("存在");
    assert_eq!(
      by_id(&db, &job_b.id).status,
      INTERRUPTED,
      "健康 ID 及时恢复"
    );
    assert_eq!(by_id(&db, &job_a.id).status, RUNNING, "故障 ID 不半落盘");

    // 本库的登记交给另一个库是空操作：另一库无此行、无写入，本库行不动。
    let mut other = seeded_db();
    let released = recover_stalled(&mut other, now, vec![job_a.id.clone()]).expect("陌生库提交");
    assert!(released.is_empty(), "陌生库无此运行，登记随行释放不残留");
    assert!(run_rows(&other).is_empty(), "陌生库不产生任何写入");
    assert_eq!(
      by_id(&db, &job_a.id).status,
      RUNNING,
      "另一库的恢复不改动本库"
    );

    // 故障解除：首个 ID 后续恢复成功，登记清空。
    db.execute_batch("DROP TRIGGER fault_abort_first;")
      .expect("移除恢复故障");
    let remaining = recover_stalled(&mut db, now + 1, remaining).expect("补恢复提交");
    assert!(remaining.is_empty());
    assert_eq!(by_id(&db, &job_a.id).status, INTERRUPTED);
  }
}
