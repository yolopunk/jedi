//! A single IANA calendar for preview, catch-up, and Git reporting periods.
use chrono::{Datelike, Days, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

/// 计划频率。与前端 `Rule.kind` 的 `'once' | 'daily' | 'weekdays' | 'weekly'` 同构。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleKind {
  /// 单次：`date` 当天的 `time` 触发一次。
  Once,
  /// 每天（含周末）。
  Daily,
  /// 周一至周五。
  Weekdays,
  /// 每周：按选择的 ISO 星期触发。
  Weekly,
}

/// 与前端 `Rule` 同构的日历规则（serde camelCase）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRule {
  pub kind: RuleKind,
  /// 触发的本地时刻 "HH:mm"（计划时区）。
  pub time: String,
  /// IANA 时区名，创建时固定（PA-04）。
  pub timezone: String,
  /// 1=周一 … 7=周日；每周规则选择的星期。
  pub weekdays: Vec<u8>,
  /// "YYYY-MM-DD"；单次规则的触发日。
  pub date: Option<String>,
}

pub fn next_due(rule: &ScheduleRule, now: i64) -> Result<Option<i64>, String> {
  occurrence(rule, now, true)
}

pub fn last_due(rule: &ScheduleRule, now: i64) -> Result<Option<i64>, String> {
  occurrence(rule, now, false)
}

fn occurrence(rule: &ScheduleRule, now: i64, forward: bool) -> Result<Option<i64>, String> {
  validate(rule)?;
  let tz = Tz::resolve(&rule.timezone)?;
  let seconds = i64::from(parse_time(&rule.time)?);
  if let Some(date) = &rule.date {
    let at = tz.instant_of(parse_date(date)?, seconds)?;
    return Ok(((at > now) == forward).then_some(at));
  }
  let start = tz.civil_of(now)?;
  for delta in 0..=14 {
    let days = Days::new(delta);
    let date = if forward {
      start.checked_add_days(days)
    } else {
      start.checked_sub_days(days)
    }
    .ok_or("日期超出支持范围")?;
    let dow = date.weekday().number_from_monday() as u8;
    let matches = match rule.kind {
      RuleKind::Daily => true,
      RuleKind::Weekdays => dow <= 5,
      RuleKind::Weekly => rule.weekdays.contains(&dow),
      RuleKind::Once => false,
    };
    if matches {
      let at = tz.instant_of(date, seconds)?;
      if (at > now) == forward {
        return Ok(Some(at));
      }
    }
  }
  Err("未找到有效的触发时间".into())
}

pub fn yesterday(rule: &ScheduleRule, at: i64) -> Result<(i64, i64), String> {
  validate(rule)?;
  let tz = Tz::resolve(&rule.timezone)?;
  let today = tz.civil_of(at)?;
  let previous = today.pred_opt().ok_or("日期超出支持范围")?;
  Ok((tz.instant_of(previous, 0)?, tz.instant_of(today, 0)?))
}

pub fn validate(rule: &ScheduleRule) -> Result<(), String> {
  parse_time(&rule.time)?;
  Tz::resolve(&rule.timezone)?;
  if rule.kind == RuleKind::Once {
    parse_date(rule.date.as_deref().ok_or("请选择日期")?)?;
  } else if rule.date.is_some() {
    return Err("周期任务不应指定日期".into());
  }
  let days = &rule.weekdays;
  let valid = match rule.kind {
    RuleKind::Weekly => {
      !days.is_empty()
        && days.len() <= 7
        && days
          .iter()
          .enumerate()
          .all(|(i, day)| (1..=7).contains(day) && !days[..i].contains(day))
    }
    RuleKind::Weekdays => days.is_empty() || days == &[1, 2, 3, 4, 5],
    _ => days.is_empty(),
  };
  if !valid {
    return Err("星期选择与频率不匹配".into());
  }
  Ok(())
}

struct Tz(chrono_tz::Tz);

impl Tz {
  fn resolve(name: &str) -> Result<Self, String> {
    name
      .parse::<chrono_tz::Tz>()
      .map(Self)
      .map_err(|_| "请选择有效的 IANA 时区".into())
  }

  fn civil_of(&self, at: i64) -> Result<NaiveDate, String> {
    self
      .0
      .timestamp_opt(at, 0)
      .single()
      .map(|v| v.date_naive())
      .ok_or_else(|| "时间超出支持范围".into())
  }

  // Match the first occurrence of a repeated time and advance through a DST gap
  // to the first valid minute within the same civil day.
  fn instant_of(&self, date: NaiveDate, seconds: i64) -> Result<i64, String> {
    let midnight = date.and_hms_opt(0, 0, 0).ok_or("日期无效")?;
    for offset in (seconds..86400).step_by(60) {
      let local = midnight + chrono::Duration::seconds(offset);
      if let Some(dt) = self.0.from_local_datetime(&local).earliest() {
        return Ok(dt.timestamp());
      }
    }
    Err("计划时区不存在这一日期或时刻".into())
  }

  #[cfg(test)]
  fn offset_at(&self, at: i64) -> Result<i32, String> {
    Ok(
      self
        .0
        .timestamp_opt(at, 0)
        .single()
        .ok_or("时间无效")?
        .fixed_offset()
        .offset()
        .local_minus_utc(),
    )
  }
}

fn parse_time(text: &str) -> Result<u32, String> {
  let bytes = text.as_bytes();
  let is_digits = |range: std::ops::Range<usize>| {
    bytes
      .get(range.clone())
      .is_some_and(|slice| slice.iter().all(u8::is_ascii_digit))
  };
  if bytes.len() != 5 || bytes[2] != b':' || !is_digits(0..2) || !is_digits(3..5) {
    return Err(format!("日历规则的 time 必须是 HH:mm 格式: {text}"));
  }
  let hour = (bytes[0] - b'0') as u32 * 10 + (bytes[1] - b'0') as u32;
  let minute = (bytes[3] - b'0') as u32 * 10 + (bytes[4] - b'0') as u32;
  if hour > 23 || minute > 59 {
    return Err(format!("日历规则的 time 超出 00:00–23:59: {text}"));
  }
  Ok(hour * 3600 + minute * 60)
}

/// 严格解析 "YYYY-MM-DD"。
fn parse_date(text: &str) -> Result<NaiveDate, String> {
  let bytes = text.as_bytes();
  if bytes.len() != 10
    || bytes[4] != b'-'
    || bytes[7] != b'-'
    || !(0..10).all(|i| i == 4 || i == 7 || bytes[i].is_ascii_digit())
  {
    return Err(format!("日历规则的 date 必须是 YYYY-MM-DD 格式: {text}"));
  }
  NaiveDate::parse_from_str(text, "%Y-%m-%d")
    .map_err(|_| format!("日历规则的 date 不是有效日期: {text}"))
}

#[cfg(test)]
mod tests {
  use super::*;
  use chrono::TimeZone;

  fn rule(
    kind: RuleKind,
    time: &str,
    timezone: &str,
    weekdays: Vec<u8>,
    date: Option<&str>,
  ) -> ScheduleRule {
    ScheduleRule {
      kind,
      time: time.into(),
      timezone: timezone.into(),
      weekdays,
      date: date.map(Into::into),
    }
  }

  fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
    chrono::Utc
      .with_ymd_and_hms(y, m, d, h, mi, s)
      .single()
      .expect("合法 UTC 时刻")
      .timestamp()
  }

  fn daily(time: &str, timezone: &str) -> ScheduleRule {
    rule(RuleKind::Daily, time, timezone, Vec::new(), None)
  }

  #[test]
  fn fixed_zones_resolve_without_platform_data() {
    assert_eq!(Tz::resolve("UTC").unwrap().offset_at(0).unwrap(), 0);
    // POSIX 反号：Etc/GMT-8 = UTC+8，Etc/GMT+5 = UTC-5。
    assert_eq!(
      Tz::resolve("Etc/GMT-8").unwrap().offset_at(0).unwrap(),
      8 * 3600
    );
    assert_eq!(
      Tz::resolve("Etc/GMT+5").unwrap().offset_at(0).unwrap(),
      -5 * 3600
    );
    assert!(Tz::resolve("Etc/GMT-15").is_err());
    assert!(Tz::resolve("Not/AZone").is_err());
    assert!(Tz::resolve("../etc/passwd").is_err());
  }

  #[test]
  fn time_and_date_validation() {
    let valid = daily("09:00", "Asia/Shanghai");
    assert_eq!(validate(&valid), Ok(()));
    for bad_time in ["9:00", "24:00", "09:60", "09:0", "0900", ""] {
      let mut bad = valid.clone();
      bad.time = bad_time.into();
      assert!(validate(&bad).is_err(), "{bad_time} 应被拒绝");
    }
    let mut bad = valid.clone();
    bad.timezone = "../evil".into();
    assert!(validate(&bad).is_err());
    let mut bad = valid.clone();
    bad.kind = RuleKind::Once;
    assert!(validate(&bad).is_err(), "Once 缺 date 应被拒绝");
    let mut bad = valid.clone();
    bad.date = Some("2026-02-30".into());
    assert!(validate(&bad).is_err(), "非法日期应被拒绝");
    let mut bad = valid.clone();
    bad.weekdays = vec![1];
    assert!(validate(&bad).is_err(), "Daily 不应携带 weekdays");
    let weekdays = rule(RuleKind::Weekly, "09:00", "UTC", vec![6, 7], None);
    assert_eq!(validate(&weekdays), Ok(()));
    let mut bad = weekdays.clone();
    bad.weekdays = vec![0, 1];
    assert!(validate(&bad).is_err());
    let mut bad = weekdays.clone();
    bad.weekdays = vec![1, 1];
    assert!(validate(&bad).is_err(), "重复星期应被拒绝");
    let mut bad = weekdays.clone();
    bad.date = Some("2026-01-01".into());
    assert!(validate(&bad).is_err());
  }

  /// development-plan.md 日报固定样例：Asia/Shanghai 每天 09:00，
  /// 模拟 2026-12-26（周六）09:00 触发，昨日区间恰为 12-25 当地零点起止。
  #[test]
  fn sample_trigger_and_yesterday_range() {
    let rule = daily("09:00", "Asia/Shanghai");
    // 2026-12-26 09:00 +08 == 01:00 UTC。
    let trigger = utc(2026, 12, 26, 1, 0, 0);
    assert_eq!(
      next_due(&rule, trigger - 1).unwrap(),
      Some(trigger),
      "触发前一秒的下一次应是当日 09:00"
    );
    assert_eq!(
      next_due(&rule, trigger).unwrap(),
      Some(utc(2026, 12, 27, 1, 0, 0))
    );
    assert_eq!(
      last_due(&rule, trigger).unwrap(),
      Some(trigger),
      "last_due 包含参考时刻本身"
    );
    // 昨日 = 12-25 当地零点到 12-26 零点（UTC 12-24T16:00 → 12-25T16:00）。
    assert_eq!(
      yesterday(&rule, trigger).unwrap(),
      (utc(2026, 12, 24, 16, 0, 0), utc(2026, 12, 25, 16, 0, 0))
    );
  }

  #[test]
  fn weekdays_skip_weekend_and_next_is_monday() {
    // 首版"工作日"：周一至周五。周六 09:00 之后下一次应为周一（12-28）。
    let rule = rule(
      RuleKind::Weekdays,
      "09:00",
      "Asia/Shanghai",
      vec![1, 2, 3, 4, 5],
      None,
    );
    let saturday = utc(2026, 12, 26, 1, 0, 0);
    assert_eq!(
      next_due(&rule, saturday).unwrap(),
      Some(utc(2026, 12, 28, 1, 0, 0))
    );
    // 周六 08:59:59 的下一次同样是周一；周六当天不匹配工作日规则。
    assert_eq!(
      next_due(&rule, saturday - 1).unwrap(),
      Some(utc(2026, 12, 28, 1, 0, 0))
    );
    // 周五 08:59:59 的下一次是周五 09:00 本身。
    assert_eq!(
      next_due(&rule, saturday - 86_401).unwrap(),
      Some(saturday - 86_400)
    );
  }

  #[test]
  fn weekly_anchors_to_date_weekday() {
    // 2026-12-26 是周六：每周六 09:00。
    let rule = rule(RuleKind::Weekly, "09:00", "Asia/Shanghai", vec![6], None);
    let saturday = utc(2026, 12, 26, 1, 0, 0);
    assert_eq!(
      next_due(&rule, saturday).unwrap(),
      Some(utc(2027, 1, 2, 1, 0, 0))
    );
    assert_eq!(last_due(&rule, saturday).unwrap(), Some(saturday));
  }

  #[test]
  fn once_rule_respects_past_and_future() {
    let rule = rule(
      RuleKind::Once,
      "09:00",
      "Asia/Shanghai",
      Vec::new(),
      Some("2026-12-26"),
    );
    let trigger = utc(2026, 12, 26, 1, 0, 0);
    assert_eq!(next_due(&rule, trigger - 1).unwrap(), Some(trigger));
    assert_eq!(next_due(&rule, trigger).unwrap(), None);
    assert_eq!(last_due(&rule, trigger - 1).unwrap(), None);
    assert_eq!(last_due(&rule, trigger).unwrap(), Some(trigger));
  }

  #[test]
  fn yesterday_across_month_and_year_boundaries() {
    let rule = daily("00:00", "Asia/Shanghai");
    // 2027-01-01 00:00 +08 == 2026-12-31T16:00Z；昨日 = 2026-12-31 当地零点。
    let trigger = utc(2026, 12, 31, 16, 0, 0);
    assert_eq!(
      yesterday(&rule, trigger).unwrap(),
      (utc(2026, 12, 30, 16, 0, 0), utc(2026, 12, 31, 16, 0, 0))
    );
  }

  #[test]
  fn zone_backed_daily_matches_fixed_math() {
    // 以恒定偏移时区为基准，验证 IANA 时区的日计算一致。
    let fixed = daily("09:00", "Etc/GMT-8");
    let zoned = daily("09:00", "Asia/Shanghai");
    let now = utc(2026, 6, 1, 0, 0, 0);
    for offset in 0..5 {
      let a = next_due(&fixed, now + offset * 86_400).unwrap();
      let b = next_due(&zoned, now + offset * 86_400).unwrap();
      assert_eq!(a, b, "第 {offset} 天的下一次触发应一致");
      assert_eq!(yesterday(&fixed, a.unwrap()), yesterday(&zoned, a.unwrap()));
    }
  }

  /// 夏令时：纽约 2026-03-08 02:30 缺失 → 顺延为 03:00 当地（07:00 UTC）。
  #[test]
  fn dst_gap_falls_forward() {
    let tz = Tz::resolve("America/New_York").expect("纽约时区可用");
    let date = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
    assert_eq!(
      tz.instant_of(date, 2 * 3600 + 1800).unwrap(),
      utc(2026, 3, 8, 7, 0, 0)
    );
    // 正常时刻（01:30 EST = 06:30 UTC）不受影响。
    assert_eq!(
      tz.instant_of(date, 3600 + 1800).unwrap(),
      utc(2026, 3, 8, 6, 30, 0)
    );
  }

  /// 夏令时：纽约 2026-11-01 01:30 重复 → 取首次（EDT，05:30 UTC）。
  #[test]
  fn dst_overlap_takes_first_instant() {
    let tz = Tz::resolve("America/New_York").expect("纽约时区可用");
    let date = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    assert_eq!(
      tz.instant_of(date, 3600 + 1800).unwrap(),
      utc(2026, 11, 1, 5, 30, 0)
    );
    assert_eq!(
      tz.instant_of(date, 3 * 3600).unwrap(),
      utc(2026, 11, 1, 8, 0, 0)
    );
  }

  #[test]
  fn new_york_daily_tracks_dst_offset() {
    let rule = daily("09:00", "America/New_York");
    // 冬令时：09:00 EST == 14:00 UTC；夏令时：09:00 EDT == 13:00 UTC。
    assert_eq!(
      next_due(&rule, utc(2026, 1, 5, 0, 0, 0)).unwrap(),
      Some(utc(2026, 1, 5, 14, 0, 0))
    );
    assert_eq!(
      next_due(&rule, utc(2026, 7, 6, 0, 0, 0)).unwrap(),
      Some(utc(2026, 7, 6, 13, 0, 0))
    );
  }

  /// A09：重复时刻在调度层也只触发一次——首次 01:30 之后，下一次是次日
  /// 01:30，而不是当天被时钟回拨重放的第二次 01:30。
  #[test]
  fn dst_fold_day_fires_once_at_scheduler_level() {
    let rule = daily("01:30", "America/New_York");
    let first = utc(2026, 11, 1, 5, 30, 0); // 首次 01:30 EDT
    let second = utc(2026, 11, 1, 6, 30, 0); // 重放的 01:30 EST
    assert_eq!(
      next_due(&rule, first).unwrap(),
      Some(utc(2026, 11, 2, 6, 30, 0))
    );
    // 在两次 01:30 之间补算，最近一次仍是首次触发。
    assert_eq!(last_due(&rule, second).unwrap(), Some(first));
  }

  /// A09：全年逐点回环。next_due 严格晚于参考时刻，last_due 不晚于参考时刻，
  /// 且两侧计算互洽：last_due(next_due) 还原自身，next_due(last_due) 越过采样点。
  #[test]
  fn daily_next_and_last_round_trip_across_2026_dst() {
    let rule = daily("01:30", "America/New_York");
    let mut now = utc(2026, 1, 1, 5, 0, 0);
    let end = utc(2027, 1, 1, 5, 0, 0);
    while now < end {
      let next = next_due(&rule, now).unwrap().expect("定期规则总有下一次");
      assert!(next > now);
      let last = last_due(&rule, now).unwrap().expect("定期规则总有上一次");
      assert!(last <= now);
      assert_eq!(next_due(&rule, last).unwrap(), Some(next));
      assert_eq!(last_due(&rule, next).unwrap(), Some(next));
      now += 37 * 60;
    }
  }

  /// 整日不存在（Pacific/Apia 曾整体跳过 2011-12-30）：逐分钟扫描有界，
  /// 显式报错而不是死循环，也不静默改到其他日期触发。
  #[test]
  fn skipped_whole_day_errors_explicitly() {
    let rule = daily("09:00", "Pacific/Apia");
    // 12-29 当地 12:00（UTC-11）：当天 09:00 已过，下一次落在不存在的 12-30。
    let after = utc(2011, 12, 29, 23, 0, 0);
    assert!(next_due(&rule, after).is_err());
    assert!(next_due(&rule, after - 1).is_err());
  }

  #[test]
  fn dst_reporting_days_and_fixed_weekday_policy() {
    let r = daily("09:00", "America/New_York");
    for (month, day, hours) in [(3, 9, 23), (11, 2, 25)] {
      let (start, end) = yesterday(&r, utc(2026, month, day, 14, 0, 0)).unwrap();
      assert_eq!(end - start, hours * 3600);
    }
    assert!(validate(&rule(RuleKind::Weekdays, "09:00", "UTC", vec![6, 7], None)).is_err());
    assert!(validate(&rule(RuleKind::Weekly, "09:00", "UTC", vec![], None)).is_err());
    assert!(validate(&daily("09:00", "EST5EDT,bad")).is_err());
    assert!(validate(&daily("09:00", "")).is_err());
  }
}
