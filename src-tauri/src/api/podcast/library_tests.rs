//! library 子模块的离线验收测试。
//! 全部使用临时目录与虚构 RSS/JSON fixture，不访问真实播客数据、用户数据或网络。
//! 覆盖需求 §4 与 AC-07 / AC-08 / AC-11 / AC-13：数据库基础、迁移可靠性与稳定身份。

use super::library::{Store, SCHEMA_VERSION};
use super::*;
use crate::api::podcast::{parse_episodes_from_channel, PodcastEpisode, PodcastSubscription};
use rss::Channel;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use uuid::Uuid;

const LEGACY_FILE: &str = "subscriptions.json";

/// 旧 JSON fixture：三条订阅，字段齐全程度不同（第一条全量含付费信息，其余靠 serde 默认值）。
const LEGACY_JSON: &str = r#"[
  {
    "title": "夜航西飞",
    "rss_url": "https://example.com/feeds/night.xml",
    "description": "夜里起飞的谈话节目",
    "image_url": "https://example.com/night.png",
    "website": "https://example.com/night",
    "categories": ["旅行", "文学"],
    "language": "zh-CN",
    "copyright": "CC BY 4.0",
    "author": "小夜",
    "owner_name": "小夜",
    "owner_email": "night@example.com",
    "podcast_type": "episodic",
    "pay_type": "PAY_EPISODE_PODCAST",
    "paid_episode_count": 12
  },
  {
    "title": "代码与咖啡",
    "rss_url": "https://example.com/feeds/code.xml",
    "description": "工程闲谈",
    "image_url": "https://example.com/code.png",
    "website": "https://example.com/code",
    "pay_type": "FREE"
  },
  {
    "title": "山间电台",
    "rss_url": "https://example.com/feeds/hill.xml",
    "description": "户外记录",
    "image_url": "https://example.com/hill.png",
    "website": "https://example.com/hill",
    "categories": ["户外"],
    "pay_type": "FREE"
  }
]"#;

const CORRUPT_JSON: &str =
  r#"[{"title": "被截断的订阅", "rss_url": "https://example.com/feeds/truncated.xml""#;

/// 结构合法但缺少订阅地址：逐行校验必须失败。
const MISSING_URL_JSON: &str =
  r#"[{"title": "缺地址", "rss_url": "", "description": "d", "image_url": "i", "website": "w"}]"#;

const RSS_URL: &str = "https://example.com/feeds/fixture.xml";
const SHARED_AUDIO: &str = "https://example.com/audio/shared.mp3";
const SOLO_AUDIO: &str = "https://example.com/audio/solo.mp3";

/// 虚构 RSS：两集带 GUID。
const RSS_V1: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>虚构电台</title>
    <link>https://example.com/show</link>
    <description>fixture feed</description>
    <item>
      <title>第七集：出发</title>
      <guid>ep-7</guid>
      <link>https://example.com/show/7</link>
      <description>第七集描述</description>
      <pubDate>Mon, 08 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ep7-v1.mp3" length="1000" type="audio/mpeg"/>
    </item>
    <item>
      <title>第六集：路口</title>
      <guid>ep-6</guid>
      <link>https://example.com/show/6</link>
      <description>第六集描述</description>
      <pubDate>Mon, 01 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ep6.mp3" length="900" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// 同一 GUID 的第七集改了标题与音频地址，并新出现第五集（AC-07）。
const RSS_V2: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>虚构电台</title>
    <link>https://example.com/show</link>
    <description>fixture feed</description>
    <item>
      <title>第七集：改名</title>
      <guid>ep-7</guid>
      <link>https://example.com/show/7</link>
      <description>第七集新描述</description>
      <pubDate>Mon, 08 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ep7-v2.mp3" length="1100" type="audio/mpeg"/>
    </item>
    <item>
      <title>第六集：路口</title>
      <guid>ep-6</guid>
      <link>https://example.com/show/6</link>
      <description>第六集描述</description>
      <pubDate>Mon, 01 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ep6.mp3" length="900" type="audio/mpeg"/>
    </item>
    <item>
      <title>第五集：回声</title>
      <guid>ep-5</guid>
      <link>https://example.com/show/5</link>
      <description>第五集描述</description>
      <pubDate>Mon, 24 Nov 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/ep5.mp3" length="800" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

/// 虚构 RSS：两条缺失 GUID 的单集共享同一音频地址（AC-08 歧义来源）。
const RSS_GUIDLESS: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>无名电台</title>
    <link>https://example.com/anonymous</link>
    <description>fixture feed</description>
    <item>
      <title>无名一</title>
      <pubDate>Tue, 02 Dec 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/anonymous.mp3" length="700" type="audio/mpeg"/>
    </item>
    <item>
      <title>无名二</title>
      <pubDate>Tue, 25 Nov 2025 08:00:00 +0000</pubDate>
      <enclosure url="https://example.com/audio/anonymous.mp3" length="600" type="audio/mpeg"/>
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

fn fixture_ep(guid: &str, audio_url: &str, title: &str) -> PodcastEpisode {
  PodcastEpisode {
    id: String::new(),
    subscription_id: String::new(),
    title: title.to_string(),
    audio_url: audio_url.to_string(),
    guid: guid.to_string(),
    link: "https://example.com/episode".to_string(),
    image_url: String::new(),
    description: format!("{} 的描述", title),
    show_notes: String::new(),
    podcast_name: "虚构电台".to_string(),
    author: "作者".to_string(),
    episode_number: None,
    pub_date: Some("Mon, 01 Dec 2025 08:00:00 +0000".to_string()),
    duration: Some("3600".to_string()),
    chapters: Vec::new(),
    is_paid: false,
  }
}

fn channel(xml: &str) -> Channel {
  Channel::read_from(xml.as_bytes()).unwrap()
}

fn sync(store: &Store, rss_url: &str, xml: &str) -> EpisodesPayload {
  store
    .refresh_episodes_from_rss(rss_url, parse_episodes_from_channel(&channel(xml)), None)
    .unwrap()
}

type PayFeed<'a> = (&'a str, u32, &'a HashSet<String>);

fn sync_pay(store: &Store, rss_url: &str, xml: &str, pay: Option<PayFeed>) -> EpisodesPayload {
  store
    .refresh_episodes_from_rss(rss_url, parse_episodes_from_channel(&channel(xml)), pay)
    .unwrap()
}

fn raw_user_version(dir: &Path) -> i64 {
  let conn = Connection::open(dir.join("podcast.sqlite3")).unwrap();
  conn
    .query_row("PRAGMA user_version", [], |row| row.get(0))
    .unwrap()
}

fn raw_table_count(dir: &Path, table: &str) -> i64 {
  let conn = Connection::open(dir.join("podcast.sqlite3")).unwrap();
  conn
    .query_row(
      "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
      params![table],
      |row| row.get(0),
    )
    .unwrap()
}

/// AC-11：旧 JSON 完整迁移、重复迁移无重复、原文件不写不删、schema 版本化。
#[test]
fn migrates_legacy_json_once_and_preserves_file() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(dir.path().join(LEGACY_FILE), LEGACY_JSON).unwrap();
  let before = fs::read(dir.path().join(LEGACY_FILE)).unwrap();

  let store = Store::open(dir.path()).unwrap();
  let subs = store.list_active_subscriptions().unwrap();
  assert_eq!(subs.len(), 3, "三条旧订阅全部迁移");
  // 字段与顺序保留
  assert_eq!(subs[0].rss_url, "https://example.com/feeds/night.xml");
  assert_eq!(subs[0].title, "夜航西飞");
  assert_eq!(subs[0].categories, vec!["旅行", "文学"]);
  assert_eq!(subs[0].language, "zh-CN");
  assert_eq!(subs[0].copyright, "CC BY 4.0");
  assert_eq!(subs[0].owner_email, "night@example.com");
  assert_eq!(subs[0].pay_type, "PAY_EPISODE_PODCAST");
  assert_eq!(subs[0].paid_episode_count, 12);
  assert_eq!(subs[1].title, "代码与咖啡");
  assert_eq!(subs[1].pay_type, "FREE", "缺省字段按默认值补齐");
  assert_eq!(subs[1].paid_episode_count, 0);
  assert_eq!(subs[2].rss_url, "https://example.com/feeds/hill.xml");
  let ids: Vec<&str> = subs.iter().map(|s| s.id.as_str()).collect();
  for id in &ids {
    Uuid::parse_str(id).unwrap_or_else(|_| panic!("订阅 ID 必须是合法 UUID: {}", id));
  }
  assert_ne!(ids[0], ids[1]);
  assert_ne!(ids[1], ids[2]);
  drop(store);

  // 重复迁移：仅一次，无重复，ID 不变
  let store2 = Store::open(dir.path()).unwrap();
  let subs2 = store2.list_active_subscriptions().unwrap();
  assert_eq!(subs2.len(), 3);
  let ids2: Vec<&str> = subs2.iter().map(|s| s.id.as_str()).collect();
  assert_eq!(ids, ids2);
  assert_eq!(
    raw_user_version(dir.path()),
    SCHEMA_VERSION,
    "迁移完成后版本必须精确等于当前 SCHEMA_VERSION"
  );
  drop(store2);

  // 原文件不写不删
  assert_eq!(fs::read(dir.path().join(LEGACY_FILE)).unwrap(), before);
}

/// AC-11：迁移失败回滚（无半完成状态）、旧文件保持不变、可重试。
#[test]
fn migration_failure_rolls_back_and_can_retry() {
  let dir = tempfile::tempdir().unwrap();
  let legacy_path = dir.path().join(LEGACY_FILE);

  // 1) 内容截断：校验失败
  fs::write(&legacy_path, CORRUPT_JSON).unwrap();
  let before = fs::read(&legacy_path).unwrap();
  let err = Store::open(dir.path())
    .err()
    .expect("corrupt JSON must fail migration");
  assert!(
    err.contains(LEGACY_FILE),
    "错误需说明旧文件校验失败: {}",
    err
  );
  assert_eq!(fs::read(&legacy_path).unwrap(), before, "旧文件保持不变");
  assert_eq!(raw_user_version(dir.path()), 0, "迁移未提交");
  assert_eq!(
    raw_table_count(dir.path(), "subscriptions"),
    0,
    "无半完成数据"
  );
  assert_eq!(raw_table_count(dir.path(), "episodes"), 0);

  // 2) 再次重试同样失败，可反复重试且无副作用
  assert!(Store::open(dir.path()).is_err());
  assert_eq!(fs::read(&legacy_path).unwrap(), before);

  // 3) 结构非法（缺 rss_url）：逐行校验失败并回滚
  fs::write(&legacy_path, MISSING_URL_JSON).unwrap();
  let err = Store::open(dir.path())
    .err()
    .expect("empty RSS URL must fail migration");
  assert!(err.contains("rss_url"), "错误需指出缺少订阅地址: {}", err);
  assert_eq!(raw_table_count(dir.path(), "subscriptions"), 0);

  // 4) 修复文件后重试成功
  fs::write(&legacy_path, LEGACY_JSON).unwrap();
  let store = Store::open(dir.path()).unwrap();
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 3);
}

/// X7 并发首开回归（P1/AC-11，负责人 check-concurrent-migration.rs 的正式隔离版）：
/// 5 连接 Barrier 同时首启迁移 180 条虚构旧 JSON——所有调用成功、库内与返回均无重复、
/// 各连接 rss_url→稳定 ID 映射逐条一致、原 JSON 不写入；冷启动与预置 WAL 两种模式
/// 均成立，顺序重开幂等（同一批稳定 ID）。全部离线虚构数据，不自行删除任何文件。
#[test]
fn concurrent_first_open_migrates_legacy_json_exactly_once() {
  use std::collections::BTreeMap;
  use std::sync::{Arc, Barrier};
  use std::thread;

  for mode in ["cold", "wal"] {
    let dir = tempfile::tempdir().unwrap();
    let legacy: Vec<serde_json::Value> = (0..180)
      .map(|i| {
        serde_json::json!({
          "title": format!("并发台-{i}"),
          "rss_url": format!("https://example.com/feeds/concurrent-{i}.xml"),
          "description": "离线虚构订阅",
          "image_url": "https://example.com/cover.png",
          "website": "https://example.com",
          "categories": []
        })
      })
      .collect();
    let legacy_path = dir.path().join(LEGACY_FILE);
    fs::write(&legacy_path, serde_json::to_string(&legacy).unwrap()).unwrap();
    if mode == "wal" {
      // 预置 WAL 日志库（user_version 仍为 0）：迁移仍需发生，转换窗口已过
      let seed = Connection::open(dir.path().join("podcast.sqlite3")).unwrap();
      seed.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
      drop(seed);
    }
    let before = fs::read(&legacy_path).unwrap();

    let gate = Arc::new(Barrier::new(5));
    let dir_path = dir.path().to_path_buf();
    let handles: Vec<_> = (0..5)
      .map(|_| {
        let gate = Arc::clone(&gate);
        let dir_path = dir_path.clone();
        thread::spawn(move || {
          gate.wait();
          Store::open(&dir_path).and_then(|store| store.list_active_subscriptions())
        })
      })
      .collect();
    let opened: Vec<Vec<PodcastSubscription>> = handles
      .into_iter()
      .map(|handle| {
        handle
          .join()
          .unwrap()
          .unwrap_or_else(|err| panic!("{mode}: 并发首开必须全部成功: {err}"))
      })
      .collect();

    // 所有连接成功且都看到完整 180 条
    for subs in &opened {
      assert_eq!(subs.len(), 180, "{mode}: 每条连接都看到完整迁移结果");
    }
    // 相同稳定 ID：五条连接的 rss_url → id 映射逐条一致（等待者未重复导入换新 ID）
    let expected: BTreeMap<&str, &str> = opened[0]
      .iter()
      .map(|sub| (sub.rss_url.as_str(), sub.id.as_str()))
      .collect();
    assert_eq!(expected.len(), 180, "{mode}: 返回列表无重复地址");
    for subs in &opened[1..] {
      let got: BTreeMap<&str, &str> = subs
        .iter()
        .map(|sub| (sub.rss_url.as_str(), sub.id.as_str()))
        .collect();
      assert_eq!(got, expected, "{mode}: 并发连接必须看到相同稳定 ID");
    }

    // 库内无重复（迁移单次 + UNIQUE 约束），版本到位，原文件不写不删
    let conn = Connection::open(dir.path().join("podcast.sqlite3")).unwrap();
    let (total, distinct): (i64, i64) = conn
      .query_row(
        "SELECT COUNT(*), COUNT(DISTINCT rss_url) FROM subscriptions",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
      )
      .unwrap();
    assert_eq!((total, distinct), (180, 180), "{mode}: 库内无重复订阅");
    drop(conn);
    assert_eq!(
      fs::read(&legacy_path).unwrap(),
      before,
      "{mode}: 原 JSON 不写入"
    );
    assert_eq!(
      raw_user_version(dir.path()),
      SCHEMA_VERSION,
      "{mode}: 版本到位"
    );

    // 顺序重开幂等：沿用并发迁移产生的同一批稳定 ID
    let store = Store::open(dir.path()).unwrap();
    let subs = store.list_active_subscriptions().unwrap();
    let got: BTreeMap<&str, &str> = subs
      .iter()
      .map(|sub| (sub.rss_url.as_str(), sub.id.as_str()))
      .collect();
    assert_eq!(got, expected, "{mode}: 顺序重开沿用同一批稳定 ID");
  }
}

/// X7 并发首开失败回归：损坏旧 JSON 下 5 连接 Barrier 同时首启——全部以旧文件
/// 损坏原因如实失败（不因并发误报锁定/唯一约束错误）、全部整体回滚无半完成状态、
/// 原文件不变；修复文件后重试成功。
#[test]
fn concurrent_first_open_failure_rolls_back_every_connection() {
  use std::sync::{Arc, Barrier};
  use std::thread;

  let dir = tempfile::tempdir().unwrap();
  let legacy_path = dir.path().join(LEGACY_FILE);
  fs::write(&legacy_path, CORRUPT_JSON).unwrap();
  let before = fs::read(&legacy_path).unwrap();

  let gate = Arc::new(Barrier::new(5));
  let dir_path = dir.path().to_path_buf();
  let handles: Vec<_> = (0..5)
    .map(|_| {
      let gate = Arc::clone(&gate);
      let dir_path = dir_path.clone();
      thread::spawn(move || {
        gate.wait();
        match Store::open(&dir_path) {
          Ok(_) => panic!("损坏旧 JSON 下并发首开必须失败"),
          Err(err) => err,
        }
      })
    })
    .collect();
  let errors: Vec<String> = handles
    .into_iter()
    .map(|handle| handle.join().unwrap())
    .collect();
  assert_eq!(errors.len(), 5, "5 条连接全部返回");
  for err in &errors {
    assert!(
      err.contains("校验失败"),
      "失败原因必须是旧文件损坏而非并发竞争: {}",
      err
    );
    assert!(!err.contains("locked"), "并发首开不得误报锁定错误: {}", err);
    assert!(
      !err.contains("UNIQUE"),
      "并发首开不得误报唯一约束错误: {}",
      err
    );
  }
  assert_eq!(raw_user_version(dir.path()), 0, "全部回滚，版本未提交");
  assert_eq!(
    raw_table_count(dir.path(), "subscriptions"),
    0,
    "无半完成数据"
  );
  assert_eq!(fs::read(&legacy_path).unwrap(), before, "原文件不变");

  // 修复后可重试成功
  fs::write(&legacy_path, LEGACY_JSON).unwrap();
  let store = Store::open(dir.path()).unwrap();
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 3);
}

/// AC-07：同一 GUID 的单集刷新后仍是同一 ID，元数据更新、旧行不删；新增集打标。
#[test]
fn refresh_with_same_guid_keeps_stable_episode_identity() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "虚构电台"), false)
    .unwrap();

  let first = sync(&store, RSS_URL, RSS_V1);
  assert_eq!(first.episodes.len(), 2);
  assert!(first.episodes.iter().all(|ep| !ep.id.is_empty()));
  assert_ne!(first.episodes[0].id, first.episodes[1].id);

  let second = sync(&store, RSS_URL, RSS_V2);
  assert_eq!(second.episodes.len(), 3);
  assert_eq!(
    second.episodes[0].id, first.episodes[0].id,
    "同 GUID 保持稳定 ID"
  );
  assert_eq!(
    second.episodes[0].title, "第七集：改名",
    "元数据跟随 RSS 更新"
  );
  assert_eq!(
    second.episodes[0].audio_url,
    "https://example.com/audio/ep7-v2.mp3"
  );
  assert_eq!(second.episodes[1].id, first.episodes[1].id);
  assert_ne!(second.episodes[2].id, first.episodes[0].id);
  assert_ne!(second.episodes[2].id, first.episodes[1].id);

  // 旧行不删除；首次导入不打新增标，刷新新发现的集打标
  let flags = store.episode_flags(&sub_id);
  assert_eq!(flags.len(), 3);
  let flag_of = |id: &str| flags.iter().find(|f| f.0 == id).unwrap();
  assert!(!flag_of(&first.episodes[0].id).1);
  assert!(!flag_of(&first.episodes[1].id).1);
  assert!(
    flag_of(&second.episodes[2].id).1,
    "刷新新发现的集标记为新增"
  );
}

/// AC-08：GUID 优先；同 URL 不同 GUID、多个空 GUID、歧义替代标识都不误合并；
/// 唯一精确音频 URL 才可复用 ID；重复刷新不堆积重复行。
#[test]
fn ambiguous_guid_and_url_identity_is_not_merged() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let rss_url = "https://example.com/feeds/ambiguity.xml";
  let sub_id = store
    .upsert_subscription(&fixture_sub(rss_url, "歧义台"), false)
    .unwrap();

  // 同 URL 两个不同 GUID：必须独立
  let base = vec![
    fixture_ep("ep-a", SHARED_AUDIO, "甲"),
    fixture_ep("ep-b", SHARED_AUDIO, "乙"),
  ];
  let base_payload = store
    .refresh_episodes_from_rss(rss_url, base, None)
    .unwrap();
  let a_id = &base_payload.episodes[0].id;
  let b_id = &base_payload.episodes[1].id;
  assert_ne!(a_id, b_id);

  // 多个空 GUID 共享音频 URL：不得误合并
  let guidless = sync(&store, rss_url, RSS_GUIDLESS);
  let n1_id = &guidless.episodes[0].id;
  let n2_id = &guidless.episodes[1].id;
  assert_ne!(n1_id, n2_id);
  assert_ne!(n1_id, a_id);
  assert_ne!(n2_id, b_id);

  // 重复同步：幂等，ID 不变、行数不涨
  let again = sync(&store, rss_url, RSS_GUIDLESS);
  assert_eq!(again.episodes[0].id, *n1_id);
  assert_eq!(again.episodes[1].id, *n2_id);
  assert_eq!(store.episode_flags(&sub_id).len(), 4);

  // 节目内唯一精确音频 URL：无歧义替代匹配可复用 ID（标题变化也更新原行）
  let solo = store
    .refresh_episodes_from_rss(rss_url, vec![fixture_ep("", SOLO_AUDIO, "独家")], None)
    .unwrap();
  let solo_id = solo.episodes[0].id.clone();
  let solo_renamed = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("", SOLO_AUDIO, "独家（改名）")],
      None,
    )
    .unwrap();
  assert_eq!(solo_renamed.episodes[0].id, solo_id);
  assert_eq!(solo_renamed.episodes[0].title, "独家（改名）");

  // 歧义替代标识（URL 与已有两 GUID 行冲突、标题无精确匹配）：保留独立记录，不串写
  let stranger = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("", SHARED_AUDIO, "陌生来客")],
      None,
    )
    .unwrap();
  let stranger_id = stranger.episodes[0].id.clone();
  assert_ne!(stranger_id, *a_id);
  assert_ne!(stranger_id, *b_id);
  let flags = store.episode_flags(&sub_id);
  let flag_of = |id: &str| flags.iter().find(|f| f.0 == id).unwrap();
  assert_eq!(flag_of(a_id).0, *a_id);
  assert_eq!(flag_of(b_id).0, *b_id);
  // 重复刷新同一歧义条目：按标题/发布日期精确匹配复用，不堆积新行
  let stranger_again = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("", SHARED_AUDIO, "陌生来客")],
      None,
    )
    .unwrap();
  assert_eq!(stranger_again.episodes[0].id, stranger_id);
  assert_eq!(store.episode_flags(&sub_id).len(), 6);

  // 空 GUID 行后来拿到 GUID：唯一 URL 行补登 GUID 升级，而非新增
  let upgraded = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("ep-c", SOLO_AUDIO, "独家（改名）")],
      None,
    )
    .unwrap();
  assert_eq!(upgraded.episodes[0].id, solo_id, "GUID 补登复用原 ID");
  let flags = store.episode_flags(&sub_id);
  let flag_of = |id: &str| flags.iter().find(|f| f.0 == id).unwrap();
  assert!(!flag_of(&solo_id).2, "补登后 GUID 不再缺失");
  assert_eq!(flags.len(), 6);
}

/// AC-13：取消订阅保留单集与 ID，重新订阅复用同一订阅与单集 ID。
#[test]
fn resubscribe_reuses_subscription_and_episode_ids() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "虚构电台"), false)
    .unwrap();

  let first = sync(&store, RSS_URL, RSS_V1);
  let flags_before = store.episode_flags(&sub_id);

  store.cancel_subscription(RSS_URL).unwrap();
  assert!(
    store.list_active_subscriptions().unwrap().is_empty(),
    "取消后不出现在订阅列表"
  );

  // 重新订阅：复用订阅 ID，单集仍在
  let again_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "虚构电台（回归）"), false)
    .unwrap();
  assert_eq!(again_id, sub_id, "取消后重订复用订阅 ID");
  let active = store.list_active_subscriptions().unwrap();
  assert_eq!(active.len(), 1);
  assert_eq!(active[0].id, sub_id);
  assert_eq!(active[0].title, "虚构电台（回归）");

  let second = sync(&store, RSS_URL, RSS_V1);
  assert_eq!(second.episodes[0].id, first.episodes[0].id, "单集 ID 不变");
  assert_eq!(second.episodes[1].id, first.episodes[1].id);
  assert_eq!(store.episode_flags(&sub_id), flags_before, "单集行原样保留");

  // 取消不存在的地址：无副作用
  store
    .cancel_subscription("https://example.com/feeds/ghost.xml")
    .unwrap();
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 1);
}

/// 元数据缓存与付费保护：抓取失败不得抹去已知付费状态；单集付费标记只被确认的抓取覆盖。
#[test]
fn failed_pay_fetch_preserves_known_paid_state() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let mut paid = fixture_sub(RSS_URL, "付费台");
  paid.pay_type = "PAY_EPISODE_PODCAST".to_string();
  paid.paid_episode_count = 12;
  store.upsert_subscription(&paid, true).unwrap();

  // 模拟付费抓取失败后的回传（FREE/0）：保留已知付费状态
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "付费台"), false)
    .unwrap();
  let stored = store.get_subscription(RSS_URL).unwrap().unwrap();
  assert_eq!(stored.pay_type, "PAY_EPISODE_PODCAST");
  assert_eq!(stored.paid_episode_count, 12);

  // 单集付费标记：按确认的 paid_eids 标记；抓取失败（None）时保留原标记
  let eids: HashSet<String> = ["ep-7".to_string()].into_iter().collect();
  let marked = sync_pay(
    &store,
    RSS_URL,
    RSS_V1,
    Some(("PAY_EPISODE_PODCAST", 12, &eids)),
  );
  assert!(marked.episodes[0].is_paid, "ep-7 命中付费清单");
  assert!(!marked.episodes[1].is_paid);
  assert_eq!(marked.pay_type, "PAY_EPISODE_PODCAST");
  assert_eq!(marked.paid_episode_count, 12);

  let failed = sync_pay(&store, RSS_URL, RSS_V1, None);
  assert!(failed.episodes[0].is_paid, "付费补充失败不抹除已知标记");
  assert_eq!(
    failed.pay_type, "PAY_EPISODE_PODCAST",
    "回退到库内已存付费信息"
  );
  assert_eq!(failed.paid_episode_count, 12);

  // 确认转为免费才更新
  let empty: HashSet<String> = HashSet::new();
  let freed = sync_pay(&store, RSS_URL, RSS_V1, Some(("FREE", 0, &empty)));
  assert!(!freed.episodes[0].is_paid);
  assert_eq!(freed.pay_type, "FREE");
}

/// AC-08 精确反例：既有两条同地址/标题/发布日期但不同 GUID 的单集，
/// 缺失 GUID 的同条目不得按顺序挑第一条（rowid 歧义）；保持独立记录且重复刷新 ID 稳定。
#[test]
fn guidless_item_matching_ambiguous_guid_rows_stays_independent() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let rss_url = "https://example.com/feeds/twins.xml";
  let sub_id = store
    .upsert_subscription(&fixture_sub(rss_url, "双胞胎台"), false)
    .unwrap();

  let twins = vec![
    fixture_ep("ep-x", SHARED_AUDIO, "同名同日"),
    fixture_ep("ep-y", SHARED_AUDIO, "同名同日"),
  ];
  let first = store
    .refresh_episodes_from_rss(rss_url, twins, None)
    .unwrap();
  assert_ne!(first.episodes[0].id, first.episodes[1].id);

  let stranger = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("", SHARED_AUDIO, "同名同日")],
      None,
    )
    .unwrap();
  let stranger_id = stranger.episodes[0].id.clone();
  assert_ne!(stranger_id, first.episodes[0].id, "不得误选第一条 GUID 行");
  assert_ne!(stranger_id, first.episodes[1].id);
  assert_eq!(store.episode_flags(&sub_id).len(), 3, "保留独立记录");

  // 重复刷新：无歧义的独立记录保持 ID，行数不涨；两条 GUID 行原样保留
  let again = store
    .refresh_episodes_from_rss(
      rss_url,
      vec![fixture_ep("", SHARED_AUDIO, "同名同日")],
      None,
    )
    .unwrap();
  assert_eq!(again.episodes[0].id, stranger_id, "重复刷新保持 ID");
  assert_eq!(store.episode_flags(&sub_id).len(), 3);
  let rows = store.episode_rows(&sub_id);
  assert_eq!(rows.iter().filter(|row| row.guid.is_none()).count(), 1);
}

/// AC-08 精确反例：库中已有缺失 GUID 的旧行时，新批次两个不同 GUID 共用该地址，
/// 都不得补登继承旧 ID；旧行保持缺失 GUID 且元数据不变，重复刷新各自稳定。
#[test]
fn two_guids_sharing_url_do_not_inherit_legacy_guidless_row() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let rss_url = "https://example.com/feeds/legacy-url.xml";
  let sub_id = store
    .upsert_subscription(&fixture_sub(rss_url, "遗产台"), false)
    .unwrap();

  let legacy = store
    .refresh_episodes_from_rss(rss_url, vec![fixture_ep("", SOLO_AUDIO, "旧集")], None)
    .unwrap();
  let old_id = legacy.episodes[0].id.clone();

  let batch = || {
    vec![
      fixture_ep("g-1", SOLO_AUDIO, "新甲"),
      fixture_ep("g-2", SOLO_AUDIO, "新乙"),
    ]
  };
  let synced = store
    .refresh_episodes_from_rss(rss_url, batch(), None)
    .unwrap();
  assert_ne!(synced.episodes[0].id, old_id, "GUID 条目不得继承旧 ID");
  assert_ne!(synced.episodes[1].id, old_id);
  let rows = store.episode_rows(&sub_id);
  assert_eq!(rows.len(), 3);
  let old = rows.iter().find(|row| row.id == old_id).unwrap();
  assert_eq!(old.guid, None, "旧行保持缺失 GUID");
  assert_eq!(old.title, "旧集", "旧行元数据不被批次改写");
  assert_eq!(old.audio_url, SOLO_AUDIO, "旧行音频地址不被批次改写");

  let again = store
    .refresh_episodes_from_rss(rss_url, batch(), None)
    .unwrap();
  assert_eq!(
    again.episodes[0].id, synced.episodes[0].id,
    "GUID 行按 GUID 稳定"
  );
  assert_eq!(again.episodes[1].id, synced.episodes[1].id);
  assert_eq!(store.episode_flags(&sub_id).len(), 3, "旧行依旧不被认领");
}

/// AC-08 精确反例：同批“非空 GUID + 缺 GUID”共用地址，空库下调换条目次序结果一致，互不串写。
#[test]
fn mixed_guid_batch_sharing_url_is_order_independent() {
  let cases = [
    (
      "guid-first",
      vec![
        fixture_ep("g-1", SOLO_AUDIO, "同址"),
        fixture_ep("", SOLO_AUDIO, "同址"),
      ],
    ),
    (
      "guidless-first",
      vec![
        fixture_ep("", SOLO_AUDIO, "同址"),
        fixture_ep("g-1", SOLO_AUDIO, "同址"),
      ],
    ),
  ];
  for (label, batch) in cases {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let rss_url = "https://example.com/feeds/mixed.xml";
    let sub_id = store
      .upsert_subscription(&fixture_sub(rss_url, "混批台"), false)
      .unwrap();

    let payload = store
      .refresh_episodes_from_rss(rss_url, batch, None)
      .unwrap();
    assert_eq!(payload.episodes.len(), 2, "{}", label);
    let guid_item = payload.episodes.iter().find(|e| e.guid == "g-1").unwrap();
    let guidless_item = payload.episodes.iter().find(|e| e.guid.is_empty()).unwrap();
    assert_ne!(guid_item.id, guidless_item.id, "{}: 不得写进同一行", label);
    let rows = store.episode_rows(&sub_id);
    assert_eq!(rows.len(), 2, "{}", label);
    let g_row = rows.iter().find(|row| row.id == guid_item.id).unwrap();
    assert_eq!(
      g_row.guid.as_deref(),
      Some("g-1"),
      "{}: GUID 行带 GUID",
      label
    );
    let u_row = rows.iter().find(|row| row.id == guidless_item.id).unwrap();
    assert_eq!(u_row.guid, None, "{}: 缺 GUID 行保持缺失", label);
  }
}

/// AC-08 精确反例：库中已有缺失 GUID 的旧行时，混批中缺 GUID 条目认领唯一旧行，
/// GUID 条目独立新增（批次内身份不唯一，禁止补登）；调换次序结论一致。
#[test]
fn mixed_guid_batch_with_legacy_guidless_row_is_order_independent() {
  let cases = [
    (
      "guid-first",
      vec![
        fixture_ep("g-1", SOLO_AUDIO, "同批新集"),
        fixture_ep("", SOLO_AUDIO, "同批新集"),
      ],
    ),
    (
      "guidless-first",
      vec![
        fixture_ep("", SOLO_AUDIO, "同批新集"),
        fixture_ep("g-1", SOLO_AUDIO, "同批新集"),
      ],
    ),
  ];
  for (label, batch) in cases {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let rss_url = "https://example.com/feeds/mixed-legacy.xml";
    let sub_id = store
      .upsert_subscription(&fixture_sub(rss_url, "混批旧档台"), false)
      .unwrap();

    let legacy = store
      .refresh_episodes_from_rss(rss_url, vec![fixture_ep("", SOLO_AUDIO, "旧集")], None)
      .unwrap();
    let old_id = legacy.episodes[0].id.clone();

    let payload = store
      .refresh_episodes_from_rss(rss_url, batch, None)
      .unwrap();
    assert_eq!(payload.episodes.len(), 2, "{}", label);
    let guid_item = payload.episodes.iter().find(|e| e.guid == "g-1").unwrap();
    let guidless_item = payload.episodes.iter().find(|e| e.guid.is_empty()).unwrap();
    assert_eq!(
      guidless_item.id, old_id,
      "{}: 缺 GUID 条目认领唯一旧行",
      label
    );
    assert_ne!(guid_item.id, old_id, "{}: GUID 条目不继承旧 ID", label);
    let rows = store.episode_rows(&sub_id);
    assert_eq!(rows.len(), 2, "{}", label);
    let g_row = rows.iter().find(|row| row.id == guid_item.id).unwrap();
    assert_eq!(g_row.guid.as_deref(), Some("g-1"), "{}", label);
    let old = rows.iter().find(|row| row.id == old_id).unwrap();
    assert_eq!(old.guid, None, "{}: 旧行保持缺失 GUID", label);
  }
}

/// AC-11 边界：缺少旧 JSON 才按空库启动（显式钉住该行为）。
#[test]
fn missing_legacy_json_starts_with_empty_library() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  assert!(store.list_active_subscriptions().unwrap().is_empty());
  drop(store);
  assert_eq!(raw_user_version(dir.path()), SCHEMA_VERSION);
}

/// AC-11：空白旧文件按损坏处理（不得误判空库），不可读的旧文件同样失败；
/// 均整体回滚、原对象保持不变、可反复重试，修复后可成功。
#[test]
fn blank_or_unreadable_legacy_json_fails_migration_and_can_retry() {
  let dir = tempfile::tempdir().unwrap();
  let legacy_path = dir.path().join(LEGACY_FILE);

  for blank in ["", "   \n\t "] {
    fs::write(&legacy_path, blank).unwrap();
    let before = fs::read(&legacy_path).unwrap();
    let err = Store::open(dir.path()).err().expect("空白旧文件必须失败");
    assert!(err.contains(LEGACY_FILE), "错误需说明旧文件损坏: {}", err);
    assert_eq!(raw_user_version(dir.path()), 0, "迁移未提交");
    assert_eq!(
      raw_table_count(dir.path(), "subscriptions"),
      0,
      "无半完成数据"
    );
    assert_eq!(fs::read(&legacy_path).unwrap(), before, "原文件保持不变");
  }

  // 目录占位：不可读同样按失败处理，不得当作不存在
  fs::remove_file(&legacy_path).unwrap();
  fs::create_dir(&legacy_path).unwrap();
  let err = Store::open(dir.path())
    .err()
    .expect("不可读的旧文件必须失败");
  assert!(err.contains(LEGACY_FILE), "错误需说明读取失败: {}", err);
  assert_eq!(raw_user_version(dir.path()), 0);
  assert!(legacy_path.is_dir(), "原对象保持不变");

  // 修复后可重试成功
  fs::remove_dir(&legacy_path).unwrap();
  fs::write(&legacy_path, LEGACY_JSON).unwrap();
  let store = Store::open(dir.path()).unwrap();
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 3);
}

/// AC-11：文件开头合法、中途损坏（第二行起非法 JSON）整体失败回滚，原文件保持不变，可修复重试。
#[test]
fn mid_file_corruption_fails_migration_without_touching_file() {
  let dir = tempfile::tempdir().unwrap();
  let legacy_path = dir.path().join(LEGACY_FILE);
  let broken =
    "[\n  {\"title\": \"完整行\", \"rss_url\": \"https://example.com/feeds/first.xml\", \
                \"description\": \"d\", \"image_url\": \"i\", \"website\": \"w\"},\n  \
                {\"title\": \"broken\"\n";
  fs::write(&legacy_path, broken).unwrap();
  let before = fs::read(&legacy_path).unwrap();

  let err = Store::open(dir.path()).err().expect("中途损坏必须失败");
  assert!(
    err.contains("校验失败"),
    "错误需说明旧文件校验失败: {}",
    err
  );
  assert_eq!(raw_user_version(dir.path()), 0, "迁移未提交");
  assert_eq!(
    raw_table_count(dir.path(), "subscriptions"),
    0,
    "无半完成数据"
  );
  assert_eq!(fs::read(&legacy_path).unwrap(), before, "原文件保持不变");

  // 修复后可重试成功
  fs::write(&legacy_path, LEGACY_JSON).unwrap();
  let store = Store::open(dir.path()).unwrap();
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 3);
}

/// AC-08 边界：一批内同 GUID 的重复条目只写进同一行；重复刷新行数与 ID 稳定。
#[test]
fn duplicate_guid_within_batch_produces_single_row() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "同 GUID 台"), false)
    .unwrap();

  let batch = vec![
    fixture_ep("dup-1", SOLO_AUDIO, "同 GUID 条目"),
    fixture_ep(
      "dup-1",
      "https://example.com/audio/dup-alt.mp3",
      "同 GUID 条目（改址）",
    ),
  ];
  let first = store
    .refresh_episodes_from_rss(RSS_URL, batch, None)
    .unwrap();
  assert_eq!(first.episodes.len(), 2, "批次逐条返回");
  assert_eq!(
    first.episodes[0].id, first.episodes[1].id,
    "同 GUID 共用一行"
  );
  assert_eq!(
    store.episode_flags(&sub_id).len(),
    1,
    "一批内同 GUID 只产出一行"
  );
  let rows = store.episode_rows(&sub_id);
  assert_eq!(rows[0].guid.as_deref(), Some("dup-1"));

  let again = store
    .refresh_episodes_from_rss(
      RSS_URL,
      vec![fixture_ep("dup-1", SOLO_AUDIO, "同 GUID 条目")],
      None,
    )
    .unwrap();
  assert_eq!(
    again.episodes[0].id, first.episodes[0].id,
    "重复刷新 ID 稳定"
  );
  assert_eq!(store.episode_flags(&sub_id).len(), 1);
}

/// AC-08 边界：缺 GUID 且同地址/标题/发布日期的两条目首次入库保留两行独立记录；
/// 原样重复刷新按内容一致复用，不堆积新条目；数量差（1 条或 3 条）对账正确。
#[test]
fn identical_guidless_twins_stay_independent_and_do_not_pile_up() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let rss_url = "https://example.com/feeds/twins-repeat.xml";
  let sub_id = store
    .upsert_subscription(&fixture_sub(rss_url, "双生台"), false)
    .unwrap();
  let twin = || fixture_ep("", SHARED_AUDIO, "同日同名");

  let first = store
    .refresh_episodes_from_rss(rss_url, vec![twin(), twin()], None)
    .unwrap();
  assert_ne!(
    first.episodes[0].id, first.episodes[1].id,
    "首次保留独立记录"
  );
  assert_eq!(store.episode_flags(&sub_id).len(), 2);

  // 原样重复刷新：内容一致复用，零堆积
  let again = store
    .refresh_episodes_from_rss(rss_url, vec![twin(), twin()], None)
    .unwrap();
  let first_ids: HashSet<&String> = first.episodes.iter().map(|e| &e.id).collect();
  let again_ids: HashSet<&String> = again.episodes.iter().map(|e| &e.id).collect();
  assert_eq!(again_ids, first_ids, "重复刷新 ID 稳定");
  assert_eq!(store.episode_flags(&sub_id).len(), 2, "不堆积新条目");

  // 数量差：只来一条 → 复用其一，另一行保留
  let one = store
    .refresh_episodes_from_rss(rss_url, vec![twin()], None)
    .unwrap();
  assert!(
    first.episodes.iter().any(|e| e.id == one.episodes[0].id),
    "复用既有行而非新增"
  );
  assert_eq!(store.episode_flags(&sub_id).len(), 2);

  // 数量差：来三条 → 既有两行全部复用，补一条新行
  let three = store
    .refresh_episodes_from_rss(rss_url, vec![twin(), twin(), twin()], None)
    .unwrap();
  assert_eq!(three.episodes.len(), 3);
  let reused = first
    .episodes
    .iter()
    .filter(|e| three.episodes.iter().any(|t| t.id == e.id))
    .count();
  assert_eq!(reused, 2, "既有两行均被复用");
  assert_eq!(store.episode_flags(&sub_id).len(), 3, "只补数量差");
}

/// AC-08 边界：歧义键上内容不同的条目一律新增独立行，旧行元数据原样保留；
/// 重复刷新后稳定复用新增行，绝不按顺序改写歧义旧行。
#[test]
fn divergent_content_on_ambiguous_key_inserts_instead_of_overwriting() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let rss_url = "https://example.com/feeds/twins-diverge.xml";
  let sub_id = store
    .upsert_subscription(&fixture_sub(rss_url, "分岔台"), false)
    .unwrap();
  let old = || {
    let mut ep = fixture_ep("", SHARED_AUDIO, "同日同名");
    ep.description = "旧描述".to_string();
    ep
  };

  let first = store
    .refresh_episodes_from_rss(rss_url, vec![old(), old()], None)
    .unwrap();
  assert_ne!(first.episodes[0].id, first.episodes[1].id);

  // 同键但内容不同：新增独立行，歧义旧行不被动
  let fresh = || PodcastEpisode {
    description: "新描述".to_string(),
    ..fixture_ep("", SHARED_AUDIO, "同日同名")
  };
  let diverged = store
    .refresh_episodes_from_rss(rss_url, vec![fresh()], None)
    .unwrap();
  assert_eq!(
    store.episode_flags(&sub_id).len(),
    3,
    "内容不同不写入歧义旧行"
  );
  assert!(
    first
      .episodes
      .iter()
      .all(|e| e.id != diverged.episodes[0].id),
    "新增行是独立记录"
  );
  let description_of = |id: &str| -> String {
    store
      .conn()
      .query_row(
        "SELECT description FROM episodes WHERE id = ?1",
        params![id],
        |row| row.get(0),
      )
      .unwrap()
  };
  assert_eq!(
    description_of(&first.episodes[0].id),
    "旧描述",
    "旧行元数据原样"
  );
  assert_eq!(
    description_of(&first.episodes[1].id),
    "旧描述",
    "旧行元数据原样"
  );

  // 重复刷新同一新内容：复用新增行，不再堆积
  let again = store
    .refresh_episodes_from_rss(rss_url, vec![fresh()], None)
    .unwrap();
  assert_eq!(again.episodes[0].id, diverged.episodes[0].id);
  assert_eq!(store.episode_flags(&sub_id).len(), 3);
}

/// AC-11：库 schema 版本比应用更新时拒绝打开（不得当作旧库迁移或覆盖新数据）；
/// 既有数据与稳定 ID 原样保留，修复（升级应用）前无法读写该库。
#[test]
fn future_schema_version_refuses_to_open_and_keeps_data() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  let sub_id = store
    .upsert_subscription(&fixture_sub(RSS_URL, "未来版本库"), false)
    .unwrap();
  drop(store);

  // 模拟库被更新版本的应用写过：user_version 超出本程序认知
  {
    let conn = Connection::open(dir.path().join("podcast.sqlite3")).unwrap();
    conn
      .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
      .unwrap();
  }
  let err = Store::open(dir.path())
    .err()
    .expect("过新的 schema 必须拒绝打开");
  assert!(
    err.contains("版本过新"),
    "错误需说明 schema 版本过新: {}",
    err
  );

  // 库文件未被改写：版本、数据行与稳定 ID 原样保留
  let conn = Connection::open(dir.path().join("podcast.sqlite3")).unwrap();
  let version: i64 = conn
    .query_row("PRAGMA user_version", [], |row| row.get(0))
    .unwrap();
  assert_eq!(version, SCHEMA_VERSION + 1, "拒绝打开不写库");
  let count: i64 = conn
    .query_row("SELECT COUNT(*) FROM subscriptions", [], |row| row.get(0))
    .unwrap();
  assert_eq!(count, 1, "既有订阅不被清空或重建");
  let (title, stored_id): (String, String) = conn
    .query_row(
      "SELECT title, id FROM subscriptions WHERE id = ?1",
      params![sub_id],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(title, "未来版本库");
  assert_eq!(stored_id, sub_id, "稳定主键未被重建");
}

/// AC-11 / §4 保守去重（AC-08 同 URL 冲突的迁移侧）：旧 JSON 内重复地址只迁移首条，
/// 迁移不得制造重复订阅；迁移后对同一地址的正常 upsert 复用同一订阅 ID。
#[test]
fn duplicate_urls_in_legacy_json_migrate_first_entry_only() {
  let dir = tempfile::tempdir().unwrap();
  let legacy = r#"[
    {"title": "首条订阅", "rss_url": "https://example.com/feeds/dup.xml",
     "description": "首条描述", "image_url": "i", "website": "w"},
    {"title": "重复条目", "rss_url": "https://example.com/feeds/dup.xml",
     "description": "重复描述", "image_url": "i2", "website": "w2"}
  ]"#;
  fs::write(dir.path().join(LEGACY_FILE), legacy).unwrap();
  let store = Store::open(dir.path()).unwrap();
  let subs = store.list_active_subscriptions().unwrap();
  assert_eq!(subs.len(), 1, "重复地址只迁移一条");
  assert_eq!(subs[0].title, "首条订阅", "后条不得覆盖先条");
  assert_eq!(subs[0].description, "首条描述", "后条字段不得混入");

  // 迁移后的同地址 upsert 复用迁移产生的订阅 ID（UNIQUE 约束 + 保守去重）
  let migrated_id = subs[0].id.clone();
  let again_id = store
    .upsert_subscription(
      &fixture_sub("https://example.com/feeds/dup.xml", "重订同名"),
      false,
    )
    .unwrap();
  assert_eq!(again_id, migrated_id, "同地址 upsert 复用迁移的订阅 ID");
  assert_eq!(store.list_active_subscriptions().unwrap().len(), 1);
}

/// 缺 GUID 的已知付费行：付费清单无法核对（来条缺 GUID 或抓取失败）时保留标记，不误清。
#[test]
fn guidless_paid_mark_survives_unverifiable_pay_info() {
  let dir = tempfile::tempdir().unwrap();
  let store = Store::open(dir.path()).unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "付费台"), false)
    .unwrap();

  let eids: HashSet<String> = ["ep-7".to_string()].into_iter().collect();
  let marked = sync_pay(
    &store,
    RSS_URL,
    RSS_V1,
    Some(("PAY_EPISODE_PODCAST", 12, &eids)),
  );
  assert!(marked.episodes[0].is_paid, "ep-7 命中付费清单");

  // 模拟来源缺失 GUID 的已知付费行；来条同样缺 GUID（无法对照付费清单）
  let ep7 = marked.episodes[0].id.clone();
  store
    .conn()
    .execute(
      "UPDATE episodes SET guid = NULL WHERE id = ?1",
      params![ep7],
    )
    .unwrap();
  let guidless_ep7 = || {
    let mut ep = fixture_ep("", "https://example.com/audio/ep7-v1.mp3", "第七集：出发");
    ep.pub_date = Some("Mon, 08 Dec 2025 08:00:00 +0000".to_string());
    ep
  };

  // 付费清单不含该行（无法核对）：不得清除
  let empty: HashSet<String> = HashSet::new();
  let kept = store
    .refresh_episodes_from_rss(
      RSS_URL,
      vec![guidless_ep7()],
      Some(("PAY_EPISODE_PODCAST", 12, &empty)),
    )
    .unwrap();
  assert!(kept.episodes[0].is_paid, "缺 GUID 不误清已知付费标记");

  // 抓取失败（补充信息未知）：同样保留
  let failed = store
    .refresh_episodes_from_rss(RSS_URL, vec![guidless_ep7()], None)
    .unwrap();
  assert!(failed.episodes[0].is_paid, "补充信息未知不误清已知付费标记");
}

/// §3.2 / 负责人边界回归 D4：详情状态随 `local_episodes` 按稳定 ID 批量读取本地进度
/// （单条 SQL 同查，无逐集 IPC）。覆盖：无历史的手动标记已听重启后不丢、
/// 删历史后进度保留可读、同名节目按 ID 归属不串、listened_ms 来自会话快照之和。
/// 替换旧的「按节目标题查历史（limit 200）」状态来源：删史即丢、超 200 条截断、同名共享。
#[test]
fn local_episodes_batches_progress_by_stable_id() {
  use super::playback::{self, PlaybackRequest};

  let store = Store::open_in_memory().unwrap();
  // 两个同名节目（不同地址）：状态必须按稳定 ID 归属，不按节目标题共享
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "同名电台"), false)
    .unwrap();
  let twin_url = "https://example.com/feeds/twin.xml";
  store
    .upsert_subscription(&fixture_sub(twin_url, "同名电台"), false)
    .unwrap();
  let mine = sync(&store, RSS_URL, &RSS_V1);
  let twin = sync(&store, twin_url, &RSS_V1);
  let ep_mine = &mine.episodes[0];
  let ep_twin = &twin.episodes[0];
  assert_ne!(ep_mine.id, ep_twin.id, "同名节目的单集身份独立");

  let progress_of = |payload: &EpisodesPayload, id: &str| {
    payload
      .progress
      .iter()
      .find(|row| row.episode_id == id)
      .cloned()
  };
  let sessions_of = |id: &str| -> i64 {
    store
      .conn()
      .query_row(
        "SELECT COUNT(*) FROM playback_sessions WHERE episode_id = ?1",
        params![id],
        |row| row.get(0),
      )
      .unwrap()
  };

  // 无历史的手动标记已听：不开会话、不写历史，但进度行必须随批量读返回
  playback::handle(
    &store,
    PlaybackRequest::MarkFinished {
      episode_id: ep_mine.id.clone(),
    },
  )
  .unwrap();
  assert_eq!(sessions_of(&ep_mine.id), 0, "手动标记不开收听会话");
  let local = store.local_episodes(RSS_URL).unwrap();
  let row = progress_of(&local, &ep_mine.id).expect("手动标记的进度随批量读返回");
  assert_eq!(row.status, "finished", "无历史也有状态（重启后详情不丢）");
  assert_eq!(row.listened_ms, 0, "手动标记不虚增收听时长");
  assert!(
    progress_of(&local, &ep_twin.id).is_none(),
    "同名节目未播放就没有状态行，不串"
  );

  // 删除历史：会话清空、进度保留，状态仍可读（旧实现此时会丢状态）
  playback::handle(
    &store,
    PlaybackRequest::RemoveHistory {
      episode_id: ep_mine.id.clone(),
    },
  )
  .unwrap();
  assert_eq!(sessions_of(&ep_mine.id), 0);
  let local = store.local_episodes(RSS_URL).unwrap();
  assert_eq!(
    progress_of(&local, &ep_mine.id).unwrap().status,
    "finished",
    "删历史后进度保留可读"
  );

  // 真实收听：位置与会话快照之和随批量读返回
  let reply = playback::handle(
    &store,
    PlaybackRequest::Prepare {
      episode_id: ep_mine.id.clone(),
    },
  )
  .unwrap();
  let generation = match reply {
    playback::PlaybackReply::Prepared { generation, .. } => generation,
    other => panic!("期望 Prepared，实际 {:?}", other),
  };
  let reply = playback::handle(
    &store,
    PlaybackRequest::Start {
      episode_id: ep_mine.id.clone(),
      generation,
      position_ms: 60_000,
    },
  )
  .unwrap();
  let session_id = match reply {
    playback::PlaybackReply::Started { session_id, .. } => session_id,
    other => panic!("期望 Started，实际 {:?}", other),
  };
  playback::handle(
    &store,
    PlaybackRequest::Checkpoint {
      episode_id: ep_mine.id.clone(),
      generation,
      session_id,
      seq: 1,
      position_ms: 90_000,
      listened_ms: 30_000,
    },
  )
  .unwrap();
  let local = store.local_episodes(RSS_URL).unwrap();
  let row = progress_of(&local, &ep_mine.id).unwrap();
  assert_eq!(row.status, "in_progress");
  assert_eq!(row.position_ms, 90_000);
  assert_eq!(row.listened_ms, 30_000, "listened_ms 来自会话快照之和");
  assert!(row.last_played_at.is_some(), "真实收听带最近收听时间");
}

/// §3.2：订阅级批量进度读无 200 条上限——排在第 200 条之后的单集状态同样随
/// `local_episodes` 返回（旧实现按节目标题查历史 limit=200 会截断后面的单集）。
#[test]
fn local_episodes_progress_has_no_two_hundred_entry_cap() {
  use super::playback::{self, PlaybackRequest};

  let store = Store::open_in_memory().unwrap();
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "长清单"), false)
    .unwrap();
  let total = 220usize;
  let episodes: Vec<PodcastEpisode> = (0..total)
    .map(|i| {
      fixture_ep(
        &format!("bulk-{i}"),
        &format!("https://example.com/audio/bulk-{i}.mp3"),
        &format!("第{i}集"),
      )
    })
    .collect();
  let synced = store
    .refresh_episodes_from_rss(RSS_URL, episodes, None)
    .unwrap();
  assert_eq!(synced.episodes.len(), total);

  // 全部手动标已听（无历史）：每一条都必须出现在批量进度里
  for ep in &synced.episodes {
    playback::handle(
      &store,
      PlaybackRequest::MarkFinished {
        episode_id: ep.id.clone(),
      },
    )
    .unwrap();
  }
  let local = store.local_episodes(RSS_URL).unwrap();
  assert_eq!(local.progress.len(), total, "220 条全部返回，无 200 条上限");
  assert!(
    local.progress.iter().all(|row| row.status == "finished"),
    "状态按稳定 ID 一一对应"
  );
}

/// X6 §4.1：稳定订阅 ID 随单集 DTO 贯穿本地详情、prepare、历史/继续收听与最近更新——
/// 同名节目各归各订阅 ID，前端播放指示灯等归属按 ID 判定，不得凭节目标题改投。
/// prepare 返回的库内最新同 ID 载荷（含最新媒体地址）是前端绑定媒体的唯一来源：
/// RSS 改址后旧详情快照点击播放，下一次加载即用新地址（不重放旧媒体）。
#[test]
fn episode_dtos_carry_stable_subscription_id_across_paths() {
  use super::playback::{self, PlaybackRequest};

  let store = Store::open_in_memory().unwrap();
  // 两个同名节目（不同地址）：单集 DTO 必须各带各的订阅 ID
  store
    .upsert_subscription(&fixture_sub(RSS_URL, "同名电台"), false)
    .unwrap();
  let twin_url = "https://example.com/feeds/twin.xml";
  store
    .upsert_subscription(&fixture_sub(twin_url, "同名电台"), false)
    .unwrap();
  let mine = sync(&store, RSS_URL, &RSS_V1);
  let twin = sync(&store, twin_url, &RSS_V1);
  let ep_mine = &mine.episodes[0];
  let ep_twin = &twin.episodes[0];
  assert_ne!(ep_mine.id, ep_twin.id, "同名节目的单集身份独立");
  assert!(
    !ep_mine.subscription_id.is_empty() && !ep_twin.subscription_id.is_empty(),
    "详情列表单集携带稳定订阅 ID"
  );
  assert_ne!(
    ep_mine.subscription_id, ep_twin.subscription_id,
    "同名节目的订阅 ID 各归各，不得按标题共享归属"
  );

  // prepare（播放加载）路径：返回库内最新同 ID 载荷——先刷新改址再 prepare，
  // 模拟「详情页旧快照点击播放」必须读到最新媒体与订阅归属
  let changed = sync(&store, twin_url, &RSS_V2);
  let twin_fresh = changed
    .episodes
    .iter()
    .find(|ep| ep.guid == "ep-7")
    .unwrap();
  assert_eq!(
    twin_fresh.id, ep_twin.id,
    "同 GUID 保留同一单集 ID（AC-07）"
  );
  assert_ne!(
    twin_fresh.audio_url, ep_twin.audio_url,
    "刷新后媒体地址已更新"
  );
  let reply = playback::handle(
    &store,
    PlaybackRequest::Prepare {
      episode_id: ep_twin.id.clone(),
    },
  )
  .unwrap();
  let generation = match reply {
    playback::PlaybackReply::Prepared {
      episode,
      generation,
      ..
    } => {
      assert_eq!(episode.id, ep_twin.id, "prepare 返回同 ID 载荷");
      assert_eq!(episode.subscription_id, ep_twin.subscription_id);
      assert_eq!(
        episode.audio_url, twin_fresh.audio_url,
        "prepare 携带最新媒体地址"
      );
      generation
    }
    other => panic!("期望 Prepared，实际 {:?}", other),
  };

  // 真实收听一集：历史与继续收听条目内的单集同样携带订阅 ID
  let reply = playback::handle(
    &store,
    PlaybackRequest::Start {
      episode_id: ep_twin.id.clone(),
      generation,
      position_ms: 30_000,
    },
  )
  .unwrap();
  let session_id = match reply {
    playback::PlaybackReply::Started { session_id, .. } => session_id,
    other => panic!("期望 Started，实际 {:?}", other),
  };
  playback::handle(
    &store,
    PlaybackRequest::Checkpoint {
      episode_id: ep_twin.id.clone(),
      generation,
      session_id,
      seq: 1,
      position_ms: 60_000,
      listened_ms: 30_000,
    },
  )
  .unwrap();
  let reply = playback::handle(
    &store,
    PlaybackRequest::History {
      query: None,
      limit: None,
      offset: None,
    },
  )
  .unwrap();
  match reply {
    playback::PlaybackReply::History { entries, .. } => {
      let entry = entries
        .iter()
        .find(|e| e.episode.id == ep_twin.id)
        .expect("历史包含该集");
      assert_eq!(entry.episode.subscription_id, ep_twin.subscription_id);
      assert_eq!(entry.subscription_id, ep_twin.subscription_id);
    }
    other => panic!("期望 History，实际 {:?}", other),
  }
  let reply = playback::handle(&store, PlaybackRequest::ContinueListening { limit: None }).unwrap();
  match reply {
    playback::PlaybackReply::ContinueListening { entries } => {
      let entry = entries
        .iter()
        .find(|e| e.episode.id == ep_twin.id)
        .expect("继续收听包含该集");
      assert_eq!(entry.episode.subscription_id, ep_twin.subscription_id);
    }
    other => panic!("期望 ContinueListening，实际 {:?}", other),
  }

  // 最近更新（跨节目）：增量入库的新集各带各的订阅 ID
  let recent = store.recent_updates(20).unwrap();
  assert_eq!(recent.len(), 1, "仅增量入库的新集出现在最近更新");
  assert_eq!(recent[0].subscription_id, ep_twin.subscription_id);
}
