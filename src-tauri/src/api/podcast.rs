use futures::future::join_all;
use regex::Regex;
use reqwest::Client;
use rss::Channel;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

mod library;
#[cfg(test)]
mod library_tests;
mod playback;
#[cfg(test)]
mod playback_tests;
mod refresh;
#[cfg(test)]
mod refresh_tests;

#[derive(Debug, Serialize, Deserialize)]
pub struct PodcastEpisode {
  /// 资料库稳定单集 ID；仅未入库的预览解析为空
  #[serde(default)]
  pub id: String,
  /// 所属订阅的稳定 ID（§4.1 单集身份贯穿全链路）：前端播放指示灯归属、
  /// 详情/最近更新/继续收听/退订历史共用，不凭节目标题改投；预览解析为空
  #[serde(default)]
  pub subscription_id: String,
  pub title: String,
  pub audio_url: String,
  pub guid: String,
  pub link: String,
  pub image_url: String,
  pub description: String,
  pub show_notes: String,   // content:encoded or description
  pub podcast_name: String, // Optional, can be filled by frontend
  pub author: String,
  pub episode_number: Option<String>,
  pub pub_date: Option<String>,
  pub duration: Option<String>,
  pub chapters: Vec<String>, // Placeholder for now
  /// 小宇宙付费单集（payType != FREE 或 isPrivateMedia）
  #[serde(default)]
  pub is_paid: bool,
}

/// 小宇宙播客的付费信息（来自播客网页的 __NEXT_DATA__）
#[derive(Debug, Default, Clone)]
struct PayInfo {
  pay_type: String,
  paid_episode_count: u32,
  paid_eids: HashSet<String>,
}

/// 单集库内进度快照：随 local_episodes / fetch_episodes 按订阅批量同查（无逐集 IPC），
/// 是详情页筛选与状态展示的权威来源；按稳定 ID 索引，无历史、删历史、>200 集与
/// 同名节目都精确归属（§3.2，修复按节目标题查历史的 200 上限与删史后状态丢失）。
#[derive(Debug, Clone, Serialize)]
pub struct EpisodeProgress {
  pub episode_id: String,
  pub position_ms: i64,
  pub status: String,
  /// 最近实际收听时间（UTC 毫秒）；手动标记不是收听，可能为 NULL
  pub last_played_at: Option<i64>,
  /// 该集全部会话的实际播放快照之和（每段会话从 0 起算）
  pub listened_ms: i64,
}

/// fetch_episodes / podcast_local_episodes 的返回体：剧集 + 播客级付费信息 + 批量进度
#[derive(Debug, Serialize)]
pub struct EpisodesPayload {
  pub episodes: Vec<PodcastEpisode>,
  pub pay_type: String,
  pub paid_episode_count: u32,
  /// 库内已知的单集进度/状态（未入库预览为空）
  pub progress: Vec<EpisodeProgress>,
}

/// 订阅刷新状态（查询与全库刷新共用）：时间统一 UTC 毫秒；错误已脱敏。
#[derive(Debug, Serialize)]
pub struct PodcastRefreshState {
  pub subscription_id: String,
  pub rss_url: String,
  pub title: String,
  /// 最近一次检查（含 304 与失败）；NULL = 从未检查
  pub last_checked_at: Option<i64>,
  /// 最近一次成功同步内容；NULL = 从未成功
  pub last_refresh_at: Option<i64>,
  /// 最近一次失败的脱敏错误；成功后清空
  pub refresh_error: Option<String>,
  /// 距最近检查是否超过调用方阈值（过期订阅，需要刷新）
  pub stale: bool,
}

/// 单条导入失败明细：标题 + OPML 里的 xmlUrl + 原因，供前端展示和重试
#[derive(Debug, Serialize, Clone)]
pub struct OpmlImportFailure {
  pub title: String,
  pub xml_url: String,
  pub error: String,
}

/// import_opml 的返回体：完整订阅列表 + 失败明细（原来失败是静默跳过的）
#[derive(Debug, Serialize)]
pub struct OpmlImportResult {
  pub subscriptions: Vec<PodcastSubscription>,
  pub failures: Vec<OpmlImportFailure>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PodcastSubscription {
  /// 资料库稳定订阅 ID；取消后重订与迁移均保持不变
  #[serde(default)]
  pub id: String,
  pub title: String,
  pub rss_url: String,
  pub description: String,
  pub image_url: String,
  pub website: String, // link
  #[serde(default)]
  pub categories: Vec<String>,
  #[serde(default)]
  pub language: String,
  #[serde(default)]
  pub copyright: String,
  #[serde(default)]
  pub author: String,
  #[serde(default)]
  pub owner_name: String,
  #[serde(default)]
  pub owner_email: String,
  #[serde(default)]
  pub podcast_type: String,
  /// FREE / PAY_EPISODE_PODCAST / ...
  #[serde(default)]
  pub pay_type: String,
  #[serde(default)]
  pub paid_episode_count: u32,
}

// ==================== Helper Functions ====================

fn parse_subscription_from_channel(channel: &Channel, rss_url: &str) -> PodcastSubscription {
  // Extract iTunes extension
  let itunes = channel.itunes_ext.as_ref();

  // Image: iTunes > Channel Image > Default
  let image_url = itunes
    .and_then(|ext| ext.image.clone())
    .or_else(|| channel.image.as_ref().map(|i| i.url.clone()))
    .unwrap_or_default();

  // Categories
  let categories = itunes
    .map(|ext| ext.categories.iter().map(|c| c.text.clone()).collect())
    .unwrap_or_default();

  // Author
  let author = itunes
    .and_then(|ext| ext.author.clone())
    .unwrap_or_default();

  // Owner
  let (owner_name, owner_email) = itunes
    .and_then(|ext| ext.owner.as_ref())
    .map(|o| {
      (
        o.name.clone().unwrap_or_default(),
        o.email.clone().unwrap_or_default(),
      )
    })
    .unwrap_or_default();

  // Type
  let podcast_type = itunes
    .and_then(|ext| ext.r#type.clone())
    .unwrap_or_else(|| "episodic".to_string());

  PodcastSubscription {
    id: String::new(),
    title: channel.title.clone(),
    rss_url: rss_url.to_string(),
    description: channel.description.clone(),
    image_url,
    website: channel.link.clone(),
    categories,
    language: channel.language.clone().unwrap_or_default(),
    copyright: channel.copyright.clone().unwrap_or_default(),
    author,
    owner_name,
    owner_email,
    podcast_type,
    pay_type: "FREE".to_string(),
    paid_episode_count: 0,
  }
}

fn parse_episodes_from_channel(channel: &Channel) -> Vec<PodcastEpisode> {
  let channel_image = channel
    .itunes_ext
    .as_ref()
    .and_then(|ext| ext.image.clone())
    .or_else(|| channel.image.as_ref().map(|i| i.url.clone()));

  channel
    .items
    .iter()
    .map(|item| {
      // Audio URL
      let audio_url = item
        .enclosure
        .as_ref()
        .map(|e| e.url.clone())
        .unwrap_or_default();

      // GUID
      let guid = item
        .guid
        .as_ref()
        .map(|g| g.value.clone())
        .unwrap_or_default();

      // Image: Item iTunes > Item Media > Channel Image
      let image_url = item
        .itunes_ext
        .as_ref()
        .and_then(|i| i.image.clone())
        .or_else(|| channel_image.clone())
        .unwrap_or_default();

      // Duration
      let duration = item.itunes_ext.as_ref().and_then(|i| i.duration.clone());

      // Episode Number
      let episode_number = item.itunes_ext.as_ref().and_then(|i| i.episode.clone());

      // Author
      let author = item
        .author
        .clone()
        .or_else(|| item.itunes_ext.as_ref().and_then(|i| i.author.clone()))
        .unwrap_or_default();

      // Show Notes / Content
      // Priority: content:encoded > description
      let show_notes = item
        .content
        .clone()
        .or_else(|| item.description.clone())
        .unwrap_or_default();

      PodcastEpisode {
        id: String::new(),
        subscription_id: String::new(),
        title: item.title.clone().unwrap_or_default(),
        audio_url,
        guid,
        link: item.link.clone().unwrap_or_default(),
        image_url,
        description: item.description.clone().unwrap_or_default(),
        show_notes,
        podcast_name: channel.title.clone(),
        author,
        episode_number,
        pub_date: item.pub_date.clone(),
        duration,
        chapters: Vec::new(), // TODO: Parse chapters if available
        is_paid: false,
      }
    })
    .collect()
}

/// 抓 RSS 用的 UA：不少 CDN/播客平台会拦截非浏览器 UA（403），统一用浏览器 UA
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

async fn fetch_rss_content(url: &str) -> Result<Channel, String> {
  let client = Client::builder()
    .timeout(Duration::from_secs(20))
    .build()
    .map_err(|e| e.to_string())?;
  let res = client
    .get(url)
    .header("User-Agent", BROWSER_UA)
    .send()
    .await
    .map_err(|e| e.to_string())?;

  if !res.status().is_success() {
    return Err(format!("Failed to fetch RSS: HTTP {}", res.status()));
  }

  let content = res.bytes().await.map_err(|e| e.to_string())?;
  parse_rss_response(&content)
}

// 有些 CDN 将拒绝访问重定向到状态为 200 的 HTML 错误页。
// 先解析正文，兼容 Content-Type 标错的有效 RSS，错误中不包含页面或订阅凭据。
fn parse_rss_response(content: &[u8]) -> Result<Channel, String> {
  Channel::read_from(content).map_err(|error| {
    if !matches!(error, rss::Error::InvalidStartTag) {
      return error.to_string();
    }
    let prefix = String::from_utf8_lossy(&content[..content.len().min(8192)]);
    if Regex::new(r"(?i)<title\b[^>]*>\s*403\b")
      .unwrap()
      .is_match(&prefix)
    {
      "RSS access denied (403)".to_string()
    } else if Regex::new(r"(?i)<html\b").unwrap().is_match(&prefix) {
      "Received a web page instead of RSS".to_string()
    } else {
      "Invalid RSS document".to_string()
    }
  })
}

// ==================== Paid Episode Support ====================

/// 从频道 link 中取出小宇宙播客 id
fn xiaoyuzhou_podcast_id(channel_link: &str) -> Option<String> {
  let re = Regex::new(r"xiaoyuzhoufm\.com/podcast/([0-9a-f]+)").ok()?;
  re.captures(channel_link)
    .and_then(|cap| cap.get(1))
    .map(|m| m.as_str().to_string())
}

/// 抓取小宇宙播客网页并解析付费信息（网页内嵌的 __NEXT_DATA__）。
/// 只有小宇宙来源的播客才有，其它来源返回 None。
async fn fetch_pay_info(channel_link: &str) -> Option<PayInfo> {
  let pid = xiaoyuzhou_podcast_id(channel_link)?;
  let client = Client::builder()
    .timeout(Duration::from_secs(12))
    .build()
    .ok()?;

  let html = client
    .get(format!("https://www.xiaoyuzhoufm.com/podcast/{pid}"))
    .header("User-Agent", BROWSER_UA)
    .send()
    .await
    .ok()?
    .text()
    .await
    .ok()?;

  let re =
    Regex::new(r#"(?s)<script id="__NEXT_DATA__" type="application/json">(.*?)</script>"#).ok()?;
  let json: serde_json::Value = serde_json::from_str(re.captures(&html)?.get(1)?.as_str()).ok()?;
  let podcast = json.pointer("/props/pageProps/podcast")?;

  let pay_type = podcast
    .get("payType")
    .and_then(|v| v.as_str())
    .unwrap_or("FREE")
    .to_string();
  let paid_episode_count = podcast
    .get("payEpisodeCount")
    .and_then(|v| v.as_u64())
    .unwrap_or(0) as u32;

  // 播客页只内嵌最近若干集，能确认付费的就先标记出来
  let mut paid_eids = HashSet::new();
  if let Some(episodes) = podcast.get("episodes").and_then(|v| v.as_array()) {
    for ep in episodes {
      let ep_pay = ep.get("payType").and_then(|v| v.as_str()).unwrap_or("FREE");
      let private = ep
        .get("isPrivateMedia")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      if ep_pay != "FREE" || private {
        if let Some(eid) = ep.get("eid").and_then(|v| v.as_str()) {
          paid_eids.insert(eid.to_string());
        }
      }
    }
  }

  Some(PayInfo {
    pay_type,
    paid_episode_count,
    paid_eids,
  })
}

/// 把付费信息补充到订阅对象上
async fn apply_pay_info(sub: &mut PodcastSubscription, channel_link: &str) {
  if let Some(info) = fetch_pay_info(channel_link).await {
    sub.pay_type = info.pay_type;
    sub.paid_episode_count = info.paid_episode_count;
  }
}

// ==================== Tauri Commands ====================

#[tauri::command]
pub async fn refresh_subscription(
  app: AppHandle,
  rss_url: String,
) -> Result<PodcastSubscription, String> {
  // 收敛到统一条件刷新链（X5）：不再自行抓取 + upsert——旧实现绕过同节目互斥与
  // ETag 条件请求，一次手动刷新产生第二条 RSS 请求，且网络等待期间的 upsert 会把
  // 已取消订阅暗中复活（AC-13）。现在频道元数据与单集由 refresh_one 在同一短事务
  // 同步；已退订节目不发起网络；失败保留缓存并落库脱敏错误（AC-10）。
  let mut store = library::open_for_app(&app)?;
  if store.get_subscription(&rss_url)?.is_none() {
    return Err("订阅不存在，无法刷新".to_string());
  }
  let url = rss_url.clone();
  let fetch = move |etag: Option<String>, last_modified: Option<String>| {
    refresh::http_conditional_get(url.clone(), etag, last_modified)
  };
  refresh::refresh_one(&mut store, &rss_url, library::now_ms(), fetch).await?;
  store
    .get_subscription(&rss_url)?
    .ok_or_else(|| "订阅不存在，无法刷新".to_string())
}

#[tauri::command]
pub async fn resolve_xiaoyuzhou_podcast(url: String) -> Result<PodcastSubscription, String> {
  // This function now only acts as a URL resolver, then fetches RSS
  // （解析/抓取错误先脱敏：原始错误可能内嵌完整地址，§4.2）
  let rss_url = if url.contains("xiaoyuzhoufm.com") {
    resolve_xiaoyuzhou_rss_url(&url)
      .await
      .map_err(|e| refresh::sanitize_network_error(&e))?
  } else {
    url
  };

  let channel = fetch_rss_content(&rss_url)
    .await
    .map_err(|e| refresh::sanitize_network_error(&e))?;
  let mut sub = parse_subscription_from_channel(&channel, &rss_url);
  apply_pay_info(&mut sub, &channel.link).await;
  Ok(sub)
}

#[tauri::command]
pub async fn fetch_rss_channel(rss_url: String) -> Result<PodcastSubscription, String> {
  let resolved_url = resolve_rss_url(&rss_url)
    .await
    .map_err(|e| refresh::sanitize_network_error(&e))?;
  let channel = fetch_rss_content(&resolved_url)
    .await
    .map_err(|e| refresh::sanitize_network_error(&e))?;
  let mut sub = parse_subscription_from_channel(&channel, &resolved_url);
  apply_pay_info(&mut sub, &channel.link).await;
  Ok(sub)
}

/// 单节目内容刷新（P3 条件链路）：携带库内 ETag/Last-Modified 做条件请求；304 仅更新
/// 检查时间；200 在短事务内同步；失败保留缓存并记录脱敏错误。同节目并发请求合并为
/// 一次抓取；未订阅地址维持纯解析预览；已退订节目不发起网络。
#[tauri::command]
pub async fn fetch_episodes(app: AppHandle, rss_url: String) -> Result<EpisodesPayload, String> {
  let mut store = library::open_for_app(&app)?;
  let url = rss_url.clone();
  let fetch = move |etag: Option<String>, last_modified: Option<String>| {
    refresh::http_conditional_get(url.clone(), etag, last_modified)
  };
  let outcome = refresh::refresh_one(&mut store, &rss_url, library::now_ms(), fetch).await?;
  Ok(outcome.into_payload())
}

/// 打开节目时的本地缓存读：不经网络（断网仍可浏览，AC-10），按发布时间倒序。
#[tauri::command]
pub async fn podcast_local_episodes(
  app: AppHandle,
  rss_url: String,
) -> Result<EpisodesPayload, String> {
  let store = library::open_for_app(&app)?;
  store.local_episodes(&rss_url)
}

/// 跨节目「最近更新」：活跃订阅内首次入库的单集，按发布时间倒序；
/// 首次存量导入不冒充更新。
#[tauri::command]
pub async fn podcast_recent_updates(
  app: AppHandle,
  limit: Option<u32>,
) -> Result<Vec<PodcastEpisode>, String> {
  let store = library::open_for_app(&app)?;
  store.recent_updates(limit.unwrap_or(20).clamp(1, 100) as usize)
}

/// 刷新状态/过期查询：启动与周期检查据此决定要刷新哪些订阅（不引入后台服务）。
/// `stale_after_ms` 缺省 60 分钟（§3.4 建议），前端可传自己的检查周期。
#[tauri::command]
pub async fn podcast_refresh_states(
  app: AppHandle,
  stale_after_ms: Option<i64>,
) -> Result<Vec<PodcastRefreshState>, String> {
  let store = library::open_for_app(&app)?;
  store.refresh_states(
    stale_after_ms.unwrap_or(refresh::DEFAULT_STALE_AFTER_MS),
    library::now_ms(),
  )
}

/// 全库刷新：活跃订阅共用单节目同一条条件刷新链，限制并发、同节目合并；
/// 失败按节目记录脱敏错误，返回刷新后的状态列表（含每节目错误与过期标记）。
#[tauri::command]
pub async fn refresh_podcast_library(app: AppHandle) -> Result<Vec<PodcastRefreshState>, String> {
  let requested_at = library::now_ms();
  let urls = {
    let store = library::open_for_app(&app)?;
    store
      .list_active_subscriptions()?
      .into_iter()
      .map(|s| s.rss_url)
      .collect::<Vec<_>>()
  };
  let opener_app = app.clone();
  refresh::refresh_library_feed(
    urls,
    requested_at,
    move |_| library::open_for_app(&opener_app),
    move |url: String| {
      move |etag: Option<String>, last_modified: Option<String>| {
        refresh::http_conditional_get(url.clone(), etag, last_modified)
      }
    },
  )
  .await;
  let store = library::open_for_app(&app)?;
  store.refresh_states(refresh::DEFAULT_STALE_AFTER_MS, library::now_ms())
}

#[tauri::command]
pub async fn get_subscriptions(app: AppHandle) -> Result<Vec<PodcastSubscription>, String> {
  let store = library::open_for_app(&app)?;
  store.list_active_subscriptions()
}

#[tauri::command]
pub async fn save_subscription(
  app: AppHandle,
  sub: PodcastSubscription,
) -> Result<Vec<PodcastSubscription>, String> {
  let store = library::open_for_app(&app)?;
  // 回传的付费字段可能来自一次失败的抓取（默认 FREE/0），已有付费状态不因此被抹去
  let confirmed_pay = sub.pay_type != "FREE" || sub.paid_episode_count > 0;
  store.upsert_subscription(&sub, confirmed_pay)?;
  store.list_active_subscriptions()
}

#[tauri::command]
pub async fn remove_subscription(
  app: AppHandle,
  rss_url: String,
) -> Result<Vec<PodcastSubscription>, String> {
  let store = library::open_for_app(&app)?;
  // 取消订阅只改状态：单集保留，重新订阅复用同一订阅与单集 ID（AC-13）
  store.cancel_subscription(&rss_url)?;
  store.list_active_subscriptions()
}

#[tauri::command]
pub async fn import_opml(app: AppHandle, opml_content: String) -> Result<OpmlImportResult, String> {
  println!("Importing OPML content length: {}", opml_content.len());

  let outline_re = Regex::new(r#"<outline[^>]+>"#).map_err(|e| e.to_string())?;
  let xml_url_re = Regex::new(r#"xmlUrl=(?:"([^"]*)"|'([^']*)')"#).unwrap();
  let title_re = Regex::new(r#"(?:text|title)=(?:"([^"]*)"|'([^']*)')"#).unwrap();

  let store = library::open_for_app(&app)?;
  let existing: HashSet<String> = store
    .list_active_subscriptions()?
    .iter()
    .map(|s| s.rss_url.clone())
    .collect();

  // 先收集去重后的 (title, url)，避免并发闭包借用冲突
  let mut pending: Vec<(String, String)> = Vec::new();
  let mut seen: HashSet<String> = existing;

  for cap in outline_re.captures_iter(&opml_content) {
    let tag = &cap[0];

    let mut rss_url = String::new();
    if let Some(url_cap) = xml_url_re.captures(tag) {
      if let Some(m) = url_cap.get(1).or(url_cap.get(2)) {
        rss_url = m.as_str().to_string();
      }
    }

    rss_url = rss_url.trim().replace('`', "");

    if rss_url.is_empty() {
      continue;
    }

    if seen.contains(&rss_url) {
      continue;
    }
    seen.insert(rss_url.clone());

    let mut title = String::new();
    if let Some(title_cap) = title_re.captures(tag) {
      if let Some(m) = title_cap.get(1).or(title_cap.get(2)) {
        title = m.as_str().to_string();
      }
    }

    pending.push((title, rss_url));
  }

  // 并发抓取，成功的入库，失败的进 failures 反馈给前端
  let fetches = pending.into_iter().map(|(title, rss_url)| async move {
    match fetch_rss_channel(rss_url.clone()).await {
      Ok(s) => (Some(s), None),
      Err(e) => (
        None,
        Some(OpmlImportFailure {
          title,
          xml_url: rss_url,
          error: e,
        }),
      ),
    }
  });

  let mut failures = Vec::new();
  let mut added = 0usize;
  for (sub, failure) in join_all(fetches).await {
    if let Some(s) = sub {
      // 回传的付费字段可能来自一次失败的抓取（默认 FREE/0），已有付费状态不因此被抹去
      let confirmed_pay = s.pay_type != "FREE" || s.paid_episode_count > 0;
      match store.upsert_subscription(&s, confirmed_pay) {
        Ok(_) => added += 1,
        Err(e) => failures.push(OpmlImportFailure {
          title: s.title,
          xml_url: s.rss_url,
          error: e,
        }),
      }
    }
    if let Some(f) = failure {
      failures.push(f);
    }
  }

  let subscriptions = store.list_active_subscriptions()?;

  println!(
    "OPML import done: {} added, {} failed",
    added,
    failures.len()
  );

  Ok(OpmlImportResult {
    subscriptions,
    failures,
  })
}

/// Podcast 播放状态/会话/历史的唯一 IPC 入口（P2）：
/// 分配代次与读取不算收听，只有真实播放才开会话；请求与响应均为类型约束的枚举。
#[tauri::command]
pub async fn podcast_playback(
  app: AppHandle,
  req: playback::PlaybackRequest,
) -> Result<playback::PlaybackReply, String> {
  if matches!(req, playback::PlaybackRequest::Start { .. }) {
    let mut state = EXIT_FLUSH.lock().map_err(|_| "无法初始化播放退出状态")?;
    if matches!(*state, ExitFlush::Idle) {
      *state = ExitFlush::Ready;
    }
  }
  let store = library::open_for_app(&app)?;
  playback::handle(&store, req)
}

// 未播放时退出不打开或迁移资料库。超时后由下次访问按最后成功检查点恢复。
enum ExitFlush {
  Idle,
  Ready,
  Waiting(Option<tokio::sync::oneshot::Sender<()>>),
  Done,
}
static EXIT_FLUSH: Mutex<ExitFlush> = Mutex::new(ExitFlush::Idle);

#[tauri::command]
pub fn podcast_exit_flush_done(window: tauri::WebviewWindow) {
  if window.label() != "main" {
    return;
  }
  let mut state = EXIT_FLUSH.lock().unwrap_or_else(|e| e.into_inner());
  if let ExitFlush::Waiting(ack) = &mut *state {
    if let Some(tx) = ack.take() {
      let _ = tx.send(());
    }
  }
}

/// 合并等待期间的重复退出请求。回执或三秒超时后仅重发一次原退出码。
pub fn defer_playback_exit(app: &AppHandle, code: i32) -> bool {
  let Some(window) = app.get_webview_window("main") else {
    return false;
  };
  let (tx, rx) = tokio::sync::oneshot::channel();
  {
    let mut state = EXIT_FLUSH.lock().unwrap_or_else(|e| e.into_inner());
    match *state {
      ExitFlush::Idle | ExitFlush::Done => return false,
      ExitFlush::Waiting(_) => return true,
      ExitFlush::Ready => *state = ExitFlush::Waiting(Some(tx)),
    }
  }
  let app = app.clone();
  tauri::async_runtime::spawn(async move {
    if window.emit("podcast-exit-flush", ()).is_ok() {
      let _ = tokio::time::timeout(Duration::from_secs(3), rx).await;
    }
    *EXIT_FLUSH.lock().unwrap_or_else(|e| e.into_inner()) = ExitFlush::Done;
    app.exit(code);
  });
  true
}

// ==================== Internal Utils ====================

async fn resolve_rss_url(url: &str) -> Result<String, String> {
  // If it's a Xiaoyuzhou URL, try to extract RSS from it
  if url.contains("xiaoyuzhoufm.com") {
    return resolve_xiaoyuzhou_rss_url(url).await;
  }

  let client = Client::new();
  let res = client
    .get(url)
    .header("User-Agent", BROWSER_UA)
    .send()
    .await
    .map_err(|e| e.to_string())?;

  if !res.status().is_success() {
    return Ok(url.to_string());
  }

  let content_type = res
    .headers()
    .get("content-type")
    .and_then(|v| v.to_str().ok())
    .unwrap_or("");

  if content_type.contains("html") {
    let html = res.text().await.map_err(|e| e.to_string())?;
    let re = Regex::new(r#""rssUrl"\s*:\s*"([^"]+)""#).map_err(|e| e.to_string())?;
    if let Some(cap) = re.captures(&html) {
      if let Some(rss) = cap.get(1) {
        return Ok(rss.as_str().to_string());
      }
    }
  }

  Ok(url.to_string())
}

async fn resolve_xiaoyuzhou_rss_url(url: &str) -> Result<String, String> {
  let client = Client::new();
  let res = client
    .get(url)
    .header("User-Agent", BROWSER_UA)
    .send()
    .await
    .map_err(|e| format!("Request failed: {}", e))?;

  if !res.status().is_success() {
    return Err(format!("HTTP {}", res.status()));
  }

  let html = res
    .text()
    .await
    .map_err(|e| format!("Read failed: {}", e))?;

  let rss_patterns = [
    r#""rssUrl"\s*:\s*"([^"]+)""#,
    r#"<link[^>]+type="application/rss\+xml"[^>]+href="([^"]+)""#,
  ];

  for pattern in &rss_patterns {
    let re = Regex::new(pattern).map_err(|e| e.to_string())?;
    if let Some(cap) = re.captures(&html) {
      if let Some(matched) = cap.get(1) {
        return Ok(matched.as_str().to_string().replace("\\u002F", "/"));
      }
    }
  }

  Err("Could not find RSS URL in page".to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn rss_response_distinguishes_denied_pages_without_exposing_the_body() {
    let denied =
      b"<!doctype html><html><head><title>403 - Forbidden</title></head><body>secret</body></html>";
    assert_eq!(
      parse_rss_response(denied).unwrap_err(),
      "RSS access denied (403)"
    );
    assert_eq!(
      parse_rss_response(b"<HTML><body>secret</body></HTML>").unwrap_err(),
      "Received a web page instead of RSS"
    );
    assert_eq!(
      parse_rss_response(b"<error>secret</error>").unwrap_err(),
      "Invalid RSS document"
    );
    let rss = b"<rss><channel><title>403 episodes</title><description><![CDATA[<html>]]></description></channel></rss>";
    assert_eq!(parse_rss_response(rss).unwrap().title, "403 episodes");
  }

  #[test]
  fn test_parse_rss_info_complete() {
    let rss = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Test Podcast</title><link>https://example.com</link><description>Fixture</description>
    <itunes:author>Test Author</itunes:author><itunes:category text="Technology"/>
    <itunes:image href="https://example.com/cover.png"/>
    <item><title>Test Episode</title><guid>episode-1</guid>
      <enclosure url="https://example.com/episode.mp3" length="100" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;
    let channel = Channel::read_from(rss.as_bytes()).unwrap();
    let sub = parse_subscription_from_channel(&channel, "https://example.com/feed");
    assert_eq!(sub.title, "Test Podcast");
    assert_eq!(sub.author, "Test Author");
    assert_eq!(sub.categories, vec!["Technology"]);
    assert_eq!(sub.image_url, "https://example.com/cover.png");
    let episodes = parse_episodes_from_channel(&channel);
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].guid, "episode-1");
    assert_eq!(episodes[0].audio_url, "https://example.com/episode.mp3");
  }

  #[tokio::test]
  #[ignore = "live RSS service; run explicitly for integration acceptance"]
  async fn test_fetch_rss_info_complete() {
    let url = "https://feed.xyzfm.space/dk4yh3pkpjp3";
    match fetch_rss_channel(url.to_string()).await {
      Ok(sub) => {
        println!("Title: {}", sub.title);
        println!("Author: {}", sub.author);
        println!("Owner: {} <{}>", sub.owner_name, sub.owner_email);
        println!("Categories: {:?}", sub.categories);
        println!("Image: {}", sub.image_url);
        assert!(!sub.categories.is_empty());
        assert!(!sub.image_url.is_empty());
      }
      Err(e) => panic!("Failed: {}", e),
    }
  }
}
