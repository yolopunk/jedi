//! playback 子模块的离线验收测试。
//! 全部使用内存库（重开场景用临时目录文件库）与虚构单集，不访问真实播客数据、用户数据或网络。
//! 覆盖需求 §3.3 与 AC-01 / AC-02 / AC-03 / AC-04 / AC-05 / AC-06 / AC-12 / AC-13 / AC-14 / AC-15。
//! 另覆盖 P2 修订语义：会话内从 0 起算的快照、同代次未结算会话 start 零写入复用、
//! 已暂停后同代恢复以已保存位置为准、同 seq 重放只读、首次结算 seq 严格大于已用序号、
//! 会话内累计单调不减、恢复与手动重置不重开会话、历史排序只按实际播放。

use super::library::Store;
use super::playback::{handle, HistoryEntry, PlaybackReply, PlaybackRequest, SettleReason};
use crate::api::podcast::{PodcastEpisode, PodcastSubscription};
use rusqlite::params;
use std::path::Path;

const RSS_URL: &str = "https://example.com/feeds/playback.xml";

// ==================== fixture ====================

fn fixture_sub() -> PodcastSubscription {
  PodcastSubscription {
    id: String::new(),
    title: "虚构电台".to_string(),
    rss_url: RSS_URL.to_string(),
    description: "播放验收用订阅".to_string(),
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

fn fixture_ep(index: usize, title: &str) -> PodcastEpisode {
  PodcastEpisode {
    id: String::new(),
    subscription_id: String::new(),
    title: title.to_string(),
    audio_url: format!("https://example.com/audio/ep{}.mp3", index),
    guid: format!("ep-{}", index),
    link: format!("https://example.com/episode/{}", index),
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

/// 把订阅与指定数量的单集写入库（内存或文件库均可）。
fn seed_episodes(store: &Store, titles: &[&str]) {
  store.upsert_subscription(&fixture_sub(), false).unwrap();
  let episodes: Vec<PodcastEpisode> = titles
    .iter()
    .enumerate()
    .map(|(i, title)| fixture_ep(i + 1, title))
    .collect();
  store
    .refresh_episodes_from_rss(RSS_URL, episodes, None)
    .unwrap();
}

fn in_memory_store(titles: &[&str]) -> Store {
  let store = Store::open_in_memory().unwrap();
  seed_episodes(&store, titles);
  store
}

fn file_store(dir: &Path, titles: &[&str]) -> Store {
  let store = Store::open(dir).unwrap();
  seed_episodes(&store, titles);
  store
}

fn episode_ids(store: &Store) -> Vec<String> {
  let mut stmt = store
    .conn()
    .prepare("SELECT id FROM episodes ORDER BY rowid")
    .unwrap();
  stmt
    .query_map([], |row| row.get::<_, String>(0))
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

// ==================== 请求构造 ====================

fn prepare(ep: &str) -> PlaybackRequest {
  PlaybackRequest::Prepare {
    episode_id: ep.to_string(),
  }
}

fn start(ep: &str, gen: i64, pos: i64) -> PlaybackRequest {
  PlaybackRequest::Start {
    episode_id: ep.to_string(),
    generation: gen,
    position_ms: pos,
  }
}

#[allow(clippy::too_many_arguments)]
fn ck(ep: &str, gen: i64, sid: &str, seq: i64, pos: i64, listened: i64) -> PlaybackRequest {
  PlaybackRequest::Checkpoint {
    episode_id: ep.to_string(),
    generation: gen,
    session_id: sid.to_string(),
    seq,
    position_ms: pos,
    listened_ms: listened,
  }
}

#[allow(clippy::too_many_arguments)]
fn st(
  ep: &str,
  gen: i64,
  sid: &str,
  seq: i64,
  pos: i64,
  listened: i64,
  reason: SettleReason,
) -> PlaybackRequest {
  PlaybackRequest::Settle {
    episode_id: ep.to_string(),
    generation: gen,
    session_id: sid.to_string(),
    seq,
    position_ms: pos,
    listened_ms: listened,
    reason,
  }
}

fn hist(query: Option<&str>) -> PlaybackRequest {
  PlaybackRequest::History {
    query: query.map(str::to_string),
    limit: None,
    offset: None,
  }
}

fn listening() -> PlaybackRequest {
  PlaybackRequest::ContinueListening { limit: None }
}

// ==================== 响应解包 ====================

fn prepared(reply: PlaybackReply) -> (i64, i64, String) {
  match reply {
    PlaybackReply::Prepared {
      generation,
      position_ms,
      status,
      ..
    } => (generation, position_ms, status),
    other => panic!("期望 Prepared，实际 {:?}", other),
  }
}

fn started(reply: PlaybackReply) -> String {
  match reply {
    PlaybackReply::Started { session_id, .. } => session_id,
    other => panic!("期望 Started，实际 {:?}", other),
  }
}

fn applied(reply: PlaybackReply) -> (i64, i64) {
  match reply {
    PlaybackReply::Applied {
      position_ms,
      listened_ms,
      ..
    } => (position_ms, listened_ms),
    other => panic!("期望 Applied，实际 {:?}", other),
  }
}

fn settled(reply: PlaybackReply) -> (i64, String) {
  match reply {
    PlaybackReply::Settled {
      position_ms,
      status,
      ..
    } => (position_ms, status),
    other => panic!("期望 Settled，实际 {:?}", other),
  }
}

fn marked(reply: PlaybackReply) -> (String, i64) {
  match reply {
    PlaybackReply::Marked {
      status,
      position_ms,
    } => (status, position_ms),
    other => panic!("期望 Marked，实际 {:?}", other),
  }
}

fn history_entries(reply: PlaybackReply) -> Vec<HistoryEntry> {
  match reply {
    PlaybackReply::History { entries, .. } => entries,
    other => panic!("期望 History，实际 {:?}", other),
  }
}

fn continue_entries(reply: PlaybackReply) -> Vec<String> {
  match reply {
    PlaybackReply::ContinueListening { entries } => {
      entries.into_iter().map(|e| e.episode.id).collect()
    }
    other => panic!("期望 ContinueListening，实际 {:?}", other),
  }
}

// ==================== 操作辅助 ====================

fn do_prepare(store: &Store, ep: &str) -> (i64, i64, String) {
  prepared(handle(store, prepare(ep)).unwrap())
}

fn do_start(store: &Store, ep: &str, gen: i64, pos: i64) -> String {
  started(handle(store, start(ep, gen, pos)).unwrap())
}

#[allow(clippy::too_many_arguments)]
fn do_ck(
  store: &Store,
  ep: &str,
  gen: i64,
  sid: &str,
  seq: i64,
  pos: i64,
  listened: i64,
) -> (i64, i64) {
  applied(handle(store, ck(ep, gen, sid, seq, pos, listened)).unwrap())
}

#[allow(clippy::too_many_arguments)]
fn do_settle(
  store: &Store,
  ep: &str,
  gen: i64,
  sid: &str,
  seq: i64,
  pos: i64,
  listened: i64,
  reason: SettleReason,
) -> (i64, String) {
  settled(handle(store, st(ep, gen, sid, seq, pos, listened, reason)).unwrap())
}

fn do_history(store: &Store, query: Option<&str>) -> Vec<HistoryEntry> {
  history_entries(handle(store, hist(query)).unwrap())
}

// ==================== 库内自省 ====================

fn progress_of(store: &Store, ep: &str) -> (i64, String) {
  store
    .conn()
    .query_row(
      "SELECT position_ms, status FROM playback_progress WHERE episode_id = ?1",
      params![ep],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

fn session_count(store: &Store) -> i64 {
  store
    .conn()
    .query_row("SELECT COUNT(*) FROM playback_sessions", [], |row| {
      row.get(0)
    })
    .unwrap()
}

/// (ended_at 是否非空, end_reason, listened_ms)
fn session_row(store: &Store, sid: &str) -> (bool, Option<String>, i64) {
  store
    .conn()
    .query_row(
      "SELECT ended_at, end_reason, listened_ms FROM playback_sessions WHERE id = ?1",
      params![sid],
      |row| {
        Ok((
          row.get::<_, Option<i64>>(0)?.is_some(),
          row.get(1)?,
          row.get(2)?,
        ))
      },
    )
    .unwrap()
}

fn session_updated_at(store: &Store, sid: &str) -> i64 {
  store
    .conn()
    .query_row(
      "SELECT updated_at FROM playback_sessions WHERE id = ?1",
      params![sid],
      |row| row.get(0),
    )
    .unwrap()
}

// ==================== 基础语义 ====================

/// 分配代次不算收听：不开会话、不产生历史与继续收听；重复 prepare 递增代次。
#[test]
fn prepare_assigns_generation_without_listening() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen1, pos, status) = do_prepare(&store, &ep);
  assert_eq!((pos, status.as_str()), (0, "unplayed"));
  assert_eq!(session_count(&store), 0, "分配代次不开会话");
  assert!(do_history(&store, None).is_empty(), "读取不产生历史");
  assert!(continue_entries(handle(&store, listening()).unwrap()).is_empty());

  let (gen2, _, _) = do_prepare(&store, &ep);
  assert!(gen2 > gen1, "重复 prepare 递增代次");

  // 旧代次 start 被拒绝
  assert!(handle(&store, start(&ep, gen1, 0)).is_err());
  // 未入库的单集被拒绝
  assert!(handle(&store, prepare("not-in-db")).is_err());
}

// ==================== AC-01 ====================

/// 听到 120 秒暂停退出，重开后位置恢复、历史唯一。
#[test]
fn ac01_resume_position_and_unique_history_survive_restart() {
  let dir = tempfile::tempdir().unwrap();
  let store = file_store(dir.path(), &["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);
  do_ck(&store, &ep, gen, &sid, 2, 120_000, 60_000);
  do_settle(
    &store,
    &ep,
    gen,
    &sid,
    3,
    120_000,
    60_000,
    SettleReason::Paused,
  );
  drop(store);

  let store2 = Store::open(dir.path()).unwrap();
  let (_, position, status) = do_prepare(&store2, &ep);
  assert_eq!(position, 120_000, "重开后恢复最后保存位置");
  assert_eq!(status, "in_progress");
  let entries = do_history(&store2, None);
  assert_eq!(entries.len(), 1, "历史唯一");
  assert_eq!(entries[0].episode.id, ep);
  assert_eq!(entries[0].position_ms, 120_000);
  assert_eq!(entries[0].listened_ms, 60_000);
  assert_eq!(entries[0].subscription_title, "虚构电台");
}

// ==================== AC-02 ====================

/// 两个单集位置独立；A 的迟到事件被拒绝，且绝不写入 B；重开后位置保持。
#[test]
fn ac02_positions_independent_and_late_writes_rejected() {
  let dir = tempfile::tempdir().unwrap();
  let store = file_store(dir.path(), &["甲集", "乙集"]);
  let eps = episode_ids(&store);
  let (a, b) = (eps[0].clone(), eps[1].clone());

  let (gen_a, _, _) = do_prepare(&store, &a);
  let sid_a = do_start(&store, &a, gen_a, 0);
  do_ck(&store, &a, gen_a, &sid_a, 1, 120_000, 60_000);
  do_settle(
    &store,
    &a,
    gen_a,
    &sid_a,
    2,
    120_000,
    60_000,
    SettleReason::Paused,
  );

  let (gen_b, _, _) = do_prepare(&store, &b);
  let sid_b = do_start(&store, &b, gen_b, 0);
  do_ck(&store, &b, gen_b, &sid_b, 1, 37_000, 20_000);

  // 切回 A：先结算 B（switched 使 B 旧代次失效），再重新绑定 A
  do_settle(
    &store,
    &b,
    gen_b,
    &sid_b,
    2,
    37_000,
    20_000,
    SettleReason::Switched,
  );
  let (gen_a2, pos_a2, _) = do_prepare(&store, &a);
  assert_eq!(pos_a2, 120_000, "重新绑定恢复 A 的位置");
  let sid_a2 = do_start(&store, &a, gen_a2, 120_000);
  do_ck(&store, &a, gen_a2, &sid_a2, 1, 130_000, 10_000);

  // A 的迟到事件（旧代次）被拒绝
  let err = handle(&store, ck(&a, gen_a, &sid_a, 3, 999_000, 999_000)).unwrap_err();
  assert!(err.contains("代次"), "错误需说明代次失效: {}", err);
  assert_eq!(progress_of(&store, &b).0, 37_000, "B 不受 A 迟到事件影响");
  drop(store);

  let store2 = Store::open(dir.path()).unwrap();
  assert_eq!(do_prepare(&store2, &a).1, 130_000, "重开后 A 独立保持");
  assert_eq!(do_prepare(&store2, &b).1, 37_000, "重开后 B 独立保持");
}

// ==================== AC-03 ====================

/// 主动回退是最后一次有效操作：旧写入最后到达也被拒绝，位置不回跳。
#[test]
fn ac03_user_rollback_wins_over_stale_write() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  let (_, _) = do_ck(&store, &ep, gen, &sid, 1, 605_000, 300_000);

  // 主动回退至 120 秒
  let (pos, _) = do_ck(&store, &ep, gen, &sid, 2, 120_000, 300_000);
  assert_eq!(pos, 120_000);

  // 旧写入（605 秒）最后到达：拒绝，不覆盖
  assert!(handle(&store, ck(&ep, gen, &sid, 1, 605_000, 300_000)).is_err());

  // 同 seq 幂等重放：位置与累计均不变（AC-15 重试安全）
  let (pos2, listened2) = do_ck(&store, &ep, gen, &sid, 2, 120_000, 300_000);
  assert_eq!((pos2, listened2), (120_000, 300_000));
  assert_eq!(progress_of(&store, &ep).0, 120_000, "最终为回退后的位置");
}

/// AC-03 审查补充：605 秒有效位置回退至 120 秒后，迟到的 start(605 秒) 重试直接复用
/// 未结算会话且零写入——最终保持 120 秒，历史时间、收听时间与修订号都不变。
#[test]
fn ac03_late_retry_start_after_rollback_writes_nothing() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 605_000, 300_000);
  // 主动回退至 120 秒
  do_ck(&store, &ep, gen, &sid, 2, 120_000, 300_000);

  let (revision, last_played_at): (i64, i64) = store
    .conn()
    .query_row(
      "SELECT revision, last_played_at FROM playback_progress WHERE episode_id = ?1",
      params![ep],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  let updated_at = session_updated_at(&store, &sid);

  // 迟到重试 start(605 秒)：复用未结算会话且不写任何位置、时长、修订与时间
  let again = do_start(&store, &ep, gen, 605_000);
  assert_eq!(again, sid, "迟到重试复用未结算会话");
  assert_eq!(
    progress_of(&store, &ep).0,
    120_000,
    "迟到 start 不覆盖用户主动回退"
  );
  let (revision2, last_played_at2): (i64, i64) = store
    .conn()
    .query_row(
      "SELECT revision, last_played_at FROM playback_progress WHERE episode_id = ?1",
      params![ep],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(
    (revision, last_played_at),
    (revision2, last_played_at2),
    "修订号与收听时间不变"
  );
  assert_eq!(session_updated_at(&store, &sid), updated_at, "会话时间不变");
  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 1);
  assert_eq!(entries[0].last_played_at, updated_at, "历史时间不变");
  assert_eq!(entries[0].position_ms, 120_000);
}

// ==================== AC-04 ====================

/// 暂停、缓冲与 seek 跳过不计入时长；2 倍速听 60 秒只累计约 60 秒实际时长。
/// `listened_ms` 是本次会话内从 0 开始的实际播放快照：新会话不继承上一段的累计。
#[test]
fn ac04_listened_time_excludes_pause_seek_and_buffers() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid1 = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid1, 1, 60_000, 30_000);
  // 暂停 30 秒（无检查点）：结算快照不虚增
  do_settle(
    &store,
    &ep,
    gen,
    &sid1,
    2,
    60_000,
    30_000,
    SettleReason::Paused,
  );
  assert_eq!(session_row(&store, &sid1).2, 30_000);

  // 恢复播放进入新会话
  let sid2 = do_start(&store, &ep, gen, 60_000);
  assert_ne!(sid2, sid1);
  // seek 跳过 40 分钟：位置跳变，本次会话累计快照仍从 0 开始（跳转距离不计为收听时长）
  let (_, listened) = do_ck(&store, &ep, gen, &sid2, 1, 2_460_000, 0);
  assert_eq!(listened, 0);
  // 2 倍速听 60 秒：媒体位置 +120 秒，本次会话实际时长 +60 秒
  let (_, listened) = do_ck(&store, &ep, gen, &sid2, 2, 2_580_000, 60_000);
  assert_eq!(listened, 60_000);
  do_settle(
    &store,
    &ep,
    gen,
    &sid2,
    3,
    2_580_000,
    60_000,
    SettleReason::Paused,
  );
  assert_eq!(
    session_row(&store, &sid2).2,
    60_000,
    "第二个会话只累计 60 秒"
  );

  let entries = do_history(&store, None);
  assert_eq!(entries[0].listened_ms, 90_000, "历史合计为两段会话快照之和");
  assert_eq!(entries[0].position_ms, 2_580_000);
}

// ==================== AC-05 ====================

/// 未发生真实播放则无历史无会话；缓冲恢复复用同一会话，不重复累计。
#[test]
fn ac05_no_session_without_real_playback_and_rebuffer_reuses_session() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  // 点击播放被拦截 / 网络错误：只到 prepare 为止，无历史无会话
  let (gen, _, _) = do_prepare(&store, &ep);
  assert_eq!(session_count(&store), 0);
  assert!(do_history(&store, None).is_empty());

  // 真实播放
  let sid = do_start(&store, &ep, gen, 0);
  assert_eq!(session_count(&store), 1);
  do_ck(&store, &ep, gen, &sid, 1, 30_000, 15_000);

  // 重新缓冲后恢复播放：同代次复用会话，不重复建会话、不重置累计
  let again = do_start(&store, &ep, gen, 30_000);
  assert_eq!(again, sid, "缓冲恢复复用未结算会话");
  assert_eq!(session_count(&store), 1);
  let (_, listened) = do_ck(&store, &ep, gen, &sid, 2, 60_000, 45_000);
  assert_eq!(listened, 45_000, "复用会话不重置累计");

  // 暂停后再恢复：旧会话已结算，新会话另起一段
  do_settle(
    &store,
    &ep,
    gen,
    &sid,
    3,
    60_000,
    45_000,
    SettleReason::Paused,
  );
  let sid2 = do_start(&store, &ep, gen, 60_000);
  assert_ne!(sid2, sid);
}

// ==================== AC-06 ====================

/// 自然结束→已听完；手动已听不虚构时长；手动未听重置进度但保留历史；
/// 拖到末端不算自然听完。
#[test]
fn ac06_status_transitions_follow_rules() {
  let store = in_memory_store(&["自然结束", "手动标记", "拖到末端"]);
  let eps = episode_ids(&store);
  let (e1, e2, e3) = (eps[0].clone(), eps[1].clone(), eps[2].clone());

  // 自然播放结束：标记已听完
  let (gen1, _, _) = do_prepare(&store, &e1);
  let sid1 = do_start(&store, &e1, gen1, 0);
  do_ck(&store, &e1, gen1, &sid1, 1, 3_600_000, 1_800_000);
  let ended = st(
    &e1,
    gen1,
    &sid1,
    2,
    3_600_000,
    1_800_000,
    SettleReason::Ended,
  );
  let (_, status) = settled(handle(&store, ended).unwrap());
  assert_eq!(status, "finished");
  assert_eq!(do_prepare(&store, &e1).2, "finished");

  // 手动标记已听：位置与历史累计都不虚构
  let (gen2, _, _) = do_prepare(&store, &e2);
  let sid2 = do_start(&store, &e2, gen2, 0);
  do_ck(&store, &e2, gen2, &sid2, 1, 100_000, 50_000);
  do_settle(
    &store,
    &e2,
    gen2,
    &sid2,
    2,
    100_000,
    50_000,
    SettleReason::Paused,
  );
  let finished = PlaybackRequest::MarkFinished {
    episode_id: e2.clone(),
  };
  let (status, position_ms) = marked(handle(&store, finished).unwrap());
  assert_eq!(status, "finished");
  assert_eq!(position_ms, 100_000, "标记已听保留原位置");
  let entries = do_history(&store, Some("手动"));
  assert_eq!(entries.len(), 1);
  assert_eq!(entries[0].listened_ms, 50_000, "手动标记不虚构收听时长");
  assert_eq!(do_prepare(&store, &e2).2, "finished");

  // 手动标记未听：进度归零，历史收听会话保留
  handle(
    &store,
    PlaybackRequest::MarkUnplayed {
      episode_id: e2.clone(),
    },
  )
  .unwrap();
  assert_eq!(progress_of(&store, &e2), (0, "unplayed".to_string()));
  assert_eq!(
    do_history(&store, Some("手动")).len(),
    1,
    "标记未听不抹除历史"
  );
  assert!(continue_entries(handle(&store, listening()).unwrap()).is_empty());

  // 主动拖到末端并暂停：不等于自然听完
  let (gen3, _, _) = do_prepare(&store, &e3);
  let sid3 = do_start(&store, &e3, gen3, 0);
  do_ck(&store, &e3, gen3, &sid3, 1, 3_600_000, 10_000);
  let (_, status) = do_settle(
    &store,
    &e3,
    gen3,
    &sid3,
    2,
    3_600_000,
    10_000,
    SettleReason::Paused,
  );
  assert_eq!(status, "in_progress", "仅跳到末端不是自然听完");

  // 已听完的单集再次播放：从头开始并回到收听中
  let (gen1b, _, _) = do_prepare(&store, &e1);
  let sid1b = do_start(&store, &e1, gen1b, 0);
  do_ck(&store, &e1, gen1b, &sid1b, 1, 1_000, 500);
  let (_, status) = progress_of(&store, &e1);
  assert_eq!(status, "in_progress");
}

// ==================== AC-12 ====================

/// 移除/清空历史后旧写入不能复活历史；默认保留进度；再次真实播放才重建历史。
#[test]
fn ac12_removed_history_not_resurrected_by_stale_writes() {
  let store = in_memory_store(&["被移除的集", "另一集"]);
  let eps = episode_ids(&store);
  let (e1, e2) = (eps[0].clone(), eps[1].clone());

  let (gen1, _, _) = do_prepare(&store, &e1);
  let sid1 = do_start(&store, &e1, gen1, 0);
  do_ck(&store, &e1, gen1, &sid1, 1, 100_000, 50_000);
  do_settle(
    &store,
    &e1,
    gen1,
    &sid1,
    2,
    100_000,
    50_000,
    SettleReason::Paused,
  );

  // 移除单条历史
  handle(
    &store,
    PlaybackRequest::RemoveHistory {
      episode_id: e1.clone(),
    },
  )
  .unwrap();
  // 旧写入排队到达：被旧代次保护拒绝，历史不复活
  assert!(handle(&store, ck(&e1, gen1, &sid1, 3, 200_000, 60_000)).is_err());
  assert!(do_history(&store, None).is_empty(), "历史已移除");
  assert_eq!(
    progress_of(&store, &e1),
    (100_000, "in_progress".to_string()),
    "默认保留进度"
  );

  // 再次真实播放后历史重建且唯一
  let (gen2, _, _) = do_prepare(&store, &e1);
  let sid2 = do_start(&store, &e1, gen2, 100_000);
  do_ck(&store, &e1, gen2, &sid2, 1, 110_000, 5_000);
  do_settle(
    &store,
    &e1,
    gen2,
    &sid2,
    2,
    110_000,
    5_000,
    SettleReason::Paused,
  );
  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 1, "再次收听重建唯一历史");

  // 清空历史：全部会话删除，进度保留，所有旧代次失效
  do_prepare(&store, &e2);
  handle(&store, PlaybackRequest::ClearHistory).unwrap();
  assert_eq!(session_count(&store), 0);
  assert!(do_history(&store, None).is_empty());
  assert_eq!(progress_of(&store, &e1).0, 110_000, "清空历史保留进度");
  assert!(
    handle(&store, ck(&e1, gen2, &sid2, 3, 500_000, 9_999)).is_err(),
    "旧代次写入失效"
  );
}

/// AC-12 / §3.1：正在播放时移除单条/清空全部历史——旧代次在途写入立即失效（不复活历史），
/// 进度默认保留；删除点之后的真实播放重新建会话，只累计删除后的实际收听。
#[test]
fn history_removal_during_playback_rejects_stale_writes_and_rebuilds() {
  let store = in_memory_store(&["播放中移除", "播放中清空"]);
  let eps = episode_ids(&store);
  let (e1, e2) = (eps[0].clone(), eps[1].clone());

  // e1 在播（会话未结算）时移除单条历史
  let (gen1, _, _) = do_prepare(&store, &e1);
  let sid1 = do_start(&store, &e1, gen1, 0);
  do_ck(&store, &e1, gen1, &sid1, 1, 100_000, 50_000);
  handle(
    &store,
    PlaybackRequest::RemoveHistory {
      episode_id: e1.clone(),
    },
  )
  .unwrap();
  // 删除前排队的旧写入（旧代次 + 已删除会话）被拒绝，历史不复活
  let err = handle(&store, ck(&e1, gen1, &sid1, 2, 150_000, 80_000)).unwrap_err();
  assert!(err.contains("代次"), "删除使旧代次立即失效: {}", err);
  assert_eq!(session_count(&store), 0, "在播会话随历史一并删除");
  assert_eq!(
    progress_of(&store, &e1),
    (100_000, "in_progress".to_string()),
    "默认保留进度与状态"
  );
  assert!(do_history(&store, None).is_empty());

  // 删除点之后的真实播放：重新建会话，只累计新的实际收听
  let (gen1b, pos, _) = do_prepare(&store, &e1);
  assert_eq!(pos, 100_000, "续播位置不因删除历史而丢失");
  let sid1b = do_start(&store, &e1, gen1b, 100_000);
  do_ck(&store, &e1, gen1b, &sid1b, 1, 110_000, 5_000);
  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 1, "删除后的真实播放重建历史");
  assert_eq!(entries[0].listened_ms, 5_000, "只累计删除点之后的收听");

  // e2 在播时清空全部历史：所有单集的旧代次同时失效，进度保留
  let (gen2, _, _) = do_prepare(&store, &e2);
  let sid2 = do_start(&store, &e2, gen2, 0);
  do_ck(&store, &e2, gen2, &sid2, 1, 30_000, 20_000);
  let cleared = match handle(&store, PlaybackRequest::ClearHistory).unwrap() {
    PlaybackReply::HistoryCleared { sessions_removed } => sessions_removed,
    other => panic!("期望 HistoryCleared，实际 {:?}", other),
  };
  assert_eq!(cleared, 2, "两个未结算会话都被清空删除");
  assert!(
    handle(&store, ck(&e1, gen1b, &sid1b, 2, 120_000, 8_000)).is_err(),
    "清空后 e1 旧代次写入失效"
  );
  assert!(
    handle(&store, ck(&e2, gen2, &sid2, 2, 40_000, 25_000)).is_err(),
    "清空后 e2 旧代次写入失效"
  );
  assert_eq!(session_count(&store), 0);
  assert_eq!(progress_of(&store, &e1).0, 110_000, "清空保留 e1 进度");
  assert_eq!(progress_of(&store, &e2).0, 30_000, "清空保留 e2 进度");
  assert!(do_history(&store, None).is_empty(), "清空后历史为空");
}

// ==================== AC-13 ====================

/// 取消订阅后历史入口仍可查看原节目；重新订阅复用 ID（订阅侧行为见 library_tests）。
#[test]
fn ac13_history_kept_for_cancelled_subscription() {
  let store = in_memory_store(&["退订后仍可见"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 80_000, 40_000);
  do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    80_000,
    40_000,
    SettleReason::Paused,
  );

  store.cancel_subscription(RSS_URL).unwrap();
  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 1, "取消订阅不删除历史");
  assert_eq!(entries[0].subscription_status, "cancelled");
  assert_eq!(entries[0].episode.id, ep);
  assert_eq!(entries[0].position_ms, 80_000);
  // 继续收听同样保留
  assert_eq!(
    continue_entries(handle(&store, listening()).unwrap()),
    vec![ep]
  );
}

// ==================== AC-14 ====================

/// 崩溃遗留的未结束会话在启动时收拢一次：恢复最近检查点、不计关闭间隔、旧代次失效。
#[test]
fn ac14_recovery_closes_leftover_sessions_without_offline_time() {
  let store = in_memory_store(&["崩溃的集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 模拟上个运行周期崩溃：会话仍打开且属于旧进程
  store
    .conn()
    .execute("UPDATE playback_sessions SET run_token = 'crashed-run'", [])
    .unwrap();

  // 启动收拢（正常退出路径由 settle 覆盖，见 AC-01）
  let recovered = store.recover_abandoned_sessions("current-run").unwrap();
  assert_eq!(recovered, 1);
  let (ended, end_reason, listened) = session_row(&store, &sid);
  assert!(ended, "遗留会话已收拢");
  assert_eq!(end_reason.as_deref(), Some("interrupted"));
  assert_eq!(listened, 30_000, "不补离线时间");
  let (ended_at, updated_at): (Option<i64>, i64) = store
    .conn()
    .query_row(
      "SELECT ended_at, updated_at FROM playback_sessions WHERE id = ?1",
      params![sid],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(
    ended_at,
    Some(updated_at),
    "结束时间为最后确认活动，不计关闭间隔"
  );
  assert_eq!(progress_of(&store, &ep).0, 60_000, "恢复最近成功位置");
  assert_eq!(
    do_prepare(&store, &ep).2,
    "in_progress",
    "异常终止不等于完成"
  );

  // 旧代次写入失效
  assert!(handle(&store, ck(&ep, gen, &sid, 2, 999_000, 9_999)).is_err());

  // 重复收拢是幂等空操作（启动仅一次的语义）
  assert_eq!(store.recover_abandoned_sessions("current-run").unwrap(), 0);
}

// ==================== AC-15 ====================

/// SQLite 写失败时原子回滚无半完成状态；删除故障后重试成功；重复结算为幂等回放。
#[test]
fn ac15_write_failure_is_atomic_and_retries_are_safe() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 注入真实 SQLite 写失败（ABORT）。SQLite 触发器不能使用变量（绑定参数），
  // 改用 TEMP TRIGGER 精确拦截 UPDATE OF ended_at：本测试窗口内只有结算会话写该列。
  store
    .conn()
    .execute(
      "CREATE TEMP TRIGGER fail_settle BEFORE UPDATE OF ended_at ON playback_sessions \
       BEGIN SELECT RAISE(ABORT, 'simulated failure'); END",
      [],
    )
    .unwrap();
  let failing = st(&ep, gen, &sid, 2, 120_000, 45_000, SettleReason::Paused);
  let err = handle(&store, failing).unwrap_err();
  assert!(
    err.contains("结算收听会话失败"),
    "错误需如实反馈写失败: {}",
    err
  );
  // 无半完成状态：会话仍打开、进度与累计不变
  assert!(!session_row(&store, &sid).0, "会话未被打断的写拆散");
  assert_eq!(progress_of(&store, &ep).0, 60_000);
  assert_eq!(session_row(&store, &sid).2, 30_000);

  store
    .conn()
    .execute("DROP TRIGGER temp.fail_settle", [])
    .unwrap();
  // 重试成功
  let (_, status) = do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    120_000,
    45_000,
    SettleReason::Paused,
  );
  assert_eq!(status, "in_progress");
  assert_eq!(session_row(&store, &sid).2, 45_000, "不重复累计");

  // 同一结算请求重放：幂等返回已保存值，不再结算第二次
  let (pos, status) = do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    120_000,
    45_000,
    SettleReason::Paused,
  );
  assert_eq!((pos, status.as_str()), (120_000, "in_progress"));
  assert_eq!(session_count(&store), 1);
}

/// 非法参数、跨集迟到、乱序修订号都被拒绝。
#[test]
fn rejects_invalid_params_and_cross_episode_writes() {
  let store = in_memory_store(&["甲集", "乙集"]);
  let eps = episode_ids(&store);
  let (a, b) = (eps[0].clone(), eps[1].clone());

  let (gen_a, _, _) = do_prepare(&store, &a);
  let sid_a = do_start(&store, &a, gen_a, 0);
  do_ck(&store, &a, gen_a, &sid_a, 1, 60_000, 30_000);
  let (gen_b, _, _) = do_prepare(&store, &b);

  // 非法参数
  assert!(
    handle(&store, start(&a, gen_a, -1)).is_err(),
    "负位置被拒绝"
  );
  assert!(
    handle(&store, ck(&a, gen_a, &sid_a, 2, 60_000, -1)).is_err(),
    "负累计被拒绝"
  );
  assert!(
    handle(&store, ck(&a, gen_a, &sid_a, 0, 60_000, 30_000)).is_err(),
    "修订号必须为正"
  );
  // 未知会话 / 跨集迟到：乙集的请求携带甲集会话
  assert!(handle(&store, ck(&a, gen_a, "unknown-session", 2, 1, 1)).is_err());
  assert!(
    handle(&store, ck(&b, gen_b, &sid_a, 2, 1, 1)).is_err(),
    "A 的会话不能写入 B"
  );
  // 乱序修订号
  assert!(handle(&store, ck(&a, gen_a, &sid_a, 2, 70_000, 40_000)).is_ok());
  assert!(
    handle(&store, ck(&a, gen_a, &sid_a, 1, 999_000, 999_000)).is_err(),
    "旧修订号被拒绝"
  );
}

// ==================== P2 修订语义 ====================

/// 同代次再次 start（缓冲恢复或迟到重试）不得把位置回写得更早；
/// 已暂停后同代恢复新会话以已保存位置为准：携带更高位置也不用历史最大值前跳，
/// 主动 seek 由按序检查点记录；新代次首次 start 才允许任意合法起点（如重听从 0 开始）。
#[test]
fn same_generation_start_cannot_rewind_position() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 缓冲恢复复用未结算会话：携带更早位置也不回写（零写入复用）
  let again = do_start(&store, &ep, gen, 0);
  assert_eq!(again, sid);
  assert_eq!(progress_of(&store, &ep).0, 60_000, "复用 start 不回写位置");

  // 暂停结算后同代次迟到 start（如请求重试携带位置 0）：另起会话但不清掉已保存位置
  do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    60_000,
    30_000,
    SettleReason::Paused,
  );
  // 已暂停后同代迟到 start 携带更高位置（如旧请求重试）：以已保存位置为准，不用历史最大值
  let late_high = do_start(&store, &ep, gen, 605_000);
  assert_eq!(
    progress_of(&store, &ep).0,
    60_000,
    "恢复 start 不用历史最大值，主动 seek 由检查点承接"
  );
  do_settle(
    &store,
    &ep,
    gen,
    &late_high,
    1,
    60_000,
    0,
    SettleReason::Paused,
  );
  let sid2 = do_start(&store, &ep, gen, 0);
  assert_ne!(sid2, sid);
  assert_eq!(
    progress_of(&store, &ep).0,
    60_000,
    "同代次恢复 start 不得回写更早位置"
  );
  assert_eq!(session_row(&store, &sid).2, 30_000, "旧会话累计不受影响");

  // 前进的位置正常写入；新代次首次 start 才可从 0 重新开始
  do_ck(&store, &ep, gen, &sid2, 1, 90_000, 10_000);
  assert_eq!(progress_of(&store, &ep).0, 90_000);
  do_settle(
    &store,
    &ep,
    gen,
    &sid2,
    2,
    90_000,
    10_000,
    SettleReason::Paused,
  );
  let (gen2, _, _) = do_prepare(&store, &ep);
  do_start(&store, &ep, gen2, 0);
  assert_eq!(
    progress_of(&store, &ep).0,
    0,
    "新代次首次 start 允许从 0 开始"
  );
}

/// 同 seq 重放是只读幂等：返回已应用的快照，不改会话、进度与历史聚合。
#[test]
fn same_seq_replay_is_readonly_snapshot() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);
  let (updated_at, listened): (i64, i64) = store
    .conn()
    .query_row(
      "SELECT updated_at, listened_ms FROM playback_sessions WHERE id = ?1",
      params![sid],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();

  // 携带不同值的同 seq 重放：返回原快照，不产生任何写入
  let replayed = do_ck(&store, &ep, gen, &sid, 1, 999_000, 999_000);
  assert_eq!(replayed, (60_000, 30_000), "同 seq 重放返回原快照");
  let (updated_at2, listened2): (i64, i64) = store
    .conn()
    .query_row(
      "SELECT updated_at, listened_ms FROM playback_sessions WHERE id = ?1",
      params![sid],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(
    (updated_at, listened),
    (updated_at2, listened2),
    "会话未被重放改写"
  );
  assert_eq!(progress_of(&store, &ep).0, 60_000, "进度未被重放改写");

  // 历史聚合只反映真实播放活动：时间取会话最后活动，时长为会话快照
  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 1);
  assert_eq!(entries[0].last_played_at, updated_at);
  assert_eq!(entries[0].listened_ms, 30_000);
}

/// AC-15 并发约束：当前序号已被检查点使用时，同 seq 携冲突数据的结算不能覆盖检查点结果；
/// 未结算会话的首次结算 seq 必须严格更大；已结算后的同请求重放仍幂等返回已保存值。
#[test]
fn settle_seq_must_be_strictly_new_and_replay_stays_idempotent() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 同 seq 结算携带冲突数据：整体拒绝，无半完成状态
  let err = handle(
    &store,
    st(&ep, gen, &sid, 1, 999_000, 999_000, SettleReason::Paused),
  )
  .unwrap_err();
  assert!(
    err.contains("严格大于"),
    "错误需说明首次结算序号约束: {}",
    err
  );
  assert!(!session_row(&store, &sid).0, "冲突结算不能结算会话");
  assert_eq!(session_row(&store, &sid).2, 30_000, "检查点累计未被覆盖");
  assert_eq!(progress_of(&store, &ep).0, 60_000, "检查点位置未被覆盖");

  // 首次结算 seq 严格更大：正常结算
  let (pos, status) = do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    120_000,
    45_000,
    SettleReason::Paused,
  );
  assert_eq!((pos, status.as_str()), (120_000, "in_progress"));

  // 已结算后同请求重放（seq 相同）仍幂等：携带冲突数据也只返回已保存值
  let (pos2, status2) = do_settle(
    &store,
    &ep,
    gen,
    &sid,
    2,
    999_000,
    999_000,
    SettleReason::Paused,
  );
  assert_eq!((pos2, status2.as_str()), (120_000, "in_progress"));
  assert_eq!(session_row(&store, &sid).2, 45_000, "重放不重复累计");
}

/// 会话内累计快照单调不减：更高 seq 但更低的累计被拒绝且不回减存储；结算同样受保护。
#[test]
fn late_lower_listened_snapshot_cannot_decrease_totals() {
  let store = in_memory_store(&["第一集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 更高 seq 携带更低累计：拒绝，已确认累计与位置不回减
  let err = handle(&store, ck(&ep, gen, &sid, 2, 70_000, 10_000)).unwrap_err();
  assert!(err.contains("累计"), "错误需说明累计回退被拒绝: {}", err);
  assert_eq!(session_row(&store, &sid).2, 30_000);
  assert_eq!(progress_of(&store, &ep).0, 60_000);

  // 正确递增的快照不受影响
  do_ck(&store, &ep, gen, &sid, 2, 70_000, 40_000);
  assert_eq!(session_row(&store, &sid).2, 40_000);

  // 结算携带更低累计同样整体拒绝，无半完成状态
  let settle_low = st(&ep, gen, &sid, 3, 70_000, 5_000, SettleReason::Paused);
  let err = handle(&store, settle_low).unwrap_err();
  assert!(
    err.contains("累计"),
    "结算错误需说明累计回退被拒绝: {}",
    err
  );
  assert!(!session_row(&store, &sid).0, "被拒绝的结算不能拆散会话");
  do_settle(
    &store,
    &ep,
    gen,
    &sid,
    3,
    70_000,
    40_000,
    SettleReason::Paused,
  );
  assert_eq!(session_row(&store, &sid).2, 40_000);
  let entries = do_history(&store, None);
  assert_eq!(entries[0].listened_ms, 40_000, "历史合计不被迟到低值回减");
}

/// 手动重置与启动恢复都只收拢/保留既有会话：不新开会话、不重开已结束会话。
#[test]
fn recovery_and_manual_reset_do_not_reopen_sessions() {
  let store = in_memory_store(&["重置的集"]);
  let ep = episode_ids(&store).remove(0);

  let (gen, _, _) = do_prepare(&store, &ep);
  let sid = do_start(&store, &ep, gen, 0);
  do_ck(&store, &ep, gen, &sid, 1, 60_000, 30_000);

  // 手动重置：正在播放的会话按最后检查点收拢，不新开会话；进度归零、历史会话保留
  handle(
    &store,
    PlaybackRequest::ResetProgress {
      episode_id: ep.clone(),
    },
  )
  .unwrap();
  assert_eq!(session_count(&store), 1, "手动重置不新开会话");
  let (ended, reason, listened) = session_row(&store, &sid);
  assert!(ended, "正在播放的会话被收拢而非重开");
  assert_eq!(reason.as_deref(), Some("manual_status"));
  assert_eq!(listened, 30_000, "收拢保留已确认累计");
  assert_eq!(progress_of(&store, &ep), (0, "unplayed".to_string()));
  assert!(
    handle(&store, ck(&ep, gen, &sid, 2, 90_000, 40_000)).is_err(),
    "重置后旧代次写入失效"
  );

  // 启动恢复：已收拢的会话不被重开或改写；恢复本身也不新开会话
  store
    .conn()
    .execute("UPDATE playback_sessions SET run_token = 'crashed-run'", [])
    .unwrap();
  let recovered = store.recover_abandoned_sessions("current-run").unwrap();
  assert_eq!(recovered, 0, "已结束会话不是遗留会话");
  assert_eq!(session_count(&store), 1, "恢复不新开会话");
  let (ended2, reason2, _) = session_row(&store, &sid);
  assert!(ended2);
  assert_eq!(
    reason2.as_deref(),
    Some("manual_status"),
    "已收拢会话不被恢复改写"
  );
}

/// 历史排序与时间只由实际播放会话决定：手动状态与重复 prepare 不改写历史时间或顺序。
#[test]
fn history_ordering_follows_actual_playback_only() {
  let store = in_memory_store(&["早听的集", "晚听的集"]);
  let eps = episode_ids(&store);
  let (early, late) = (eps[0].clone(), eps[1].clone());
  let ids = |store: &Store| -> Vec<String> {
    do_history(store, None)
      .into_iter()
      .map(|e| e.episode.id)
      .collect()
  };

  let (gen_a, _, _) = do_prepare(&store, &early);
  let sid_a = do_start(&store, &early, gen_a, 0);
  do_ck(&store, &early, gen_a, &sid_a, 1, 10_000, 5_000);
  do_settle(
    &store,
    &early,
    gen_a,
    &sid_a,
    2,
    10_000,
    5_000,
    SettleReason::Paused,
  );
  let (gen_b, _, _) = do_prepare(&store, &late);
  let sid_b = do_start(&store, &late, gen_b, 0);
  do_ck(&store, &late, gen_b, &sid_b, 1, 10_000, 5_000);
  do_settle(
    &store,
    &late,
    gen_b,
    &sid_b,
    2,
    10_000,
    5_000,
    SettleReason::Paused,
  );

  let early_session_at: i64 = store
    .conn()
    .query_row(
      "SELECT updated_at FROM playback_sessions WHERE id = ?1",
      params![sid_a],
      |row| row.get(0),
    )
    .unwrap();
  let late_session_at: i64 = store
    .conn()
    .query_row(
      "SELECT updated_at FROM playback_sessions WHERE id = ?1",
      params![sid_b],
      |row| row.get(0),
    )
    .unwrap();

  assert_eq!(
    ids(&store),
    vec![late.clone(), early.clone()],
    "按实际收听时间倒序"
  );
  let entries = do_history(&store, None);
  assert_eq!(
    entries[0].last_played_at, late_session_at,
    "历史时间取会话最后活动"
  );

  // 手动标记已听不是一次收听：不动会话时间，顺序与时间保持不变
  handle(
    &store,
    PlaybackRequest::MarkFinished {
      episode_id: early.clone(),
    },
  )
  .unwrap();
  assert_eq!(
    ids(&store),
    vec![late.clone(), early.clone()],
    "手动状态不改历史排序"
  );
  let entries = do_history(&store, None);
  assert_eq!(
    entries[1].last_played_at, early_session_at,
    "手动标记不改历史时间"
  );

  // 重复 prepare 同样不触碰历史
  do_prepare(&store, &early);
  assert_eq!(ids(&store), vec![late.clone(), early.clone()]);
  let entries = do_history(&store, None);
  assert_eq!(entries[1].last_played_at, early_session_at);
}

// ==================== 查询 ====================

/// 历史按单集聚合去重；子串搜索命中标题与节目名；未命中返回空。
#[test]
fn history_query_dedups_and_searches() {
  let store = in_memory_store(&["深秋谈话", "初雪特辑"]);
  let eps = episode_ids(&store);
  let (e1, e2) = (eps[0].clone(), eps[1].clone());

  // 同一集两段会话：历史仍只有一条，时长合计
  let (gen, _, _) = do_prepare(&store, &e1);
  let sid1 = do_start(&store, &e1, gen, 0);
  do_ck(&store, &e1, gen, &sid1, 1, 20_000, 20_000);
  do_settle(
    &store,
    &e1,
    gen,
    &sid1,
    2,
    20_000,
    20_000,
    SettleReason::Paused,
  );
  let sid2 = do_start(&store, &e1, gen, 20_000);
  do_ck(&store, &e1, gen, &sid2, 1, 40_000, 30_000);
  do_settle(
    &store,
    &e1,
    gen,
    &sid2,
    2,
    40_000,
    30_000,
    SettleReason::Paused,
  );

  let (gen2, _, _) = do_prepare(&store, &e2);
  let sid3 = do_start(&store, &e2, gen2, 0);
  do_ck(&store, &e2, gen2, &sid3, 1, 10_000, 40_000);
  do_settle(
    &store,
    &e2,
    gen2,
    &sid3,
    2,
    10_000,
    40_000,
    SettleReason::Paused,
  );

  let entries = do_history(&store, None);
  assert_eq!(entries.len(), 2, "单集去重");
  let e1_entry = entries.iter().find(|e| e.episode.id == e1).unwrap();
  assert_eq!(e1_entry.listened_ms, 50_000, "多段会话时长合计");
  assert_eq!(e1_entry.episode.podcast_name, "虚构电台", "DTO 携带节目名");
  assert_eq!(e1_entry.status, "in_progress");

  assert_eq!(do_history(&store, Some("深秋")).len(), 1, "标题子串搜索");
  assert_eq!(do_history(&store, Some("虚构")).len(), 2, "节目名子串搜索");
  assert_eq!(do_history(&store, Some("月球")).len(), 0, "无命中");
  assert!(do_history(&store, Some("深秋"))[0].episode.id == e1);
}

/// 继续收听只含收听中的单集；已听完与未听不出现；手动标记同步生效。
#[test]
fn continue_listening_follows_progress_state() {
  let store = in_memory_store(&["收听中", "已听完", "未听"]);
  let eps = episode_ids(&store);
  let (e1, e2, e3) = (eps[0].clone(), eps[1].clone(), eps[2].clone());

  let (gen1, _, _) = do_prepare(&store, &e1);
  let sid1 = do_start(&store, &e1, gen1, 0);
  do_ck(&store, &e1, gen1, &sid1, 1, 100_000, 50_000);
  do_settle(
    &store,
    &e1,
    gen1,
    &sid1,
    2,
    100_000,
    50_000,
    SettleReason::Paused,
  );

  let (gen2, _, _) = do_prepare(&store, &e2);
  let sid2 = do_start(&store, &e2, gen2, 0);
  do_settle(
    &store,
    &e2,
    gen2,
    &sid2,
    1,
    3_600_000,
    1_800_000,
    SettleReason::Ended,
  );

  // e3 只 prepare（未听）：读取不算收听
  do_prepare(&store, &e3);

  assert_eq!(
    continue_entries(handle(&store, listening()).unwrap()),
    vec![e1.clone()]
  );

  // 手动标记已听后退出继续收听
  handle(
    &store,
    PlaybackRequest::MarkFinished {
      episode_id: e1.clone(),
    },
  )
  .unwrap();
  assert!(continue_entries(handle(&store, listening()).unwrap()).is_empty());
}
