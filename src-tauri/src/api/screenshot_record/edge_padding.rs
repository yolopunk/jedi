//! Extend only pixels inside the selection. OpenH264 otherwise pads with black,
//! which bleeds into the last visible chroma samples after quantization.
pub(super) fn extend(frame: image::RgbaImage) -> image::RgbaImage {
  let (w, h) = frame.dimensions();
  let (pw, ph) = (w.next_multiple_of(16), h.next_multiple_of(16));
  if (w, h) == (pw, ph) {
    return frame;
  }
  let mut bytes = frame.into_raw();
  let row = w as usize * 4;
  let stride = pw as usize * 4;
  bytes.resize(stride * ph as usize, 0);
  for y in (0..h as usize).rev() {
    let start = y * stride;
    if row != stride {
      bytes.copy_within(y * row..y * row + row, start);
      for x in (start + row..start + stride).step_by(4) {
        bytes.copy_within(x - 4..x, x);
      }
    }
  }
  for y in h as usize..ph as usize {
    bytes.copy_within((y - 1) * stride..y * stride, y * stride);
  }
  image::RgbaImage::from_raw(pw, ph, bytes).expect("padded RGBA dimensions")
}

// Only handles the progressive Baseline SPS generated locally by OpenH264.
// Keep VUI and timing bits intact. Crop units in progressive 4:2:0 are 2x2.
pub(super) fn crop(sps: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
  if w.is_multiple_of(16) && h.is_multiple_of(16) {
    return Some(sps.to_vec());
  }
  if sps.get(1) != Some(&66) || sps[0] & 31 != 7 {
    return None;
  }
  let mut bits = Vec::new();
  let mut zeros = 0;
  for &b in &sps[1..] {
    if zeros == 2 && b == 3 {
      zeros = 0;
      continue;
    }
    zeros = if b == 0 { zeros + 1 } else { 0 };
    bits.extend((0..8).rev().map(|i| (b >> i) & 1));
  }
  let mut pos = 24;
  read_ue(&bits, &mut pos)?; // SPS id
  read_ue(&bits, &mut pos)?; // log2_max_frame_num_minus4
  match read_ue(&bits, &mut pos)? {
    0 => {
      read_ue(&bits, &mut pos)?;
    }
    2 => (),
    _ => return None,
  }
  read_ue(&bits, &mut pos)?; // max_num_ref_frames
  pos += 1;
  if read_ue(&bits, &mut pos)? != w.div_ceil(16) - 1
    || read_ue(&bits, &mut pos)? != h.div_ceil(16) - 1
    || *bits.get(pos)? != 1
    || *bits.get(pos + 2)? != 0
  {
    return None;
  }
  pos += 2;
  let mut out = bits[..pos].to_vec();
  out.push(1);
  for offset in [0, (16 - w % 16) % 16 / 2, 0, (16 - h % 16) % 16 / 2] {
    let code = offset + 1;
    let n = code.ilog2();
    out.resize(out.len() + n as usize, 0);
    out.extend((0..=n).rev().map(|i| ((code >> i) & 1) as u8));
  }
  let stop = bits.iter().rposition(|&b| b == 1)?;
  if stop <= pos + 1 {
    return None;
  }
  out.extend_from_slice(&bits[pos + 1..=stop]);
  out.resize(out.len().next_multiple_of(8), 0);
  let mut nal = vec![sps[0]];
  for byte in out.chunks_exact(8) {
    let value = byte.iter().fold(0u8, |a, b| (a << 1) | b);
    if value <= 3 && nal.ends_with(&[0, 0]) {
      nal.push(3);
    }
    nal.push(value);
  }
  Some(nal)
}

fn read_ue(bits: &[u8], pos: &mut usize) -> Option<u32> {
  let n = bits.get(*pos..)?.iter().position(|&b| b == 1)?;
  if n > 30 {
    return None;
  }
  *pos += n;
  let code = bits
    .get(*pos..*pos + n + 1)?
    .iter()
    .fold(0u32, |a, &b| (a << 1) | u32::from(b));
  *pos += n + 1;
  Some(code - 1)
}

#[cfg(test)]
mod tests {
  use super::*;
  use openh264::encoder::{Encoder, EncoderConfig, UsageType};
  use openh264::formats::{RgbaSliceU8, YUVBuffer};

  fn sps(w: usize, h: usize) -> Vec<u8> {
    let rgb = [0, 255, 0, 255].repeat(w * h);
    let yuv = YUVBuffer::from_rgb8_source(RgbaSliceU8::new(&rgb, (w, h)));
    let mut encoder = Encoder::with_api_config(
      openh264::OpenH264API::from_source(),
      EncoderConfig::new().usage_type(UsageType::ScreenContentRealTime),
    )
    .unwrap();
    let packet = encoder.encode(&yuv).unwrap().to_vec();
    super::super::split_annexb(&packet)
      .into_iter()
      .find(|n| !n.is_empty() && n[0] & 31 == 7)
      .unwrap()
      .to_vec()
  }

  #[test]
  fn every_even_crop_matches_native_openh264() {
    let aligned = sps(48, 48);
    for w in (34..=48).step_by(2) {
      for h in (34..=48).step_by(2) {
        assert_eq!(
          crop(&aligned, w, h).unwrap(),
          sps(w as usize, h as usize),
          "{w}x{h}"
        );
      }
    }
    assert!(crop(&aligned, 50, 42).is_none());
    for len in 0..5 {
      assert!(crop(&aligned[..len], 42, 42).is_none());
    }
  }

  #[test]
  fn padding_repeats_nearest_selected_pixel() {
    for (w, h) in [(16, 18), (22, 16), (18, 28), (32, 32)] {
      let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
      let padded = extend(img.clone());
      assert_eq!(
        padded.dimensions(),
        (w.next_multiple_of(16), h.next_multiple_of(16))
      );
      for (x, y, pixel) in padded.enumerate_pixels() {
        assert_eq!(pixel, img.get_pixel(x.min(w - 1), y.min(h - 1)));
      }
    }
  }
}
