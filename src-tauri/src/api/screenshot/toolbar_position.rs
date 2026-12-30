/// All coordinates are relative to the monitor, in its window positioning units.
pub(super) fn layout(
  screen: (f64, f64),
  region: (f64, f64, f64, f64),
  scale: f64,
  recording: bool,
) -> (f64, f64, f64, bool) {
  let (mw, mh) = screen;
  let (x, y, w, h) = region;
  let vertical = y.max(mh - y - h);
  let horizontal = x.max(mw - x - w);
  let compact =
    recording && (mw < 480. * scale || (vertical < 64. * scale && horizontal < 480. * scale));
  let width = if compact { 240. } else { 480. };
  let (px, py) = place_with_width(screen, region, scale, width);
  let overlaps = px < x + w && px + width * scale > x && py < y + h && py + 64. * scale > y;
  (px, py, width, overlaps)
}

fn place_with_width(
  (mw, mh): (f64, f64),
  (x, y, w, h): (f64, f64, f64, f64),
  scale: f64,
  width: f64,
) -> (f64, f64) {
  let (tw, th, gap) = (width * scale, 64. * scale, 12. * scale);
  let max_x = (mw - tw).max(0.);
  let max_y = (mh - th).max(0.);
  let cx = (x + (w - tw) / 2.).clamp(0., max_x);
  let cy = (y + (h - th) / 2.).clamp(0., max_y);
  // Preserve the preferred gap when possible, then use any remaining clear strip.
  for margin in [gap, 0.] {
    let below = (y + h + margin).ceil();
    if below <= max_y {
      return (cx, below);
    }
    let above = (y - th - margin).floor();
    if above >= 0. {
      return (cx, above);
    }
    let right = (x + w + margin).ceil();
    if right <= max_x {
      return (right, cy);
    }
    let left = (x - tw - margin).floor();
    if left >= 0. {
      return (left, cy);
    }
  }
  // Full-screen captures still need an accessible stop button.
  (cx, 0.)
}

#[cfg(test)]
mod tests {
  use super::layout;

  fn place(screen: (f64, f64), region: (f64, f64, f64, f64), scale: f64) -> (f64, f64) {
    let (x, y, _, _) = layout(screen, region, scale, false);
    (x, y)
  }

  #[test]
  fn compact_recording_keeps_half_screen_clear() {
    let screen = (640., 480.);
    let region = (0., 0., 320., 480.);
    assert_eq!(layout(screen, region, 1., true), (332., 208., 240., false));
    assert_eq!(layout(screen, region, 1., false).2, 480.);
    assert_eq!(layout(screen, (0., 0., 128., 480.), 1., true).2, 480.);
  }

  #[test]
  fn overlap_requires_positive_intersection_at_monitor_scale() {
    let screen = (640., 480.);
    assert!(layout(screen, (10., 10., 620., 460.), 1., true).3);
    assert!(!layout(screen, (0., 0., 400., 480.), 1., true).3);
    assert!(!layout(screen, (0., 64., 640., 416.), 1., true).3);
    assert!(layout(screen, (0., 64., 640., 416.), 1.5, true).3);
    assert!(!layout(screen, (0., 96., 640., 384.), 1.5, true).3);
  }

  #[test]
  fn tall_selection_uses_either_free_side() {
    let screen = (1280., 720.);
    assert_eq!(place(screen, (0., 0., 600., 720.), 1.), (612., 328.));
    assert_eq!(place(screen, (680., 0., 600., 720.), 1.), (188., 328.));
  }

  #[test]
  fn near_full_height_uses_the_clear_strip_below() {
    assert_eq!(
      place((1280., 720.), (0., 0., 1280., 656.), 1.),
      (400., 656.)
    );
  }

  #[test]
  fn fractional_edges_round_away_from_capture() {
    let screen = (1920., 1080.);
    assert_eq!(place(screen, (0., 0., 1920., 600.5), 1.25), (660., 616.));
    assert_eq!(place(screen, (0., 200.5, 1920., 879.5), 1.25), (660., 105.));
    assert_eq!(place(screen, (0., 0., 1920., 1080.), 1.25), (660., 0.));
  }
}
