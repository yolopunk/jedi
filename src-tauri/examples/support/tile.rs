use std::ptr::{null, null_mut};
use windows_sys::Win32::{
  Foundation::HWND,
  Graphics::Gdi::{GetDC, PatBlt, ReleaseDC, UpdateWindow, BLACKNESS, WHITENESS},
  UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ShowWindow, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
  },
};

pub(super) struct Tile(pub(super) HWND);
impl Drop for Tile {
  fn drop(&mut self) {
    // SAFETY: tiles are owned by this thread and dropped once.
    unsafe {
      DestroyWindow(self.0);
    }
  }
}
pub(super) fn tile(x: i32, y: i32, size: i32, style: u32) -> std::io::Result<Tile> {
  // SAFETY: STATIC is a system class and neither pointer argument outlives the call.
  unsafe {
    let hwnd = CreateWindowExW(
      WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
      windows_sys::w!("STATIC"),
      null(),
      WS_POPUP | style | 0x100, // SS_NOTIFY enables hit testing for STATIC
      x,
      y,
      size,
      size,
      null_mut(),
      null_mut(),
      null_mut(),
      null(),
    );
    if hwnd.is_null() {
      return Err(std::io::Error::last_os_error());
    }
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    UpdateWindow(hwnd);
    let tile = Tile(hwnd);
    // Force literal black and white, independent of the Windows color scheme.
    let dc = GetDC(hwnd);
    if dc.is_null() {
      return Err(std::io::Error::last_os_error());
    }
    let ok = PatBlt(
      dc,
      0,
      0,
      size,
      size,
      if style == 4 { BLACKNESS } else { WHITENESS },
    );
    ReleaseDC(hwnd, dc);
    if ok == 0 {
      return Err(std::io::Error::last_os_error());
    }
    Ok(tile)
  }
}
