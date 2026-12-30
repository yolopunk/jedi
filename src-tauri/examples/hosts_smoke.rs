//! Offline Hosts workflow. Build dist first, then cargo run --locked --features custom-protocol --example hosts_smoke.
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[path = "../src/api/hosts_format.rs"]
mod format;

#[cfg(not(all(any(windows, target_os = "linux"), feature = "custom-protocol")))]
fn main() {
  eprintln!("Requires Windows or Linux and --features custom-protocol");
  std::process::exit(2);
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
  let dir = tempfile::tempdir()?;
  let path = dir.path().join("hosts");
  std::fs::write(&path, fixture::ORIGINAL)?;
  let webview = dir.path().join("profile");
  let app = tauri::Builder::default()
    .manage(fixture::File(path.clone()))
    .invoke_handler(tauri::generate_handler![
      fixture::read_system_hosts,
      fixture::update_hosts_with_groups,
      fixture::get_hosts_sources
    ])
    .setup(move |app| {
      let (tx, rx) = std::sync::mpsc::channel();
      let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("hosts".into()))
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
        let result = fixture::check(&window, rx, &path);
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
  use super::format::{
    disable_managed_hosts, parse_hosts_groups, render_hosts_content, GroupHosts,
  };
  use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::Duration,
  };
  pub struct File(pub PathBuf);
  pub const ORIGINAL: &str = "# outside\r\n# === JEDI HOSTS MANAGER ===\r\n# +Alpha+\r\n127.0.0.1 API.test\r\n::1 API.test\r\n# === END JEDI HOSTS MANAGER ===\r\n192.0.2.1 external.test";
  #[tauri::command]
  pub fn read_system_hosts(file: tauri::State<'_, File>) -> Result<Vec<GroupHosts>, String> {
    fs::read_to_string(&file.0)
      .map(|text| parse_hosts_groups(&text))
      .map_err(|e| e.to_string())
  }
  #[tauri::command]
  pub fn get_hosts_sources() -> Vec<String> {
    Vec::new()
  }
  #[tauri::command]
  pub fn update_hosts_with_groups(
    file: tauri::State<'_, File>,
    source: String,
    groups: Vec<GroupHosts>,
  ) -> Result<String, String> {
    if source != "current" {
      return Err("Unexpected source".into());
    }
    let original = fs::read_to_string(&file.0).map_err(|e| e.to_string())?;
    let content = render_hosts_content(&original, &groups)?;
    fs::write(&file.0, content).map_err(|e| e.to_string())?;
    Ok("ok".into())
  }

  pub fn check(
    window: &tauri::WebviewWindow,
    rx: Receiver<String>,
    path: &Path,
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
    wait(
      "dual-stack",
      "document.querySelectorAll('.data-row:not(.disabled)').length===2",
    )?;
    window.eval("document.querySelector('.hosts-head .outline-btn').click()")?;
    wait(
      "conflict",
      "document.querySelectorAll('.side-row').length===2",
    )?;
    window.eval("document.querySelector('.propose-btn').click()")?;
    wait(
      "ipv6-preview",
      "document.querySelector('.proposal-target')?.innerText.includes('::1')",
    )?;
    if fs::read_to_string(path)? != ORIGINAL {
      return Err("Unexpected write before confirmation".into());
    }
    window.eval("document.querySelector('.proposal-box .primary-btn').click()")?;
    wait(
      "resolved",
      "document.querySelector('.conflict-panel .quiet-text')",
    )?;
    let saved = fs::read_to_string(path)?;
    if saved != ORIGINAL.replace("::1 API.test", "# ::1 API.test") {
      return Err("Unexpected file diff".into());
    }
    window.eval("location.reload()")?;
    wait("reloaded","document.querySelectorAll('.data-row').length===2 && document.querySelector('.data-row.disabled .cell-ip')?.innerText==='::1' && document.querySelector('.data-row:not(.disabled) .cell-ip')?.innerText==='127.0.0.1'")?;
    let disabled = disable_managed_hosts(&saved)?.ok_or("Missing managed section")?;
    if disabled != saved.replace("127.0.0.1 API.test", "# 127.0.0.1 API.test") {
      return Err("Unexpected disable diff".into());
    }
    println!("PASS persisted target and external bytes");
    Ok(())
  }
}
