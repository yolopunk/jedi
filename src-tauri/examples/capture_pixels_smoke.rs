//! Explicit Windows desktop test. Briefly shows two non-activating test rectangles.
//! Captures only their interior with the production region reader. No image is saved.
#[cfg(not(windows))]
fn main() {
  eprintln!("Requires Windows");
  std::process::exit(2);
}

#[cfg(windows)]
#[path = "../src/api/screenshot/capture_target.rs"]
mod capture_target;
#[cfg(windows)]
#[path = "support/tile.rs"]
mod tile;
#[cfg(windows)]
use capture_target::WindowRect;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use capture_target::CaptureTarget;
  use tile::tile;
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
  if bounds.width < 256 || bounds.height < 256 {
    return Err("Test display too small".into());
  }
  let target = CaptureTarget {
    id: monitor.id()?,
    bounds,
    pixels: (bounds.width, bounds.height),
  };
  let monitor = target.resolve()?;
  let (mx, my, w, h) = target.geometry();
  let (x, y) = (mx + (w / 2) as i32, my + (h / 2) as i32);
  let white = tile(x - 64, y - 64, 128, 6)?; // SS_WHITERECT
  let black = tile(x - 16, y - 16, 32, 4)?; // SS_BLACKRECT
  let crop = WindowRect {
    x: x - 32,
    y: y - 32,
    width: 64,
    height: 64,
  }
  .on_monitor(bounds)
  .ok_or("missing crop")?;
  let capture = || -> Result<_, Box<dyn std::error::Error>> {
    // SAFETY: all windows remain alive for the duration of this synchronous check.
    unsafe {
      std::thread::sleep(std::time::Duration::from_millis(100));
      if DwmFlush() < 0 {
        return Err("Cannot synchronize desktop compositor".into());
      }
      for (dx, dy) in [(-32, -32), (31, -32), (-32, 31), (31, 31), (0, 0)] {
        let expected = if dx == 0 { black.0 } else { white.0 };
        if WindowFromPoint(POINT {
          x: x + dx,
          y: y + dy,
        }) != expected
        {
          return Err("Fixture obscured or moved, capture skipped".into());
        }
      }
    }
    Ok(target.capture(
      &monitor,
      crop.x as u32,
      crop.y as u32,
      crop.width,
      crop.height,
    )?)
  };
  let before = capture()?;
  for (x, y, pixel) in before.enumerate_pixels() {
    let dark = (16..48).contains(&x) && (16..48).contains(&y);
    if !pixel.0[..3]
      .iter()
      .all(|&c| if dark { c < 12 } else { c > 243 })
    {
      return Err(
        format!(
          "Mismatch at {x},{y} dark={} white={} other={}",
          before.pixels().filter(|p| p.0[0] < 12).count(),
          before.pixels().filter(|p| p.0[0] > 243).count(),
          before
            .pixels()
            .filter(|p| (12..=243).contains(&p.0[0]))
            .count()
        )
        .into(),
      );
    }
  }
  println!("PASS 64x64 physical crop with exact 32x32 occluder");
  capture_target::exclude_window(black.0)?;
  let after = capture()?;
  if !after.pixels().all(|p| p.0[..3].iter().all(|&c| c > 243)) {
    return Err("Excluded overlay still present".into());
  }
  println!("PASS capture exclusion restored all 4096 background pixels");
  Ok(())
}
