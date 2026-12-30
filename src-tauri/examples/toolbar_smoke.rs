//! Run after building dist. Uses a temporary WebView profile and in-memory recording state.
#[cfg(not(all(any(windows, target_os = "linux"), feature = "custom-protocol")))]
fn main() {
  eprintln!("Requires Windows or Linux and --features custom-protocol");
  std::process::exit(2);
}
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[allow(dead_code)]
#[path = "../src/api/screenshot/capture_target.rs"]
mod capture_target;
#[cfg(all(target_os = "linux", feature = "custom-protocol"))]
#[path = "support/xvfb_video.rs"]
mod xvfb_video;
#[cfg(all(windows, feature = "custom-protocol"))]
use capture_target::WindowRect;
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[path = "../src/api/screenshot_record/encoder.rs"]
mod encoder;
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[path = "../src/api/screenshot/gallery.rs"]
mod gallery;
#[cfg(all(windows, feature = "custom-protocol"))]
#[path = "../src/api/screenshot/record_frame.rs"]
mod record_frame;
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[path = "support/recording.rs"]
mod recording;
#[cfg(all(windows, feature = "custom-protocol"))]
#[path = "support/tile.rs"]
mod tile;
#[cfg(all(target_os = "linux", feature = "custom-protocol"))]
#[path = "../src/api/screenshot/toolbar_position.rs"]
mod toolbar_position;
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[path = "../src/api/screenshot/toolbar_window.rs"]
mod toolbar_window;

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use tauri::Manager;
  let temp = tempfile::tempdir()?;
  let dir = temp.path().to_owned();
  let app = tauri::Builder::default()
    .manage(recording::Session::default())
    .manage(temp.path().join("fixture.mp4"))
    .invoke_handler(tauri::generate_handler![
      screenshot_toolbar_info,
      toggle_region_record_pause,
      stop_region_record,
      list_screenshots
    ])
    .setup(move |app| {
      let (gallery_tx, gallery_rx) = std::sync::mpsc::channel();
      let main =
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("screenshot".into()))
          .visible(cfg!(target_os = "linux"))
          .inner_size(1200., 768.)
          .data_directory(dir.clone())
          .on_document_title_changed(move |_, text| {
            let _ = gallery_tx.send(text);
          })
          .build()?;
      let (tx, rx) = std::sync::mpsc::channel();
      #[cfg(windows)]
      let width = 480.;
      #[cfg(target_os = "linux")]
      let width = {
        let display = main.current_monitor()?.ok_or("Missing display")?;
        let (w, h) = (
          f64::from(display.size().width),
          f64::from(display.size().height),
        );
        toolbar_position::layout((w, h), (0., 0., w / 2., h), display.scale_factor(), true).2
      };
      // Runs at the window system's scale only; font DPI variants go through the
      // fullscreen recovery test instead.
      let window = toolbar_window::builder(app.handle(), "screenshot-toolbar", width, 1.0)
        .focused(false)
        .data_directory(dir)
        .on_document_title_changed(move |_, text| {
          let _ = tx.send(text);
        })
        .build()?;
      std::thread::spawn(move || {
        let status = match check_gallery(&main, gallery_rx, &window, rx) {
          Ok(()) => 0,
          Err(e) => {
            eprintln!("FAIL {e}");
            1
          }
        };
        window.app_handle().exit(status);
      });
      Ok(())
    })
    .build(tauri::generate_context!())?;
  let code = app.run_return(|_, _| {});
  drop(temp);
  std::process::exit(code)
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn screenshot_toolbar_info(session: tauri::State<'_, recording::Session>) -> serde_json::Value {
  let (elapsed, paused) = session.snapshot();
  serde_json::json!({"mode":"record","elapsedMs":elapsed.as_millis(),"frameCount":0,"maxDurationMs":600000,"startedAtMs":0,"paused":paused})
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
fn toggle_region_record_pause(
  session: tauri::State<'_, recording::Session>,
) -> Result<bool, String> {
  session.toggle()
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
async fn stop_region_record(
  app: tauri::AppHandle,
  session: tauri::State<'_, recording::Session>,
  path: tauri::State<'_, std::path::PathBuf>,
) -> Result<serde_json::Value, String> {
  let result = session.finish(path.inner().clone());
  if let Ok(path) = &result {
    gallery::notify_saved(&app, path);
  }
  *session.result.lock().unwrap() = Some(result.clone());
  result.map(|path| serde_json::json!({"path":path}))
}

#[cfg(all(windows, feature = "custom-protocol"))]
fn check(
  window: &tauri::WebviewWindow,
  rx: std::sync::mpsc::Receiver<String>,
) -> Result<(), Box<dyn std::error::Error>> {
  use capture_target::{CaptureTarget, WindowRect};
  use std::{thread::sleep, time::Duration};
  use windows_sys::Win32::{
    Foundation::POINT, Graphics::Dwm::DwmFlush, UI::WindowsAndMessaging::WindowFromPoint,
  };
  let monitor = xcap::Monitor::from_point(0, 0)?;
  let bounds = WindowRect {
    x: monitor.x()?,
    y: monitor.y()?,
    width: monitor.width()?,
    height: monitor.height()?,
  };
  let target = CaptureTarget {
    id: monitor.id()?,
    bounds,
    pixels: (bounds.width, bounds.height),
  };
  let monitor = target.resolve()?;
  let (mx, my, w, h) = target.geometry();
  let (x, y) = (mx + (w / 2) as i32, my + (h / 2) as i32);
  let size = window.inner_size()?;
  if size.width > w || size.height + 192 > h || size.height + 192 > w {
    return Err("Display too small".into());
  }
  window.set_position(tauri::PhysicalPosition::new(
    x - size.width as i32 / 2,
    y - size.height as i32 / 2,
  ))?;
  let half = size.height as i32 / 2 + 96;
  let white = tile::tile(x - half, y - half, 2 * half, 6)?;
  let crop = WindowRect {
    x: x - 24,
    y: y - 8,
    width: 48,
    height: 16,
  }
  .on_monitor(bounds)
  .ok_or("Invalid crop")?;
  let sample = || -> Result<usize, Box<dyn std::error::Error>> {
    sleep(Duration::from_millis(180));
    // Check the backing test tile outside the toolbar before reading only its center.
    unsafe {
      if DwmFlush() < 0 {
        return Err("Compositor unavailable".into());
      }
      for dx in [-28, 28] {
        for dy in [12 - half, half - 12] {
          if WindowFromPoint(POINT {
            x: x + dx,
            y: y + dy,
          }) != white.0
          {
            return Err(
              format!(
                "Test backing obscured at {dx},{dy} size={size:?} shown={}",
                window.is_visible()?
              )
              .into(),
            );
          }
        }
      }
    }
    let image = target.capture(&monitor, crop.x as u32, crop.y as u32, 48, 16)?;
    Ok(
      image
        .pixels()
        .filter(|p| p.0[..3].iter().all(|v| *v > 243))
        .count(),
    )
  };
  if sample()? != 768 {
    return Err("Invalid white baseline".into());
  }
  println!("PASS white baseline {size:?}");
  check_controls(
    window,
    rx,
    || window.show(),
    |i, paused| {
      if i == 0 {
        let visible = 768 - sample()?;
        if visible < 200 {
          return Err(format!("Toolbar not visible, only {visible} nonwhite pixels").into());
        }
        println!("PASS visible production toolbar {visible}/768");
        capture_target::exclude_window(window.hwnd()?.0 as _)?;
      }
      if sample()? != 768 {
        return Err("Toolbar in captured region".into());
      }
      println!("PASS excluded toolbar stage={i} paused={paused}");
      Ok(())
    },
  )?;
  check_edge(window, target, &monitor)
}

#[cfg(all(target_os = "linux", feature = "custom-protocol"))]
fn check(
  window: &tauri::WebviewWindow,
  rx: std::sync::mpsc::Receiver<String>,
) -> Result<(), Box<dyn std::error::Error>> {
  if !xvfb_video::enabled() {
    println!("Linux: synthetic frames only, capture exclusion untested");
  }
  let monitor = window.current_monitor()?.ok_or("Missing display")?;
  let origin = monitor.position();
  let size = monitor.size();
  let scale = monitor.scale_factor();
  let width = f64::from(size.width);
  let height = f64::from(size.height);
  let selection = (0., 0., width / 2., height);
  let (x, y, expected, _) = toolbar_position::layout((width, height), selection, scale, true);
  let position =
    tauri::PhysicalPosition::new(origin.x + x.round() as i32, origin.y + y.round() as i32);
  window.set_position(position)?;
  check_controls(
    window,
    rx,
    || toolbar_window::show_at(window, position.into()),
    |_, _| {
      let pos = window.inner_position()?;
      let bar = window.inner_size()?;
      if bar.to_logical::<u32>(scale) != tauri::LogicalSize::new(expected as u32, 64) {
        return Err(format!("Unexpected mapped toolbar size {bar:?}").into());
      }
      let left = f64::from(pos.x - origin.x);
      let top = f64::from(pos.y - origin.y);
      if left < selection.2
        || left + f64::from(bar.width) > width
        || top < 0.
        || top + f64::from(bar.height) > height
      {
        return Err(
          format!("Toolbar overlaps selection or leaves display: {pos:?} {bar:?}").into(),
        );
      }
      println!("PASS toolbar outside full-height selection {pos:?} {bar:?}");
      Ok(())
    },
  )
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_controls(
  window: &tauri::WebviewWindow,
  rx: std::sync::mpsc::Receiver<String>,
  show: impl FnOnce() -> tauri::Result<()>,
  inspect: impl Fn(usize, bool) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
  use std::{sync::atomic::Ordering, thread::sleep, time::Duration};
  use tauri::Manager;
  let session = window.state::<recording::Session>();
  session.start();
  show()?;
  for (i, paused) in [false, true, false].into_iter().enumerate() {
    if i > 0 {
      window.eval("document.querySelector('.cb-tonal').click()")?;
    }
    let mut ok = false;
    for _ in 0..40 {
      window.eval(format!("if(document.querySelector('.rec-dot') && !!document.querySelector('.rec-dot.paused')==={paused}) document.title='stage-{i}'"))?;
      if rx
        .recv_timeout(Duration::from_millis(120))
        .is_ok_and(|s| s == format!("stage-{i}"))
        && session.snapshot().1 == paused
      {
        ok = true;
        break;
      }
    }
    if !ok {
      return Err(format!("Missing toolbar state {i}").into());
    }
    if !window.is_visible()? {
      return Err("Toolbar disappeared before capture".into());
    }
    if i == 0 {
      // The hidden Win32 client area can temporarily include non-client insets.
      // Check the final WebView viewport after the frameless window is displayed.
      window.eval(
        r#"const bar = document.querySelector('.ctrl-bar').getBoundingClientRect();
        const controls = [...document.querySelectorAll('.ctrl-bar button')];
        document.title = [240,480].includes(innerWidth) && innerHeight === 64 &&
          document.querySelector('.rec-elapsed').offsetWidth > 0 &&
          controls.length === 2 && controls.every(b => b.getAttribute('aria-label') && b.offsetWidth >= 32) &&
          bar.left >= 0 && bar.top >= 0 && bar.right <= innerWidth && bar.bottom <= innerHeight
          ? 'layout-ok' : 'layout-clipped'"#,
      )?;
      if rx.recv_timeout(Duration::from_secs(2))? != "layout-ok" {
        return Err("Toolbar viewport or layout mismatch".into());
      }
      println!("PASS toolbar fits viewport with timer and named controls");
    }
    inspect(i, paused)?;
    println!("PASS toolbar stage={i} paused={paused}");
    if paused {
      let count = session.frames.load(Ordering::SeqCst);
      sleep(Duration::from_millis(650));
      if count != session.frames.load(Ordering::SeqCst) {
        return Err("Frames added during pause".into());
      }
      println!("PASS paused frame count {count}");
    } else {
      sleep(Duration::from_millis(250));
    }
  }
  window.eval("document.querySelector('.cb-stop').click()")?;
  for _ in 0..100 {
    if let Some(result) = session.result.lock().unwrap().take() {
      result?;
      return Ok(());
    }
    sleep(Duration::from_millis(50));
  }
  Err("Stop button did not finalize recording".into())
}

#[cfg(all(windows, feature = "custom-protocol"))]
fn check_edge(
  owner: &tauri::WebviewWindow,
  target: capture_target::CaptureTarget,
  monitor: &xcap::Monitor,
) -> Result<(), Box<dyn std::error::Error>> {
  use std::time::Duration;
  use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Dwm::DwmFlush,
    UI::WindowsAndMessaging::{
      GetWindowDisplayAffinity, GetWindowRect, IsWindowVisible, WindowFromPoint,
      WDA_EXCLUDEFROMCAPTURE,
    },
  };
  let geometry = target.geometry();
  let (x, y, _, _) = geometry;
  let white = tile::tile(x, y, 128, 6)?;
  let read = || -> Result<_, Box<dyn std::error::Error>> {
    std::thread::sleep(Duration::from_millis(180));
    // Only the test tile may be behind the transparent frame.
    unsafe {
      if DwmFlush() < 0 {
        return Err("Cannot synchronize frame".into());
      }
      for dx in [0, 32, 63] {
        for dy in [0, 32, 63] {
          if WindowFromPoint(POINT {
            x: x + dx,
            y: y + dy,
          }) != white.0
          {
            return Err("Edge fixture obscured".into());
          }
        }
      }
    }
    Ok(target.capture(monitor, 0, 0, 64, 64)?)
  };
  let baseline = read()?;
  if !baseline.pixels().all(|p| p.0[..3].iter().all(|v| *v > 243)) {
    return Err("Unexpected edge baseline".into());
  }
  let (tx, rx) = std::sync::mpsc::channel();
  let window = owner.clone();
  owner.run_on_main_thread(move || {
    let result = record_frame::show(&window, geometry, (0, 0, 64, 64)).map(|hwnd| hwnd as usize);
    let _ = tx.send(result);
  })?;
  let frame = rx.recv_timeout(Duration::from_secs(4))?? as windows_sys::Win32::Foundation::HWND;
  owner.hide()?;
  let after = read()?;
  // The owner stays alive until the test exits. Only query our own frame.
  unsafe {
    let mut affinity = 0;
    let mut rect: RECT = std::mem::zeroed();
    if IsWindowVisible(frame) == 0
      || GetWindowRect(frame, &mut rect) == 0
      || rect.left != x
      || rect.top != y
      || rect.right <= x + 64
      || rect.bottom <= y + 64
      || GetWindowDisplayAffinity(frame, &mut affinity) == 0
      || affinity != WDA_EXCLUDEFROMCAPTURE
    {
      return Err(format!("Invalid edge frame visibility, bounds or affinity: {affinity}").into());
    }
  }
  if after != baseline {
    return Err("Border leaked into edge region".into());
  }
  println!("PASS visible native recording border, hidden owner, 4096 unchanged edge pixels");
  Ok(())
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
static READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
static RELEASE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
#[tauri::command]
async fn list_screenshots(
  path: tauri::State<'_, std::path::PathBuf>,
) -> Result<Vec<gallery::ScreenshotItem>, String> {
  use std::sync::atomic::Ordering;
  let root = path.parent().ok_or("Missing gallery root")?;
  let snapshot = gallery::recent(root, &root.join("legacy"))?;
  if READS.fetch_add(1, Ordering::SeqCst) == 0 {
    for _ in 0..500 {
      if RELEASE.load(Ordering::SeqCst) {
        return Ok(snapshot);
      }
      tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    return Err("Fixture timed out".into());
  }
  Ok(snapshot)
}

#[cfg(all(any(windows, target_os = "linux"), feature = "custom-protocol"))]
fn check_gallery(
  main: &tauri::WebviewWindow,
  messages: std::sync::mpsc::Receiver<String>,
  toolbar: &tauri::WebviewWindow,
  rx: std::sync::mpsc::Receiver<String>,
) -> Result<(), Box<dyn std::error::Error>> {
  use std::{sync::atomic::Ordering, time::Duration};
  for _ in 0..100 {
    if READS.load(Ordering::SeqCst) > 0 {
      break;
    }
    std::thread::sleep(Duration::from_millis(80));
  }
  if READS.load(Ordering::SeqCst) != 1 {
    return Err("Expected one pending initial gallery read".into());
  }
  #[cfg(target_os = "linux")]
  if xvfb_video::enabled() {
    main.hide()?;
    std::thread::sleep(Duration::from_millis(400));
  }
  check(toolbar, rx)?;
  #[cfg(target_os = "linux")]
  if xvfb_video::enabled() {
    main.show()?;
  }
  for marker in ["saved", "refreshed"] {
    let mut ok = false;
    for _ in 0..30 {
      main.eval(if marker=="saved" {
        "if(document.querySelector('.saved-feedback .open-video')) document.title='saved'"
      } else {
        r#"if(document.querySelectorAll('.capture-open[aria-label="fixture.mp4"] .thumb-video').length===1) document.title='refreshed'"#
      })?;
      if messages
        .recv_timeout(Duration::from_millis(80))
        .is_ok_and(|value| value == marker)
      {
        ok = true;
        break;
      }
    }
    if !ok {
      return Err(
        format!(
          "Missing gallery state {marker}, reads={}",
          READS.load(Ordering::SeqCst)
        )
        .into(),
      );
    }
    RELEASE.store(true, Ordering::SeqCst);
  }
  println!("PASS main gallery refreshed after stale initial read");
  Ok(())
}
