//! Run explicitly on Windows. No key injection or capture callbacks.
#[cfg(windows)]
#[path = "../src/api/screenshot/capture_binding.rs"]
mod capture_binding;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  let app = tauri::Builder::default()
    .plugin(tauri_plugin_global_shortcut::Builder::new().build())
    .build(tauri::generate_context!())?;
  check(app.handle()).map_err(Into::into)
}

#[cfg(not(windows))]
fn main() {
  eprintln!("Requires Windows");
  std::process::exit(2);
}

#[cfg(windows)]
fn check(app: &tauri::AppHandle) -> Result<(), String> {
  use tauri_plugin_global_shortcut::GlobalShortcutExt;
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_F23, VK_F24,
  };
  const A: &str = "Ctrl+Alt+Shift+F23";
  const B: &str = "Ctrl+Alt+Shift+F24";
  // The probe uses a thread-owned registration independent of the Tauri plugin.
  struct Reservation(i32);
  impl Drop for Reservation {
    fn drop(&mut self) {
      // SAFETY: constructed only for a successful registration on this thread.
      unsafe {
        UnregisterHotKey(std::ptr::null_mut(), self.0);
      }
    }
  }
  fn reserve(key: u16) -> Result<Reservation, std::io::Error> {
    let id = 0x4300 + i32::from(key);
    // SAFETY: null HWND targets only this thread, and each probe key has a distinct ID.
    if unsafe {
      RegisterHotKey(
        std::ptr::null_mut(),
        id,
        MOD_ALT | MOD_CONTROL | MOD_SHIFT,
        key.into(),
      )
    } == 0
    {
      return Err(std::io::Error::last_os_error());
    }
    Ok(Reservation(id))
  }

  let binding = capture_binding::CaptureBinding::default();
  let blocked = reserve(VK_F24).map_err(|e| format!("Cannot reserve {B}: {e}"))?;
  binding.replace(app, A)?;
  binding.replace(app, A)?;
  assert!(binding.replace(app, B).is_err());
  assert_eq!(binding.current(), A);
  assert_eq!(
    reserve(VK_F23).err().and_then(|e| e.raw_os_error()),
    Some(1409)
  );
  println!("PASS conflict retained {A}");
  drop(blocked);
  let keys = app.global_shortcut();
  keys.register(B).map_err(|e| e.to_string())?;
  assert!(binding.replace(app, B).is_err());
  assert_eq!(binding.current(), A);
  assert!(keys.is_registered(B));
  keys.unregister(B).map_err(|e| e.to_string())?;
  println!("PASS binding owned by another feature preserved");
  binding.replace(app, B)?;
  assert_eq!(binding.current(), B);
  let released = reserve(VK_F23).map_err(|e| e.to_string())?;
  assert_eq!(
    reserve(VK_F24).err().and_then(|e| e.raw_os_error()),
    Some(1409)
  );
  println!("PASS replacement released {A} and holds {B}");
  app
    .global_shortcut()
    .unregister(B)
    .map_err(|e| e.to_string())?;
  let _last = reserve(VK_F24).map_err(|e| e.to_string())?;
  drop(released);
  println!("PASS both test bindings available again");
  Ok(())
}
