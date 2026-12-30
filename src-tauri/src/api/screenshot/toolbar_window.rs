use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder, Wry};

// Some X11 window managers replace the requested coordinates on first map.
#[cfg(target_os = "linux")]
pub(crate) fn show_at(
  window: &tauri::WebviewWindow,
  position: tauri::Position,
) -> tauri::Result<()> {
  window.show()?;
  window.set_position(position)
}

/// `width` is the design width in CSS pixels; `css_ratio` converts one CSS pixel
/// into the window system's logical units and is 1 wherever both scales agree.
pub(crate) fn builder<'a>(
  app: &'a AppHandle,
  label: &str,
  width: f64,
  css_ratio: f64,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
  let (width, height) = (width * css_ratio, 64.0 * css_ratio);
  let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App("screenshot-toolbar".into()))
    .title("Jedi Capture")
    .visible(false)
    .decorations(false)
    .resizable(cfg!(target_os = "linux"))
    .minimizable(false)
    .maximizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .shadow(false)
    .transparent(true)
    .focused(true)
    .inner_size(width, height);
  // GTK can grow non-resizable windows to the natural WebKit height after mapping.
  #[cfg(target_os = "linux")]
  let builder = builder
    .min_inner_size(width, height)
    .max_inner_size(width, height);
  builder
}
