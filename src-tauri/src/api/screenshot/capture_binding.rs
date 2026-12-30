use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct CaptureBinding {
  current: Mutex<String>,
  #[cfg(desktop)]
  changing: Mutex<()>,
}

impl CaptureBinding {
  #[cfg(all(test, target_os = "linux", feature = "custom-protocol"))]
  pub(super) fn simulate_binding(&self, key: &str) {
    *self.current.lock().unwrap() = key.to_string();
  }

  pub(crate) fn current(&self) -> String {
    self.current.lock().unwrap().clone()
  }

  #[cfg(desktop)]
  pub(crate) fn replace(&self, app: &tauri::AppHandle, accelerator: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
    // Registration can dispatch to the UI thread. Never block its event handler on this guard.
    let _guard = self.changing.try_lock().map_err(|_| "正在切换截图快捷键")?;
    let accelerator = accelerator.trim();
    if accelerator.is_empty() {
      return Err("快捷键不能为空".into());
    }
    let next = accelerator
      .parse::<Shortcut>()
      .map_err(|e| format!("快捷键格式无效：{e}"))?;
    let old = self.current().parse::<Shortcut>().ok();
    if old == Some(next) {
      return Ok(());
    }
    let keys = app.global_shortcut();
    if keys.is_registered(next) {
      return Err("该快捷键已由其他功能使用".into());
    }
    keys
      .register(next)
      .map_err(|e| format!("注册快捷键失败：{e}"))?;
    if let Some(old) = old {
      if let Err(error) = keys.unregister(old) {
        keys
          .unregister(next)
          .map_err(|rollback| format!("注销旧快捷键失败：{error}，撤销新快捷键失败：{rollback}"))?;
        return Err(format!("注销旧快捷键失败：{error}"));
      }
    }
    *self.current.lock().unwrap() = accelerator.to_string();
    Ok(())
  }
}
