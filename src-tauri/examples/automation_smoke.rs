//! Run after pnpm build with cargo run --locked --features custom-protocol --example automation_smoke.
//! Append -- --unavailable to simulate a missing author engine.
//! Append -- --history to exercise chat history with two disposable in-memory sessions.
#[cfg(not(all(any(windows, target_os = "linux"), feature = "custom-protocol")))]
fn main() {
  eprintln!("Requires Windows or Linux and --features custom-protocol");
  std::process::exit(2);
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
  let dir = tempfile::tempdir()?;
  let webview = dir.path().join("profile");
  let app = tauri::Builder::default()
    .manage(dir.path().to_path_buf())
    .invoke_handler(tauri::generate_handler![
      fixture::list_agent_groups,
      fixture::detect_agents,
      fixture::personal_tasks,
      fixture::agent_proc_spawn,
      fixture::create_session,
      fixture::list_sessions,
      fixture::delete_session,
      fixture::save_agent_group
    ])
    .setup(move |app| {
      let (tx, rx) = std::sync::mpsc::channel();
      let route = if fixture::history() {
        "agents/chat"
      } else {
        "automation"
      };
      let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(route.into()))
        .data_directory(webview)
        .inner_size(980., 600.)
        .decorations(false)
        // WebKitGTK suspends animation frames in unmapped windows. Run under Xvfb on Linux.
        .visible(cfg!(target_os = "linux"))
        .on_document_title_changed(move |_, title| {
          let _ = tx.send(title);
        })
        .build()?;
      std::thread::spawn(move || {
        let result = fixture::check(&window, rx);
        if let Err(err) = result {
          eprintln!("FAIL {err}");
          window.app_handle().exit(1);
        } else {
          window.app_handle().exit(0);
        }
      });
      Ok(())
    })
    .build(tauri::generate_context!())?;
  let code = app.run_return(|_, _| {});
  drop(dir);
  std::process::exit(code)
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
mod fixture {

  use serde_json::{json, Value};
  use std::{
    sync::{
      atomic::{AtomicUsize, Ordering},
      mpsc::Receiver,
    },
    time::Duration,
  };
  static EXECUTIONS: AtomicUsize = AtomicUsize::new(0);
  static READS: AtomicUsize = AtomicUsize::new(0);
  static DELETES: AtomicUsize = AtomicUsize::new(0);
  pub fn history() -> bool {
    std::env::args().any(|arg| arg == "--history")
  }
  #[tauri::command]
  pub fn list_sessions() -> Value {
    let mut rows = Vec::new();
    if history() {
      for id in ["keep", "remove"] {
        if id == "remove" && DELETES.load(Ordering::SeqCst) >= 2 {
          continue;
        }
        rows.push(json!({"id":id,"title":id,"provider":"fixture","model":"fixture","messages":[],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}));
      }
    }
    json!(rows)
  }
  #[tauri::command]
  pub fn delete_session(session_id: String) -> Result<(), String> {
    if !history() || session_id != "remove" {
      EXECUTIONS.fetch_add(1, Ordering::SeqCst);
      return Err("Unexpected target".into());
    }
    if DELETES.fetch_add(1, Ordering::SeqCst) == 0 {
      return Err("fixture-denied".into());
    }
    Ok(())
  }
  static RECOVERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
  fn unavailable() -> bool {
    std::env::args().any(|arg| arg == "--unavailable")
  }
  #[tauri::command]
  pub fn list_agent_groups(project: tauri::State<'_, std::path::PathBuf>) -> Value {
    let mut group = json!({"id":"demo","name":"Fixture group","hosted":true,"executionMode":"discussion",
    "members":[{"id":"m1","name":"Fixture author","role":"dev","enabled":true,"engineId":"codex@windows","lastDeliveredSeq":0},
      {"id":"m2","name":"Other member","role":"review","enabled":true,"engineId":"codex@windows","lastDeliveredSeq":0}],
    "messages":[],"runs":[],"revision":1,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"});
    group["projectPath"] = json!(project.inner());
    let mut other = group.clone();
    other["id"] = json!("other");
    other["name"] = json!("Second group");
    if unavailable() {
      group["members"][0]["engineId"] = json!("claude-code@windows");
    }
    json!([other, group])
  }
  #[tauri::command]
  pub fn detect_agents() -> Value {
    let mut reports = vec![
      json!({"id":"codex","name":"Codex","installations":[{"agentId":"codex","host":"windows","status":"ready","version":"codex-cli 0.177.4","exe":"fixture.exe","spawn":{"kind":"windows-exe","exe":"fixture.exe"}}]}),
    ];
    if RECOVERED.load(Ordering::SeqCst) {
      reports.push(json!({"id":"claude-code","name":"Claude Code","installations":[{"agentId":"claude-code","host":"windows","status":"ready","version":"2.1.0","exe":"fixture2.exe","spawn":{"kind":"windows-exe","exe":"fixture2.exe"}}]}));
    }
    json!({"reports":reports,"durationMs":1})
  }
  #[tauri::command]
  pub fn personal_tasks(payload: Value) -> Result<Value, String> {
    let run = json!({"id":"fixture","groupId":"demo","memberId":"m1","planId":null,"status":"completed","trigger":"manual","name":"Offline report","due":1798246800,"output":"REPORT_FIRST\nREPORT_LAST","delivered":true});
    match payload["op"].as_str() {
      Some("list") => Ok(json!({"runs":[run],"plans":[]})),
      Some("read") if payload["id"] == "fixture" => {
        READS.fetch_add(1, Ordering::SeqCst);
        Ok(Value::Null)
      }
      Some("deliveries") => Ok(json!([run])),
      Some("capability") => Ok(json!({"enabled":false,"reason":"offline"})),
      _ => {
        println!("Unexpected op {}", payload["op"]);
        EXECUTIONS.fetch_add(1, Ordering::SeqCst);
        Err("Unexpected task command".into())
      }
    }
  }
  #[tauri::command]
  pub fn agent_proc_spawn() {
    EXECUTIONS.fetch_add(1, Ordering::SeqCst);
  }
  #[tauri::command]
  pub fn create_session() {
    EXECUTIONS.fetch_add(1, Ordering::SeqCst);
  }
  #[tauri::command]
  pub fn save_agent_group(group: Value) -> Value {
    if group.to_string().contains("QUESTION") {
      EXECUTIONS.fetch_add(1, Ordering::SeqCst);
    }
    group
  }
  pub fn check(
    window: &tauri::WebviewWindow,
    rx: Receiver<String>,
  ) -> Result<(), Box<dyn std::error::Error>> {
    let wait = |marker: &str, predicate: &str| -> Result<(), Box<dyn std::error::Error>> {
      for _ in 0..60 {
        window.eval(format!("if ({predicate}) document.title='{marker}'"))?;
        if rx
          .recv_timeout(Duration::from_millis(130))
          .is_ok_and(|s| s == marker)
        {
          println!("PASS {marker}");
          return Ok(());
        }
      }
      Err(format!("Missing {marker}").into())
    };

    if history() {
      wait(
        "history-button",
        "document.querySelector('.workers-btn[aria-expanded]')",
      )?;
      window.eval("document.querySelector('.workers-btn[aria-expanded]').click()")?;
      wait(
        "history-list",
        "document.querySelectorAll('.session-item').length===2",
      )?;
      window.eval("document.querySelector('.session-item').click()")?;
      wait(
        "selected",
        "document.querySelector('.session-item.active .session-title')?.innerText==='keep'",
      )?;
      let click = "document.querySelectorAll('.session-item .menu-btn')[1].click()";
      window.eval(click)?;
      wait(
        "armed",
        "document.querySelector('.session-item .menu-btn.armed')",
      )?;
      if DELETES.load(Ordering::SeqCst) != 0 {
        return Err("Deleted without confirmation".into());
      }
      window.eval(click)?;
      wait("denied","document.body.innerText.includes('fixture-denied') && document.querySelectorAll('.session-item').length===2")?;
      window.eval(click)?;
      wait(
        "retry",
        "document.querySelector('.session-item .menu-btn.armed')",
      )?;
      window.eval(click)?;
      wait("removed","document.querySelectorAll('.session-item').length===1 && document.querySelector('.session-item.active .session-title')?.innerText==='keep' && !document.body.innerText.includes('fixture-denied')")?;
      if DELETES.load(Ordering::SeqCst) != 2 || EXECUTIONS.load(Ordering::SeqCst) != 0 {
        return Err("Unexpected IPC calls".into());
      }
      return Ok(());
    }
    wait("run", "document.querySelector('.auto-run-toggle')")?;
    if READS.load(Ordering::SeqCst) != 0 {
      return Err("Opening the list marked the run as read".into());
    }
    window.eval("document.querySelector('.auto-run-toggle').click()")?;
    wait("read", "document.querySelector('.report-read')")?;
    window.eval("document.querySelector('.report-read').click()")?;
    wait(
      "report",
      "document.querySelector('.report-input') && document.body.innerText.includes('REPORT_LAST')",
    )?;
    window.eval(r#"{const input=document.querySelector('.report-input'); input.value='QUESTION';input.dispatchEvent(new Event('input',{bubbles:true}))}"#)?;
    wait(
      "ready",
      "document.querySelector('[data-testid=automation-report-followup]:enabled')",
    )?;
    window.eval("document.querySelector('[data-testid=automation-report-followup]').click()")?;
    let draft = r#"location.pathname==='/agents' && !location.href.includes('QUESTION') && !location.href.includes('REPORT_FIRST') && Array.from(document.querySelectorAll('textarea')).some(t=>t.value.trim()==='QUESTION\n> REPORT_FIRST\n> REPORT_LAST')"#;
    wait("draft", draft)?;
    let gate = if unavailable() {
      r#"document.querySelector('[data-testid=agents-send]').disabled && /引擎不可用|no usable engine/.test(document.querySelector('#agents-composer-state')?.innerText) && document.querySelector('#agents-recipient option[value=m2]:enabled')"#
    } else {
      "document.querySelector('#agents-recipient').value==='m1' && !document.querySelector('[data-testid=agents-send]').disabled"
    };
    wait("author-policy", gate)?;
    if unavailable() {
      window.eval("document.querySelector('form.composer').requestSubmit()")?;
    }
    window.eval(r#"{const t=Array.from(document.querySelectorAll('textarea')).find(t=>t.value.includes('REPORT_FIRST'));t.value='EDIT '+t.value;t.dispatchEvent(new Event('input',{bubbles:true}))}"#)?;
    window.eval("history.back()")?;
    wait(
      "back",
      "location.pathname==='/automation' && document.querySelector('.auto-run-toggle')",
    )?;
    window.eval("history.forward()")?;
    wait(
      "restored",
      &draft.replace("==='QUESTION", "==='EDIT QUESTION"),
    )?;
    let switch = |id: &str| {
      window.eval(format!(
        "document.querySelector('.group-item[data-group-id={id}]').click()"
      ))
    };
    switch("other")?;
    wait("separate", "document.querySelector('.group-item.selected[data-group-id=other]') && document.querySelector('[data-testid=agents-composer-input]').value===''")?;
    window.eval(" {const t=document.querySelector('[data-testid=agents-composer-input]');t.value='OTHER_DRAFT';t.dispatchEvent(new Event('input',{bubbles:true}))}")?;
    wait(
      "other-ready",
      "!document.querySelector('[data-testid=agents-send]').disabled",
    )?;
    switch("demo")?;
    wait(
      "report-retained",
      &draft.replace("==='QUESTION", "==='EDIT QUESTION"),
    )?;
    wait("author-restored", gate)?;
    if unavailable() {
      RECOVERED.store(true, Ordering::SeqCst);
      window.eval("document.querySelector('[data-testid=agents-scan]').click()")?;
      wait(
        "engine-recovered",
        "document.querySelector('#agents-recipient option[value=m1]:enabled')",
      )?;
      wait("author-rebound","document.querySelector('#agents-recipient').value==='m1' && !document.querySelector('[data-testid=agents-send]').disabled")?;
    }
    switch("other")?;
    wait(
      "other-retained",
      "document.querySelector('[data-testid=agents-composer-input]').value==='OTHER_DRAFT'",
    )?;
    std::thread::sleep(Duration::from_millis(600));
    if READS.load(Ordering::SeqCst) != 1 {
      return Err("Expected one read for fixture".into());
    }
    if EXECUTIONS.load(Ordering::SeqCst) != 0 {
      return Err("Unexpected execution or write".into());
    }
    println!("PASS no dispatch");
    Ok(())
  }
}
