//! Run alone under Xvfb with disposable HOME and XDG directories, after pnpm build.
use super::*;
use crate::api::screenshot_record::{self, recording_snapshot};
use std::thread::sleep;

fn test_scale() -> u32 {
  if std::env::var("GDK_SCALE").as_deref() == Ok("2") {
    2
  } else {
    1
  }
}

fn wait_for(label: &str, mut ready: impl FnMut() -> bool) -> Result<(), String> {
  for _ in 0..120 {
    if ready() {
      return Ok(());
    }
    sleep(Duration::from_millis(50));
  }
  Err(format!("Timeout waiting for {label}"))
}

/// Evaluates a script that returns a JSON array of numbers.
fn page_values(window: &tauri::WebviewWindow, script: &str) -> Result<Vec<f64>, String> {
  let (tx, rx) = std::sync::mpsc::channel();
  window
    .eval_with_callback(script, move |value| {
      let _ = tx.send(value);
    })
    .map_err(|e| e.to_string())?;
  let value = rx
    .recv_timeout(Duration::from_secs(2))
    .map_err(|e| e.to_string())?;
  serde_json::from_str(&value).map_err(|e| e.to_string())
}

/// A rebuilt window needs a moment before its webview takes scripts.
fn wait_for_values(
  label: &str,
  mut read: impl FnMut() -> Result<Vec<f64>, String>,
) -> Result<Vec<f64>, String> {
  let mut last = format!("Timeout waiting for {label}");
  for _ in 0..120 {
    match read() {
      Ok(values) if values.len() == 3 => return Ok(values),
      Err(error) => last = error,
      Ok(_) => last = format!("Unexpected {label}"),
    }
    sleep(Duration::from_millis(50));
  }
  Err(format!("Timeout waiting for {label}: {last}"))
}

/// Prints the boxes of every element matching a selector so a layout timeout in
/// the log says which control left the window instead of only naming the step.
fn describe_layout(window: &tauri::WebviewWindow, selector: &str) -> String {
  let (tx, rx) = std::sync::mpsc::channel();
  let script = format!(
    r#"JSON.stringify({{viewport:[innerWidth,innerHeight,devicePixelRatio],
      items:[...document.querySelectorAll('{selector}')].map(el=>{{const r=el.getBoundingClientRect();
      return [el.className,Math.round(r.left),Math.round(r.top),Math.round(r.right),Math.round(r.bottom),
      el.scrollWidth,el.clientWidth,el.scrollHeight,el.clientHeight,el.innerText.slice(0,40)]}})}})"#
  );
  let _ = window.eval_with_callback(&script, move |value| {
    let _ = tx.send(value);
  });
  rx.recv_timeout(Duration::from_secs(2))
    .unwrap_or_else(|e| format!("<no layout: {e}>"))
}

fn select_from_overlay(app: &AppHandle) -> Result<(), String> {
  tauri::async_runtime::block_on(begin_capture(app.clone()))?;
  let overlay = app
    .get_webview_window("screenshot-overlay-0")
    .ok_or("Missing overlay")?;
  // Exercise the first visible frame instead of waiting for WM placement.
  let deadline = std::time::Instant::now() + Duration::from_secs(6);
  while !overlay.is_visible().map_err(|e| e.to_string())? {
    if std::time::Instant::now() >= deadline {
      return Err("Timeout waiting for decoded overlay".into());
    }
    sleep(Duration::from_millis(1));
  }
  println!("WAIT select");
  if overlay.inner_position().ok() != Some(PhysicalPosition::new(0, 0)) {
    return Err("Overlay shifted on first display".into());
  }
  let scale = overlay.scale_factor().map_err(|e| e.to_string())?;
  println!("Overlay scale {scale}, size {:?}", overlay.inner_size());
  if scale != test_scale() as f64 {
    return Err("Unexpected GTK scale".into());
  }
  wait_for("640x480 overlay", || {
    overlay.inner_size().ok() == Some(PhysicalSize::new(640, 480))
  })?;
  let (tx, rx) = std::sync::mpsc::channel();
  let mut position = None;
  wait_for("record action", || {
    let sender = tx.clone();
    let _ = overlay.eval_with_callback(
      r#"(() => {
        const button = document.querySelector('.tb-outputs button[aria-label="录视频"],.tb-outputs button[aria-label="Record video"]')
        if (!button || button.disabled) return null
        const r = button.getBoundingClientRect()
        return r.width && r.height ? [Math.round((r.x+r.width/2)*devicePixelRatio), Math.round((r.y+r.height/2)*devicePixelRatio)] : null
      })()"#,
      move |value| { let _ = sender.send(value); },
    );
    position = rx
      .try_iter()
      .find_map(|v| serde_json::from_str::<[i32; 2]>(&v).ok());
    position.is_some()
  })?;
  let [x, y] = position.ok_or("No record button")?;
  let origin = overlay.inner_position().map_err(|e| e.to_string())?;
  if origin != PhysicalPosition::new(0, 0) {
    return Err(format!("Unexpected overlay origin {origin:?}"));
  }
  println!("WAIT record {} {}", origin.x + x, origin.y + y);
  wait_for("recording via overlay", || {
    recording_snapshot(app).is_some()
  })?;
  let (_, region) = screenshot_record::recover_record_geometry(app).ok_or("Missing geometry")?;
  let inset = match std::env::var("JEDI_TEST_OVERLAY").as_deref() {
    Ok("near") => 10,
    Ok("aligned") => 8,
    _ => 0,
  };
  println!("Overlay origin {origin:?}, recording region {region:?}");
  if region != (inset, inset, 640 - 2 * inset, 480 - 2 * inset) {
    return Err("Recording region differs from desktop selection".into());
  }
  println!("PASS recording via overlay");
  Ok(())
}

fn recover(app: &AppHandle, external_key: bool, video: bool) -> Result<(), String> {
  if video {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    if app.path().picture_dir().map_err(|e| e.to_string())? != root.join("Pictures") {
      return Err("Refusing non-fixture pictures directory".into());
    }
    register_capture_hotkey(app, "Ctrl+Shift+F12")?;
    if std::env::var_os("JEDI_TEST_OVERLAY").is_some() {
      select_from_overlay(app)?;
    } else {
      tauri::async_runtime::block_on(screenshot_record::start_region_record(
        app.clone(),
        app.state(),
        0,
        0,
        0,
        640,
        480,
        Some(12),
      ))?;
    }
  }
  for step in ["initial", "bound", "hidden", "destroyed"] {
    if external_key && matches!(step, "hidden" | "destroyed") {
      // Only the external Xvfb harness generates events. No direct recovery fallback.
      println!("WAIT shortcut {step}");
    } else if !video || step != "initial" {
      let infos = tauri::async_runtime::block_on(begin_capture(app.clone()))?;
      if infos.len() != 1 || infos[0].width != 640 {
        return Err("Original capture session was replaced".into());
      }
    }
    wait_for(step, || {
      app
        .get_webview_window(TOOLBAR_LABEL)
        .is_some_and(|w| w.is_visible().unwrap_or(false))
    })?;
    let window = app
      .get_webview_window(TOOLBAR_LABEL)
      .ok_or("Toolbar lost")?;
    // The page is laid out in CSS pixels. Whatever the font DPI, the toolbar must
    // expose a 240x64 viewport and the native window must scale with it.
    let values = wait_for_values("toolbar viewport", || {
      page_values(&window, "[innerWidth,innerHeight,devicePixelRatio]")
    })?;
    if values[..2] != [240., 64.] {
      return Err(format!(
        "Toolbar viewport {}x{} at devicePixelRatio {}",
        values[0], values[1], values[2]
      ));
    }
    let dpr = values[2];
    println!("Toolbar viewport 240x64 at devicePixelRatio {dpr}");
    wait_for("toolbar size", || {
      window.inner_size().is_ok_and(|s| {
        s.width as f64 == (240. * dpr).round() && s.height as f64 == (64. * dpr).round()
      })
    })?;
    let paused = video || matches!(step, "hidden" | "destroyed");
    let selector = if paused {
      ".rec-dot.paused"
    } else {
      ".rec-dot:not(.paused)"
    };
    let (tx, rx) = std::sync::mpsc::channel();
    wait_for("rendered recording state", || {
      let sender = tx.clone();
      let _ = window.eval_with_callback(
        format!(
          "!!(document.querySelector('{selector}') && document.querySelector('.cb-stop:enabled'))"
        ),
        move |value| {
          let _ = sender.send(value);
        },
      );
      rx.try_iter().any(|value| value == "true")
    })?;
    println!("PASS {step} toolbar restored");
    if step == "initial" {
      if tauri::async_runtime::block_on(screenshot_record::hide_recording_controls(
        window.clone(),
        app.clone(),
        String::new(),
      ))
      .is_ok()
      {
        return Err("Hidden without a recovery shortcut".into());
      }
      if video {
        if !recording_snapshot(app).is_some_and(|s| s.2 == 0 && s.3 && s.4) {
          return Err("Full desktop recording started before confirmation".into());
        }
        if std::env::var_os("JEDI_TEST_CANCEL_BEFORE_START").is_some() {
          let saved = tauri::async_runtime::block_on(screenshot_record::stop_region_record(
            app.clone(),
            app.state(),
          ))?;
          if saved.is_some() || recording_snapshot(app).is_some() {
            return Err("Cancelled recording still active or published".into());
          }
          println!("PASS cancelled before start");
          return Ok(());
        }
      } else if external_key {
        register_capture_hotkey(app, "Ctrl+Shift+F12")?;
      } else {
        app
          .state::<ScreenshotState>()
          .hotkey
          .simulate_binding("Ctrl+Shift+F12");
      }
    } else if step == "bound" {
      if video {
        sleep(Duration::from_millis(600));
      }
      if tauri::async_runtime::block_on(screenshot_record::hide_recording_controls(
        window.clone(),
        app.clone(),
        "F1".into(),
      ))
      .is_ok()
      {
        return Err("Hidden using a stale shortcut".into());
      }
      let (tx, rx) = std::sync::mpsc::channel();
      wait_for("hide confirmation", || {
        let _ = window.eval("document.querySelector('.cb-hide')?.click()");
        let sender = tx.clone();
        let _ = window.eval_with_callback(
          r#"!!document.querySelector('.restore-key')?.innerText.includes('Ctrl+Shift+F12') &&
          [...document.querySelectorAll('.restore-key,.ctrl-bar button')].every(el => {
            const r = el.getBoundingClientRect();
            if (!(r.width > 0 && r.left >= 0 && r.right <= innerWidth &&
                  r.top >= 0 && r.bottom <= innerHeight)) return false;
            // Hinted glyphs at a fractional device scale can exceed a button's
            // content box by a fraction; the label itself must stay inside it.
            if (el.tagName !== 'BUTTON') return el.scrollWidth <= el.clientWidth;
            const range = document.createRange();
            range.selectNodeContents(el);
            const t = range.getBoundingClientRect();
            return t.left >= r.left && t.right <= r.right && t.top >= r.top && t.bottom <= r.bottom;
          })"#,
          move |v| {
            let _ = sender.send(v);
          },
        );
        rx.try_iter().any(|v| v == "true")
      })
      .map_err(|error| {
        eprintln!(
          "{error}: {}",
          describe_layout(&window, ".restore-key,.ctrl-bar button")
        );
        error
      })?;
      if video && external_key {
        let (tx, rx) = std::sync::mpsc::channel();
        window.eval_with_callback(
          "(()=>{const r=document.querySelector('.cb-hide-confirm').getBoundingClientRect();return [Math.round((r.x+r.width/2)*devicePixelRatio),Math.round((r.y+r.height/2)*devicePixelRatio)]})()",
          move |value| { let _ = tx.send(value); },
        ).map_err(|e| e.to_string())?;
        let coords = rx
          .recv_timeout(Duration::from_secs(2))
          .map_err(|e| e.to_string())?;
        let [x, y]: [i32; 2] = serde_json::from_str(&coords).map_err(|e| e.to_string())?;
        let origin = window.inner_position().map_err(|e| e.to_string())?;
        println!("WAIT confirm {} {}", origin.x + x, origin.y + y);
      } else {
        window
          .eval("document.querySelector('.cb-hide-confirm').click()")
          .map_err(|e| e.to_string())?;
      }
      wait_for("hidden", || matches!(window.is_visible(), Ok(false)))?;
      if !screenshot_record::requires_recovery_key(app)
        || recording_snapshot(app).is_none_or(|s| s.3)
        || set_capture_hotkey(app.clone(), "F2".into()).is_ok()
      {
        return Err("Unsafe hidden recording state".into());
      }
      if video {
        sleep(Duration::from_millis(1100));
      }
    } else if step == "hidden" {
      if !recording_snapshot(app).is_some_and(|s| s.3) {
        return Err("Reopening controls did not pause capture".into());
      }
      close_toolbar(app);
      wait_for("destroyed", || {
        app.get_webview_window(TOOLBAR_LABEL).is_none()
      })?;
    }
  }
  if video {
    sleep(Duration::from_millis(700));
    let outcome = tauri::async_runtime::block_on(screenshot_record::stop_region_record(
      app.clone(),
      app.state(),
    ))?;
    println!("VIDEO {}", outcome.ok_or("Missing recording")?.path);
  }
  Ok(())
}

#[test]
#[ignore = "Requires isolated 640x480 Xvfb, disposable HOME and a standalone Tauri event loop"]
fn recover_recording_toolbar() {
  let video = std::env::var("JEDI_TEST_XVFB_VIDEO").as_deref() == Ok("1");
  let monitor_id = if video {
    let display = std::env::var("DISPLAY").unwrap();
    let pid: u32 = std::env::var("JEDI_TEST_XVFB_PID")
      .unwrap()
      .parse()
      .unwrap();
    assert!(display.starts_with(':') && std::env::var_os("WAYLAND_DISPLAY").is_none());
    assert_eq!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("x11"));
    assert!(std::fs::read_link(format!("/proc/{pid}/exe"))
      .unwrap()
      .ends_with("Xvfb"));
    assert!(std::fs::read(format!("/proc/{pid}/cmdline"))
      .unwrap()
      .split(|&b| b == 0)
      .any(|arg| arg == display.as_bytes()));
    let monitor = xcap::Monitor::from_point(0, 0).unwrap();
    assert_eq!(
      (monitor.width().unwrap(), monitor.height().unwrap()),
      (640, 480)
    );
    monitor.id().unwrap()
  } else {
    1
  };
  let state = ScreenshotState::default();
  let file = tempfile::NamedTempFile::new().unwrap().into_temp_path();
  *state.session.lock().unwrap() = Some(CaptureSession {
    monitors: vec![MonitorFrame {
      monitor_id,
      index: 0,
      label: "screenshot-overlay-0".into(),
      frame_path: file.to_path_buf(),
      _frame_file: Arc::new(file),
      bounds: WindowRect {
        x: 0,
        y: 0,
        width: 640,
        height: 480,
      },
      width: 640,
      height: 480,
      scale: 1.,
      // begin_capture folds the font DPI into this; the synthetic session must too.
      web_scale: std::env::var("GDK_DPI_SCALE")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| *value > 0.)
        .unwrap_or(1.),
      window_targets: vec![],
    }],
    cursor: None,
    focus_index: 0,
  });
  let external_key = std::env::var("JEDI_TEST_XVFB_HOTKEY").as_deref() == Ok("1");
  if video && std::env::var_os("JEDI_TEST_OVERLAY").is_some() {
    *state.session.lock().unwrap() = None;
  }
  let mut builder = tauri::Builder::default().any_thread();
  if external_key {
    builder = builder.plugin(crate::capture_shortcut_plugin());
  }
  let app = builder
    .manage(state)
    .manage(if video {
      screenshot_record::RecordState::default()
    } else {
      screenshot_record::synthetic_recording((0, 0, 640, 480), (0, 0, 640, 480))
    })
    .invoke_handler(tauri::generate_handler![
      super::screenshot_frame_info,
      super::screenshot_cancel,
      screenshot_record::start_region_record,
      super::screenshot_toolbar_info,
      super::get_capture_hotkey,
      screenshot_record::hide_recording_controls,
      screenshot_record::toggle_region_record_pause
    ])
    .setup(move |app| {
      let handle = app.handle().clone();
      std::thread::spawn(move || {
        let result = recover(&handle, external_key, video);
        if let Err(error) = &result {
          eprintln!("{error}");
        }
        handle.exit(i32::from(result.is_err()));
      });
      Ok(())
    })
    .build(tauri::generate_context!())
    .unwrap();
  let status = app.run_return(|_, event| {
    if let tauri::RunEvent::ExitRequested {
      code: None, api, ..
    } = event
    {
      api.prevent_exit();
    }
  });
  assert_eq!(status, 0);
}
