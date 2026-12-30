//! Windows and Linux offline window check. Build the frontend first, then run
//! cargo run --locked --example desktop_smoke --features custom-protocol
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
  let Some(phase) = std::env::args().nth(1) else {
    for backend in ["fallback", "plugin"] {
      let profile = tempfile::tempdir()?;
      println!("backend {backend}");
      let mut steps = vec!["initial", "dark", "light"];
      if backend == "plugin" {
        steps.extend(["outage", "recovery", "confirmed"]);
      }
      for step in steps {
        let status = std::process::Command::new(std::env::current_exe()?)
          .current_dir(profile.path())
          .arg(step)
          .arg(backend)
          .status()?;
        if !status.success() {
          return Err(format!("window check failed during {step}: {status}").into());
        }
      }
    }
    return Ok(());
  };
  let plugin = using_plugin();
  // A new WebView profile per plugin process prevents localStorage from masking a failed save.
  let directory = std::env::current_dir()?.join(if plugin && phase != "recovery" {
    format!("webview-{phase}")
  } else {
    "webview".to_string()
  });
  println!("phase {phase} pid {}", std::process::id());
  let app = tauri::Builder::default()
    .plugin(tauri_plugin_store::Builder::default().build())
    .invoke_handler(tauri::generate_handler![
      set_icon_theme,
      ensure_jedi_dir,
      podcast_recent_updates,
      podcast_playback,
      get_subscriptions
    ])
    .setup(move |app| {
      let (tx, rx) = std::sync::mpsc::channel();
      let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(Default::default()));
      if plugin && phase == "initial" {
        builder = builder.initialization_script(
          r#"
          if (!sessionStorage.getItem('seeded')) {
            localStorage.setItem('theme-mode', JSON.stringify('light'))
            sessionStorage.setItem('seeded', '1')
          }
        "#,
        );
      }
      let window = builder
        .data_directory(directory)
        .inner_size(1200., 768.)
        .min_inner_size(980., 600.)
        .decorations(false)
        // Map the window under Xvfb so WebKitGTK runs animation frames.
        .visible(cfg!(target_os = "linux"))
        .on_document_title_changed(move |_, title| {
          let _ = tx.send(title);
        })
        .build()?;
      std::thread::spawn(move || {
        let result = check_routes(&window, rx, &phase);
        if let Err(error) = result {
          eprintln!("FAIL {error}");
          window.app_handle().exit(1);
        } else {
          window.app_handle().exit(0);
        }
      });
      Ok(())
    })
    .build(tauri::generate_context!())?;

  let code = app.run_return(|_, _| {});

  std::process::exit(code)
}

#[cfg(not(all(any(windows, target_os = "linux"), feature = "custom-protocol")))]
fn main() {
  eprintln!("Requires Windows or Linux and --features custom-protocol");
  std::process::exit(2);
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_routes(
  window: &tauri::WebviewWindow,
  rx: std::sync::mpsc::Receiver<String>,
  phase: &str,
) -> Result<(), Box<dyn std::error::Error>> {
  use tauri::LogicalSize;
  for (index, route) in [
    "home",
    "settings/general",
    "settings/privacy",
    "home",
    "wallpapers",
    "screenshot",
    "hosts",
    "podcast",
    "settings/general",
    "settings/privacy",
    "podcast",
  ]
  .iter()
  .enumerate()
  {
    if index == 2 {
      // Programmatic resizing can bypass the interactive minimum on Windows.
      // Let Windows apply the frameless style before the target resize.
      window.set_size(LogicalSize::new(1000., 640.))?;
      std::thread::sleep(std::time::Duration::from_millis(300));
      window.set_size(LogicalSize::new(980., 600.))?;
    }
    let selector = if *route == "settings/general" {
      ".settings-row".to_string()
    } else if index == 10 {
      ".nav-back".to_string()
    } else {
      format!("a[href=\"/{route}\"]")
    };
    if index > 0 {
      window.eval(format!("document.querySelector('{selector}')?.click()"))?;
    }
    let width = if index < 2 { 1200 } else { 980 };
    let height = if index < 2 { 768 } else { 600 };
    let mut passed = false;
    let mut title = String::new();
    for _ in 0..50 {
      std::thread::sleep(std::time::Duration::from_millis(200));
      window.eval("document.title=[location.pathname,innerWidth,innerHeight,document.documentElement.scrollWidth,document.body.innerText.length>20].join('|')")?;
      std::thread::sleep(std::time::Duration::from_millis(50));
      if let Some(latest) = rx.try_iter().last() {
        title = latest;
      }
      let size = window
        .inner_size()?
        .to_logical::<u32>(window.scale_factor()?);
      if title == format!("/{route}|{width}|{}|{width}|true", size.height)
        && size.width == width
        && size.height >= 600
        && size.height <= height
      {
        passed = true;
        break;
      }
    }
    if !passed {
      return Err(
        format!(
          "expected {route}, got {}, native {:?}",
          title,
          window.inner_size()?
        )
        .into(),
      );
    }
    println!("PASS {title}");
    if index == 0 && phase == "dark" {
      check_pins(window, &rx, false)?;
      window.eval("document.querySelector('.appgroup-toggle').click()")?;
    }
    if (index == 0 && matches!(phase, "dark" | "light")) || index == 7 {
      check_bookmarks(window, &rx, phase)?;
    }
    if index == 1 {
      if phase == "outage" {
        return check_theme(window, &rx, "dark", ThemeAction::Select);
      }
      if matches!(phase, "recovery" | "confirmed") {
        return check_theme(window, &rx, "dark", ThemeAction::Restored);
      }
      if phase != "initial" {
        check_theme(window, &rx, phase, ThemeAction::Restored)?;
        if phase == "dark" {
          check_theme(window, &rx, "light", ThemeAction::Select)?;
        }
        return Ok(());
      }
      if using_plugin() {
        check_theme(window, &rx, "light", ThemeAction::Legacy)?;
      }
      for mode in ["dark", "light", "dark"] {
        check_theme(window, &rx, mode, ThemeAction::Select)?;
      }
      check_theme(window, &rx, "dark", ThemeAction::Reload)?;
    }
  }
  check_pins(window, &rx, true)
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn get_subscriptions() -> serde_json::Value {
  serde_json::json!([])
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn podcast_playback(req: serde_json::Value) -> Result<serde_json::Value, String> {
  if req["kind"] != "continue_listening" {
    return Err("unexpected playback in bookmark test".into());
  }
  Ok(serde_json::json!({"kind":"continue_listening","entries":[]}))
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn podcast_recent_updates() -> Vec<serde_json::Value> {
  // Same title and enclosure. Only the stable ID distinguishes these rows.
  ["first", "second"]
    .map(|id| {
      serde_json::json!({
        "id": id, "subscription_id":"fixture", "title":"Same episode",
        "audio_url":"https://example.invalid/sample", "image_url":"",
        "podcast_name":"Offline", "duration":"60", "pub_date":""
      })
    })
    .to_vec()
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_bookmarks(
  window: &tauri::WebviewWindow,
  rx: &std::sync::mpsc::Receiver<String>,
  phase: &str,
) -> Result<(), Box<dyn std::error::Error>> {
  let marker = format!("bookmark-{phase}");
  let mut rendered = false;
  for _ in 0..60 {
    std::thread::sleep(std::time::Duration::from_millis(150));
    window.eval(format!(
      r#"(() => {{
      if (location.pathname !== '/podcast') {{
        document.querySelector('a[href="/podcast"]')?.click()
        return
      }}
      const buttons = [...document.querySelectorAll('.episode-list .later-btn')]
      if (buttons.length !== 2 || buttons.some(b => b.disabled)) return
      const state = buttons.map(b => b.getAttribute('aria-pressed')).join(',')
      if (!window.bookmarkChecked) {{
        if (state !== ('{phase}' === 'dark' ? 'false,true' : 'false,false')) return
        window.bookmarkChecked = true
        if ('{phase}' !== 'light') buttons[1].click()
        return
      }}
      if (state !== ('{phase}' === 'initial' ? 'false,true' : 'false,false')) return
      if (!{plugin}) {{
        const ids = JSON.parse(localStorage.getItem('podcastLaterList') || 'null')?.map(e => e.id)
        if (JSON.stringify(ids) !== ('{phase}' === 'initial' ? '["second"]' : '[]')) return
      }}
      document.title = '{marker}'
    }})()"#,
      plugin = using_plugin()
    ))?;
    rendered |= rx.try_iter().any(|title| title == marker);
    if !rendered {
      continue;
    }
    if using_plugin() {
      let saved = std::fs::read("settings.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
      let Some(rows) = saved
        .as_ref()
        .and_then(|s| s["podcastLaterList"].as_array())
      else {
        continue;
      };
      if phase == "initial" {
        if rows.len() != 1 || rows[0]["id"] != "second" {
          continue;
        }
      } else if !rows.is_empty() {
        continue;
      }
    }
    println!("PASS {marker}");
    return Ok(());
  }
  Err(format!("expected {marker}, rendered={rendered}").into())
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_pins(
  window: &tauri::WebviewWindow,
  rx: &std::sync::mpsc::Receiver<String>,
  write: bool,
) -> Result<(), Box<dyn std::error::Error>> {
  window.eval("document.querySelector('.manage-link').click()")?;
  let marker = if write { "pins-saved" } else { "pins-restored" };
  for _ in 0..60 {
    std::thread::sleep(std::time::Duration::from_millis(150));
    window.eval(format!(
      r#"(() => {{
      const rows = [...document.querySelectorAll('.pins-page .panel:not([inert]) .pin-row')]
      if (rows.length !== 4) return
      const group = document.querySelector('.appgroup-toggle')
      if ({write} && !window.pinsAttempted) {{
        window.pinsAttempted = true
        rows[0].querySelector('.pin-btn').click()
        rows[1].querySelector('.row-btn').click()
        group.click()
        return
      }}
      const order = rows.map(r => r.querySelector('.tile').className.split('tile--')[1]).join(',')
      const pins = rows.map(r => r.querySelector('.pin-btn').getAttribute('aria-pressed')).join(',')
      if (order === 'green,blue,orange,purple' && pins === 'true,false,true,true'
          && group.getAttribute('aria-expanded') === 'false'
          && document.querySelector('.foot input').checked
          && document.documentElement.scrollWidth <= innerWidth)
        document.title = '{marker}'
    }})()"#
    ))?;
    if rx.try_iter().any(|title| title == marker) {
      println!("PASS {marker}");
      // Allow the asynchronous store save to finish before closing this process.
      if write {
        std::thread::sleep(std::time::Duration::from_millis(800));
      }
      return Ok(());
    }
  }
  Err(format!("expected {marker}").into())
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn set_icon_theme(dark: bool) {
  ICON.store(
    if dark { 2 } else { 1 },
    std::sync::atomic::Ordering::SeqCst,
  );
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
static ICON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[derive(Debug)]
enum ThemeAction {
  Select,
  Reload,
  Restored,
  Legacy,
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_theme(
  window: &tauri::WebviewWindow,
  rx: &std::sync::mpsc::Receiver<String>,
  mode: &str,
  action: ThemeAction,
) -> Result<(), Box<dyn std::error::Error>> {
  use std::sync::atomic::Ordering;
  // On a fresh process verify startup state without sending a click or reload.
  if matches!(action, ThemeAction::Select | ThemeAction::Reload) {
    ICON.store(0, Ordering::SeqCst);
  }
  if matches!(action, ThemeAction::Reload) {
    window.eval("location.reload()")?;
  } else if matches!(action, ThemeAction::Select) {
    window.eval(format!(
      "document.querySelector('.sw-{mode}').closest('button').click()"
    ))?;
  }
  let expected = if mode == "dark" { 2 } else { 1 };
  let marker = format!("theme-{mode}-{action:?}");
  let mut rendered = false;
  let check_file = using_plugin() && !matches!(action, ThemeAction::Legacy);
  let storage_check = if check_file {
    "localStorage.getItem('theme-mode') === null".to_string()
  } else {
    format!("JSON.parse(localStorage.getItem('theme-mode')) === '{mode}'")
  };
  for _ in 0..30 {
    std::thread::sleep(std::time::Duration::from_millis(150));
    window.eval(format!(r#"if (document.documentElement.classList.contains('{mode}-theme')
      && document.querySelector('.sw-{mode}')?.closest('button').getAttribute('aria-pressed') === 'true' && {storage_check})
        document.title='theme-{mode}-{action:?}'"#))?;
    if let Ok(title) = rx.recv_timeout(std::time::Duration::from_millis(100)) {
      rendered |= title == marker;
    }
    let stored = if check_file {
      std::fs::read("settings.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|json| json["theme-mode"] == mode)
    } else {
      true
    };
    if rendered && stored && ICON.load(Ordering::SeqCst) == expected {
      println!("PASS theme {mode} {action:?}");
      return Ok(());
    }
  }
  Err(
    format!(
      "theme {mode} {action:?} icon={}",
      ICON.load(Ordering::SeqCst)
    )
    .into(),
  )
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn ensure_jedi_dir() -> Result<String, String> {
  if !using_plugin() {
    return Err("simulated storage unavailable".into());
  }
  std::env::current_dir()
    .map(|path| path.to_string_lossy().into_owned())
    .map_err(|e| e.to_string())
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn using_plugin() -> bool {
  std::env::args().nth(2).as_deref() == Some("plugin")
    && std::env::args().nth(1).as_deref() != Some("outage")
}
