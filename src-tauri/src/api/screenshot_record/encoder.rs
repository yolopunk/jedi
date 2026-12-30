#[path = "edge_padding.rs"]
mod edge_padding;
use std::fs;
use std::sync::{
  atomic::{AtomicBool, Ordering},
  Mutex,
};
use std::time::{Duration, Instant};

/// 录屏最长时长：线程内兜底停录（正常由悬浮条到点调 stop 命令收尾）
pub(super) const MAX_DURATION: Duration = Duration::from_secs(600);
const DEFAULT_FPS: u32 = 24;
/// Capture, pause controls and remounted toolbars share the same monotonic timeline.
pub(super) struct RecordClock {
  accumulated: Duration,
  running_since: Option<Instant>,
  revision: u64,
}

impl RecordClock {
  pub(super) fn new(now: Instant) -> Self {
    Self {
      accumulated: Duration::ZERO,
      running_since: Some(now),
      revision: 0,
    }
  }

  pub(super) fn snapshot(&self, now: Instant) -> (Duration, bool) {
    match self.running_since {
      Some(start) => (
        self.accumulated + now.saturating_duration_since(start),
        false,
      ),
      None => (self.accumulated, true),
    }
  }

  pub(super) fn toggle(&mut self, now: Instant) -> bool {
    let (elapsed, paused) = self.snapshot(now);
    self.accumulated = elapsed;
    self.running_since = paused.then_some(now);
    self.revision = self.revision.wrapping_add(1);
    !paused
  }
}

/// H.264 YUV420 色度抽样要求宽高为偶数：向下取偶，最小 2。
pub(crate) fn evenize(v: u32) -> u32 {
  v.max(2) & !1
}

pub(crate) fn clamp_fps(v: Option<u32>) -> u32 {
  v.unwrap_or(DEFAULT_FPS).clamp(5, 30)
}

/// 屏幕内容的码率经验值：按像素量与帧率估算并夹紧。
pub(crate) fn bitrate_bps(w: u32, h: u32, fps: u32) -> u32 {
  (w * h * fps / 10).clamp(2_000_000, 12_000_000)
}

// ---- Annex-B → AVCC ----

/// 按 00 00 01 / 00 00 00 01 起始码切分 NAL 单元（保留 NAL 头字节）。
pub(crate) fn split_annexb(buf: &[u8]) -> Vec<&[u8]> {
  let mut starts: Vec<usize> = Vec::new();
  let mut i = 0usize;
  while i + 3 <= buf.len() {
    if buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 1 {
      starts.push(i + 3);
      i += 3;
    } else {
      i += 1;
    }
  }
  let mut nals = Vec::with_capacity(starts.len());
  for (idx, &start) in starts.iter().enumerate() {
    let mut end = if idx + 1 < starts.len() {
      starts[idx + 1] - 3
    } else {
      buf.len()
    };
    // 4 字节起始码的前导 0 与尾部对齐零不属于 NAL 内容
    while end > start && buf[end - 1] == 0 {
      end -= 1;
    }
    if end > start {
      nals.push(&buf[start..end]);
    }
  }
  nals
}

fn append_avcc(dst: &mut Vec<u8>, nal: &[u8]) {
  dst.extend_from_slice(&(nal.len() as u32).to_be_bytes());
  dst.extend_from_slice(nal);
}

/// 收集编码器输出：SPS/PPS 单独留存（进 avcC），VCL NAL 组装为 AVCC 样本。
pub(crate) struct H264Collector {
  sps: Vec<u8>,
  pps: Vec<u8>,
  samples: Vec<(Vec<u8>, bool)>,
}

impl H264Collector {
  pub fn new() -> Self {
    Self {
      sps: Vec::new(),
      pps: Vec::new(),
      samples: Vec::new(),
    }
  }

  pub fn push_packet(&mut self, packet: &[u8]) {
    let mut sample: Vec<u8> = Vec::new();
    let mut is_sync = false;
    for nal in split_annexb(packet) {
      if nal.is_empty() {
        continue;
      }
      let nal_type = nal[0] & 0x1F;
      match nal_type {
        7 => self.sps = nal.to_vec(),
        8 => self.pps = nal.to_vec(),
        5 => {
          is_sync = true;
          append_avcc(&mut sample, nal);
        }
        _ => append_avcc(&mut sample, nal),
      }
    }
    if !sample.is_empty() {
      self.samples.push((sample, is_sync));
    }
  }

  pub fn is_empty(&self) -> bool {
    self.samples.is_empty()
  }
}

/// 帧时间戳（录制有效时长轴）→ 逐样本 (start, duration)（90k timescale）。
/// duration 取相邻帧真实间隔，最后一帧用中位数；零间隔夹到 1。
/// 捕获变慢时视频时长仍与真实一致，不会快进失真。
pub(crate) fn sample_timings(times: &[Duration]) -> Vec<(u64, u64)> {
  const TS: u64 = 90_000;
  let ts: Vec<u64> = times
    .iter()
    .map(|t| (t.as_nanos() as u64 * TS) / 1_000_000_000)
    .collect();
  let mut durs: Vec<u64> = Vec::with_capacity(ts.len());
  for i in 0..ts.len() {
    let d = if i + 1 < ts.len() {
      ts[i + 1].saturating_sub(ts[i])
    } else {
      u64::MAX
    };
    durs.push(d);
  }
  let mut known: Vec<u64> = durs[..durs.len().saturating_sub(1)]
    .iter()
    .copied()
    .filter(|d| *d > 0)
    .collect();
  known.sort_unstable();
  let last = if known.is_empty() {
    TS / DEFAULT_FPS as u64
  } else {
    known[known.len() / 2]
  };
  if let Some(l) = durs.last_mut() {
    if *l == u64::MAX {
      *l = last.max(1);
    }
  }
  for d in durs.iter_mut() {
    if *d == 0 {
      *d = 1;
    }
  }
  ts.iter().copied().zip(durs).collect()
}

/// 用 mp4 crate 封装：avc1 + avcC（真实 SPS/PPS），逐样本真实时长（timescale=90000）。
fn write_mp4(
  file: &mut fs::File,
  width: u32,
  height: u32,
  collector: &H264Collector,
  frame_times: &[Duration],
) -> Result<(), String> {
  use mp4::{AvcConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig, TrackType};
  use std::str::FromStr;
  const TIMESCALE: u32 = 90_000;
  if collector.sps.is_empty() || collector.pps.is_empty() {
    return Err("编码器未输出 SPS/PPS，无法封装".to_string());
  }
  if collector.is_empty() {
    return Err("没有可封装的视频帧".to_string());
  }
  if frame_times.len() != collector.samples.len() {
    return Err("帧时间戳与样本数不一致".to_string());
  }
  let config = Mp4Config {
    major_brand: FromStr::from_str("isom").map_err(|e| format!("{}", e))?,
    minor_version: 512,
    compatible_brands: vec![
      FromStr::from_str("isom").map_err(|e| format!("{}", e))?,
      FromStr::from_str("iso2").map_err(|e| format!("{}", e))?,
      FromStr::from_str("avc1").map_err(|e| format!("{}", e))?,
      FromStr::from_str("mp41").map_err(|e| format!("{}", e))?,
    ],
    timescale: TIMESCALE,
  };
  let mut writer =
    Mp4Writer::write_start(file, &config).map_err(|e| format!("MP4 初始化失败: {}", e))?;
  writer
    .add_track(&TrackConfig {
      track_type: TrackType::Video,
      timescale: TIMESCALE,
      language: "und".to_string(),
      media_conf: MediaConfig::AvcConfig(AvcConfig {
        width: width as u16,
        height: height as u16,
        seq_param_set: collector.sps.clone(),
        pic_param_set: collector.pps.clone(),
      }),
    })
    .map_err(|e| format!("添加视频轨失败: {}", e))?;
  for (index, ((bytes, is_sync), (start, duration))) in collector
    .samples
    .iter()
    .zip(sample_timings(frame_times))
    .enumerate()
  {
    writer
      .write_sample(
        1,
        &Mp4Sample {
          start_time: start,
          duration: duration.min(u32::MAX as u64) as u32,
          rendering_offset: 0,
          is_sync: *is_sync || index == 0,
          bytes: bytes::Bytes::copy_from_slice(bytes),
        },
      )
      .map_err(|e| format!("写入视频帧失败: {}", e))?;
  }
  writer
    .write_end()
    .map_err(|e| format!("MP4 收尾失败: {}", e))?;
  Ok(())
}

pub(super) struct Recording {
  width: u32,
  height: u32,
  collector: H264Collector,
  frame_times: Vec<Duration>,
}

impl Recording {
  pub(super) fn write_to(&self, file: &mut fs::File) -> Result<(), String> {
    write_mp4(
      file,
      self.width,
      self.height,
      &self.collector,
      &self.frame_times,
    )
  }
}

pub(super) fn record(
  width: u32,
  height: u32,
  fps: u32,
  stop: &AtomicBool,
  clock: &Mutex<RecordClock>,
  capture: impl FnMut() -> Result<image::RgbaImage, String>,
) -> Result<Recording, String> {
  record_with_progress(width, height, fps, stop, clock, capture, || {})
}

// Only report frames accepted by the encoder. A pause during screen I/O
// invalidates the captured pixels before they reach the encoder.
pub(super) fn record_with_progress(
  width: u32,
  height: u32,
  fps: u32,
  stop: &AtomicBool,
  clock: &Mutex<RecordClock>,
  mut capture: impl FnMut() -> Result<image::RgbaImage, String>,
  mut accepted: impl FnMut(),
) -> Result<Recording, String> {
  let config = openh264::encoder::EncoderConfig::new()
    .bitrate(openh264::encoder::BitRate::from_bps(bitrate_bps(
      width, height, fps,
    )))
    .max_frame_rate(openh264::encoder::FrameRate::from_hz(fps as f32))
    .usage_type(openh264::encoder::UsageType::ScreenContentRealTime)
    .intra_frame_period(openh264::encoder::IntraFramePeriod::from_num_frames(
      (fps * 2).max(1),
    ))
    .skip_frames(false);
  let mut encoder =
    openh264::encoder::Encoder::with_api_config(openh264::OpenH264API::from_source(), config)
      .map_err(|e| format!("初始化编码器失败: {}", e))?;

  let mut collector = H264Collector::new();
  let frame_budget = Duration::from_millis((1000 / fps).max(1) as u64);
  let mut next_tick = Instant::now();
  let mut frame_times: Vec<Duration> = Vec::new();

  loop {
    if stop.load(Ordering::Acquire) {
      break;
    }
    let ((elapsed, paused), revision) = {
      let guard = clock.lock().unwrap();
      (guard.snapshot(Instant::now()), guard.revision)
    };
    if elapsed >= MAX_DURATION {
      break;
    }
    if paused {
      std::thread::sleep(Duration::from_millis(40));
      next_tick = Instant::now();
      continue;
    }
    let region = capture()?;
    // Never hold the clock across screen I/O. Even a complete pause/resume
    // cycle during that call invalidates the returned pixels.
    if clock.lock().unwrap().revision != revision {
      next_tick = Instant::now();
      continue;
    }
    if region.dimensions() != (width, height) {
      return Err("录制帧尺寸已改变".into());
    }
    #[cfg(test)]
    if std::env::var("JEDI_TEST_XVFB_VIDEO").as_deref() == Ok("1")
      && region.pixels().any(|p| p.0[..3] != [0, 255, 0])
    {
      return Err("Unexpected Xvfb pixels before encoding".into());
    }
    let region = edge_padding::extend(region);
    let yuv = openh264::formats::YUVBuffer::from_rgb8_source(openh264::formats::RgbaSliceU8::new(
      region.as_raw(),
      (region.width() as usize, region.height() as usize),
    ));
    #[cfg(test)]
    if std::env::var("JEDI_TEST_XVFB_VIDEO").as_deref() == Ok("1") {
      use openh264::formats::YUVSource;
      for plane in [yuv.y(), yuv.u(), yuv.v()] {
        assert!(plane.iter().all(|v| *v == plane[0]));
      }
    }
    let packet = encoder
      .encode(&yuv)
      .map_err(|e| format!("编码失败: {}", e))?
      .to_vec();
    collector.push_packet(&packet);
    frame_times.push(elapsed);
    accepted();

    next_tick += frame_budget;
    let now = Instant::now();
    if next_tick > now {
      std::thread::sleep(next_tick - now);
    } else {
      // 捕获落后于节拍时重置基准，避免无限追赶
      next_tick = now;
    }
  }

  if !collector.is_empty() {
    collector.sps =
      edge_padding::crop(&collector.sps, width, height).ok_or("无法保留录屏选区的原始尺寸")?;
  }
  Ok(Recording {
    width,
    height,
    collector,
    frame_times,
  })
}
#[cfg(test)]
mod tests {
  use super::{bitrate_bps, clamp_fps, evenize, sample_timings, split_annexb, H264Collector};
  use std::time::Duration;

  #[test]
  fn discard_frame_spanning_pause_even_after_immediate_resume() {
    use std::sync::{atomic::AtomicBool, Mutex};
    use std::time::Instant;
    let stop = AtomicBool::new(false);
    let clock = Mutex::new(super::RecordClock::new(Instant::now()));
    let mut calls = 0;
    let recording = super::record(64, 64, 24, &stop, &clock, || {
      calls += 1;
      if calls == 1 {
        // Simulate a capture backend returning after both UI events.
        let mut guard = clock.lock().unwrap();
        let now = Instant::now();
        assert!(guard.toggle(now));
        assert!(!guard.toggle(now));
      } else {
        stop.store(true, std::sync::atomic::Ordering::Release);
      }
      Ok(image::RgbaImage::new(64, 64))
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(recording.frame_times.len(), 1);
  }

  #[test]
  fn toolbar_recovery_excludes_every_pause() {
    let origin = std::time::Instant::now();
    let at = |s| origin + Duration::from_secs(s);
    let mut clock = super::RecordClock::new(origin);
    assert!(clock.toggle(at(4)));
    assert_eq!(clock.snapshot(at(704)), (Duration::from_secs(4), true));
    assert!(!clock.toggle(at(705)));
    assert!(clock.toggle(at(708)));
    assert!(!clock.toggle(at(710)));
    assert_eq!(clock.snapshot(at(711)), (Duration::from_secs(8), false));
    assert_eq!(clock.snapshot(at(1303)).0, super::MAX_DURATION);
  }

  #[test]
  fn evenize_rounds_down_to_even_minimum_two() {
    assert_eq!(evenize(101), 100);
    assert_eq!(evenize(100), 100);
    assert_eq!(evenize(1), 2);
    assert_eq!(evenize(0), 2);
  }

  #[test]
  fn fps_defaults_and_clamps() {
    assert_eq!(clamp_fps(None), 24);
    assert_eq!(clamp_fps(Some(1)), 5);
    assert_eq!(clamp_fps(Some(120)), 30);
    assert_eq!(clamp_fps(Some(24)), 24);
  }

  #[test]
  fn bitrate_stays_in_bounds() {
    assert_eq!(bitrate_bps(64, 64, 5), 2_000_000);
    assert_eq!(bitrate_bps(7680, 4320, 60), 12_000_000);
    assert!(bitrate_bps(1920, 1080, 15) > 2_000_000);
  }

  #[test]
  fn sample_timings_use_real_gaps() {
    // 24fps 前两帧、一次 100ms 卡顿、再一帧：时长应如实反映间隔
    let times = [
      Duration::from_millis(0),
      Duration::from_millis(41),
      Duration::from_millis(83),
      Duration::from_millis(183),
    ];
    let timings = sample_timings(&times);
    assert_eq!(timings.len(), 4);
    assert_eq!(timings[0].0, 0);
    // 90k timescale：41ms ≈ 3690
    assert!((timings[0].1 as i64 - 3690).abs() < 2, "{:?}", timings[0]);
    assert!((timings[2].1 as i64 - 9000).abs() < 2, "{:?}", timings[2]);
    // 最后一帧无后继：取中位间隔
    assert!(timings[3].1 > 0);
  }

  #[test]
  fn sample_timings_never_zero() {
    let times = [Duration::from_millis(5), Duration::from_millis(5)];
    let timings = sample_timings(&times);
    assert!(timings.iter().all(|(_, d)| *d >= 1));
  }

  #[test]
  fn splits_three_and_four_byte_start_codes() {
    let buf = [
      0x00, 0x00, 0x00, 0x01, 0x67, 0xAA, // SPS（4 字节起始码）
      0x00, 0x00, 0x01, 0x68, 0xBB, // PPS（3 字节起始码）
      0x00, 0x00, 0x01, 0x65, 0xCC, 0x00, // IDR，尾部对齐零
    ];
    let nals = split_annexb(&buf);
    assert_eq!(nals.len(), 3);
    assert_eq!(nals[0], &[0x67, 0xAA]);
    assert_eq!(nals[1], &[0x68, 0xBB]);
    assert_eq!(nals[2], &[0x65, 0xCC]);
  }

  #[test]
  fn collector_extracts_params_and_builds_avcc() {
    let mut collector = H264Collector::new();
    let sps_packet = [
      0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1E, 0x00, 0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80,
      0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x00, 0x11, 0xFF,
    ];
    collector.push_packet(&sps_packet);
    assert_eq!(collector.sps, vec![0x67, 0x42, 0x00, 0x1E]);
    assert_eq!(collector.pps, vec![0x68, 0xCE, 0x3C, 0x80]);
    let (sample, is_sync) = &collector.samples[0];
    assert!(*is_sync);
    // IDR NAL（6 字节）+ 长度前缀（4 字节）
    assert_eq!(sample.len(), 4 + 6);
    assert_eq!(&sample[0..4], &[0, 0, 0, 6]);
    assert_eq!(&sample[4..], &[0x65, 0x88, 0x84, 0x00, 0x11, 0xFF]);
    assert!(!collector.is_empty());
  }

  /// 离线全链路：openh264 编码 5 帧 → mp4 封装（变时长）→ Mp4Reader 回读校验结构。
  /// 不触碰屏幕捕获，可在任意环境跑。
  #[test]
  fn encodes_and_muxes_parseable_mp4() {
    use openh264::encoder::{BitRate, EncoderConfig, FrameRate, UsageType};
    use openh264::formats::{RgbaSliceU8, YUVBuffer};

    let mut encoder = openh264::encoder::Encoder::with_api_config(
      openh264::OpenH264API::from_source(),
      EncoderConfig::new()
        .bitrate(BitRate::from_bps(2_000_000))
        .max_frame_rate(FrameRate::from_hz(24.0))
        .usage_type(UsageType::ScreenContentRealTime),
    )
    .unwrap();
    let mut collector = H264Collector::new();
    let mut frame_times = Vec::new();
    for i in 0..5u8 {
      let img = image::RgbaImage::from_fn(32, 32, |x, _| image::Rgba([x as u8, i * 10, 0x80, 255]));
      let yuv = YUVBuffer::from_rgb8_source(RgbaSliceU8::new(img.as_raw(), (32, 32)));
      let packet = encoder.encode(&yuv).unwrap().to_vec();
      collector.push_packet(&packet);
      // 模拟真实间隔：41ms 等间隔，第 4 帧一次 100ms 卡顿
      let t = if i == 4 { 264 } else { i as u64 * 41 };
      frame_times.push(Duration::from_millis(t));
    }
    assert!(!collector.sps.is_empty(), "SPS 应随首帧输出");
    assert!(!collector.pps.is_empty(), "PPS 应随首帧输出");

    let dir = std::env::temp_dir().join(format!("jedi_record_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.mp4");
    super::write_mp4(
      &mut std::fs::File::create(&path).unwrap(),
      32,
      32,
      &collector,
      &frame_times,
    )
    .unwrap();

    let file = std::fs::File::open(&path).unwrap();
    let size = std::fs::metadata(&path).unwrap().len();
    let reader = mp4::Mp4Reader::read_header(file, size);
    assert!(reader.is_ok(), "生成的 MP4 应可解析: {:?}", reader.err());
    let mut reader = reader.unwrap();
    assert_eq!(reader.tracks().len(), 1);
    assert_eq!(reader.sample_count(1).unwrap(), 5);
    // Reconstruct Annex B from the file, independent of the encoder's in-memory packets.
    use openh264::formats::YUVSource;
    let track = &reader.tracks()[&1];
    let mut packet = Vec::new();
    for params in [
      track.sequence_parameter_set().unwrap(),
      track.picture_parameter_set().unwrap(),
    ] {
      packet.extend_from_slice(&[0, 0, 0, 1]);
      packet.extend_from_slice(params);
    }
    let mut decoder = openh264::decoder::Decoder::new().unwrap();
    for (index, expected_ms) in [0, 41, 82, 123, 264].into_iter().enumerate() {
      let sample = reader.read_sample(1, index as u32 + 1).unwrap().unwrap();
      assert_eq!(sample.start_time, expected_ms * 90);
      let mut bytes = sample.bytes.as_ref();
      while !bytes.is_empty() {
        let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        packet.extend_from_slice(&[0, 0, 0, 1]);
        packet.extend_from_slice(&bytes[4..4 + size]);
        bytes = &bytes[4 + size..];
      }
      let image = decoder
        .decode(&packet)
        .unwrap()
        .expect("missing decoded frame");
      assert_eq!(image.dimensions(), (32, 32));
      packet.clear();
    }
    drop(reader);
    std::fs::remove_file(&path).ok();
  }
}
