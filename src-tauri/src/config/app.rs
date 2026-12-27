use crate::api::app::get_app_info;
use std::sync::Mutex;
use sysinfo::System;
use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager};

// Windows/Linux 托盘和任务栏共用同一份主题图标。
const WINDOW_ICON_DARK: &[u8] = include_bytes!("../../icons/app-icon-dark-32.png");
const WINDOW_ICON_LIGHT: &[u8] = include_bytes!("../../icons/app-icon-light-32.png");

/// 托盘句柄缓存：主题切换命令运行时用它更新托盘图标
pub struct TrayState {
  pub tray: Mutex<Option<TrayIcon>>,
}

/// 按主题应用窗口/任务栏图标与托盘图标（Windows/Linux；macOS 托盘用模板图标不变）
pub fn apply_icon_variant(app: &AppHandle, dark: bool) {
  // macOS 托盘走模板图标，由系统按外观反色；窗口图标保持不变
  #[cfg(target_os = "macos")]
  {
    let _ = app;
    let _ = dark;
  }

  #[cfg(not(target_os = "macos"))]
  {
    let window_bytes: &[u8] = if dark {
      WINDOW_ICON_DARK
    } else {
      WINDOW_ICON_LIGHT
    };

    let window_icon = match Image::from_bytes(window_bytes) {
      Ok(icon) => icon,
      Err(e) => {
        eprintln!("set window icon failed: {}", e);
        return;
      }
    };

    if let Some(state) = app.try_state::<TrayState>() {
      if let Ok(guard) = state.tray.lock() {
        if let Some(tray) = guard.as_ref() {
          if let Err(e) = tray.set_icon(Some(window_icon.clone())) {
            eprintln!("set tray icon failed: {}", e);
          }
        }
      }
    }

    if let Some(window) = app.get_webview_window("main") {
      if let Err(e) = window.set_icon(window_icon) {
        eprintln!("set window icon failed: {}", e);
      }
    }
  }
}

pub fn load_tray_config(app: &App) {
  let nav_chat = match MenuItem::with_id(app, "nav_chat", "💬 AI Chat", true, None::<&str>) {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create nav_chat menu item: {}", e);
      return;
    }
  };

  let nav_hosts = match MenuItem::with_id(app, "nav_hosts", "🌐 Hosts", true, None::<&str>) {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create nav_hosts menu item: {}", e);
      return;
    }
  };

  let nav_wallpapers =
    match MenuItem::with_id(app, "nav_wallpapers", "🖼️ Wallpapers", true, None::<&str>) {
      Ok(item) => item,
      Err(e) => {
        eprintln!("failed to create nav_wallpapers menu item: {}", e);
        return;
      }
    };

  let nav_podcast = match MenuItem::with_id(app, "nav_podcast", "🎧 Podcast", true, None::<&str>)
  {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create nav_podcast menu item: {}", e);
      return;
    }
  };

  let nav_skills = match MenuItem::with_id(app, "nav_skills", "🧩 Skills", true, None::<&str>) {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create nav_skills menu item: {}", e);
      return;
    }
  };

  let screenshot_capture =
    match MenuItem::with_id(app, "screenshot_capture", "📷 截图", true, None::<&str>) {
      Ok(item) => item,
      Err(e) => {
        eprintln!("failed to create screenshot_capture menu item: {}", e);
        return;
      }
    };

  let separator = match PredefinedMenuItem::separator(app) {
    Ok(s) => s,
    Err(e) => {
      eprintln!("failed to create separator: {}", e);
      return;
    }
  };

  let show = match MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>) {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create show menu item: {}", e);
      return;
    }
  };

  let quit = match MenuItem::with_id(app, "quit", "退出", true, None::<&str>) {
    Ok(item) => item,
    Err(e) => {
      eprintln!("failed to create quit menu item: {}", e);
      return;
    }
  };

  let menu = match MenuBuilder::new(app)
    .items(&[
      &nav_chat,
      &nav_hosts,
      &nav_wallpapers,
      &nav_podcast,
      &nav_skills,
      &screenshot_capture,
      &separator,
      &show,
      &quit,
    ])
    .build()
  {
    Ok(menu) => menu,
    Err(e) => {
      eprintln!("failed to build menu: {}", e);
      return;
    }
  };

  let app_info = get_app_info().unwrap_or(crate::api::app::AppInfo {
    version: "0.0.0".to_string(),
    name: "Jedi".to_string(),
  });

  let os_name = System::name().unwrap_or_else(|| "Unknown".to_string());
  let os_version = System::os_version().unwrap_or_default();

  let tooltip = format!(
    "{} v{} - 运行于 {} {}",
    app_info.name, app_info.version, os_name, os_version
  );

  // 初次创建时与下方默认深色主题一致，macOS 保留系统模板。
  #[cfg(target_os = "macos")]
  let logo_bytes: &[u8] = include_bytes!("../../icons/tray-template.png");
  #[cfg(not(target_os = "macos"))]
  let logo_bytes = WINDOW_ICON_DARK;
  let icon = match Image::from_bytes(logo_bytes) {
    Ok(icon) => icon,
    Err(e) => {
      eprintln!("failed to load tray icon: {}", e);
      return;
    }
  };

  let tray = TrayIconBuilder::new()
    .menu(&menu)
    .icon(icon)
    .tooltip(&tooltip)
    .on_menu_event(move |app, event| match event.id.as_ref() {
      "show" => {
        if let Some(window) = app.get_webview_window("main") {
          let _ = window.show();
          let _ = window.set_focus();
        }
      }
      "quit" => {
        app.exit(-1);
      }
      "screenshot_capture" => {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
          if let Err(e) = crate::api::screenshot::begin_capture(app.clone()).await {
            eprintln!("screenshot begin failed: {}", e);
          }
        });
      }
      "nav_chat" | "nav_hosts" | "nav_wallpapers" | "nav_podcast" | "nav_skills" => {
        let route = match event.id.as_ref() {
          "nav_chat" => "/chat",
          "nav_hosts" => "/hosts",
          "nav_wallpapers" => "/wallpapers",
          "nav_podcast" => "/podcast",
          "nav_skills" => "/skills",
          _ => "",
        };
        if let Some(window) = app.get_webview_window("main") {
          let _ = window.show();
          let _ = window.set_focus();
          let _ = app.emit("tray-navigate", route);
        }
      }
      _ => {}
    })
    .on_tray_icon_event(|tray, event| {
      if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
      } = event
      {
        if let Some(window) = tray.app_handle().get_webview_window("main") {
          let _ = window.show();
          let _ = window.set_focus();
        }
      }
    })
    .icon_as_template(cfg!(target_os = "macos"))
    .build(app);

  match tray {
    Ok(tray) => {
      app.manage(TrayState {
        tray: Mutex::new(Some(tray)),
      });
      apply_icon_variant(&app.handle(), true);
    }
    Err(e) => {
      eprintln!("failed to build tray icon: {}", e);
    }
  }
}
