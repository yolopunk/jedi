use super::encoder::{self, RecordClock};
use std::path::PathBuf;
use std::sync::{
  atomic::{AtomicBool, AtomicUsize, Ordering},
  Arc, Mutex,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Session {
  running: Mutex<Option<Run>>,
  pub(super) result: Mutex<Option<Result<String, String>>>,
  pub(super) frames: Arc<AtomicUsize>,
}

struct Run {
  clock: Arc<Mutex<RecordClock>>,
  stop: Arc<AtomicBool>,
  worker: std::thread::JoinHandle<Result<encoder::Recording, String>>,
  started: Instant,
}

impl Session {
  pub(super) fn start(&self) {
    let started = Instant::now();
    let clock = Arc::new(Mutex::new(RecordClock::new(started)));
    let stop = Arc::new(AtomicBool::new(false));
    let thread_clock = clock.clone();
    let thread_stop = stop.clone();
    let frames = self.frames.clone();
    let worker = std::thread::spawn(move || {
      #[cfg(target_os = "linux")]
      if super::xvfb_video::enabled() {
        return super::xvfb_video::record(&thread_stop, &thread_clock, &frames);
      }
      let size = encoder::evenize(65);
      encoder::record(
        size,
        size,
        encoder::clamp_fps(Some(24)),
        &thread_stop,
        &thread_clock,
        || {
          let n = frames.fetch_add(1, Ordering::SeqCst) as u32;
          Ok(image::RgbaImage::from_fn(size, size, |x, y| {
            image::Rgba([((x + n) * 3) as u8, (y * 3) as u8, 128, 255])
          }))
        },
      )
    });
    *self.running.lock().unwrap() = Some(Run {
      clock,
      stop,
      worker,
      started,
    });
  }

  pub(super) fn snapshot(&self) -> (Duration, bool) {
    let guard = self.running.lock().unwrap();
    let Some(run) = guard.as_ref() else {
      return (Duration::ZERO, false);
    };
    let value = run.clock.lock().unwrap().snapshot(Instant::now());
    value
  }

  pub(super) fn toggle(&self) -> Result<bool, String> {
    let guard = self.running.lock().unwrap();
    let run = guard.as_ref().ok_or("No active test recording")?;
    let paused = run.clock.lock().unwrap().toggle(Instant::now());
    Ok(paused)
  }

  pub(super) fn finish(&self, path: PathBuf) -> Result<String, String> {
    let run = self
      .running
      .lock()
      .unwrap()
      .take()
      .ok_or("No active recording")?;
    let active = run.clock.lock().unwrap().snapshot(Instant::now()).0;
    let wall = run.started.elapsed();
    run.stop.store(true, Ordering::Release);
    let recording = run.worker.join().map_err(|_| "Encoder panicked")??;
    let root = path.parent().ok_or("Missing fixture directory")?;
    let legacy = root.join("legacy");
    let path = super::gallery::save_video(&path, |file| {
      recording.write_to(file)?;
      if !super::gallery::recent(root, &legacy)?.is_empty() {
        return Err("Incomplete recording visible during save".into());
      }
      Ok(())
    })?;
    let items = super::gallery::recent(root, &legacy)?;
    if items.len() != 1
      || items[0].kind != "video"
      || items[0].path != path.to_string_lossy()
      || items[0].size == 0
    {
      return Err("Recording missing from gallery".into());
    }
    println!("PASS gallery empty before publish and one video after");
    let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let bytes = file.metadata().map_err(|e| e.to_string())?.len();
    let reader = mp4::Mp4Reader::read_header(file, bytes).map_err(|e| e.to_string())?;
    let count = reader.sample_count(1).map_err(|e| e.to_string())? as usize;
    let duration = reader.duration();
    #[cfg(target_os = "linux")]
    if super::xvfb_video::enabled() {
      super::xvfb_video::verify(&path, count)?;
    }
    if count < 5
      || count != self.frames.load(Ordering::SeqCst)
      || duration.abs_diff(active) > Duration::from_millis(200)
      || wall.saturating_sub(active) < Duration::from_millis(500)
    {
      return Err(format!(
        "Unexpected MP4 {count} frames, duration {duration:?}, active {active:?}, wall {wall:?}"
      ));
    }
    println!("PASS MP4 {count} frames duration={duration:?} active={active:?} wall={wall:?}");
    Ok(path.to_string_lossy().into_owned())
  }
}
