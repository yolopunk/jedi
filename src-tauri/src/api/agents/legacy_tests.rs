//! A16 / P4-02 offline acceptance for legacy `agent_groups` databases.
//!
//! Every scenario runs on throwaway temporary files through the real
//! production entry points only: [`AgentGroupManager::new_with_path`] for the
//! group store and `crate::agent::task_queue` for plans, runs and deliveries.
//! No network, window, real user data, or process spawn is involved; execution
//! always stops at the queue boundary — jobs are claimed and settled
//! synthetically and never reach a real engine executor.

use super::{encode_group, tests::group, AgentGroupManager, MAX_SAFE_INTEGER};
use crate::agent::task_queue::{active, init, request, settle, tick};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::Path;
use tempfile::tempdir;

/// Fixed offline clock: 2026-12-26T02:00:00Z (2026-12-26 10:00 Asia/Shanghai).
const NOW: i64 = 1_798_250_400;

/// `codex@<host>` for the platform running the test, matching the queue's
/// native-engine gate on windows/macos/linux CI runners.
fn codex_engine() -> Value {
  json!(format!("codex@{}", std::env::consts::OS))
}

/// The shared fixture as a fictional legacy session: Codex-bound member with
/// an established native session id, four old messages, and an old revision.
fn legacy_session(id: &str, engine: Value) -> Value {
  let mut session = group(id);
  session["members"][0]["engineId"] = engine;
  session["revision"] = json!(7);
  session
}

/// Build a database that only contains the pre-automation `agent_groups`
/// table (no index, no task tables) and seed it with the given sessions.
fn legacy_db(path: &Path, sessions: &[Value]) {
  let connection = Connection::open(path).expect("open legacy database");
  connection
    .execute_batch(
      "CREATE TABLE agent_groups (
         id TEXT PRIMARY KEY NOT NULL,
         updated_at TEXT NOT NULL,
         revision INTEGER NOT NULL,
         payload TEXT NOT NULL
       );",
    )
    .expect("create legacy table");
  for session in sessions {
    connection
      .execute(
        "INSERT INTO agent_groups (id, updated_at, revision, payload) VALUES (?1, ?2, ?3, ?4)",
        params![
          session["id"].as_str().expect("session id"),
          session["updatedAt"].as_str().expect("updatedAt"),
          session["revision"].as_i64().expect("revision"),
          encode_group(session).expect("encode session"),
        ],
      )
      .expect("seed legacy session");
  }
}

fn legacy_pair() -> (Value, Value) {
  let mut a = legacy_session("legacy-a", codex_engine());
  a["updatedAt"] = json!("2025-06-01T00:00:00.000Z");
  // The second session keeps a non-Codex engine so migration must not touch
  // unrelated identity either.
  let mut b = legacy_session("legacy-b", json!("local-cli"));
  b["updatedAt"] = json!("2025-05-01T00:00:00.000Z");
  (a, b)
}

fn listed(manager: &mut AgentGroupManager) -> Vec<Value> {
  manager.list().expect("list groups")
}

fn find<'a>(groups: &'a [Value], id: &str) -> &'a Value {
  groups
    .iter()
    .find(|candidate| candidate["id"].as_str() == Some(id))
    .unwrap_or_else(|| panic!("missing group {id}"))
}

fn queue(manager: &mut AgentGroupManager, payload: Value) -> Value {
  request(&mut manager.connection, payload, NOW).expect("queue request")
}

fn daily_rule() -> Value {
  json!({ "kind": "daily", "time": "09:00", "timezone": "Asia/Shanghai", "weekdays": [], "date": null })
}

/// Repeated migration over a legacy database keeps identity, history and
/// versions intact: task-table init never touches group rows, revisions
/// continue from the stored value instead of restarting, and reopen never
/// duplicates sessions (A16 "无重复身份").
#[test]
fn repeated_migration_preserves_identity_messages_and_revisions() {
  let dir = tempdir().expect("tempdir");
  let path = dir.path().join("agent_groups.sqlite3");
  let (a, b) = legacy_pair();
  legacy_db(&path, &[a.clone(), b.clone()]);

  // First open: legacy rows survive two consecutive queue inits untouched,
  // and the migrated store reports no fabricated plans or runs.
  let mut first = AgentGroupManager::new_with_path(&path).expect("open migrated store");
  init(&mut first.connection, NOW).expect("first init");
  init(&mut first.connection, NOW).expect("repeated init");
  assert_eq!(listed(&mut first), vec![a.clone(), b.clone()]);
  let views = queue(&mut first, json!({ "op": "list" }));
  assert!(views["plans"].as_array().expect("plans").is_empty());
  assert!(views["runs"].as_array().expect("runs").is_empty());

  // A save continues the stored revision (7 → 8) without resetting it.
  let migrated = first.save(a.clone()).expect("save migrated session");
  assert_eq!(migrated["revision"], json!(8));
  assert_eq!(
    migrated["members"][0]["nativeSessionId"],
    json!("native-session-1")
  );
  drop(first);

  // Close and reopen: still exactly the two sessions with the same identity,
  // messages and versions; no row was duplicated or lost.
  let mut second = AgentGroupManager::new_with_path(&path).expect("reopen store");
  init(&mut second.connection, NOW).expect("init after reopen");
  assert_eq!(listed(&mut second), vec![migrated.clone(), b.clone()]);
  let views = queue(&mut second, json!({ "op": "list" }));
  assert!(views["plans"].as_array().expect("plans").is_empty());
  assert!(views["runs"].as_array().expect("runs").is_empty());
  drop(second);
  assert_eq!(
    AgentGroupManager::new_with_path(&path)
      .expect("second reopen")
      .list()
      .expect("list after second reopen"),
    vec![migrated, b]
  );
}

/// A parameterized VACUUM INTO snapshot is an independent restore point:
/// later writes to the original never leak into it, and the restored copy
/// still opens the legacy sessions (A16 "恢复备份后旧会话可打开").
#[test]
fn vacuum_snapshot_restores_legacy_sessions_independently() {
  let dir = tempdir().expect("tempdir");
  let original_path = dir.path().join("agent_groups.sqlite3");
  let (a, b) = legacy_pair();
  legacy_db(&original_path, &[a.clone(), b.clone()]);

  let mut live = AgentGroupManager::new_with_path(&original_path).expect("open live store");
  init(&mut live.connection, NOW).expect("init live store");

  // Safe backup: the restore target is a bound parameter, never concatenated.
  let snapshot_path = dir.path().join("restore-target.sqlite3");
  live
    .connection
    .execute(
      "VACUUM INTO ?1",
      params![snapshot_path.to_str().expect("utf8 path")],
    )
    .expect("vacuum into snapshot");

  // Diverge the original after the backup: rename and bump the revision.
  let mut renamed = a.clone();
  renamed["name"] = json!("Renamed after backup");
  let diverged = live.save(renamed).expect("save diverged session");
  assert_eq!(diverged["revision"], json!(8));

  // The restored copy at the other path still opens the pre-backup sessions.
  let mut restored = AgentGroupManager::new_with_path(&snapshot_path).expect("open restored copy");
  init(&mut restored.connection, NOW).expect("init restored copy");
  assert_eq!(listed(&mut restored), vec![a.clone(), b.clone()]);
  assert_eq!(
    find(&listed(&mut restored), "legacy-a")["members"][0]["nativeSessionId"],
    json!("native-session-1")
  );
  let views = queue(&mut restored, json!({ "op": "list" }));
  assert!(views["plans"].as_array().expect("plans").is_empty());
  assert!(views["runs"].as_array().expect("runs").is_empty());
  drop(restored);

  // The live database keeps the diverged state; the snapshot never bleeds back.
  assert_eq!(listed(&mut live), vec![diverged, b]);
}

/// A failure injected after the plan row was written inside the save
/// transaction (the trigger aborts the following request-key insert) rolls the
/// whole transaction back: no half plan, the confirmation key stays unused,
/// and the same request can be retried exactly once (A16 "无半份计划").
#[test]
fn interrupted_plan_write_leaves_no_half_plan_and_retries() {
  let dir = tempdir().expect("tempdir");
  let path = dir.path().join("groups.sqlite3");
  let mut manager = AgentGroupManager::new_with_path(&path).expect("open store");
  init(&mut manager.connection, NOW).expect("init");
  manager
    .save(legacy_session("legacy-a", codex_engine()))
    .expect("seed session");

  // Simulated disk failure mid-transaction, scoped to this temporary database.
  manager
    .connection
    .execute_batch(
      "CREATE TRIGGER fail_request_keys BEFORE INSERT ON personal_requests
       BEGIN SELECT RAISE(ABORT, 'simulated disk failure'); END;",
    )
    .expect("arm failure trigger");
  let payload = json!({
    "op": "save",
    "requestId": "confirm-1",
    "plan": {
      "id": "plan-daily", "name": "日报", "groupId": "legacy-a", "memberId": "member-b",
      "rule": daily_rule(), "missed": "latest", "notify": "silent"
    }
  });
  let err = request(&mut manager.connection, payload.clone(), NOW).expect_err("write fails");
  assert!(err.contains("simulated disk failure"), "actual: {err}");
  let views = queue(&mut manager, json!({ "op": "list" }));
  assert!(
    views["plans"].as_array().expect("plans").is_empty(),
    "no half plan may survive"
  );
  assert!(views["runs"].as_array().expect("runs").is_empty());

  // Clear the fault; the un-consumed confirmation key now succeeds, and a
  // replay of the same key stays a no-op without a second plan.
  manager
    .connection
    .execute_batch("DROP TRIGGER fail_request_keys;")
    .expect("clear failure trigger");
  assert_eq!(queue(&mut manager, payload.clone()), Value::Null);
  assert_eq!(queue(&mut manager, payload), Value::Null);
  let views = queue(&mut manager, json!({ "op": "list" }));
  let plans = views["plans"].as_array().expect("plans");
  assert_eq!(plans.len(), 1);
  assert_eq!(plans[0]["id"], json!("plan-daily"));
  assert_eq!(plans[0]["enabled"], json!(true));
  assert_eq!(plans[0]["issue"], Value::Null);
  assert!(views["runs"].as_array().expect("runs").is_empty());
}

/// Legacy snapshot writes, revision rejection and independent daily-report
/// deliveries interleave on one shared database: stale writes cannot regress
/// the server-assigned revision nor duplicate identity, capped revisions are
/// rejected without corrupting the row, deliveries stay unique across reopen,
/// and nothing re-enters the executor after restart (A16 "旧写入与新投递并发").
///
/// Stale-revision upserts are last-write-wins by design (architecture §1.1);
/// the test pins the actual semantics — monotonic server-assigned revisions,
/// one row per identity — plus the hard rejection at the safe-integer cap.
#[test]
fn interleaved_snapshot_writes_and_deliveries_stay_isolated() {
  let dir = tempdir().expect("tempdir");
  let path = dir.path().join("shared.sqlite3");
  let session = legacy_session("legacy-a", codex_engine());
  legacy_db(&path, &[session.clone()]);

  let mut manager = AgentGroupManager::new_with_path(&path).expect("open shared store");
  init(&mut manager.connection, NOW).expect("init shared store");

  // Stale legacy write (old payload, revision 7): accepted, but the stored
  // revision advances to 8 instead of adopting the stale value; identity holds.
  let resaved = manager.save(session.clone()).expect("stale write");
  assert_eq!(resaved["revision"], json!(8));
  assert_eq!(
    resaved["members"][0]["nativeSessionId"],
    json!("native-session-1")
  );
  assert_eq!(listed(&mut manager).len(), 1);

  // The daily plan freezes the binding at save time; preview and scheduler
  // share the same calendar, so the dues below drive the real claims.
  let dues = queue(
    &mut manager,
    json!({ "op": "preview", "rule": daily_rule() }),
  )
  .as_array()
  .expect("preview dues")
  .iter()
  .map(|due| due.as_i64().expect("due seconds"))
  .collect::<Vec<_>>();
  assert_eq!(dues.len(), 3);
  queue(
    &mut manager,
    json!({
      "op": "save",
      "requestId": "confirm-daily",
      "plan": {
        "id": "plan-daily", "name": "日报", "groupId": "legacy-a", "memberId": "member-b",
        "rule": daily_rule(), "missed": "latest", "notify": "silent"
      }
    }),
  );

  let deliver = |manager: &mut AgentGroupManager, run_id: &str, key: &str| {
    queue(
      manager,
      json!({ "op": "deliver", "id": run_id, "requestId": key }),
    )
  };

  // First report: claimed, a snapshot rename interleaves, then completion and
  // delivery are independent steps ("已完成计算" and "待交付" stay separate).
  let job = tick(&mut manager.connection, dues[0] + 5)
    .expect("tick")
    .expect("job");
  assert_eq!(job.due, dues[0]);
  assert!(active(&manager.connection, &job.id));
  let mut renamed = session.clone();
  renamed["name"] = json!("Renamed mid-flight");
  assert_eq!(
    manager.save(renamed).expect("interleaved save")["revision"],
    json!(9)
  );
  settle(&mut manager.connection, &job.id, Ok("日报一".into()), false).expect("日报一 settled");
  assert!(!active(&manager.connection, &job.id));
  assert_eq!(deliver(&mut manager, &job.id, "deliver-1"), Value::Null);
  // The group store permits stale overwrites. The report must survive independently.
  assert_eq!(
    manager.save(session).expect("stale replay")["revision"],
    json!(10)
  );
  assert_eq!(listed(&mut manager).len(), 1);

  // The only hard revision rejection: a stored revision at the JS-safe cap is
  // refused cleanly, leaving the readable payload intact.
  manager
    .connection
    .execute(
      "UPDATE agent_groups SET revision = ?1 WHERE id = ?2",
      params![MAX_SAFE_INTEGER as i64, "legacy-a"],
    )
    .expect("pin revision column");
  let current = listed(&mut manager);
  assert_eq!(current.len(), 1);
  assert_eq!(current[0]["revision"], json!(10));
  assert!(manager
    .save(current[0].clone())
    .expect_err("capped revision rejected")
    .contains("revision"));

  // Second report while the column is capped: claims and deliveries read the
  // payload, so the queue is unaffected by the rejection.
  let second = tick(&mut manager.connection, dues[1] + 5)
    .expect("tick")
    .expect("job");
  assert_eq!(second.due, dues[1]);
  settle(
    &mut manager.connection,
    &second.id,
    Ok("日报二".into()),
    false,
  )
  .expect("日报二 settled");
  assert_eq!(deliver(&mut manager, &second.id, "deliver-2"), Value::Null);
  drop(manager);

  // Reopen: identity and reports survive, deliveries remain exactly one per
  // run, replays stay idempotent, and no run is re-claimed into the executor.
  let mut reopened = AgentGroupManager::new_with_path(&path).expect("reopen shared store");
  init(&mut reopened.connection, NOW).expect("init after reopen");
  let groups = listed(&mut reopened);
  assert_eq!(groups.len(), 1);
  assert_eq!(groups[0]["revision"], json!(10));
  assert_eq!(
    groups[0]["members"][0]["nativeSessionId"],
    json!("native-session-1")
  );
  assert!(reopened
    .save(groups[0].clone())
    .expect_err("capped revision stays rejected after reopen")
    .contains("revision"));
  assert_eq!(
    deliver(&mut reopened, &job.id, "deliver-reopen"),
    Value::Null
  );
  let delivered = queue(
    &mut reopened,
    json!({ "op": "deliveries", "groupId": "legacy-a" }),
  );
  let delivered = delivered.as_array().expect("delivered runs");
  assert_eq!(delivered.len(), 2);
  for output in ["日报一", "日报二"] {
    let run = delivered
      .iter()
      .find(|run| run["output"].as_str() == Some(output))
      .unwrap_or_else(|| panic!("missing report {output}"));
    assert_eq!(run["status"], json!("completed"));
    assert_eq!(run["delivered"], json!(true));
    assert_eq!(run["noticeUnread"], json!(false));
  }
  assert!(!active(&reopened.connection, &job.id));
  assert!(!active(&reopened.connection, &second.id));
  assert!(tick(&mut reopened.connection, dues[1] + 10)
    .expect("tick")
    .is_none());
  let views = queue(&mut reopened, json!({ "op": "list" }));
  let plans = views["plans"].as_array().expect("plans");
  assert_eq!(plans.len(), 1);
  assert_eq!(plans[0]["nextDue"], json!(dues[2]));
  assert_eq!(plans[0]["issue"], Value::Null);
  assert_eq!(views["runs"].as_array().expect("runs").len(), 2);
}
