//! The single app process owns the queue. A WebView can disappear, reload or
//! sleep without affecting deadlines, process lifetime or delivery.
use super::agents::AgentGroupManagerState;
use crate::agent::{
  daily_codex, daily_git, detector,
  task_queue::{self, Job},
};
use chrono::Utc;
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tokio::{
  sync::{Notify, OnceCell},
  time::{sleep, timeout},
};

const CHANGE: &str = "personal-task-changed";
const PERIOD: Duration = Duration::from_secs(15);
const MAX_EXECUTION: Duration = Duration::from_secs(180);
// Bounded retries for persisting a finished result across transient SQLite
// failures (~30s window): enough for short interruptions, never unbounded.
const PERSIST_ATTEMPTS: usize = 3;
// Only switch on after a real run of this exact host, version and restricted CLI.
const VALIDATED: bool = cfg!(target_os = "windows");

#[derive(Default)]
pub struct TaskService {
  ready: OnceCell<Result<(), String>>,
  wake: Notify,
}

fn now() -> i64 {
  Utc::now().timestamp()
}

async fn preflight() -> Result<detector::DailyCodex, String> {
  if !VALIDATED {
    return Err("本版本的 Codex 无工具摘要尚未通过实测，自动化已禁用".into());
  }
  detector::daily_codex_installation().await
}

impl TaskService {
  async fn init(&self, groups: &AgentGroupManagerState) -> Result<(), String> {
    self
      .ready
      .get_or_init(|| groups.with_tasks(|db| task_queue::init(db, now())))
      .await
      .clone()
  }

  pub fn start(app: AppHandle) {
    Self::start_with_clock(app, now);
  }

  pub(super) fn start_with_clock(app: AppHandle, clock: fn() -> i64) {
    tauri::async_runtime::spawn(async move {
      let service = app.state::<Self>();
      let groups = app.state::<AgentGroupManagerState>();
      if service.init(&groups).await.is_err() {
        tracing::error!("Personal task storage could not be initialized");
        return;
      }
      // Pending recovery ids whose result persistence was exhausted. Owned by
      // this loop alone (process memory): the storage was unwritable when they
      // were registered, so they cannot be persisted anywhere else. A restart
      // lands on the same outcome via `init`, which recovers any `running` row.
      let mut stalled: Vec<String> = Vec::new();
      loop {
        // At every writable moment, recover exactly the registered ids. The
        // batch is only replaced after a successful commit; a failed attempt
        // keeps every id for the next round.
        if !stalled.is_empty() {
          let pending = stalled.clone();
          match groups
            .with_tasks(move |db| task_queue::recover_stalled(db, clock(), pending))
            .await
          {
            Ok(remaining) => stalled = remaining,
            Err(_) => tracing::warn!("Personal task stalled-run recovery failed"),
          }
        }
        match groups
          .with_tasks(move |db| task_queue::tick(db, clock()))
          .await
        {
          Ok(Some(job)) => {
            let _ = app.emit_to("main", CHANGE, ());
            if execute(&groups, &app, job, clock, &mut stalled)
              .await
              .is_err()
            {
              tracing::error!("Personal task failed to persist its terminal state");
              sleep(PERIOD).await;
            }
            continue;
          }
          Ok(None) => {}
          Err(_) => tracing::warn!("Personal task queue scan failed"),
        }
        tokio::select! {
          _ = sleep(PERIOD) => {},
          _ = service.wake.notified() => {},
        }
      }
    });
  }
}

async fn generate(groups: &AgentGroupManagerState, job: &Job) -> Result<String, String> {
  let exe = preflight().await?;
  // The executor binding comes from the verified installation itself.
  if job.engine_id != exe.engine_id() {
    return Err("执行者与本机不匹配，请重新确认".into());
  }
  let project = Path::new(&job.project_path);
  if !project.is_absolute() {
    return Err("请绑定本机的 Git 仓库根目录".into());
  }
  let report = daily_git::collect_daily_git(project, job.start, job.end)
    .await
    .map_err(|_| "无法读取 Git 提交，请检查仓库根目录、权限及历史大小".to_string())?;
  let id = job.id.clone();
  groups
    .with_tasks(move |db| task_queue::authorized(db, &id))
    .await?;
  daily_codex::summarize(&exe, &report).await
}

/// Persist a finished result idempotently. `settle` only applies to a run
/// still in `running`, so replaying the same in-memory value never re-runs the
/// model, never double-delivers (the delivered flag lands in the same
/// transaction) and never overwrites a terminal state written by stop/revoke
/// in the meantime — a confirmed `false` from `run_held` means stop/revoke won
/// and the late result is discarded without an event. A transient SQLite
/// failure retries instead of dropping the result: swallowing that error used
/// to leave the run in `running` and every later occurrence was overlap-
/// skipped (A12). Once the budget is exhausted the run stays `running` for
/// now and the run id is registered in the scheduler loop's pending list:
/// the loop's next writable moment records it as a traceable `interrupted`
/// without a restart (a restart lands on the same outcome via `init`).
async fn persist_result(
  groups: &AgentGroupManagerState,
  id: &str,
  result: Result<String, String>,
  stalled: &mut Vec<String>,
) -> Result<(bool, task_queue::Notice), String> {
  let mut last = String::new();
  for attempt in 0..PERSIST_ATTEMPTS {
    if attempt > 0 {
      sleep(PERIOD).await;
    }
    let id = id.to_owned();
    let result = result.clone();
    match groups
      .with_tasks(move |db| {
        if !task_queue::run_held(db, &id)? {
          return Ok((false, task_queue::Notice::default()));
        }
        let notice = task_queue::settle(db, &id, result, true)?;
        Ok((true, notice))
      })
      .await
    {
      Ok(done) => return Ok(done),
      Err(reason) => {
        last = reason;
        tracing::warn!("Personal task result persistence failed: {last}");
      }
    }
  }
  // 预算耗尽：登记进调度循环持有的待恢复列表（仅进程内存），由循环下一可写
  // 时机补记为可追溯 interrupted 并留失败未读（A12 补缺），不再依赖重启。
  stalled.push(id.to_owned());
  Err(last)
}

async fn execute(
  groups: &AgentGroupManagerState,
  app: &AppHandle,
  job: Job,
  clock: fn() -> i64,
  stalled: &mut Vec<String>,
) -> Result<(), String> {
  // No SQLite transaction crosses an await. Dropping generate cancels the
  // underlying kill_on_drop process even while it is waiting for stdout.
  let result = {
    let task = timeout(MAX_EXECUTION, generate(groups, &job));
    let mut scan = tokio::time::interval(PERIOD);
    tokio::pin!(task);
    loop {
      let id = job.id.clone();
      if let Err(reason) = groups
        .with_tasks(move |db| task_queue::authorized(db, &id))
        .await
      {
        break Err(reason);
      }
      tokio::select! {
        result = &mut task => break result.unwrap_or_else(|_| Err("日报执行超时".into())),
        _ = sleep(Duration::from_millis(500)) => {}
        _ = scan.tick() => {
          if groups.with_tasks(move |db|task_queue::scan(db,clock())).await.is_err() {
            tracing::warn!("Personal task scan failed during execution");
          }
        }
      }
    }
  };
  let (accepted, notice) = persist_result(groups, &job.id, result, stalled).await?;
  if accepted {
    // Never include the report, path or prompt in event data or logs. The
    // stable run id is the only routing key for notification entries (A12);
    // the unread record was persisted by settle, so a rejected system
    // notification or a crash here stays traceable in the task center (PA-06).
    let _ = app.emit_to(
      "main",
      CHANGE,
      json!({"runId":job.id,"notify":notice.notify,"kind":notice.kind,"due":job.due}),
    );
  }
  Ok(())
}

#[tauri::command]
pub async fn personal_tasks(
  window: WebviewWindow,
  service: State<'_, TaskService>,
  groups: State<'_, AgentGroupManagerState>,
  payload: Value,
) -> Result<Value, String> {
  if window.label() != "main" {
    return Err("仅主窗口可管理个人任务".into());
  }
  service.init(&groups).await?;
  let op = payload
    .get("op")
    .and_then(Value::as_str)
    .ok_or("缺少操作")?;
  if op == "capability" {
    // The verified binding and its evidence are owned by this preflight; the
    // UI renders the result and never fabricates verified evidence itself.
    // The two policy flags record exactly what preflight reconfirmed: this
    // platform, the validated desktop install, version and login status.
    return Ok(match preflight().await {
      Ok(exe) => json!({
        "enabled": true,
        "engineId": exe.engine_id(),
        "evidence": {
          "engineId": exe.engine_id(),
          "agentId": "codex",
          "host": exe.host(),
          "exe": exe.path(),
          "probedVersion": exe.version(),
          "verification": "verified",
          "auth": "authenticated",
          "restrictedGroupPolicyVerified": true,
          "readOnlyRunVerified": true,
        },
      }),
      Err(reason) => json!({"enabled": false, "reason": reason}),
    });
  }
  if matches!(op, "trial" | "save" | "run" | "resume" | "retry") {
    preflight().await?;
  }
  let changed = !matches!(op, "list" | "preview" | "deliveries");
  let value = groups
    .with_tasks(move |db| task_queue::request(db, payload, now()))
    .await?;
  if changed {
    service.wake.notify_one();
    let _ = window.emit_to("main", CHANGE, ());
  }
  Ok(value)
}
