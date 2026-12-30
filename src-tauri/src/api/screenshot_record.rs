// 选区录屏：后台线程按 fps 捕获选区帧 → openh264 编码 H.264 → 纯 Rust mp4 封装
//
// 录制期间保留点击穿透的选区边框（Windows 使用排除出系统捕获的原生边框），
// 悬浮控制条提供「停止」；达到最长时长自动停止；窗口关闭/应用退出时通过
// stop 标志 + 完成信号限时收尾并产出文件（绝不 join，见 finish_record 注释）。

#[cfg(not(target_os = "windows"))]
use crate::api::screenshot::keep_selection_overlay;
#[cfg(target_os = "windows")]
use crate::api::screenshot::show_recording_frame;
use crate::api::screenshot::{
  clamp_crop_rect, screenshots_dir, session_target, show_toolbar, teardown_all,
  timestamped_filename, TOOLBAR_LABEL,
};
use serde::Serialize;
mod encoder;
use encoder::{clamp_fps, evenize, RecordClock, MAX_DURATION};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// OpenH264 不支持小于 16 像素的宽或高。
const MIN_RECORD_SIZE: u32 = 16;

/// 显示器几何：桌面坐标原点 + 物理像素宽高。
pub type MonitorGeometry = (i32, i32, u32, u32);
/// 选区：显示器帧内的物理像素坐标与宽高。
pub type CaptureRegion = (u32, u32, u32, u32);

pub struct RecordState {
  active: Mutex<Option<ActiveRecord>>,
}

#[cfg(all(test, target_os = "linux", feature = "custom-protocol"))]
pub(super) fn synthetic_recording(monitor: MonitorGeometry, region: CaptureRegion) -> RecordState {
  RecordState {
    active: Mutex::new(Some(ActiveRecord {
      hide_to_record: false,
      controls_hidden: false,
      stop: Arc::new(AtomicBool::new(false)),
      clock: Arc::new(Mutex::new(RecordClock::new(Instant::now()))),
      started_at_ms: 1,
      monitor,
      region,
      result: Arc::new(Mutex::new(None)),
      done: None,
    })),
  }
}

// None is an intentional cancellation before the first confirmed frame.
type RecordResult = Result<Option<RecordOutcome>, String>;
type ResultSlot = Arc<Mutex<Option<RecordResult>>>;

struct ActiveRecord {
  hide_to_record: bool,
  controls_hidden: bool,
  stop: Arc<AtomicBool>,
  clock: Arc<Mutex<RecordClock>>,
  /// 录制开始时刻（Unix 毫秒），悬浮条据此对表计时
  started_at_ms: u64,
  /// 显示器几何与选区：截图快捷键找回悬浮条时按原位置重新弹出
  monitor: MonitorGeometry,
  region: CaptureRegion,
  result: ResultSlot,
  /// 线程收尾信号：收尾方只做限时等待、绝不 join——
  /// 录制线程收尾前可能 emit_to（tauri tracing 下 eval_script 阻塞等主线程），
  /// join 会与其形成循环等待 → 停止命令挂死、会话残留、快捷键失灵。
  done: Option<std::sync::mpsc::Receiver<()>>,
}

impl Default for RecordState {
  fn default() -> Self {
    Self {
      active: Mutex::new(None),
    }
  }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RecordStartInfo {
  pub width: u32,
  pub height: u32,
  pub fps: u32,
  pub max_duration_ms: u64,
  pub started_at_ms: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RecordOutcome {
  pub path: String,
}

/// 最长时长、起始毫秒、有效毫秒、暂停状态、是否需要隐藏后再录制。
pub fn recording_snapshot(app: &AppHandle) -> Option<(u64, u64, u64, bool, bool)> {
  let state = app.state::<RecordState>();
  let guard = state.active.lock().unwrap();
  let rec = guard.as_ref()?;
  let (elapsed, paused) = rec.clock.lock().unwrap().snapshot(Instant::now());
  Some((
    MAX_DURATION.as_millis() as u64,
    rec.started_at_ms,
    elapsed.as_millis() as u64,
    paused,
    rec.hide_to_record,
  ))
}

/// 录屏进行中时返回其显示器几何与选区，供截图快捷键找回悬浮控制条。
pub fn recover_record_geometry(app: &AppHandle) -> Option<(MonitorGeometry, CaptureRegion)> {
  let state = app.state::<RecordState>();
  let mut guard = state.active.lock().unwrap();
  let rec = guard.as_mut()?;
  if rec.controls_hidden {
    let mut clock = rec.clock.lock().unwrap();
    let now = Instant::now();
    if !clock.snapshot(now).1 {
      clock.toggle(now);
    }
    rec.controls_hidden = false;
  }
  Some((rec.monitor, rec.region))
}

pub(super) fn requires_recovery_key(app: &AppHandle) -> bool {
  app
    .state::<RecordState>()
    .active
    .lock()
    .unwrap()
    .as_ref()
    .is_some_and(|r| r.controls_hidden || r.hide_to_record)
}

#[tauri::command]
pub async fn hide_recording_controls(
  window: tauri::WebviewWindow,
  app: AppHandle,
  accelerator: String,
) -> Result<(), String> {
  let shot = app.state::<crate::api::screenshot::ScreenshotState>();
  let _operation = shot.capture_operation.try_lock().map_err(|_| "busy")?;
  if window.label() != TOOLBAR_LABEL
    || accelerator.is_empty()
    || accelerator != crate::api::screenshot::current_capture_hotkey(&app)
  {
    return Err("shortcut_unavailable".into());
  }
  let state = app.state::<RecordState>();
  let resume = {
    let mut guard = state.active.lock().unwrap();
    let rec = guard.as_mut().ok_or("inactive")?;
    if rec.controls_hidden
      || rec.clock.lock().unwrap().snapshot(Instant::now()).1 != rec.hide_to_record
    {
      return Err("not_running".into());
    }
    rec.controls_hidden = true;
    rec.hide_to_record
  };
  if let Err(error) = window.hide() {
    if let Some(rec) = state.active.lock().unwrap().as_mut() {
      rec.controls_hidden = false;
    }
    return Err(error.to_string());
  }
  if resume {
    // GTK queues the unmap. Do not advance the clock while the toolbar is visible.
    if !matches!(window.is_visible(), Ok(false)) {
      if let Some(rec) = state.active.lock().unwrap().as_mut() {
        rec.controls_hidden = false;
      }
      let _ = window.show();
      return Err("toolbar_visible".into());
    }
    let guard = state.active.lock().unwrap();
    let rec = guard.as_ref().ok_or("inactive")?;
    rec.clock.lock().unwrap().toggle(Instant::now());
  }
  Ok(())
}

/// 录制线程主体：捕获 → 编码 → 封装，结果写回共享槽位。
/// 无人调用停止命令时，把收尾交给异步任务，避免录制线程等待自己退出。
fn record_thread(
  app: AppHandle,
  target: crate::api::screenshot::capture_target::CaptureTarget,
  x: u32,
  y: u32,
  width: u32,
  height: u32,
  fps: u32,
  stop: Arc<AtomicBool>,
  clock: Arc<Mutex<RecordClock>>,
  result: ResultSlot,
  done: std::sync::mpsc::Sender<()>,
) {
  let outcome = (|| -> RecordResult {
    let monitor = target.resolve()?;
    let recording = encoder::record(width, height, fps, &stop, &clock, || {
      target.capture(&monitor, x, y, width, height)
    })?;
    if clock.lock().unwrap().snapshot(Instant::now()).0.is_zero() {
      return Ok(None);
    }
    let dir = screenshots_dir(&app)?;
    let path = dir.join(timestamped_filename("Record_", "mp4"));
    let path = crate::api::screenshot::gallery::save_video(&path, |file| recording.write_to(file))?;
    Ok(Some(RecordOutcome {
      path: path.to_string_lossy().into_owned(),
    }))
  })();

  let failed = outcome.is_err();
  // 结果先入槽：收尾方（stop 命令 / 自动清理）拿到完成信号后总能读到结果。
  *result.lock().unwrap() = Some(outcome.clone());
  // 保存完成后由写入方通知图库，即使停止命令已超时也能刷新。
  // 先发送完成信号，避免窗口事件等待主线程时阻塞关停。
  let _ = done.send(());
  if let Ok(Some(saved)) = &outcome {
    crate::api::screenshot::gallery::notify_saved(&app, &saved.path);
  }
  // 仅后台自行失败时提示工具条，通知线程不能阻塞完成信号。
  if let Err(message) = outcome {
    let notify_app = app.clone();
    let notify_stop = stop.clone();
    std::thread::spawn(move || {
      if !notify_stop.load(Ordering::Acquire) {
        let _ = notify_app.emit_to(
          TOOLBAR_LABEL,
          "record-finished",
          &serde_json::json!({ "ok": false, "message": message }),
        );
      }
      let _ = notify_app.emit_to(
        "main",
        "screenshot-notice",
        &vec!["record_failed".to_string()],
      );
    });
  }
  if !stop.load(Ordering::Acquire) {
    tauri::async_runtime::spawn(async move {
      if failed {
        // 给已加载的悬浮条留出显示错误的时间；未加载时仍由这里收尾。
        tokio::time::sleep(Duration::from_millis(2500)).await;
      }
      let shot_state = app.state::<crate::api::screenshot::ScreenshotState>();
      let _operation = shot_state.capture_operation.lock().await;
      let _output = shot_state.capture_output.lock().await;
      let record = {
        let state = app.state::<RecordState>();
        let mut active = state.active.lock().unwrap();
        if !active
          .as_ref()
          .is_some_and(|record| Arc::ptr_eq(&record.stop, &stop))
        {
          return; // 用户已停止这次录制，不能清理新的会话。
        }
        active.take()
      };
      if let Some(record) = record {
        let _ = finish_record(&app, record).await;
      }
    });
  }
}

// ---- Tauri commands ----

/// 开始选区录制：准备覆盖窗与悬浮条，启动后台捕获编码线程。
#[tauri::command]
pub async fn start_region_record(
  app: AppHandle,
  state: State<'_, RecordState>,
  monitor_index: usize,
  x: i32,
  y: i32,
  width: u32,
  height: u32,
  fps: Option<u32>,
) -> Result<RecordStartInfo, String> {
  let shot_state = app.state::<crate::api::screenshot::ScreenshotState>();
  let _operation = shot_state
    .capture_operation
    .try_lock()
    .map_err(|_| "截图操作进行中")?;
  let _output = shot_state
    .capture_output
    .try_lock()
    .map_err(|_| "截图操作进行中")?;
  let target = session_target(&shot_state, monitor_index)?;
  let geometry = target.geometry();
  let (_, _, mw, mh) = geometry;
  let (rx, ry, rw, rh) = clamp_crop_rect(mw, mh, x, y, width, height);
  let w = evenize(rw);
  let h = evenize(rh);
  if w < MIN_RECORD_SIZE || h < MIN_RECORD_SIZE {
    return Err("录屏选区宽高至少需要 16 像素".into());
  }
  let fps = clamp_fps(fps);

  if state.active.lock().unwrap().is_some() {
    return Err("已有录制进行中".into());
  }

  let region = (rx, ry, w, h);
  let hide_to_record = cfg!(target_os = "linux")
    && std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("x11")
    && crate::api::screenshot::recording_toolbar_overlaps(&shot_state, monitor_index, region)?
    && !crate::api::screenshot::current_capture_hotkey(&app).is_empty();
  #[cfg(target_os = "windows")]
  show_recording_frame(&app, monitor_index, geometry, region).await?;
  #[cfg(not(target_os = "windows"))]
  keep_selection_overlay(&app, (!hide_to_record).then_some(monitor_index));

  let started_at_ms = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or_default();
  let stop = Arc::new(AtomicBool::new(false));
  let now = Instant::now();
  let mut timeline = RecordClock::new(now);
  if hide_to_record {
    timeline.toggle(now);
  }
  let clock = Arc::new(Mutex::new(timeline));
  let result: ResultSlot = Arc::new(Mutex::new(None));
  let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
  let thread_app = app.clone();
  let thread_stop = stop.clone();
  let thread_clock = clock.clone();
  let thread_result = result.clone();
  // 线程完全分离（句柄不保存）：收尾只通过 done 信号 + 结果槽协作，绝不 join。
  std::thread::spawn(move || {
    record_thread(
      thread_app,
      target,
      rx,
      ry,
      w,
      h,
      fps,
      thread_stop,
      thread_clock,
      thread_result,
      done_tx,
    )
  });
  *state.active.lock().unwrap() = Some(ActiveRecord {
    hide_to_record,
    controls_hidden: false,
    stop: stop.clone(),
    clock,
    started_at_ms,
    monitor: geometry,
    region,
    result,
    done: Some(done_rx),
  });
  // 与长截图一样，先返回命令结果，避免 WebView2 同步建窗卡住响应。
  let toolbar_app = app.clone();
  tauri::async_runtime::spawn(async move {
    tokio::time::sleep(Duration::from_millis(350)).await;
    if !stop.load(Ordering::Acquire) {
      show_toolbar(&toolbar_app, geometry, region, true);
    }
  });
  Ok(RecordStartInfo {
    width: w,
    height: h,
    fps,
    max_duration_ms: MAX_DURATION.as_millis() as u64,
    started_at_ms,
  })
}

/// 暂停/继续录制：暂停期间不捕获，产出视频时长不含暂停段。返回切换后的暂停态。
#[tauri::command]
pub fn toggle_region_record_pause(state: State<'_, RecordState>) -> Result<bool, String> {
  let guard = state.active.lock().unwrap();
  let Some(rec) = guard.as_ref() else {
    return Err("没有正在进行的录制".to_string());
  };
  if rec.controls_hidden || rec.hide_to_record {
    return Err("请先找回录制控制条".into());
  }
  let next = rec.clock.lock().unwrap().toggle(Instant::now());
  Ok(next)
}

/// 停止录制并等待封装完成，返回 MP4 路径。
#[tauri::command]
pub async fn stop_region_record(
  app: AppHandle,
  state: State<'_, RecordState>,
) -> Result<Option<RecordOutcome>, String> {
  let shot_state = app.state::<crate::api::screenshot::ScreenshotState>();
  let _operation = shot_state
    .capture_operation
    .try_lock()
    .map_err(|_| "截图操作进行中")?;
  let _output = shot_state
    .capture_output
    .try_lock()
    .map_err(|_| "截图操作进行中")?;
  let record = state
    .active
    .lock()
    .unwrap()
    .take()
    .ok_or_else(|| "没有正在进行的录制".to_string())?;
  finish_record(&app, record).await
}

/// 手动停止和录制线程自行结束共用收尾，调用方持有截图操作锁。
async fn finish_record(app: &AppHandle, record: ActiveRecord) -> RecordResult {
  record.stop.store(true, Ordering::Release);
  let app_for_close = app.clone();
  tauri::async_runtime::spawn_blocking(move || -> RecordResult {
    // 绝不 join：录制线程完成信号发出前结果已入槽，限时等待即可。
    // （历史缺陷：线程收尾 emit_to 可能阻塞等主线程，无限 join 与其循环
    //  等待 → 停止命令挂死、覆盖窗/取景框残留、快捷键从此失灵。）
    if let Some(done) = record.done {
      // 长录制的封装可能耗时数秒；超时则不再等待，线程会在后台自行写完文件。
      let _ = done.recv_timeout(Duration::from_secs(10));
    }
    let outcome = record
      .result
      .lock()
      .unwrap()
      .take()
      .unwrap_or_else(|| Err("录制收尾超时，文件将在后台继续写入".to_string()));
    teardown_all(&app_for_close);
    outcome
  })
  .await
  .map_err(|e| format!("停止任务异常: {}", e))?
}

/// 应用退出前收尾：停止线程并产出文件（ExitRequested 在主线程调用）。
///
/// 不能 join：录制线程收尾时会 emit_to（tauri tracing 下 eval_script 阻塞
/// 等主线程执行脚本），join 会与其形成循环等待 → AppHang。改为限时等待
/// 线程的完成信号，超时则放弃（进程即将退出）。
pub fn shutdown(app: &AppHandle) {
  let state = app.state::<RecordState>();
  let taken = state.active.lock().unwrap().take();
  if let Some(record) = taken {
    record.stop.store(true, Ordering::Release);
    if let Some(done) = record.done {
      // 给封装留时间；信号不来（线程收尾被阻塞）则 2s 后放弃
      let _ = done.recv_timeout(Duration::from_secs(2));
    }
  }
}
