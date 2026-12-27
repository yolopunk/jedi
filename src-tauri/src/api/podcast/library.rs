//! Podcast 本地资料库（SQLite）。
//! SQLite 是订阅与单集状态的唯一写入来源；旧 subscriptions.json 只读迁移一次并保留原文件作备份。
//! 所有写入走短事务，网络请求不持有连接或写锁；错误信息与日志不携带订阅地址。

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use super::{
  EpisodeProgress, EpisodesPayload, PodcastEpisode, PodcastRefreshState, PodcastSubscription,
};

const DB_FILE: &str = "podcast.sqlite3";
const LEGACY_JSON: &str = "subscriptions.json";
/// V1：订阅与单集表；V2：播放进度与收听会话表（P2 增量迁移）。
pub(super) const SCHEMA_VERSION: i64 = 2;
const BUSY_TIMEOUT_MS: u64 = 5000;
/// journal_mode=WAL 转换的有限重试：仅存量回滚日志库（外部拷贝等异常来源）在
/// 并发首开转换时可能短暂 BUSY；正常路径（新文件/已是 WAL/内存库）零重试。
const WAL_CONVERSION_RETRIES: u32 = 6;
const WAL_CONVERSION_BACKOFF_MS: u64 = 100;

const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS subscriptions (
  id TEXT PRIMARY KEY,
  rss_url TEXT NOT NULL UNIQUE,
  status TEXT NOT NULL DEFAULT 'active',
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  image_url TEXT NOT NULL DEFAULT '',
  website TEXT NOT NULL DEFAULT '',
  categories TEXT NOT NULL DEFAULT '[]',
  language TEXT NOT NULL DEFAULT '',
  copyright TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL DEFAULT '',
  owner_name TEXT NOT NULL DEFAULT '',
  owner_email TEXT NOT NULL DEFAULT '',
  podcast_type TEXT NOT NULL DEFAULT '',
  pay_type TEXT NOT NULL DEFAULT 'FREE',
  paid_episode_count INTEGER NOT NULL DEFAULT 0,
  last_checked_at INTEGER,
  last_refresh_at INTEGER,
  etag TEXT,
  last_modified TEXT,
  refresh_error TEXT,
  episodes_imported_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS episodes (
  id TEXT PRIMARY KEY,
  subscription_id TEXT NOT NULL REFERENCES subscriptions(id),
  guid TEXT,
  audio_url TEXT NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  show_notes TEXT NOT NULL DEFAULT '',
  link TEXT NOT NULL DEFAULT '',
  image_url TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL DEFAULT '',
  episode_number TEXT,
  pub_date TEXT,
  duration TEXT,
  chapters TEXT NOT NULL DEFAULT '[]',
  is_paid INTEGER NOT NULL DEFAULT 0,
  is_new INTEGER NOT NULL DEFAULT 0,
  first_seen_at INTEGER NOT NULL,
  metadata_updated_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_episodes_subscription_guid
  ON episodes(subscription_id, guid) WHERE guid IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_episodes_subscription_audio
  ON episodes(subscription_id, audio_url);
";

/// V2：播放进度与收听会话。旧库（V1）没有可迁移的历史和进度，不伪造记录；
/// 时间统一 UTC 毫秒，未知时长/结束时间为 NULL。外键不级联删除，避免清掉有效历史。
const SCHEMA_V2: &str = "
CREATE TABLE IF NOT EXISTS playback_progress (
  episode_id TEXT PRIMARY KEY REFERENCES episodes(id),
  position_ms INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'unplayed',
  last_played_at INTEGER,
  progress_updated_at INTEGER NOT NULL DEFAULT 0,
  generation INTEGER NOT NULL DEFAULT 0,
  revision INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS playback_sessions (
  id TEXT PRIMARY KEY,
  episode_id TEXT NOT NULL REFERENCES episodes(id),
  generation INTEGER NOT NULL DEFAULT 0,
  run_token TEXT NOT NULL DEFAULT '',
  started_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  ended_at INTEGER,
  start_position_ms INTEGER NOT NULL DEFAULT 0,
  last_position_ms INTEGER NOT NULL DEFAULT 0,
  end_position_ms INTEGER,
  listened_ms INTEGER NOT NULL DEFAULT 0,
  end_reason TEXT,
  last_seq INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_playback_sessions_episode
  ON playback_sessions(episode_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_playback_progress_status
  ON playback_progress(status, last_played_at);
";

const SUBSCRIPTION_COLUMNS: &str =
  "id, rss_url, title, description, image_url, website, categories, language, copyright, \
   author, owner_name, owner_email, podcast_type, pay_type, paid_episode_count";

/// 打开应用数据目录下的 podcast.sqlite3（与旧 subscriptions.json 同目录）。
pub fn open_for_app(app: &AppHandle) -> Result<Store, String> {
  let dir = app
    .path()
    .app_data_dir()
    .map_err(|e| format!("解析 Podcast 数据目录失败: {}", e))?;
  fs::create_dir_all(&dir).map_err(|e| format!("创建 Podcast 数据目录失败: {}", e))?;
  Store::open(&dir)
}

pub struct Store {
  conn: Connection,
}

impl Store {
  /// 打开数据库并执行待处理的版本迁移（含旧 JSON 导入），失败整体回滚、可重试。
  /// 并发首开在库内互斥完成迁移（IMMEDIATE 事务 + 事务内重读判版）：只有取得写锁
  /// 且版本仍旧的连接执行迁移，等待者沿用其结果，所有连接得到同一份数据与稳定 ID。
  pub fn open(dir: &Path) -> Result<Store, String> {
    let mut conn =
      Connection::open(dir.join(DB_FILE)).map_err(|e| format!("打开 Podcast 数据库失败: {}", e))?;
    init_connection(&conn)?;
    migrate(&mut conn, Some(dir))?;
    Ok(Store { conn })
  }

  /// 测试辅助：内存库（无旧 JSON 可导入），离线验收用。
  #[cfg(test)]
  pub(super) fn open_in_memory() -> Result<Store, String> {
    let mut conn =
      Connection::open_in_memory().map_err(|e| format!("打开 Podcast 内存库失败: {}", e))?;
    init_connection(&conn)?;
    migrate(&mut conn, None)?;
    Ok(Store { conn })
  }

  /// 播放模块与测试在同一连接上执行短事务。
  pub(super) fn conn(&self) -> &Connection {
    &self.conn
  }

  /// 订阅列表（活跃），保持迁移前的插入顺序。
  pub fn list_active_subscriptions(&self) -> Result<Vec<PodcastSubscription>, String> {
    let sql = format!(
      "SELECT {} FROM subscriptions WHERE status = 'active' ORDER BY rowid",
      SUBSCRIPTION_COLUMNS
    );
    let mut stmt = self
      .conn
      .prepare(&sql)
      .map_err(|e| format!("读取订阅列表失败: {}", e))?;
    let subs = stmt
      .query_map([], row_to_subscription)
      .map_err(|e| format!("读取订阅列表失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取订阅列表失败: {}", e))?;
    Ok(subs)
  }

  pub fn get_subscription(&self, rss_url: &str) -> Result<Option<PodcastSubscription>, String> {
    let sql = format!(
      "SELECT {} FROM subscriptions WHERE rss_url = ?1",
      SUBSCRIPTION_COLUMNS
    );
    self
      .conn
      .query_row(&sql, params![rss_url], row_to_subscription)
      .optional()
      .map_err(|e| format!("读取订阅失败: {}", e))
  }

  /// 按地址 upsert 订阅并返回稳定 ID。已存在的订阅被取消时会重新激活（重订复用 ID）。
  /// `confirmed_pay` 为 false 时保留库内已知的付费信息（抓取失败不得抹去付费状态）。
  pub fn upsert_subscription(
    &self,
    sub: &PodcastSubscription,
    confirmed_pay: bool,
  ) -> Result<String, String> {
    let now = now_ms();
    let tx = self
      .conn
      .unchecked_transaction()
      .map_err(|e| format!("开启订阅写入事务失败: {}", e))?;
    let existing: Option<String> = tx
      .query_row(
        "SELECT id FROM subscriptions WHERE rss_url = ?1",
        params![sub.rss_url],
        |row| row.get(0),
      )
      .optional()
      .map_err(|e| format!("读取订阅失败: {}", e))?;

    let id = match existing {
      Some(id) => {
        tx.execute(
          "UPDATE subscriptions SET status = 'active', title = ?2, description = ?3, \
           image_url = ?4, website = ?5, categories = ?6, language = ?7, copyright = ?8, \
           author = ?9, owner_name = ?10, owner_email = ?11, podcast_type = ?12, \
           pay_type = CASE WHEN ?13 THEN ?14 ELSE pay_type END, \
           paid_episode_count = CASE WHEN ?13 THEN ?15 ELSE paid_episode_count END, \
           updated_at = ?16 WHERE rss_url = ?1",
          params![
            sub.rss_url,
            sub.title,
            sub.description,
            sub.image_url,
            sub.website,
            categories_json(&sub.categories),
            sub.language,
            sub.copyright,
            sub.author,
            sub.owner_name,
            sub.owner_email,
            sub.podcast_type,
            confirmed_pay,
            sub.pay_type,
            sub.paid_episode_count as i64,
            now
          ],
        )
        .map_err(|e| format!("更新订阅失败: {}", e))?;
        id
      }
      None => {
        let id = Uuid::new_v4().to_string();
        insert_subscription(&tx, sub, &id, now, "写入订阅失败")?;
        id
      }
    };
    tx.commit()
      .map_err(|e| format!("提交订阅写入失败: {}", e))?;
    Ok(id)
  }

  /// 取消订阅只改状态：单集与未来历史保留，重新订阅复用同一 ID（AC-13）。
  pub fn cancel_subscription(&self, rss_url: &str) -> Result<(), String> {
    self
      .conn
      .execute(
        "UPDATE subscriptions SET status = 'cancelled', updated_at = ?2 WHERE rss_url = ?1",
        params![rss_url, now_ms()],
      )
      .map_err(|e| format!("取消订阅失败: {}", e))?;
    Ok(())
  }

  /// 测试入口：无条件头的同步（生产刷新链路经 refresh.rs 携带 ETag/Last-Modified）。
  #[cfg(test)]
  pub fn refresh_episodes_from_rss(
    &self,
    rss_url: &str,
    episodes: Vec<PodcastEpisode>,
    pay: Option<(&str, u32, &HashSet<String>)>,
  ) -> Result<EpisodesPayload, String> {
    self.refresh_episodes_from_rss_with_conditions(rss_url, episodes, None, pay, None, None)
  }

  /// 把一次抓取到的单集列表同步进资料库（单事务），返回带稳定 ID 的列表供 DTO 使用。
  /// `meta` 为本次抓到的频道级元数据（标题/描述/封面等，来自同一响应），与单集同步
  /// 在同一短事务提交；付费字段不在此列（由 `pay` 单独管理），status 绝不在此改动
  /// （刷新绝不复活已取消订阅，AC-13）。
  /// `pay` 为 Some 时表示本次付费信息抓取成功，才允许覆盖付费状态。
  /// 未订阅或已取消的地址走纯解析预览，不落库。
  /// `etag`/`last_modified` 为本次响应携带的缓存验证器，缺省时保留旧值；与单集同步同事务提交。
  pub fn refresh_episodes_from_rss_with_conditions(
    &self,
    rss_url: &str,
    episodes: Vec<PodcastEpisode>,
    meta: Option<&PodcastSubscription>,
    pay: Option<(&str, u32, &HashSet<String>)>,
    etag: Option<&str>,
    last_modified: Option<&str>,
  ) -> Result<EpisodesPayload, String> {
    let now = now_ms();
    let tx = self
      .conn
      .unchecked_transaction()
      .map_err(|e| format!("开启单集同步事务失败: {}", e))?;
    let brief: Option<SubscriptionBrief> = tx
      .query_row(
        "SELECT id, status, episodes_imported_at, pay_type, paid_episode_count \
         FROM subscriptions WHERE rss_url = ?1",
        params![rss_url],
        |row| {
          Ok(SubscriptionBrief {
            id: row.get(0)?,
            status: row.get(1)?,
            episodes_imported_at: row.get(2)?,
            pay_type: row.get(3)?,
            paid_episode_count: row.get::<_, i64>(4)? as u32,
          })
        },
      )
      .optional()
      .map_err(|e| format!("读取订阅状态失败: {}", e))?;

    // 未订阅（预览）或已取消：维持旧的纯解析行为，不落库
    let brief = match brief {
      Some(brief) if brief.status == "active" => brief,
      _ => {
        let mut episodes = episodes;
        let (pay_type, count) = match pay {
          Some((pay_type, count, eids)) => {
            for ep in &mut episodes {
              ep.is_paid = !ep.guid.is_empty() && eids.contains(&ep.guid);
            }
            (pay_type.to_string(), count)
          }
          None => ("FREE".to_string(), 0),
        };
        return Ok(EpisodesPayload {
          episodes,
          pay_type,
          paid_episode_count: count,
          progress: Vec::new(), // 未入库预览没有库内进度
        });
      }
    };

    // 订阅建立后的首次导入是存量，不作为新更新提醒；之后的刷新新发现才打标
    let stock_done = brief.episodes_imported_at.is_some();
    // 频道级元数据与单集同步在同一短事务提交（200 独有；304/失败/取消不到这里）。
    // 只更新频道描述性字段：付费字段归 `pay` 管、status 归订阅/退订命令管，
    // 刷新借不到这里复活订阅或抹去付费状态（AC-13 / 付费保护）。
    if let Some(meta) = meta {
      tx.execute(
        "UPDATE subscriptions SET title = ?2, description = ?3, image_url = ?4, website = ?5, \
         categories = ?6, language = ?7, copyright = ?8, author = ?9, owner_name = ?10, \
         owner_email = ?11, podcast_type = ?12, updated_at = ?13 WHERE id = ?1",
        params![
          brief.id,
          meta.title,
          meta.description,
          meta.image_url,
          meta.website,
          categories_json(&meta.categories),
          meta.language,
          meta.copyright,
          meta.author,
          meta.owner_name,
          meta.owner_email,
          meta.podcast_type,
          now
        ],
      )
      .map_err(|e| format!("更新订阅元数据失败: {}", e))?;
    }
    // 一次预加载订阅内全部单集身份，整批匹配在内存完成，避免逐条 SQL 往返（N+1）
    let mut index = load_episode_index(&tx, &brief.id)?;
    // 本批次已认领的单集行：同一次抓取内两个条目不得写进同一行（串写防护）
    let mut claimed: HashSet<String> = HashSet::new();
    let url_identities = batch_url_identities(&episodes);
    let mut synced = Vec::with_capacity(episodes.len());
    for ep in episodes {
      let guid = normalize_guid(&ep.guid);
      let chapters = serde_json::to_string(&ep.chapters).unwrap_or_else(|_| "[]".to_string());
      let item = match match_existing(
        &index,
        &claimed,
        url_identities.get(&ep.audio_url).copied().unwrap_or(0),
        guid.as_deref(),
        &ep,
        &chapters,
      ) {
        Some((id, is_paid)) => {
          claimed.insert(id.clone());
          let next_is_paid = match (pay, guid.as_deref()) {
            // 有 GUID 且本次抓取成功：按付费清单覆盖（确认转免费才清除）
            (Some((_, _, eids)), Some(g)) => eids.contains(g),
            // 缺 GUID 无法对照清单，或付费补充信息未知：保留已知付费标记，不误清
            _ => is_paid,
          };
          tx.execute(
            "UPDATE episodes SET guid = COALESCE(?2, guid), audio_url = ?3, title = ?4, \
             description = ?5, show_notes = ?6, link = ?7, image_url = ?8, author = ?9, \
             episode_number = ?10, pub_date = ?11, duration = ?12, chapters = ?13, \
             is_paid = CASE WHEN ?14 THEN ?15 ELSE is_paid END, metadata_updated_at = ?16 \
             WHERE id = ?1",
            params![
              id,
              guid,
              ep.audio_url,
              ep.title,
              ep.description,
              ep.show_notes,
              ep.link,
              ep.image_url,
              ep.author,
              ep.episode_number,
              ep.pub_date,
              ep.duration,
              chapters,
              pay.is_some(),
              next_is_paid,
              now
            ],
          )
          .map_err(|e| format!("更新单集元数据失败: {}", e))?;
          // 补登 GUID 的行登记进 GUID 索引，本批后续同 GUID 条目才不会重复插入
          if let Some(g) = &guid {
            index.by_guid.insert(g.clone(), id.clone());
          }
          PodcastEpisode {
            id,
            subscription_id: brief.id.clone(),
            is_paid: next_is_paid,
            ..ep
          }
        }
        None => {
          let id = Uuid::new_v4().to_string();
          let is_paid = pay
            .map(|(_, _, eids)| guid.as_deref().is_some_and(|g| eids.contains(g)))
            .unwrap_or(false);
          tx.execute(
            "INSERT INTO episodes (id, subscription_id, guid, audio_url, title, description, \
             show_notes, link, image_url, author, episode_number, pub_date, duration, chapters, \
             is_paid, is_new, first_seen_at, metadata_updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?17)",
            params![
              id,
              brief.id,
              guid,
              ep.audio_url,
              ep.title,
              ep.description,
              ep.show_notes,
              ep.link,
              ep.image_url,
              ep.author,
              ep.episode_number,
              ep.pub_date,
              ep.duration,
              chapters,
              is_paid,
              stock_done,
              now
            ],
          )
          .map_err(|e| format!("写入单集失败: {}", e))?;
          claimed.insert(id.clone());
          index.rows.insert(
            id.clone(),
            EpisodeIdentity {
              id: id.clone(),
              guid: guid.clone(),
              audio_url: ep.audio_url.clone(),
              title: ep.title.clone(),
              pub_date: ep.pub_date.clone(),
              is_paid,
              content: episode_content(&ep, &chapters),
            },
          );
          if let Some(g) = &guid {
            index.by_guid.insert(g.clone(), id.clone());
          }
          PodcastEpisode {
            id,
            subscription_id: brief.id.clone(),
            is_paid,
            ..ep
          }
        }
      };
      synced.push(item);
    }

    // 付费信息只在抓取成功时覆盖，避免失败请求抹去已知付费状态
    if let Some((pay_type, paid_episode_count, _)) = pay {
      tx.execute(
        "UPDATE subscriptions SET pay_type = ?2, paid_episode_count = ?3 WHERE id = ?1",
        params![brief.id, pay_type, paid_episode_count as i64],
      )
      .map_err(|e| format!("更新订阅付费信息失败: {}", e))?;
    }
    tx.execute(
      "UPDATE subscriptions SET last_checked_at = ?2, last_refresh_at = ?2, \
       episodes_imported_at = COALESCE(episodes_imported_at, ?2), refresh_error = NULL, \
       etag = COALESCE(?3, etag), last_modified = COALESCE(?4, last_modified), \
       updated_at = ?2 WHERE id = ?1",
      params![brief.id, now, etag, last_modified],
    )
    .map_err(|e| format!("更新订阅刷新状态失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交单集同步失败: {}", e))?;

    let (pay_type, paid_episode_count) = match pay {
      Some((pay_type, paid_episode_count, _)) => (pay_type.to_string(), paid_episode_count),
      None => (brief.pay_type, brief.paid_episode_count),
    };
    let progress = self.episode_progress_rows(&brief.id)?;
    Ok(EpisodesPayload {
      episodes: synced,
      pay_type,
      paid_episode_count,
      progress,
    })
  }

  /// 单节目本地缓存读（不经网络，断网仍可浏览，AC-10）：按发布时间倒序，
  /// 未知发布时间的单集排最后。已退订节目同样可读（AC-13）；未订阅地址返回空载荷。
  /// 进度与状态随本调用按订阅批量同查（§3.2）：详情页一次 IPC 即得整列表状态，
  /// 不按节目标题查历史（200 上限/删史丢失/同名串扰），也无逐集往返。
  pub fn local_episodes(&self, rss_url: &str) -> Result<EpisodesPayload, String> {
    let Some(sub) = self.get_subscription(rss_url)? else {
      return Ok(EpisodesPayload {
        episodes: Vec::new(),
        pay_type: "FREE".to_string(),
        paid_episode_count: 0,
        progress: Vec::new(),
      });
    };
    let mut rows = self.load_episode_rows(&sub.id)?;
    sort_episodes_by_pub_date_desc(&mut rows);
    let progress = self.episode_progress_rows(&sub.id)?;
    Ok(EpisodesPayload {
      episodes: rows.into_iter().map(|(_, ep)| ep).collect(),
      pay_type: sub.pay_type,
      paid_episode_count: sub.paid_episode_count,
      progress,
    })
  }

  /// 跨节目「最近更新」（§3.5）：活跃订阅内首次入库（is_new）的单集，按发布时间倒序。
  /// 首次存量导入不冒充更新（is_new 只在存量导入完成后的增量刷新中打标）。
  pub fn recent_updates(&self, limit: usize) -> Result<Vec<PodcastEpisode>, String> {
    let sql = "SELECT e.rowid AS rowid, e.id AS id, e.subscription_id AS subscription_id, \
       e.guid AS guid, e.audio_url AS audio_url, e.title AS title, \
       e.description AS description, e.show_notes AS show_notes, \
       e.link AS link, e.image_url AS image_url, e.author AS author, \
       e.episode_number AS episode_number, e.pub_date AS pub_date, e.duration AS duration, \
       e.chapters AS chapters, e.is_paid AS is_paid, sub.title AS podcast_name \
       FROM episodes e JOIN subscriptions sub ON sub.id = e.subscription_id \
       WHERE e.is_new = 1 AND sub.status = 'active' ORDER BY e.rowid";
    let mut stmt = self
      .conn
      .prepare(sql)
      .map_err(|e| format!("读取最近更新失败: {}", e))?;
    let mut rows = stmt
      .query_map([], |row| {
        Ok((row.get::<_, i64>("rowid")?, episode_dto_from_row(row)?))
      })
      .map_err(|e| format!("读取最近更新失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取最近更新失败: {}", e))?;
    sort_episodes_by_pub_date_desc(&mut rows);
    Ok(rows.into_iter().take(limit).map(|(_, ep)| ep).collect())
  }

  /// 刷新状态（活跃订阅）：最近检查/成功时间与脱敏错误；`stale` 由调用方阈值判定，
  /// 从未检查过的订阅视为过期（启动时需要刷新）。时间统一 UTC 毫秒。
  pub fn refresh_states(
    &self,
    stale_after_ms: i64,
    now: i64,
  ) -> Result<Vec<PodcastRefreshState>, String> {
    let sql = "SELECT id, rss_url, title, last_checked_at, last_refresh_at, refresh_error \
               FROM subscriptions WHERE status = 'active' ORDER BY rowid";
    let mut stmt = self
      .conn
      .prepare(sql)
      .map_err(|e| format!("读取刷新状态失败: {}", e))?;
    let states = stmt
      .query_map([], |row| {
        let last_checked_at: Option<i64> = row.get(3)?;
        Ok(PodcastRefreshState {
          subscription_id: row.get(0)?,
          rss_url: row.get(1)?,
          title: row.get(2)?,
          last_checked_at,
          last_refresh_at: row.get(4)?,
          refresh_error: row.get(5)?,
          stale: last_checked_at.map_or(true, |at| now - at > stale_after_ms),
        })
      })
      .map_err(|e| format!("读取刷新状态失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取刷新状态失败: {}", e))?;
    Ok(states)
  }

  /// 条件刷新计划：订阅存在性、活跃状态、库内缓存验证器、最近检查时间与失败错误。
  pub(super) fn refresh_plan(&self, rss_url: &str) -> Result<Option<RefreshPlan>, String> {
    self
      .conn
      .query_row(
        "SELECT status, etag, last_modified, last_checked_at, refresh_error \
         FROM subscriptions WHERE rss_url = ?1",
        params![rss_url],
        |row| {
          Ok(RefreshPlan {
            status: row.get(0)?,
            etag: row.get(1)?,
            last_modified: row.get(2)?,
            last_checked_at: row.get(3)?,
            refresh_error: row.get(4)?,
          })
        },
      )
      .optional()
      .map_err(|e| format!("读取刷新计划失败: {}", e))
  }

  /// 条件刷新走到 304 或合并复用时：只更新最近检查时间；
  /// 业务数据、最近成功时间与缓存验证器一律不动（AC-09）。
  /// 304 是一次成功的内容检查：随检查清空上一次失败留下的过期错误
  /// （与 PodcastRefreshState 的「成功后清空」语义一致）。
  pub(super) fn touch_refresh_check(&self, rss_url: &str, now: i64) -> Result<(), String> {
    self
      .conn
      .execute(
        "UPDATE subscriptions SET last_checked_at = ?2, refresh_error = NULL, updated_at = ?2 \
         WHERE rss_url = ?1",
        params![rss_url, now],
      )
      .map_err(|e| format!("更新刷新检查时间失败: {}", e))?;
    Ok(())
  }

  /// 刷新失败：记录脱敏错误并推进检查时间；缓存、历史、进度与最近成功时间保持
  /// 不变，重试不产生重复数据（AC-10）。
  pub(super) fn record_refresh_failure(
    &self,
    rss_url: &str,
    error: &str,
    now: i64,
  ) -> Result<(), String> {
    self
      .conn
      .execute(
        "UPDATE subscriptions SET last_checked_at = ?3, refresh_error = ?2, updated_at = ?3 \
         WHERE rss_url = ?1",
        params![rss_url, error, now],
      )
      .map_err(|e| format!("记录刷新失败状态失败: {}", e))?;
    Ok(())
  }

  /// 读取一个订阅的全部单集 DTO（含入库 rowid 供稳定次序）；退订节目同样可读。
  fn load_episode_rows(&self, sub_id: &str) -> Result<Vec<(i64, PodcastEpisode)>, String> {
    let sql = "SELECT e.rowid AS rowid, e.id AS id, e.subscription_id AS subscription_id, \
       e.guid AS guid, e.audio_url AS audio_url, e.title AS title, \
       e.description AS description, e.show_notes AS show_notes, e.link AS link, \
       e.image_url AS image_url, e.author AS author, e.episode_number AS episode_number, \
       e.pub_date AS pub_date, e.duration AS duration, e.chapters AS chapters, \
       e.is_paid AS is_paid, sub.title AS podcast_name \
       FROM episodes e JOIN subscriptions sub ON sub.id = e.subscription_id \
       WHERE e.subscription_id = ?1 ORDER BY e.rowid";
    let mut stmt = self
      .conn
      .prepare(sql)
      .map_err(|e| format!("读取单集列表失败: {}", e))?;
    let rows = stmt
      .query_map(params![sub_id], |row| {
        Ok((row.get::<_, i64>("rowid")?, episode_dto_from_row(row)?))
      })
      .map_err(|e| format!("读取单集列表失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取单集列表失败: {}", e))?;
    Ok(rows)
  }

  /// 批量读取一个订阅内单集的播放进度（单条 SQL，按稳定 ID 归属；订阅级无上限，
  /// 修复按标题查历史的 200 条上限）。只有已写入进度行的单集出现在结果里；
  /// 删历史保留进度行，手动标记即使无任何收听会话也可读（§3.2 详情状态来源）。
  fn episode_progress_rows(&self, sub_id: &str) -> Result<Vec<EpisodeProgress>, String> {
    let sql = "SELECT p.episode_id, p.position_ms, p.status, p.last_played_at, \
       (SELECT COALESCE(SUM(s.listened_ms), 0) FROM playback_sessions s \
        WHERE s.episode_id = p.episode_id) AS listened_ms \
       FROM playback_progress p \
       JOIN episodes e ON e.id = p.episode_id \
       WHERE e.subscription_id = ?1 ORDER BY e.rowid";
    let mut stmt = self
      .conn
      .prepare(sql)
      .map_err(|e| format!("读取单集进度失败: {}", e))?;
    let rows = stmt
      .query_map(params![sub_id], |row| {
        Ok(EpisodeProgress {
          episode_id: row.get(0)?,
          position_ms: row.get(1)?,
          status: row.get(2)?,
          last_played_at: row.get(3)?,
          listened_ms: row.get(4)?,
        })
      })
      .map_err(|e| format!("读取单集进度失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取单集进度失败: {}", e))?;
    Ok(rows)
  }
}

/// 条件刷新的输入：订阅的活跃状态、库内缓存验证器与最近检查时间。
pub(super) struct RefreshPlan {
  pub(super) status: String,
  pub(super) etag: Option<String>,
  pub(super) last_modified: Option<String>,
  pub(super) last_checked_at: Option<i64>,
  /// 最近一次失败的脱敏错误：非空说明最后一次检查失败，排队方不得合并复用。
  pub(super) refresh_error: Option<String>,
}

/// 发布时间排序键：RFC2822 解析为 UTC 毫秒；无法解析视为最旧（排最后）。
fn pub_date_sort_key(pub_date: Option<&str>) -> i64 {
  pub_date
    .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
    .map(|dt| dt.timestamp_millis())
    .unwrap_or(i64::MIN)
}

/// 按（发布时间倒序，入库序倒序）排列：发布时间是内容排序依据（§3.4）。
fn sort_episodes_by_pub_date_desc(rows: &mut [(i64, PodcastEpisode)]) {
  rows.sort_by(|a, b| {
    let key_a = pub_date_sort_key(a.1.pub_date.as_deref());
    let key_b = pub_date_sort_key(b.1.pub_date.as_deref());
    key_b.cmp(&key_a).then(b.0.cmp(&a.0))
  });
}

/// 从带别名的查询行构造单集 DTO（podcast_name 来自订阅标题列）。
fn episode_dto_from_row(row: &rusqlite::Row) -> rusqlite::Result<PodcastEpisode> {
  let chapters: String = row.get("chapters")?;
  Ok(PodcastEpisode {
    id: row.get("id")?,
    subscription_id: row.get("subscription_id")?,
    guid: row.get::<_, Option<String>>("guid")?.unwrap_or_default(),
    audio_url: row.get("audio_url")?,
    title: row.get("title")?,
    description: row.get("description")?,
    show_notes: row.get("show_notes")?,
    link: row.get("link")?,
    image_url: row.get("image_url")?,
    author: row.get("author")?,
    episode_number: row.get("episode_number")?,
    pub_date: row.get("pub_date")?,
    duration: row.get("duration")?,
    chapters: serde_json::from_str(&chapters).unwrap_or_default(),
    is_paid: row.get::<_, i64>("is_paid")? != 0,
    podcast_name: row.get("podcast_name")?,
  })
}

// ==================== 单集身份匹配（§4.1，AC-08） ====================

/// 除身份键（地址/标题/发布日期）外的 RSS 元数据，用于“不可区分内容”的精确判定。
/// 付费标记不参与：它由确认的抓取单独管理，不是来源内容的一部分。
#[derive(Debug, PartialEq, Eq)]
struct EpisodeContent {
  description: String,
  show_notes: String,
  link: String,
  image_url: String,
  author: String,
  episode_number: Option<String>,
  duration: Option<String>,
  chapters: String,
}

/// 从批次条目抽取内容指纹；chapters 为该条目已序列化的章节 JSON。
fn episode_content(ep: &PodcastEpisode, chapters: &str) -> EpisodeContent {
  EpisodeContent {
    description: ep.description.clone(),
    show_notes: ep.show_notes.clone(),
    link: ep.link.clone(),
    image_url: ep.image_url.clone(),
    author: ep.author.clone(),
    episode_number: ep.episode_number.clone(),
    duration: ep.duration.clone(),
    chapters: chapters.to_string(),
  }
}

/// 预加载的单集身份行（订阅内一条）。
struct EpisodeIdentity {
  id: String,
  guid: Option<String>,
  audio_url: String,
  title: String,
  pub_date: Option<String>,
  is_paid: bool,
  content: EpisodeContent,
}

/// 订阅内单集身份索引：一次预加载供整批匹配在内存完成，避免逐条 SQL 往返（N+1）。
#[derive(Default)]
struct EpisodeIndex {
  rows: HashMap<String, EpisodeIdentity>,
  by_guid: HashMap<String, String>,
  /// audio_url → 行 ID（保持入库顺序）。本批次新增行不入索引，由认领集合隔离。
  by_url: HashMap<String, Vec<String>>,
}

impl EpisodeIndex {
  /// 同地址且未被本批次认领的行（保持入库顺序）。
  fn unclaimed_on_url<'a>(
    &'a self,
    audio_url: &str,
    claimed: &HashSet<String>,
  ) -> Vec<&'a EpisodeIdentity> {
    match self.by_url.get(audio_url) {
      None => Vec::new(),
      Some(ids) => ids
        .iter()
        .filter(|id| !claimed.contains(*id))
        .filter_map(|id| self.rows.get(id))
        .collect(),
    }
  }
}

/// 一次查询加载订阅内全部单集身份（按入库顺序）。
fn load_episode_index(tx: &Transaction, sub_id: &str) -> Result<EpisodeIndex, String> {
  let mut stmt = tx
    .prepare(
      "SELECT id, guid, audio_url, title, pub_date, is_paid, description, show_notes, link, \
       image_url, author, episode_number, duration, chapters \
       FROM episodes WHERE subscription_id = ?1 ORDER BY rowid",
    )
    .map_err(|e| format!("读取单集身份失败: {}", e))?;
  let rows = stmt
    .query_map(params![sub_id], |row| {
      Ok(EpisodeIdentity {
        id: row.get(0)?,
        guid: row.get(1)?,
        audio_url: row.get(2)?,
        title: row.get(3)?,
        pub_date: row.get(4)?,
        is_paid: row.get::<_, i64>(5)? != 0,
        content: EpisodeContent {
          description: row.get(6)?,
          show_notes: row.get(7)?,
          link: row.get(8)?,
          image_url: row.get(9)?,
          author: row.get(10)?,
          episode_number: row.get(11)?,
          duration: row.get(12)?,
          chapters: row.get(13)?,
        },
      })
    })
    .map_err(|e| format!("读取单集身份失败: {}", e))?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| format!("读取单集身份失败: {}", e))?;
  let mut index = EpisodeIndex::default();
  for row in rows {
    if let Some(guid) = row.guid.clone() {
      index.by_guid.insert(guid, row.id.clone());
    }
    index
      .by_url
      .entry(row.audio_url.clone())
      .or_default()
      .push(row.id.clone());
    index.rows.insert(row.id.clone(), row);
  }
  Ok(index)
}

/// 统计批次内每个音频地址的“身份”数：不同非空 GUID 各计一个，缺失 GUID 的条目合计一个。
/// 补登 GUID 只允许发生在“批次内仅此一个身份”的地址上，避免同批竞争者互相串写。
fn batch_url_identities(episodes: &[PodcastEpisode]) -> HashMap<String, usize> {
  let mut counted: HashMap<String, (HashSet<String>, bool)> = HashMap::new();
  for ep in episodes {
    let entry = counted.entry(ep.audio_url.clone()).or_default();
    match normalize_guid(&ep.guid) {
      Some(guid) => {
        entry.0.insert(guid);
      }
      None => entry.1 = true,
    }
  }
  counted
    .into_iter()
    .map(|(url, (guids, has_guidless))| (url, guids.len() + usize::from(has_guidless)))
    .collect()
}

/// 稳定身份匹配（纯内存判定），返回可复用行的 (episode_id, 当前付费标记)：
/// - 非空 GUID 优先按 (订阅, GUID) 唯一匹配；
/// - 补登 GUID 仅当批次内该音频地址只此一个身份、且库内缺失 GUID 的同地址行唯一且未被本批次认领；
/// - 缺失 GUID 条目只认领未被本批次占用的同地址行：候选唯一即可复用（GUID 行的 GUID 不会被覆盖）；
///   候选多个时按标题与发布日期精确过滤：命中唯一直接复用；命中多个时仅当其中缺失 GUID 的行
///   唯一才复用；其余按“不可区分内容的数量差”对账——只复用与来条内容完全一致的缺 GUID 行
///   （原样重复刷新零堆积），内容不同的条目一律新增独立行，绝不按顺序把新元数据写给歧义旧行（AC-08）。
fn match_existing(
  index: &EpisodeIndex,
  claimed: &HashSet<String>,
  url_identity_count: usize,
  guid: Option<&str>,
  ep: &PodcastEpisode,
  chapters: &str,
) -> Option<(String, bool)> {
  if let Some(guid) = guid {
    if let Some(id) = index.by_guid.get(guid) {
      return Some((id.clone(), index.rows[id].is_paid));
    }
    if url_identity_count == 1 {
      let mut candidates = index
        .unclaimed_on_url(&ep.audio_url, claimed)
        .into_iter()
        .filter(|row| row.guid.is_none());
      let (first, second) = (candidates.next(), candidates.next());
      if second.is_none() {
        return first.map(|row| (row.id.clone(), row.is_paid));
      }
    }
    return None;
  }

  let candidates = index.unclaimed_on_url(&ep.audio_url, claimed);
  match candidates.len() {
    0 => None,
    // 唯一候选（含 GUID 行）：节目内唯一精确音频地址即可复用，保持原 ID 与既有历史
    1 => Some((candidates[0].id.clone(), candidates[0].is_paid)),
    _ => {
      if ep.title.is_empty() && ep.pub_date.is_none() {
        return None;
      }
      let matches: Vec<&EpisodeIdentity> = candidates
        .into_iter()
        .filter(|row| row.title == ep.title && row.pub_date.as_deref() == ep.pub_date.as_deref())
        .collect();
      match matches.len() {
        1 => Some((matches[0].id.clone(), matches[0].is_paid)),
        0 => None,
        _ => {
          // 多个键命中时只认缺失 GUID 的行；GUID 行是已识别身份，不得按顺序挑选
          let guidless: Vec<&EpisodeIdentity> = matches
            .into_iter()
            .filter(|row| row.guid.is_none())
            .collect();
          match guidless.len() {
            // 唯一缺 GUID 命中：无歧义，可复用并更新元数据
            1 => Some((guidless[0].id.clone(), guidless[0].is_paid)),
            // 歧义（≥2 条同键缺 GUID 行）：只认领与来条内容完全一致的行——认领不产生
            // 元数据改写；无一致行时新增独立记录，绝不按顺序改写歧义旧行
            _ => {
              let content = episode_content(ep, chapters);
              guidless
                .into_iter()
                .find(|row| row.content == content)
                .map(|row| (row.id.clone(), row.is_paid))
            }
          }
        }
      }
    }
  }
}

/// 空 GUID 一律归一化为 NULL，不作为共用身份。
fn normalize_guid(guid: &str) -> Option<String> {
  let trimmed = guid.trim();
  if trimmed.is_empty() {
    None
  } else {
    Some(trimmed.to_string())
  }
}

fn categories_json(categories: &[String]) -> String {
  serde_json::to_string(categories).unwrap_or_else(|_| "[]".to_string())
}

fn row_to_subscription(row: &rusqlite::Row) -> rusqlite::Result<PodcastSubscription> {
  let categories: String = row.get("categories")?;
  Ok(PodcastSubscription {
    id: row.get("id")?,
    title: row.get("title")?,
    rss_url: row.get("rss_url")?,
    description: row.get("description")?,
    image_url: row.get("image_url")?,
    website: row.get("website")?,
    categories: serde_json::from_str(&categories).unwrap_or_default(),
    language: row.get("language")?,
    copyright: row.get("copyright")?,
    author: row.get("author")?,
    owner_name: row.get("owner_name")?,
    owner_email: row.get("owner_email")?,
    podcast_type: row.get("podcast_type")?,
    pay_type: row.get("pay_type")?,
    paid_episode_count: row.get::<_, i64>("paid_episode_count")? as u32,
  })
}

struct SubscriptionBrief {
  id: String,
  status: String,
  episodes_imported_at: Option<i64>,
  pay_type: String,
  paid_episode_count: u32,
}

pub(super) fn now_ms() -> i64 {
  chrono::Utc::now().timestamp_millis()
}

/// 连接级初始化：busy timeout、外键与 WAL（内存库自动回退为 memory 日志）。
fn init_connection(conn: &Connection) -> Result<(), String> {
  conn
    .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
    .map_err(|e| format!("设置 Podcast 数据库等待时间失败: {}", e))?;
  conn
    .execute_batch("PRAGMA foreign_keys = ON;")
    .map_err(|e| format!("初始化 Podcast 数据库失败: {}", e))?;
  enable_wal_journal_mode(conn)
}

/// 设置 journal_mode = WAL。并发首开时转换需要独占锁：新文件无转换 IO、
/// 已是 WAL 的库为无锁 no-op，均一次成功；仅存量回滚日志库在并发首开时可能
/// BUSY 或转换未生效，busy_timeout 之外做有限重试，耗尽仍失败如实报错（不吞错）。
fn enable_wal_journal_mode(conn: &Connection) -> Result<(), String> {
  let mut last_error = String::new();
  for attempt in 0..=WAL_CONVERSION_RETRIES {
    if attempt > 0 {
      thread::sleep(Duration::from_millis(WAL_CONVERSION_BACKOFF_MS));
    }
    match conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
      row.get::<_, String>(0)
    }) {
      Ok(mode) if mode.eq_ignore_ascii_case("wal") || mode.eq_ignore_ascii_case("memory") => {
        return Ok(());
      }
      Ok(mode) => {
        last_error = format!("Podcast 数据库日志模式设置未生效（返回 {}）", mode);
      }
      Err(e) => {
        last_error = format!("初始化 Podcast 数据库失败: {}", e);
      }
    }
  }
  Err(last_error)
}

/// 版本化迁移：逐版本增量执行（V1 建库 + 旧 JSON 导入，V2 播放表），
/// 同一事务内提交，失败整体回滚、旧文件不动、可重试。内存库传 None 跳过旧文件导入。
/// 新版库走只读快路径；需要迁移时先取 IMMEDIATE 写事务，再在事务内重读判版——
/// 版本读取与写入进入同一原子区间，并发首开不会重复导入（修复 UNIQUE constraint
/// failed: subscriptions.rss_url）。
fn migrate(conn: &mut Connection, legacy_dir: Option<&Path>) -> Result<(), String> {
  // 只读快路径：版本已到位的库不取写锁。
  let version = schema_version(conn)?;
  if version == SCHEMA_VERSION {
    return Ok(());
  }
  if version > SCHEMA_VERSION {
    return Err(too_new_schema_error(version));
  }

  // IMMEDIATE 在 BEGIN 时即取写锁（busy_timeout 内排队等待其他连接完成迁移）；
  // 事务内重读才是权威版本，取得写锁且版本仍旧的连接才执行迁移。
  let tx = conn
    .transaction_with_behavior(TransactionBehavior::Immediate)
    .map_err(|e| format!("开启 Podcast 数据库迁移事务失败: {}", e))?;
  let version = schema_version(&tx)?;
  if version == SCHEMA_VERSION {
    // 等待写锁期间另一连接已完成迁移：沿用其结果（无写入，回滚即释放锁）。
    return Ok(());
  }
  if version > SCHEMA_VERSION {
    return Err(too_new_schema_error(version));
  }

  if version < 1 {
    tx.execute_batch(SCHEMA_V1)
      .map_err(|e| format!("创建 Podcast 资料库表失败: {}", e))?;
    import_legacy_json(&tx, legacy_dir)?;
  }
  if version < 2 {
    tx.execute_batch(SCHEMA_V2)
      .map_err(|e| format!("创建 Podcast 播放表失败: {}", e))?;
  }
  tx.pragma_update(None, "user_version", SCHEMA_VERSION)
    .map_err(|e| format!("标记 Podcast 数据库版本失败: {}", e))?;
  tx.commit()
    .map_err(|e| format!("提交 Podcast 数据库迁移失败: {}", e))?;
  Ok(())
}

/// 当前库 schema 版本（PRAGMA user_version）。
fn schema_version(conn: &Connection) -> Result<i64, String> {
  conn
    .query_row("PRAGMA user_version", [], |row| row.get(0))
    .map_err(|e| format!("读取 Podcast 数据库版本失败: {}", e))
}

fn too_new_schema_error(version: i64) -> String {
  format!(
    "Podcast 数据库 schema 版本过新（{} > {}），请升级应用",
    version, SCHEMA_VERSION
  )
}

/// 旧 subscriptions.json 完整校验后一次性导入；文件只读，保留为可恢复备份。
/// 只有文件明确缺失才按空库处理；存在但空白、不可读或非法都按损坏对待，
/// 整体失败回滚、可修复后重试，不得把检查失败误当作文件不存在。
fn import_legacy_json(tx: &Transaction, legacy_dir: Option<&Path>) -> Result<(), String> {
  let Some(dir) = legacy_dir else {
    return Ok(());
  };
  let path = dir.join(LEGACY_JSON);
  match fs::metadata(&path) {
    Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
    Err(e) => return Err(format!("检查旧订阅文件 {} 失败: {}", LEGACY_JSON, e)),
    Ok(_) => {}
  }
  let content =
    fs::read_to_string(&path).map_err(|e| format!("读取旧订阅文件 {} 失败: {}", LEGACY_JSON, e))?;
  if content.trim().is_empty() {
    return Err(format!(
      "旧订阅文件 {} 为空白，按损坏处理以防误判为空库，请修复或删除后重试",
      LEGACY_JSON
    ));
  }
  let legacy: Vec<PodcastSubscription> = serde_json::from_str(&content)
    .map_err(|e| format!("旧订阅文件 {} 校验失败: {}", LEGACY_JSON, e))?;
  let now = now_ms();
  let mut seen: HashSet<String> = HashSet::new();
  for sub in &legacy {
    if sub.rss_url.trim().is_empty() {
      return Err(format!(
        "旧订阅文件 {} 存在缺少 rss_url 的条目",
        LEGACY_JSON
      ));
    }
    // 防御性去重：重复地址只迁移首条，避免迁移本身制造重复订阅
    if !seen.insert(sub.rss_url.clone()) {
      continue;
    }
    insert_subscription(tx, sub, &Uuid::new_v4().to_string(), now, "迁移订阅失败")?;
  }
  Ok(())
}

/// 订阅插入的唯一 SQL 入口（订阅 upsert 与旧 JSON 迁移共用）。
fn insert_subscription(
  tx: &Transaction,
  sub: &PodcastSubscription,
  id: &str,
  now: i64,
  context: &str,
) -> Result<(), String> {
  tx.execute(
    "INSERT INTO subscriptions (id, rss_url, status, title, description, image_url, \
     website, categories, language, copyright, author, owner_name, owner_email, \
     podcast_type, pay_type, paid_episode_count, created_at, updated_at) \
     VALUES (?1, ?2, 'active', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
    params![
      id,
      sub.rss_url,
      sub.title,
      sub.description,
      sub.image_url,
      sub.website,
      categories_json(&sub.categories),
      sub.language,
      sub.copyright,
      sub.author,
      sub.owner_name,
      sub.owner_email,
      sub.podcast_type,
      sub.pay_type,
      sub.paid_episode_count as i64,
      now
    ],
  )
  .map_err(|e| format!("{}: {}", context, e))?;
  Ok(())
}

#[cfg(test)]
pub(super) struct EpisodeRowView {
  pub(super) id: String,
  pub(super) guid: Option<String>,
  pub(super) title: String,
  pub(super) audio_url: String,
  pub(super) is_new: bool,
}

#[cfg(test)]
impl Store {
  /// 测试辅助：按入库顺序返回单集行视图。
  pub(super) fn episode_rows(&self, sub_id: &str) -> Vec<EpisodeRowView> {
    let mut stmt = self
      .conn
      .prepare(
        "SELECT id, guid, title, audio_url, is_new \
         FROM episodes WHERE subscription_id = ?1 ORDER BY rowid",
      )
      .unwrap();
    stmt
      .query_map(params![sub_id], |row| {
        Ok(EpisodeRowView {
          id: row.get(0)?,
          guid: row.get(1)?,
          title: row.get(2)?,
          audio_url: row.get(3)?,
          is_new: row.get::<_, i64>(4)? != 0,
        })
      })
      .unwrap()
      .collect::<Result<Vec<_>, _>>()
      .unwrap()
  }

  /// 测试辅助：按入库顺序返回 (id, is_new, guid 是否缺失)。
  pub(super) fn episode_flags(&self, sub_id: &str) -> Vec<(String, bool, bool)> {
    self
      .episode_rows(sub_id)
      .into_iter()
      .map(|row| (row.id, row.is_new, row.guid.is_none()))
      .collect()
  }
}
