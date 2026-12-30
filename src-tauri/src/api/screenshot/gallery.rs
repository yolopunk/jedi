use serde::Serialize;
use std::{
  fs,
  path::{Path, PathBuf},
};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotItem {
  pub name: String,
  pub path: String,
  pub size: u64,
  /// 修改时间（Unix 毫秒）
  pub modified_ms: i64,
  /// 条目类型：image | video
  pub kind: String,
}

pub(crate) fn recent(dir: &Path, legacy: &Path) -> Result<Vec<ScreenshotItem>, String> {
  let mut items = Vec::new();
  let entries = fs::read_dir(dir)
    .map_err(|e| e.to_string())?
    .chain(fs::read_dir(legacy).into_iter().flatten());
  for entry in entries.flatten() {
    let path = entry.path();
    let kind = match path.extension().and_then(|e| e.to_str()) {
      Some("png") => "image",
      Some("mp4") => "video",
      _ => continue,
    };
    let meta = match entry.metadata() {
      Ok(m) if m.is_file() => m,
      _ => continue,
    };
    let modified_ms = meta
      .modified()
      .ok()
      .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
      .map(|d| d.as_millis() as i64)
      .unwrap_or(0);
    items.push(ScreenshotItem {
      name: path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default(),
      path: path.to_string_lossy().into_owned(),
      size: meta.len(),
      modified_ms,
      kind: kind.into(),
    });
  }
  items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
  items.truncate(24);
  Ok(items)
}

pub(crate) fn notify_saved(app: &tauri::AppHandle, path: &str) {
  use tauri::Emitter;
  if let Err(error) = app.emit_to("main", "screenshot-saved", path) {
    log::warn!("通知截图库刷新失败: {error}");
  }
}

/// Keep partial videos out of the gallery and never truncate an existing recording.
pub(crate) fn save_video(
  requested: &Path,
  encode: impl FnOnce(&mut fs::File) -> Result<(), String>,
) -> Result<PathBuf, String> {
  let dir = requested.parent().ok_or("缺少录屏目录")?;
  let stem = requested
    .file_stem()
    .and_then(|s| s.to_str())
    .ok_or("无效的录屏文件名")?;
  let mut pending = tempfile::Builder::new()
    .prefix(".jedi-record-")
    .suffix(".part")
    .tempfile_in(dir)
    .map_err(|e| format!("创建录屏临时文件失败: {e}"))?;
  encode(pending.as_file_mut())?;
  pending
    .as_file()
    .sync_all()
    .map_err(|e| format!("写入录屏文件失败: {e}"))?;
  let mut candidate = requested.to_path_buf();
  for suffix in 1..=1000 {
    match pending.persist_noclobber(&candidate) {
      Ok(_) => return Ok(candidate),
      Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
        pending = e.file;
        candidate = dir.join(format!("{stem}_{suffix}.mp4"));
      }
      Err(e) => return Err(format!("保存录屏文件失败: {}", e.error)),
    }
  }
  Err("录屏文件名冲突，请重试".into())
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::io::Write;

  #[test]
  fn failed_recording_never_appears_and_leaves_no_partial_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy = root.join("missing");
    let result = save_video(&root.join("test.mp4"), |file| {
      file.write_all(b"incomplete").unwrap();
      assert!(recent(root, &legacy).unwrap().is_empty());
      Err("simulated mux failure".into())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
  }

  #[test]
  fn collision_preserves_original_and_reports_actual_gallery_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("Jedi_Record_1.mp4");
    fs::write(&path, b"old").unwrap();
    let saved = save_video(&path, |file| {
      file.write_all(b"second").map_err(|e| e.to_string())
    })
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), b"old");
    assert_eq!(fs::read(&saved).unwrap(), b"second");
    let items = recent(root, &root.join("missing")).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items
      .iter()
      .any(|i| i.path == saved.to_string_lossy() && i.kind == "video" && i.size == 6));
  }
}
