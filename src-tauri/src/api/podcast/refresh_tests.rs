//! refresh 子模块的离线验收测试。
//! 全部使用临时目录文件库与虚构 RSS fixture；网络边界以注入的虚构抓取替代，
//! 不访问真实播客数据、用户数据或网络。覆盖 §3.4 与 AC-07 / AC-09 / AC-10 / AC-13。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::library::{now_ms, Store};
use super::playback::{handle, PlaybackReply, PlaybackRequest, SettleReason};
use super::refresh::{
  refresh_library_feed, refresh_one, ChainOutcome, Fetched, LIBRARY_REFRESH_CONCURRENCY,
};
use super::{parse_episodes_from_channel, EpisodesPayload, PodcastSubscription};
use rss::Channel;
use rusqlite::params;

const RSS_URL: &str = "https://example.com/feeds/refresh.xml";
const OTHER_URL: &str = "https://example.com/feeds/other.xml";
/// X5 专属地址：避免与其他用例共享的全局节目锁互相干扰合并判定。
const META_URL: &str = "https://example.com/feeds/meta-refresh.xml";
const GATE_URL: &str = "https://example.com/feeds/gate-refresh.xml";

const ETAG_A: &str = "\"refresh-a\"";
const ETAG_B: &str = "\"refresh-b\"";
const ETAG_C: &str = "\"refresh-c\"";
const LAST_MODIFIED_A: &str = "Wed, 10 Dec 2025 09:00:00 GMT";
const LAST_MODIFIED_B: &str = "Wed, 17 Dec 2025 09:00:00 GMT";
const LAST_MODIFIED_C: &str = "Tue, 23 Dec 2025 09:00:00 GMT";

/// 虚构 RSS V1：两集（第一集 12 月 10 日，第二集 12 月 3 日）。
const RSS_R1: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>刷新电台</title>
    <link>https://example.com/refresh</link>
    <description>refresh fixture</description>
    <item>
      <title>第一集：晨光</title>
      <guid>rp-1</guid>
      <link>https://example.com/refresh/1</link>
      <description>第一集描述</description>
      <pubDate>Wed, 10 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp1.mp3" length="1000" type="audio/mpeg"/>
    </item>
    <item>
      <title>第二集：夜色</title>
      <guid>rp-2</guid>
      <link>https://example.com/refresh/2</link>
      <description>第二集描述</description>
      <pubDate>Wed, 03 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp2.mp3" length="900" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// V2：同 GUID 的第一集改标题与音频地址（AC-07），新增第三集（12 月 17 日，AC-09 增量）。
const RSS_R2: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>刷新电台</title>
    <link>https://example.com/refresh</link>
    <description>refresh fixture</description>
    <item>
      <title>第三集：回声</title>
      <guid>rp-3</guid>
      <link>https://example.com/refresh/3</link>
      <description>第三集描述</description>
      <pubDate>Wed, 17 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp3.mp3" length="800" type="audio/mpeg"/>
    </item>
    <item>
      <title>第一集：晨光（重制）</title>
      <guid>rp-1</guid>
      <link>https://example.com/refresh/1</link>
      <description>第一集新描述</description>
      <pubDate>Wed, 10 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp1-v2.mp3" length="1100" type="audio/mpeg"/>
    </item>
    <item>
      <title>第二集：夜色</title>
      <guid>rp-2</guid>
      <link>https://example.com/refresh/2</link>
      <description>第二集描述</description>
      <pubDate>Wed, 03 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp2.mp3" length="900" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// V3：滚掉第二集（AC-09 淘汰保留）。
const RSS_R3: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>刷新电台</title>
    <link>https://example.com/refresh</link>
    <description>refresh fixture</description>
    <item>
      <title>第三集：回声</title>
      <guid>rp-3</guid>
      <link>https://example.com/refresh/3</link>
      <description>第三集描述</description>
      <pubDate>Wed, 17 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp3.mp3" length="800" type="audio/mpeg"/>
    </item>
    <item>
      <title>第一集：晨光（重制）</title>
      <guid>rp-1</guid>
      <link>https://example.com/refresh/1</link>
      <description>第一集新描述</description>
      <pubDate>Wed, 10 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp1-v2.mp3" length="1100" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// 另一档节目：一集（12 月 20 日）。
const RSS_OTHER_V1: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>远山电台</title>
    <link>https://example.com/other</link>
    <description>other fixture</description>
    <item>
      <title>远山第一集</title>
      <guid>ob-1</guid>
      <pubDate>Sat, 20 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ob1.mp3" length="700" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// 远山电台增量：新增一集（12 月 24 日）。
const RSS_OTHER_V2: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>远山电台</title>
    <link>https://example.com/other</link>
    <description>other fixture</description>
    <item>
      <title>远山第二集</title>
      <guid>ob-2</guid>
      <pubDate>Wed, 24 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ob2.mp3" length="700" type="audio/mpeg"/>
    </item>
    <item>
      <title>远山第一集</title>
      <guid>ob-1</guid>
      <pubDate>Sat, 20 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ob1.mp3" length="700" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// 频道元数据改版（X5）：标题/描述/链接/封面/作者更新，单集仍为第一集（同 GUID）。
const RSS_META: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>刷新电台（改版）</title>
    <link>https://example.com/refresh-new</link>
    <description>refresh fixture v2</description>
    <itunes:author>新作者</itunes:author>
    <itunes:image href="https://example.com/cover-new.png"/>
    <item>
      <title>第一集：晨光</title>
      <guid>rp-1</guid>
      <link>https://example.com/refresh/1</link>
      <description>第一集描述</description>
      <pubDate>Wed, 10 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/rp1.mp3" length="1000" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

fn fixture_sub(rss_url: &str, title: &str) -> PodcastSubscription {
  PodcastSubscription {
    id: String::new(),
    title: title.to_string(),
    rss_url: rss_url.to_string(),
    description: format!("{} 的描述", title),
    image_url: "https://example.com/cover.png".to_string(),
    website: "https://example.com".to_string(),
    categories: vec!["科技".to_string()],
    language: "zh-CN".to_string(),
    copyright: "CC BY 4.0".to_string(),
    author: "作者".to_string(),
    owner_name: "站长".to_string(),
    owner_email: "owner@example.com".to_string(),
    podcast_type: "episodic".to_string(),
    pay_type: "FREE".to_string(),
    paid_episode_count: 0,
  }
}

fn channel(xml: &str) -> Channel {
  Channel::read_from(xml.as_bytes()).unwrap()
}

type SeenValidators = Arc<Mutex<Vec<(Option<String>, Option<String>)>>>;

/// 固定结果的虚构抓取：记录收到的条件头，返回注入的结果。
fn fake_fetch(
  seen: &SeenValidators,
  result: Result<Fetched, String>,
) -> impl FnOnce(Option<String>, Option<String>) -> std::future::Ready<Result<Fetched, String>> {
  let seen = seen.clone();
  move |etag, last_modified| {
    seen.lock().unwrap().push((etag, last_modified));
    std::future::ready(result)
  }
}

/// 走真实链路同步一份固定频道（携带验证器）；requested_at 取未来时刻避免误判合并。
async fn sync_via_chain(
  store: &mut Store,
  rss_url: &str,
  xml: &str,
  etag: &str,
  last_modified: &str,
) -> EpisodesPayload {
  let fetch = move |_: Option<String>, _: Option<String>| {
    std::future::ready(Ok(Fetched::Content {
      channel: channel(xml),
      etag: Some(etag.to_string()),
      last_modified: Some(last_modified.to_string()),
    }))
  };
  match refresh_one(store, rss_url, now_ms() + 1, fetch)
    .await
    .unwrap()
  {
    ChainOutcome::Synced(payload) => payload,
    other => panic!("期望 Synced，实际 {:?}", other),
  }
}

/// 读取订阅的刷新状态行：(last_checked, last_refresh, etag, last_modified, refresh_error)。
fn refresh_row(
  store: &Store,
  rss_url: &str,
) -> (
  Option<i64>,
  Option<i64>,
  Option<String>,
  Option<String>,
  Option<String>,
) {
  store
    .conn()
    .query_row(
      "SELECT last_checked_at, last_refresh_at, etag, last_modified, refresh_error \
       FROM subscriptions WHERE rss_url = ?1",
      params![rss_url],
      |row| {
        Ok((
          row.get(0)?,
          row.get(1)?,
          row.get(2)?,
          row.get(3)?,
          row.get(4)?,
        ))
      },
    )
    .unwrap()
}

fn episode_count(store: &Store) -> i64 {
  store
    .conn()
    .query_row("SELECT COUNT(*) FROM episodes", [], |row| row.get(0))
    .unwrap()
}

// ==================== 条件请求与 304（AC-09） ====================

/// AC-09：首次同步记录验证器；304 只更新检查时间，业务数据、验证器与成功时间不动。
#[tokio::test]
async fn conditional_refresh_uses_validators_and_304_touches_check_time_only() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();

  let seen: SeenValidators = Arc::new(Mutex::new(Vec::new()));
  let first = fake_fetch(
    &seen,
    Ok(Fetched::Content {
      channel: channel(RSS_R1),
      etag: Some(ETAG_A.to_string()),
      last_modified: Some(LAST_MODIFIED_A.to_string()),
    }),
  );
  let outcome = refresh_one(&mut store, RSS_URL, now_ms() + 1, first)
    .await
    .unwrap();
  assert!(matches!(outcome, ChainOutcome::Synced(_)));
  {
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0], (None, None), "首次无验证器时不发条件头");
  }

  let (checked1, refreshed1, etag, last_modified, error) = refresh_row(&store, RSS_URL);
  assert_eq!(checked1, refreshed1, "首次同步检查与成功时间一致");
  assert_eq!(etag.as_deref(), Some(ETAG_A), "验证器随同步入库");
  assert_eq!(last_modified.as_deref(), Some(LAST_MODIFIED_A));
  assert!(error.is_none());

  // 304：回传库内验证器，仅检查时间推进
  let second = fake_fetch(&seen, Ok(Fetched::NotModified));
  let outcome = refresh_one(&mut store, RSS_URL, now_ms() + 1, second)
    .await
    .unwrap();
  assert!(matches!(outcome, ChainOutcome::NotModified(_)));
  {
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
      calls[1],
      (Some(ETAG_A.to_string()), Some(LAST_MODIFIED_A.to_string())),
      "条件请求携带库内 ETag / Last-Modified"
    );
  }
  let (checked2, refreshed2, etag2, lm2, error2) = refresh_row(&store, RSS_URL);
  assert_eq!(refreshed2, refreshed1, "304 不更改最近成功时间");
  assert!(checked2 >= refreshed1, "304 仍更新检查时间");
  assert_eq!(etag2.as_deref(), Some(ETAG_A));
  assert_eq!(lm2.as_deref(), Some(LAST_MODIFIED_A));
  assert!(error2.is_none());

  // 业务数据未动：条目数量与清单不变
  let payload = outcome.into_payload();
  assert_eq!(payload.episodes.len(), 2);
  assert_eq!(episode_count(&store), 2);
}

/// AC-09：存量不打新增标；增量刷新新集只插一次；重复刷新不重复；滚动淘汰的旧集保留。
#[tokio::test]
async fn incremental_refresh_marks_new_once_and_eviction_keeps_old_rows() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  let sub_id = store.get_subscription(RSS_URL).unwrap().unwrap().id;

  // 存量导入：不作为新更新提醒
  store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  assert!(
    store
      .episode_flags(&sub_id)
      .iter()
      .all(|(_, is_new, _)| !is_new),
    "首次存量不冒充更新"
  );

  // 链路增量刷新：新集 ep-3 打标，只插一次
  sync_via_chain(&mut store, RSS_URL, RSS_R2, ETAG_B, LAST_MODIFIED_B).await;
  let rows = store.episode_rows(&sub_id);
  assert_eq!(rows.len(), 3);
  let ep3 = rows
    .iter()
    .find(|r| r.guid.as_deref() == Some("rp-3"))
    .unwrap();
  assert!(ep3.is_new, "刷新新发现的集标记为新增");
  let ep1 = rows
    .iter()
    .find(|r| r.guid.as_deref() == Some("rp-1"))
    .unwrap();
  assert!(!ep1.is_new);

  // 重复刷新同一频道：不堆积、ID 稳定
  let payload = sync_via_chain(&mut store, RSS_URL, RSS_R2, ETAG_B, LAST_MODIFIED_B).await;
  assert_eq!(store.episode_flags(&sub_id).len(), 3, "重复刷新不堆积");
  assert_eq!(payload.episodes.len(), 3);

  // RSS 滚动淘汰 ep-2：旧行与本地缓存保留
  sync_via_chain(&mut store, RSS_URL, RSS_R3, ETAG_C, LAST_MODIFIED_C).await;
  let rows = store.episode_rows(&sub_id);
  assert_eq!(rows.len(), 3, "被滚出频道的旧集不删除");
  assert!(rows.iter().any(|r| r.guid.as_deref() == Some("rp-2")));
  let local = store.local_episodes(RSS_URL).unwrap();
  assert_eq!(local.episodes.len(), 3, "淘汰集仍可本地浏览");
}

// ==================== 失败保留缓存与脱敏（AC-10） ====================

/// AC-10：抓取失败保留缓存与最近成功时间，只记脱敏错误；重试成功后清错。
#[tokio::test]
async fn refresh_failure_keeps_cache_and_sanitizes_error() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  let (checked0, refreshed0, _, _, _) = refresh_row(&store, RSS_URL);

  let seen: SeenValidators = Arc::new(Mutex::new(Vec::new()));
  let bad = fake_fetch(
    &seen,
    Err(
      "error sending request for url (https://user:secret@feeds.example.com/private.xml?token=abc)"
        .to_string(),
    ),
  );
  let err = refresh_one(&mut store, RSS_URL, now_ms() + 1, bad)
    .await
    .unwrap_err();
  assert!(!err.contains("https"), "错误不得携带订阅地址: {}", err);
  assert!(!err.contains("secret") && !err.contains("token"), "{}", err);
  assert!(!err.contains("example.com"), "{}", err);
  assert!(err.contains("订阅地址"), "错误保留类别信息: {}", err);

  let (checked1, refreshed1, _, _, stored_error) = refresh_row(&store, RSS_URL);
  let stored = stored_error.expect("失败需落库脱敏错误");
  assert!(!stored.contains("https"), "落库错误同样脱敏: {}", stored);
  assert_eq!(refreshed1, refreshed0, "失败不更新最近成功时间");
  assert!(checked1 >= checked0, "失败仍推进检查时间");
  let local = store.local_episodes(RSS_URL).unwrap();
  assert_eq!(local.episodes.len(), 2, "失败后缓存仍可浏览");

  // 重试成功：错误清空
  sync_via_chain(&mut store, RSS_URL, RSS_R1, ETAG_A, LAST_MODIFIED_A).await;
  let (_, _, _, _, cleared) = refresh_row(&store, RSS_URL);
  assert!(cleared.is_none(), "成功后清空刷新错误");
}

/// 检查时间与失败记录：注入时钟验证字段语义（304/失败链路复用这两个入口）。
#[test]
fn check_time_and_failure_recording_use_injected_clock() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  store
    .upsert_subscription(&fixture_sub(OTHER_URL, "远山电台"), false)
    .unwrap();

  store.touch_refresh_check(RSS_URL, 1000).unwrap();
  let (checked, refreshed, _, _, error) = refresh_row(&store, RSS_URL);
  assert_eq!(checked, Some(1000));
  assert_eq!(refreshed, None, "检查不冒充成功刷新");
  assert!(error.is_none());

  store
    .record_refresh_failure(OTHER_URL, "HTTP 403", 2000)
    .unwrap();
  let (checked, refreshed, _, _, error) = refresh_row(&store, OTHER_URL);
  assert_eq!(checked, Some(2000));
  assert_eq!(refreshed, None, "失败不冒充成功刷新");
  assert_eq!(error.as_deref(), Some("HTTP 403"));
}

/// 刷新状态/过期查询：从未检查与超阈值视为过期；已退订节目不参与刷新状态。
#[test]
fn refresh_states_flag_stale_subscriptions() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let fresh_url = "https://example.com/feeds/fresh.xml";
  let stale_url = "https://example.com/feeds/stale.xml";
  let gone_url = "https://example.com/feeds/gone.xml";
  store
    .upsert_subscription(&fixture_sub(fresh_url, "新鲜台"), false)
    .unwrap();
  store
    .upsert_subscription(&fixture_sub(stale_url, "过期台"), false)
    .unwrap();
  store
    .upsert_subscription(&fixture_sub(gone_url, "退订台"), false)
    .unwrap();

  let now = now_ms();
  const HOUR: i64 = 60 * 60 * 1000;
  store
    .touch_refresh_check(fresh_url, now - 10 * 60 * 1000)
    .unwrap();
  store
    .record_refresh_failure(stale_url, "HTTP 403", now - 2 * HOUR)
    .unwrap();
  store.cancel_subscription(gone_url).unwrap();

  let states = store.refresh_states(HOUR, now).unwrap();
  let by_url = |url: &str| {
    states
      .iter()
      .find(|s| s.rss_url == url)
      .unwrap_or_else(|| panic!("缺少 {} 的状态", url))
  };
  let fresh = by_url(fresh_url);
  assert!(!fresh.stale, "10 分钟前检查过：未过期");
  assert!(fresh.refresh_error.is_none());
  let stale = by_url(stale_url);
  assert!(stale.stale, "2 小时前失败：过期");
  assert_eq!(stale.refresh_error.as_deref(), Some("HTTP 403"));
  assert!(
    states.iter().all(|s| s.rss_url != gone_url),
    "已退订节目不参与刷新状态"
  );
}

// ==================== 同节目合并与全库限流（AC-10） ====================

/// 同节目合并：等待节目锁期间已有更新写入的并发请求合并复用本地缓存，只抓一次。
#[tokio::test]
async fn concurrent_same_url_refresh_merges_into_one_fetch() {
  let dir = tempfile::tempdir().unwrap();
  let mut s1 = Store::open(dir.path()).unwrap();
  let mut s2 = Store::open(dir.path()).unwrap();
  s1.upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();

  let calls = Arc::new(AtomicUsize::new(0));
  let make_fetcher = |calls: Arc<AtomicUsize>| {
    move |_: Option<String>, _: Option<String>| {
      calls.fetch_add(1, Ordering::SeqCst);
      async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        Ok(Fetched::Content {
          channel: channel(RSS_R1),
          etag: Some(ETAG_A.to_string()),
          last_modified: None,
        })
      }
    }
  };
  let t0 = now_ms();
  let (r1, r2) = tokio::join!(
    refresh_one(&mut s1, RSS_URL, t0, make_fetcher(calls.clone())),
    refresh_one(&mut s2, RSS_URL, t0, make_fetcher(calls.clone())),
  );
  let outcomes = [r1.unwrap(), r2.unwrap()];
  let synced = outcomes
    .iter()
    .filter(|o| matches!(o, ChainOutcome::Synced(_)))
    .count();
  let merged = outcomes
    .iter()
    .filter(|o| matches!(o, ChainOutcome::Merged(_)))
    .count();
  assert_eq!(synced, 1, "一次有效抓取");
  assert_eq!(merged, 1, "等待方合并复用本地缓存");
  assert_eq!(
    calls.load(Ordering::SeqCst),
    1,
    "同节目并发只执行一次网络抓取"
  );
  // 合并方拿到完整本地缓存
  let merged_payload = outcomes
    .iter()
    .find_map(|o| match o {
      ChainOutcome::Merged(payload) => Some(payload.episodes.len()),
      _ => None,
    })
    .unwrap();
  assert_eq!(merged_payload, 2);
}

/// 并发合并只认“成功的刷新”：等待节目锁期间上一路抓取失败时，排队方必须重试抓取
/// 并如实反馈，不得把失败合并成成功（否则 AC-10 的失败反馈被第二路吞掉，错误横幅被清空）。
/// 使用专属地址：与其他用例共享的全局节目锁会互相干扰合并判定。
#[tokio::test]
async fn queued_refresh_after_failure_retries_instead_of_masking() {
  let retry_url = "https://example.com/feeds/merge-retry.xml";
  let dir = tempfile::tempdir().unwrap();
  let mut s1 = Store::open(dir.path()).unwrap();
  let mut s2 = Store::open(dir.path()).unwrap();
  s1.upsert_subscription(&fixture_sub(retry_url, "合并重试台"), false)
    .unwrap();

  let calls = Arc::new(AtomicUsize::new(0));
  let make_fetch = |calls: Arc<AtomicUsize>| {
    move |_: Option<String>, _: Option<String>| {
      let calls = calls.clone();
      async move {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
          // 第一路：网络失败（脱敏前的原始形态可能内嵌完整地址）
          Err("error sending request for url (https://feeds.example.com/private.xml)".to_string())
        } else {
          // 第二路（重试）：网络恢复
          Ok(Fetched::Content {
            channel: channel(RSS_R1),
            etag: Some(ETAG_A.to_string()),
            last_modified: None,
          })
        }
      }
    }
  };

  // 排队方在第一路发起前采样 requested_at；第一路失败落库的检查时间必然晚于它
  let requested_b = now_ms();
  let r1 = refresh_one(&mut s1, retry_url, now_ms(), make_fetch(calls.clone()))
    .await
    .err()
    .expect("第一路抓取失败应报错");
  assert!(!r1.contains("https"), "失败错误不得携带订阅地址: {}", r1);

  let outcome = refresh_one(&mut s2, retry_url, requested_b, make_fetch(calls.clone()))
    .await
    .unwrap();
  assert_eq!(
    calls.load(Ordering::SeqCst),
    2,
    "上一路失败后，排队方必须重试抓取而不是合并复用"
  );
  assert!(
    matches!(outcome, ChainOutcome::Synced(_)),
    "重试成功后如实同步，不得返回 Merged 掩盖失败: {:?}",
    outcome
  );
  let (_, _, _, _, error) = refresh_row(&s2, retry_url);
  assert!(error.is_none(), "重试成功后清空失败错误");
}

/// 全库刷新：共用单节目链路且并发受限；每节目结果齐全。
#[tokio::test]
async fn library_refresh_shares_chain_and_limits_concurrency() {
  let dir = tempfile::tempdir().unwrap();
  let seed = Store::open(dir.path()).unwrap();
  let urls: Vec<String> = (0..6)
    .map(|i| format!("https://example.com/feeds/lib{}.xml", i))
    .collect();
  for (i, url) in urls.iter().enumerate() {
    seed
      .upsert_subscription(&fixture_sub(url, &format!("全库台{}", i)), false)
      .unwrap();
  }
  drop(seed);

  let current = Arc::new(AtomicUsize::new(0));
  let peak = Arc::new(AtomicUsize::new(0));
  let fetch_count = Arc::new(AtomicUsize::new(0));
  let make_fetch = {
    let current = current.clone();
    let peak = peak.clone();
    let fetch_count = fetch_count.clone();
    move |_url: String| {
      let current = current.clone();
      let peak = peak.clone();
      let fetch_count = fetch_count.clone();
      move |_: Option<String>, _: Option<String>| {
        let current = current.clone();
        let peak = peak.clone();
        let fetch_count = fetch_count.clone();
        async move {
          fetch_count.fetch_add(1, Ordering::SeqCst);
          let now_current = current.fetch_add(1, Ordering::SeqCst) + 1;
          peak.fetch_max(now_current, Ordering::SeqCst);
          tokio::time::sleep(std::time::Duration::from_millis(20)).await;
          current.fetch_sub(1, Ordering::SeqCst);
          Ok(Fetched::Content {
            channel: channel(RSS_R1),
            etag: None,
            last_modified: None,
          })
        }
      }
    }
  };
  let results = refresh_library_feed(
    urls.clone(),
    now_ms(),
    |_| Store::open(dir.path()),
    make_fetch,
  )
  .await;

  assert_eq!(results.len(), 6, "每节目都有结果");
  for url in &urls {
    assert!(
      results
        .iter()
        .any(|(done_url, r)| done_url == url && r.is_ok()),
      "{} 应刷新成功",
      url
    );
  }
  assert_eq!(fetch_count.load(Ordering::SeqCst), 6);
  assert!(
    peak.load(Ordering::SeqCst) <= LIBRARY_REFRESH_CONCURRENCY,
    "并发受限于信号量（峰值 {}）",
    peak.load(Ordering::SeqCst)
  );
}

// ==================== 防复活与预览（AC-13 / §3.4） ====================

/// 防并发复活：已退订节目不发起网络刷新，本地缓存可读，订阅状态不变。
#[tokio::test]
async fn cancelled_subscription_is_never_resurrected_by_refresh() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  store.cancel_subscription(RSS_URL).unwrap();

  let calls = Arc::new(AtomicUsize::new(0));
  let fetch = {
    let calls = calls.clone();
    move |_: Option<String>, _: Option<String>| {
      calls.fetch_add(1, Ordering::SeqCst);
      std::future::ready(Ok(Fetched::Content {
        channel: channel(RSS_R1),
        etag: None,
        last_modified: None,
      }))
    }
  };
  let outcome = refresh_one(&mut store, RSS_URL, now_ms() + 1, fetch)
    .await
    .unwrap();
  assert!(matches!(outcome, ChainOutcome::Cancelled(_)));
  assert_eq!(calls.load(Ordering::SeqCst), 0, "已退订节目不发起网络");
  assert!(
    store.list_active_subscriptions().unwrap().is_empty(),
    "订阅保持取消状态"
  );
  assert_eq!(
    store.local_episodes(RSS_URL).unwrap().episodes.len(),
    2,
    "取消后本地缓存保留"
  );
  assert_eq!(store.episode_flags(&sub_id).len(), 2, "单集行保留");
}

/// 未订阅地址走纯解析预览：不落库，返回未入库的预解析载荷。
#[tokio::test]
async fn unknown_url_refreshes_as_preview_without_persisting() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  let fetch = move |_: Option<String>, _: Option<String>| {
    std::future::ready(Ok(Fetched::Content {
      channel: channel(RSS_R1),
      etag: None,
      last_modified: None,
    }))
  };
  let outcome = refresh_one(&mut store, RSS_URL, now_ms(), fetch)
    .await
    .unwrap();
  match outcome {
    ChainOutcome::Preview(payload) => {
      assert_eq!(payload.episodes.len(), 2);
      assert!(
        payload.episodes.iter().all(|ep| ep.id.is_empty()),
        "预览条目不入库、无稳定 ID"
      );
    }
    other => panic!("期望 Preview，实际 {:?}", other),
  }
  assert_eq!(episode_count(&store), 0, "预览不写库");
}

// ==================== 手动刷新收敛（X5，AC-09 / AC-10 / AC-13） ====================

/// X5：200 在同一短事务更新频道元数据与单集；付费状态不误清；304/失败不动元数据。
#[tokio::test]
async fn content_refresh_updates_channel_metadata_and_preserves_pay() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  let mut sub = fixture_sub(META_URL, "刷新电台");
  // 预置已知付费状态：元数据同步不得误清（付费保护）
  sub.pay_type = "PAY_EPISODE_PODCAST".to_string();
  sub.paid_episode_count = 3;
  store.upsert_subscription(&sub, true).unwrap();
  store
    .refresh_episodes_from_rss(
      META_URL,
      parse_episodes_from_channel(&channel(RSS_R1)),
      None,
    )
    .unwrap();

  let seen: SeenValidators = Arc::new(Mutex::new(Vec::new()));
  let first = fake_fetch(
    &seen,
    Ok(Fetched::Content {
      channel: channel(RSS_META),
      etag: Some(ETAG_B.to_string()),
      last_modified: Some(LAST_MODIFIED_B.to_string()),
    }),
  );
  let outcome = refresh_one(&mut store, META_URL, now_ms() + 1, first)
    .await
    .unwrap();
  assert!(matches!(outcome, ChainOutcome::Synced(_)));
  assert_eq!(seen.lock().unwrap().len(), 1, "一次内容同步只有一次抓取");

  let updated = store.get_subscription(META_URL).unwrap().unwrap();
  assert_eq!(
    updated.title, "刷新电台（改版）",
    "频道元数据随 200 同步更新"
  );
  assert_eq!(updated.description, "refresh fixture v2");
  assert_eq!(updated.website, "https://example.com/refresh-new");
  assert_eq!(updated.image_url, "https://example.com/cover-new.png");
  assert_eq!(updated.author, "新作者");
  assert_eq!(
    updated.pay_type, "PAY_EPISODE_PODCAST",
    "元数据同步不抹去已知付费状态"
  );
  assert_eq!(updated.paid_episode_count, 3);
  let (_, refreshed, etag, lm, error) = refresh_row(&store, META_URL);
  assert!(refreshed.is_some(), "200 推进最近成功时间");
  assert_eq!(etag.as_deref(), Some(ETAG_B));
  assert_eq!(lm.as_deref(), Some(LAST_MODIFIED_B));
  assert!(error.is_none());
  // 同一次刷新内单集也同步：新列表只有 rp-1，滚出的 rp-2 保留为缓存行
  assert_eq!(episode_count(&store), 2);

  // 304：元数据与业务数据一律不动
  let second = fake_fetch(&seen, Ok(Fetched::NotModified));
  let outcome = refresh_one(&mut store, META_URL, now_ms() + 1, second)
    .await
    .unwrap();
  assert!(matches!(outcome, ChainOutcome::NotModified(_)));
  assert_eq!(
    store.get_subscription(META_URL).unwrap().unwrap().title,
    "刷新电台（改版）",
    "304 不改频道元数据"
  );

  // 失败：元数据保持上次成功状态，脱敏错误落库
  let bad = fake_fetch(
    &seen,
    Err("error sending request for url (https://feeds.example.com/meta.xml)".to_string()),
  );
  refresh_one(&mut store, META_URL, now_ms() + 1, bad)
    .await
    .unwrap_err();
  assert_eq!(
    store.get_subscription(META_URL).unwrap().unwrap().title,
    "刷新电台（改版）",
    "失败不改频道元数据"
  );
  let (_, _, _, _, stored) = refresh_row(&store, META_URL);
  assert!(stored.unwrap().contains("订阅地址"), "失败错误脱敏落库");
}

/// X5 / AC-13：刷新在途（网络等待）期间另一连接取消订阅——内容到达后绝不复活订阅、
/// 不落任何业务数据（元数据/单集/验证器/成功时间），历史与进度保留，且只发一次请求。
#[tokio::test]
async fn cancel_during_in_flight_refresh_never_resurrects_subscription() {
  use tokio::sync::oneshot;

  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(GATE_URL, "刷新电台"), false)
    .unwrap();
  let stock = store
    .refresh_episodes_from_rss(
      GATE_URL,
      parse_episodes_from_channel(&channel(RSS_R1)),
      None,
    )
    .unwrap();
  let ep1 = stock.episodes[0].id.clone();
  listen_for_120s(&store, &ep1);
  let (checked0, refreshed0, _, _, _) = refresh_row(&store, GATE_URL);

  // 第二连接：模拟另一命令入口（取消订阅）在刷新的网络等待期间到达
  let other = Store::open(dir.path()).unwrap();

  let calls = Arc::new(AtomicUsize::new(0));
  let (started_tx, started_rx) = oneshot::channel::<()>();
  let (release_tx, release_rx) = oneshot::channel::<Result<Fetched, String>>();
  let fetch = {
    let calls = calls.clone();
    move |_: Option<String>, _: Option<String>| {
      let calls = calls.clone();
      async move {
        calls.fetch_add(1, Ordering::SeqCst);
        let _ = started_tx.send(());
        match release_rx.await {
          Ok(result) => result,
          Err(_) => Err("刷新等待被放弃".to_string()),
        }
      }
    }
  };
  // +1 避免同毫秒误合并：存量导入刚写入的 last_checked_at 与这里的采样可能落在
  // 同一毫秒，链路判定是“last_checked_at >= requested_at”——不 +1 会直接走 Merged
  // 复用，fetch（oneshot 门）根本不执行，在途窗口消失。
  let requested_at = now_ms() + 1;
  let gate = async {
    // 计划读取完成（当时仍 active）、网络等待已开始：此刻取消订阅
    started_rx.await.unwrap();
    other.cancel_subscription(GATE_URL).unwrap();
    // send 返回 Result<(), Result<Fetched, String>>：unwrap 会要求生产枚举 Fetched: Debug
    //（不为测试扩大生产接口）。发送成功本身仍断言——接收方必须仍在途等待这次放行。
    let released = release_tx.send(Ok(Fetched::Content {
      channel: channel(RSS_META),
      etag: Some(ETAG_B.to_string()),
      last_modified: Some(LAST_MODIFIED_B.to_string()),
    }));
    assert!(
      released.is_ok(),
      "放行在途内容失败：接收方应仍在等待（oneshot 未失效）"
    );
  };
  // join! 单线程交错：refresh_one 先读到 active 计划并进入网络等待，gate 再取消放行
  let (outcome, _) = tokio::join!(refresh_one(&mut store, GATE_URL, requested_at, fetch), gate,);
  let outcome = outcome.unwrap();

  // 取消后到达的内容不落库：返回的是未入库载荷（无稳定 ID）
  let payload = outcome.into_payload();
  assert!(
    payload.episodes.iter().all(|ep| ep.id.is_empty()),
    "取消后到达的内容不落库"
  );
  assert_eq!(calls.load(Ordering::SeqCst), 1, "单次在途刷新只发一次请求");

  // 全部断言走第二连接：订阅保持取消，元数据/验证器/成功时间未被改写
  assert!(
    other.list_active_subscriptions().unwrap().is_empty(),
    "刷新绝不复活取消的订阅"
  );
  let status: String = other
    .conn()
    .query_row(
      "SELECT status FROM subscriptions WHERE rss_url = ?1",
      params![GATE_URL],
      |row| row.get(0),
    )
    .unwrap();
  assert_eq!(status, "cancelled");
  let (checked, refreshed, etag, lm, error) = refresh_row(&other, GATE_URL);
  assert_eq!(
    (checked, refreshed),
    (checked0, refreshed0),
    "取消后不推进检查/成功时间"
  );
  assert!(etag.is_none() && lm.is_none(), "取消后到达的验证器不落库");
  assert!(error.is_none());
  let updated = other.get_subscription(GATE_URL).unwrap().unwrap();
  assert_eq!(updated.title, "刷新电台", "取消后到达的频道改版不落库");

  // 旧历史与进度保留：单集行不被改写，续播位置与历史完整
  assert_eq!(
    other.episode_flags(&sub_id).len(),
    2,
    "单集行不被取消后的内容改写"
  );
  let (position_ms, play_status) = prepared_position(&other, &ep1);
  assert_eq!(position_ms, 120_000, "取消后续播位置保留");
  assert_eq!(play_status, "in_progress");
  let (total, episode_ids, _) = history_summary(&other);
  assert_eq!(total, 1, "历史保留一条");
  assert_eq!(episode_ids, vec![ep1]);
}

// ==================== 稳定身份 × 播放状态（AC-07 / AC-13） ====================

/// 在指定单集上真实收听一轮：prepare → start → 检查点 120 秒 → 暂停结算。
fn listen_for_120s(store: &Store, episode_id: &str) -> String {
  let PlaybackReply::Prepared { generation, .. } = handle(
    store,
    PlaybackRequest::Prepare {
      episode_id: episode_id.to_string(),
    },
  )
  .unwrap() else {
    panic!("prepare 应返回 Prepared");
  };
  let PlaybackReply::Started { session_id, .. } = handle(
    store,
    PlaybackRequest::Start {
      episode_id: episode_id.to_string(),
      generation,
      position_ms: 120_000,
    },
  )
  .unwrap() else {
    panic!("start 应返回 Started");
  };
  handle(
    store,
    PlaybackRequest::Checkpoint {
      episode_id: episode_id.to_string(),
      generation,
      session_id: session_id.clone(),
      seq: 1,
      position_ms: 120_000,
      listened_ms: 30_000,
    },
  )
  .unwrap();
  handle(
    store,
    PlaybackRequest::Settle {
      episode_id: episode_id.to_string(),
      generation,
      session_id,
      seq: 2,
      position_ms: 120_000,
      listened_ms: 30_000,
      reason: SettleReason::Paused,
    },
  )
  .unwrap();
  generation.to_string()
}

fn prepared_position(store: &Store, episode_id: &str) -> (i64, String) {
  match handle(
    store,
    PlaybackRequest::Prepare {
      episode_id: episode_id.to_string(),
    },
  )
  .unwrap()
  {
    PlaybackReply::Prepared {
      position_ms,
      status,
      ..
    } => (position_ms, status),
    other => panic!("期望 Prepared，实际 {:?}", other),
  }
}

fn history_summary(store: &Store) -> (i64, Vec<String>, Vec<String>) {
  match handle(
    store,
    PlaybackRequest::History {
      query: None,
      limit: None,
      offset: None,
    },
  )
  .unwrap()
  {
    PlaybackReply::History { entries, total } => (
      total,
      entries.iter().map(|e| e.episode.id.clone()).collect(),
      entries
        .iter()
        .map(|e| e.subscription_status.clone())
        .collect(),
    ),
    other => panic!("期望 History，实际 {:?}", other),
  }
}

/// AC-07：同 GUID 刷新改标题/音频地址——单集 ID 不变，历史一条，续播位置不丢。
#[tokio::test]
async fn metadata_refresh_preserves_progress_and_history() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  let stock = store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  let ep1 = stock.episodes[0].id.clone();

  listen_for_120s(&store, &ep1);

  // 同 GUID 改标题与音频地址
  let second = sync_via_chain(&mut store, RSS_URL, RSS_R2, ETAG_B, LAST_MODIFIED_B).await;
  let refreshed_ep1 = second
    .episodes
    .iter()
    .find(|ep| ep.guid == "rp-1")
    .expect("RSS_R2 含第一集");
  assert_eq!(refreshed_ep1.id, ep1, "同 GUID 保持稳定 ID");
  assert_eq!(refreshed_ep1.title, "第一集：晨光（重制）");
  assert_eq!(
    refreshed_ep1.audio_url,
    "https://example.com/audio/rp1-v2.mp3"
  );

  let (position_ms, status) = prepared_position(&store, &ep1);
  assert_eq!(position_ms, 120_000, "续播位置不丢失");
  assert_eq!(status, "in_progress");

  let (total, episode_ids, _) = history_summary(&store);
  assert_eq!(total, 1, "同一单集只展示一条历史");
  assert_eq!(episode_ids, vec![ep1]);
}

/// AC-13：取消订阅后历史可查（保留退订节目），重订复用 ID，刷新后历史与进度可恢复。
#[tokio::test]
async fn resubscribe_restores_history_and_progress() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  let stock = store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  let ep1 = stock.episodes[0].id.clone();
  listen_for_120s(&store, &ep1);

  // 取消订阅：历史入口保留原节目
  store.cancel_subscription(RSS_URL).unwrap();
  let (total, _, statuses) = history_summary(&store);
  assert_eq!(total, 1);
  assert_eq!(statuses, vec!["cancelled".to_string()]);

  // 重新订阅：复用订阅 ID
  let again = store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台（回归）"), false)
    .unwrap();
  assert_eq!(again, sub_id, "重订复用订阅 ID");

  // 刷新：单集 ID 不变，进度与历史可恢复
  let payload = sync_via_chain(&mut store, RSS_URL, RSS_R1, ETAG_A, LAST_MODIFIED_A).await;
  assert_eq!(payload.episodes[0].id, ep1, "单集 ID 不变");
  let (position_ms, _) = prepared_position(&store, &ep1);
  assert_eq!(position_ms, 120_000, "重订后进度可恢复");
  let (total, episode_ids, statuses) = history_summary(&store);
  assert_eq!(total, 1);
  assert_eq!(episode_ids, vec![ep1]);
  assert_eq!(statuses, vec!["active".to_string()]);
}

// ==================== 本地读与最近更新（§3.4 / §3.5） ====================

/// 本地读按发布时间倒序；最近更新只含增量新集且跨节目按发布时间倒序。
#[tokio::test]
async fn local_reads_and_recent_updates_are_pub_date_ordered() {
  let dir = tempfile::tempdir().unwrap();
  let mut store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "刷新电台"), false)
    .unwrap();
  store
    .upsert_subscription(&fixture_sub(OTHER_URL, "远山电台"), false)
    .unwrap();

  // 存量
  store
    .refresh_episodes_from_rss(RSS_URL, parse_episodes_from_channel(&channel(RSS_R1)), None)
    .unwrap();
  store
    .refresh_episodes_from_rss(
      OTHER_URL,
      parse_episodes_from_channel(&channel(RSS_OTHER_V1)),
      None,
    )
    .unwrap();

  // 增量：A 新增 rp-3（12-17），B 新增 ob-2（12-24）
  sync_via_chain(&mut store, RSS_URL, RSS_R2, ETAG_B, LAST_MODIFIED_B).await;
  sync_via_chain(&mut store, OTHER_URL, RSS_OTHER_V2, ETAG_B, LAST_MODIFIED_B).await;

  // 本地缓存读：按发布时间倒序，未知时间排最后
  let local = store.local_episodes(RSS_URL).unwrap();
  let guids: Vec<&str> = local.episodes.iter().map(|ep| ep.guid.as_str()).collect();
  assert_eq!(guids, vec!["rp-3", "rp-1", "rp-2"], "发布时间倒序");
  assert_eq!(local.pay_type, "FREE");

  // 最近更新：只含增量新集，跨节目按发布时间倒序
  let updates = store.recent_updates(10).unwrap();
  let update_guids: Vec<&str> = updates.iter().map(|ep| ep.guid.as_str()).collect();
  assert_eq!(
    update_guids,
    vec!["ob-2", "rp-3"],
    "仅新增集且跨节目按发布时间倒序"
  );
  assert!(
    updates.iter().all(|ep| !ep.podcast_name.is_empty()),
    "节目名随条目返回"
  );

  let limited = store.recent_updates(1).unwrap();
  assert_eq!(limited.len(), 1);
  assert_eq!(limited[0].guid, "ob-2", "limit 生效");
}
