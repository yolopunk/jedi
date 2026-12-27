//! Podcast 订阅内容刷新（P3，§3.4）。
//! 单节目内容/元数据刷新与全库刷新共用同一条条件刷新链（AC-09 / AC-10）：
//! - 条件请求：携带库内 ETag / Last-Modified，304 仅更新检查时间，业务数据不动；
//! - 同节目合并：每个节目同一时间只执行一次有效刷新，排队期间的并发请求按
//!   “最近成功检查时间 ≥ 请求发起时间”合并复用本地缓存，不重复抓取；
//!   上一路失败的检查不算（排队方重试并如实反馈，不吞错误）；
//!   旧 refresh_subscription 命令同样收敛到本链，一次手动刷新至多一条有效 RSS 请求。
//! - 全库限流：并发抓取数受信号量约束；网络等待期间不持有任何数据库写事务；
//! - 失败可重试：保留上次成功缓存、历史与进度，仅记录脱敏错误与检查时间；
//! - 已退订节目跳过网络刷新（防并发复活），未订阅地址维持纯解析预览不落库；
//! - 200：订阅频道元数据与单集在同一短事务提交（付费字段由抓取确认单独管理）。
//! 网络边界收敛在 Fetched 的真实实现 http_conditional_get；离线测试注入虚构结果。

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use futures::stream::StreamExt;
use regex::Regex;
use reqwest::{Client, StatusCode};
use rss::Channel;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

use super::library::{now_ms, Store};
use super::{
  fetch_pay_info, parse_episodes_from_channel, parse_subscription_from_channel, EpisodesPayload,
  BROWSER_UA,
};

/// 默认过期阈值（§3.4 建议 60 分钟）；前端可经 IPC 传入自己的检查周期覆盖。
pub(super) const DEFAULT_STALE_AFTER_MS: i64 = 60 * 60 * 1000;
/// 全库刷新的最大并发抓取数；每个节目同一时间仍只执行一次有效刷新。
pub(super) const LIBRARY_REFRESH_CONCURRENCY: usize = 4;
/// 刷新错误落库/回传的最大长度（脱敏后仍超长的截断）。
const MAX_REFRESH_ERROR_CHARS: usize = 200;

// ==================== 并发治理：同节目合并 + 全库限流 ====================

struct RefreshGate {
  /// rss_url → 在途刷新互斥：同节目的并发请求在锁上排队，靠“最近检查时间”合并。
  urls: StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>,
  /// 全库并发上限。
  limits: Semaphore,
}

fn gate() -> &'static RefreshGate {
  static GATE: OnceLock<RefreshGate> = OnceLock::new();
  GATE.get_or_init(|| RefreshGate {
    urls: StdMutex::new(HashMap::new()),
    limits: Semaphore::new(LIBRARY_REFRESH_CONCURRENCY),
  })
}

fn url_lock(rss_url: &str) -> Arc<AsyncMutex<()>> {
  let mut urls = gate()
    .urls
    .lock()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  urls.entry(rss_url.to_string()).or_default().clone()
}

/// 在全库并发额度内执行一段网络等待：信号量许可只在网络期间持有。
async fn with_permit<F: Future>(fut: F) -> Result<F::Output, String> {
  let _permit = gate()
    .limits
    .acquire()
    .await
    .map_err(|e| format!("等待全库刷新并发额度失败: {}", e))?;
  Ok(fut.await)
}

// ==================== 网络边界 ====================

/// 条件抓取结果：304 或携带频道与缓存验证器的 200。
pub(super) enum Fetched {
  /// 服务器确认内容未变：仅更新检查时间
  NotModified,
  /// 200：完整频道 + 响应携带的缓存验证器（缺省时保留库内旧值）
  Content {
    channel: Channel,
    etag: Option<String>,
    last_modified: Option<String>,
  },
}

/// 真实条件抓取：If-None-Match / If-Modified-Since；304 → NotModified（不读正文）。
pub(super) async fn http_conditional_get(
  url: String,
  etag: Option<String>,
  last_modified: Option<String>,
) -> Result<Fetched, String> {
  let client = Client::builder()
    .timeout(Duration::from_secs(20))
    .build()
    .map_err(|e| e.to_string())?;
  let mut req = client.get(&url).header("User-Agent", BROWSER_UA);
  if let Some(tag) = &etag {
    req = req.header(reqwest::header::IF_NONE_MATCH, tag);
  }
  if let Some(since) = &last_modified {
    req = req.header(reqwest::header::IF_MODIFIED_SINCE, since);
  }
  let res = req.send().await.map_err(|e| e.to_string())?;
  if res.status() == StatusCode::NOT_MODIFIED {
    return Ok(Fetched::NotModified);
  }
  if !res.status().is_success() {
    return Err(format!("Failed to fetch RSS: HTTP {}", res.status()));
  }
  let etag = res
    .headers()
    .get(reqwest::header::ETAG)
    .and_then(|v| v.to_str().ok())
    .map(str::to_string);
  let last_modified = res
    .headers()
    .get(reqwest::header::LAST_MODIFIED)
    .and_then(|v| v.to_str().ok())
    .map(str::to_string);
  let content = res.bytes().await.map_err(|e| e.to_string())?;
  let channel = Channel::read_from(&content[..]).map_err(|e| e.to_string())?;
  Ok(Fetched::Content {
    channel,
    etag,
    last_modified,
  })
}

/// 网络错误脱敏：剥离完整地址（可能内嵌访问凭据）并限长；落库与回传共用。
/// 旧命令边界（refresh_subscription / fetch_rss_channel）同样经此回传错误（§4.2）。
pub(super) fn sanitize_network_error(raw: &str) -> String {
  let url_re = Regex::new(r#"[a-zA-Z][a-zA-Z0-9+.-]*://[^\s"'<>)]+"#).unwrap();
  let stripped = url_re.replace_all(raw, "订阅地址");
  let mut out: String = stripped.chars().take(MAX_REFRESH_ERROR_CHARS).collect();
  if stripped.chars().count() > MAX_REFRESH_ERROR_CHARS {
    out.push('…');
  }
  out
}

// ==================== 条件刷新链 ====================

/// 单节目条件刷新的结果；payload 统一供 IPC 返回。
#[derive(Debug)]
pub(super) enum ChainOutcome {
  /// 200：已事务式同步入库
  Synced(EpisodesPayload),
  /// 304：仅更新检查时间，业务数据未动
  NotModified(EpisodesPayload),
  /// 等待节目锁期间已有更新的成功刷新：合并复用本地缓存，不再发起网络
  Merged(EpisodesPayload),
  /// 已退订：不发起网络（防并发复活），返回本地缓存
  Cancelled(EpisodesPayload),
  /// 未订阅：纯解析预览，不落库
  Preview(EpisodesPayload),
}

impl ChainOutcome {
  /// 取出返回给前端的载荷（缓存读的节目同时携带库内付费信息）。
  pub(super) fn into_payload(self) -> EpisodesPayload {
    match self {
      ChainOutcome::Synced(payload)
      | ChainOutcome::NotModified(payload)
      | ChainOutcome::Merged(payload)
      | ChainOutcome::Cancelled(payload)
      | ChainOutcome::Preview(payload) => payload,
    }
  }
}

/// 单节目条件刷新（内容/元数据手动刷新与全库刷新共用的唯一链路）：
/// 1. 同节目互斥：并发请求排队，等待期间已有更新写入则合并复用本地缓存；
/// 2. 已退订：不发起网络（防并发复活）；未订阅：纯解析预览不落库；
/// 3. 条件请求：304 只更新检查时间；200 在同一短事务内同步频道元数据与单集，
///    网络等待不持事务；
/// 4. 失败：保留缓存、记录脱敏错误，可重试。
/// `store` 以 `&mut` 传入仅为满足跨 await 的 Send（连接不跨线程共享）；
/// `requested_at` 在获取节目锁之前采样，用于识别排队期间已完成的刷新。
pub(super) async fn refresh_one<F, Fut>(
  store: &mut Store,
  rss_url: &str,
  requested_at: i64,
  fetch: F,
) -> Result<ChainOutcome, String>
where
  F: FnOnce(Option<String>, Option<String>) -> Fut + Send,
  Fut: Future<Output = Result<Fetched, String>> + Send,
{
  // 同节目互斥：同一时间只执行一次有效刷新；后续请求靠检查时间合并
  let lock = url_lock(rss_url);
  let _guard = lock.lock().await;

  let Some(plan) = store.refresh_plan(rss_url)? else {
    return preview(store, rss_url, fetch).await;
  };
  if plan.status != "active" {
    // 已退订：缓存可继续浏览，绝不借刷新复活订阅（AC-13）
    return Ok(ChainOutcome::Cancelled(store.local_episodes(rss_url)?));
  }
  if plan.last_checked_at.is_some_and(|at| at >= requested_at) && plan.refresh_error.is_none() {
    // 排队期间已有更新的成功刷新：合并复用，不再发起第二次网络。
    // 失败的检查不算（refresh_error 非空）：排队方必须重试并如实反馈，
    // 不得把上一路的失败合并成成功、吞掉 AC-10 的错误反馈。
    return Ok(ChainOutcome::Merged(store.local_episodes(rss_url)?));
  }

  let fetched = with_permit(fetch(plan.etag.clone(), plan.last_modified.clone())).await?;
  match fetched {
    Ok(Fetched::NotModified) => {
      store.touch_refresh_check(rss_url, now_ms())?;
      Ok(ChainOutcome::NotModified(store.local_episodes(rss_url)?))
    }
    Ok(Fetched::Content {
      channel,
      etag,
      last_modified,
    }) => {
      let pay_info = with_permit(fetch_pay_info(&channel.link)).await?;
      let pay = pay_info.as_ref().map(|info| {
        (
          info.pay_type.as_str(),
          info.paid_episode_count,
          &info.paid_eids,
        )
      });
      // 频道元数据取自同一响应，与单集同步在同一短事务提交（付费字段与状态除外）
      let meta = parse_subscription_from_channel(&channel, rss_url);
      let payload = store.refresh_episodes_from_rss_with_conditions(
        rss_url,
        parse_episodes_from_channel(&channel),
        Some(&meta),
        pay,
        etag.as_deref(),
        last_modified.as_deref(),
      )?;
      Ok(ChainOutcome::Synced(payload))
    }
    Err(raw) => {
      let sanitized = sanitize_network_error(&raw);
      store.record_refresh_failure(rss_url, &sanitized, now_ms())?;
      Err(sanitized)
    }
  }
}

/// 未订阅地址的纯解析预览：同一条抓取链但不落库（保持旧 fetch_episodes 行为）。
async fn preview<F, Fut>(store: &mut Store, rss_url: &str, fetch: F) -> Result<ChainOutcome, String>
where
  F: FnOnce(Option<String>, Option<String>) -> Fut + Send,
  Fut: Future<Output = Result<Fetched, String>> + Send,
{
  let fetched = with_permit(fetch(None, None)).await?;
  let channel = match fetched {
    Ok(Fetched::Content { channel, .. }) => channel,
    Ok(Fetched::NotModified) => return Err("未订阅的地址不应返回 304".to_string()),
    Err(raw) => return Err(sanitize_network_error(&raw)),
  };
  let pay_info = with_permit(fetch_pay_info(&channel.link)).await?;
  let pay = pay_info.as_ref().map(|info| {
    (
      info.pay_type.as_str(),
      info.paid_episode_count,
      &info.paid_eids,
    )
  });
  let payload = store.refresh_episodes_from_rss_with_conditions(
    rss_url,
    parse_episodes_from_channel(&channel),
    None,
    pay,
    None,
    None,
  )?;
  Ok(ChainOutcome::Preview(payload))
}

/// 全库刷新：活跃订阅各自走同一条单节目链路；并发受信号量约束，返回每节目结果。
/// `open` 按节目开库（连接不跨线程共享），`make_fetch` 为每节目构造抓取闭包。
pub(super) async fn refresh_library_feed<M, MF, Fut>(
  urls: Vec<String>,
  requested_at: i64,
  open: impl Fn(&str) -> Result<Store, String> + Send + Sync,
  make_fetch: M,
) -> Vec<(String, Result<ChainOutcome, String>)>
where
  M: Fn(String) -> MF + Send + Sync,
  MF: FnOnce(Option<String>, Option<String>) -> Fut + Send,
  Fut: Future<Output = Result<Fetched, String>> + Send,
{
  let tasks = urls.into_iter().map(|url| {
    let open = &open;
    let make_fetch = &make_fetch;
    async move {
      let outcome = match open(&url) {
        Ok(mut store) => refresh_one(&mut store, &url, requested_at, make_fetch(url.clone())).await,
        Err(e) => Err(e),
      };
      (url, outcome)
    }
  });
  futures::stream::iter(tasks)
    .buffer_unordered(LIBRARY_REFRESH_CONCURRENCY)
    .collect::<Vec<_>>()
    .await
}
