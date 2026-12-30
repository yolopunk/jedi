//! Opt-in only, for a private 640x480 Xvfb with a solid green root window.
use super::capture_target::{CaptureTarget, WindowRect};
use super::encoder::{self, RecordClock};
use std::sync::{
  atomic::{AtomicBool, AtomicUsize, Ordering},
  Mutex,
};

pub(super) fn enabled() -> bool {
  std::env::var_os("JEDI_TEST_XVFB_PID").is_some()
}

pub(super) fn record(
  stop: &AtomicBool,
  clock: &Mutex<RecordClock>,
  frames: &AtomicUsize,
) -> Result<encoder::Recording, String> {
  let pid = std::env::var("JEDI_TEST_XVFB_PID")
    .unwrap_or_default()
    .parse::<u32>()
    .map_err(|e| e.to_string())?;
  let display = std::env::var("DISPLAY").map_err(|e| e.to_string())?;
  let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).map_err(|e| e.to_string())?;
  let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map_err(|e| e.to_string())?;
  if !exe.ends_with("Xvfb")
    || !display.starts_with(':')
    || !cmd.split(|&b| b == 0).any(|arg| arg == display.as_bytes())
    || std::env::var_os("WAYLAND_DISPLAY").is_some()
    || std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("x11")
  {
    return Err("Expected private Xvfb".into());
  }
  let monitor = xcap::Monitor::from_point(0, 0).map_err(|e| e.to_string())?;
  let target = CaptureTarget {
    id: monitor.id().map_err(|e| e.to_string())?,
    bounds: WindowRect {
      x: 0,
      y: 0,
      width: 640,
      height: 480,
    },
    pixels: (640, 480),
  };
  let monitor = target.resolve()?;
  let mut captured = 0;
  let recording = encoder::record_with_progress(
    320,
    480,
    encoder::clamp_fps(Some(24)),
    stop,
    clock,
    || {
      let image = target.capture(&monitor, 0, 0, 320, 480)?;
      if !image.pixels().all(|p| green(&p.0)) {
        return Err("Non-green pixel in raw Xvfb selection".into());
      }
      captured += 1;
      Ok(image)
    },
    || {
      frames.fetch_add(1, Ordering::SeqCst);
    },
  )?;
  println!(
    "Xvfb captured={captured} accepted={}",
    frames.load(Ordering::SeqCst)
  );
  Ok(recording)
}

fn green(p: &[u8]) -> bool {
  p[0] < 20 && p[1] > 235 && p[2] < 20
}

pub(super) fn verify(path: &std::path::Path, count: usize) -> Result<(), String> {
  let output = std::process::Command::new("ffmpeg")
    .args(["-nostdin", "-v", "error", "-i"])
    .arg(path)
    .args([
      "-fps_mode",
      "passthrough",
      "-pix_fmt",
      "rgb24",
      "-f",
      "rawvideo",
      "pipe:1",
    ])
    .output()
    .map_err(|e| e.to_string())?;
  if !output.status.success()
    || count == 0
    || output.stdout.len() != count * 320 * 480 * 3
    || !output.stdout.chunks_exact(3).all(green)
  {
    return Err(format!(
      "MP4 pixel check failed, bytes={}, {}",
      output.stdout.len(),
      String::from_utf8_lossy(&output.stderr)
    ));
  }
  println!("PASS decoded {count} Xvfb frames, 320x480 green selection, no toolbar pixels");
  Ok(())
}
