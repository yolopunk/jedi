use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct WindowRect {
  pub(super) x: i32,
  pub(super) y: i32,
  pub(super) width: u32,
  pub(super) height: u32,
}

impl WindowRect {
  /// 与显示器相交，并转成该显示器左上角为原点的坐标。
  pub(super) fn on_monitor(self, monitor: Self) -> Option<Self> {
    let left = i64::from(self.x.max(monitor.x));
    let top = i64::from(self.y.max(monitor.y));
    let right = (i64::from(self.x) + i64::from(self.width))
      .min(i64::from(monitor.x) + i64::from(monitor.width));
    let bottom = (i64::from(self.y) + i64::from(self.height))
      .min(i64::from(monitor.y) + i64::from(monitor.height));
    (right > left && bottom > top).then(|| Self {
      x: (left - i64::from(monitor.x)) as i32,
      y: (top - i64::from(monitor.y)) as i32,
      width: (right - left) as u32,
      height: (bottom - top) as u32,
    })
  }
}

/// Apply the OS exclusion used by the capture toolbar and overlay windows.
#[cfg(windows)]
pub(crate) fn exclude_window(hwnd: windows_sys::Win32::Foundation::HWND) -> std::io::Result<()> {
  use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
  };
  // SAFETY: Windows validates the opaque window handle and its process ownership.
  if unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } == 0 {
    return Err(std::io::Error::last_os_error());
  }
  Ok(())
}

pub(crate) const CHANGED: &str = "显示器已改变，请重新框选";

/// Desktop coordinates may be logical points. The crop always uses frozen image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CaptureTarget {
  pub(super) id: u32,
  pub(super) bounds: WindowRect,
  pub(super) pixels: (u32, u32),
}

impl CaptureTarget {
  pub(crate) fn geometry(self) -> (i32, i32, u32, u32) {
    (self.bounds.x, self.bounds.y, self.pixels.0, self.pixels.1)
  }

  fn matches(self, monitor: &xcap::Monitor) -> bool {
    let identity = || {
      Some((
        monitor.id().ok()?,
        WindowRect {
          x: monitor.x().ok()?,
          y: monitor.y().ok()?,
          width: monitor.width().ok()?,
          height: monitor.height().ok()?,
        },
      ))
    };
    self.accepts(identity())
  }

  fn accepts(self, identity: Option<(u32, WindowRect)>) -> bool {
    identity == Some((self.id, self.bounds))
  }

  pub(crate) fn resolve(self) -> Result<xcap::Monitor, String> {
    xcap::Monitor::all()
      .map_err(|e| e.to_string())?
      .into_iter()
      .find(|m| self.matches(m))
      .ok_or_else(|| CHANGED.into())
  }

  fn contains(self, x: u32, y: u32, w: u32, h: u32) -> bool {
    w > 0
      && h > 0
      && x.checked_add(w).is_some_and(|r| r <= self.pixels.0)
      && y.checked_add(h).is_some_and(|b| b <= self.pixels.1)
  }

  pub(crate) fn capture(
    self,
    monitor: &xcap::Monitor,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
  ) -> Result<image::RgbaImage, String> {
    if !self.contains(x, y, w, h) || !self.matches(monitor) {
      return Err(CHANGED.into());
    }
    #[cfg(windows)]
    let region = {
      if self.pixels != (self.bounds.width, self.bounds.height) {
        return Err(CHANGED.into());
      }
      monitor
        .capture_region(x, y, w, h)
        .map_err(|e| e.to_string())?
    };
    #[cfg(not(windows))]
    let region = {
      let frame = monitor.capture_image().map_err(|e| e.to_string())?;
      if frame.dimensions() != self.pixels {
        return Err(CHANGED.into());
      }
      image::imageops::crop_imm(&frame, x, y, w, h).to_image()
    };
    if region.dimensions() != (w, h) || !self.matches(monitor) {
      return Err(CHANGED.into());
    }
    Ok(region)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  const TARGET: CaptureTarget = CaptureTarget {
    id: 7,
    bounds: WindowRect {
      x: -1280,
      y: 100,
      width: 1280,
      height: 720,
    },
    pixels: (2560, 1440),
  };

  #[test]
  fn rejects_replaced_moved_resized_or_unreadable_monitor() {
    let original = TARGET.bounds;
    assert!(TARGET.accepts(Some((7, original))));
    assert!(!TARGET.accepts(Some((8, original))));
    assert!(!TARGET.accepts(Some((7, WindowRect { x: 0, ..original }))));
    assert!(!TARGET.accepts(Some((
      7,
      WindowRect {
        width: 1920,
        ..original
      }
    ))));
    assert!(!TARGET.accepts(None));
  }

  #[test]
  fn region_uses_frozen_pixels_and_rejects_overflow() {
    assert!(TARGET.contains(2500, 1400, 60, 40));
    assert!(!TARGET.contains(2500, 1400, 61, 40));
    assert!(!TARGET.contains(0, 0, 0, 40));
    assert!(!TARGET.contains(u32::MAX, 0, 2, 40));
    assert!(!TARGET.contains(0, u32::MAX, 1, 40));
  }
}
