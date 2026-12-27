//! Podcast 播放状态、收听会话与历史（P2）。
//! 唯一 IPC 入口 `podcast_playback` 按类型约束的请求枚举分发。代次（generation）由后端在
//! prepare 时分配，切集/停止/重置/历史删除/手动状态/崩溃收拢都会使其失效，旧代次写入被拒绝；
//! 会话内用递增 seq 防乱序（检查点同 seq 幂等重放；首次结算 seq 必须严格大于已用序号）。
//! `listened_ms` 是本次会话内从 0 开始的实际播放快照：独立于跨会话
//! 总和与媒体位置，会话内单调不减（更高 seq 的更低快照被拒绝），同 seq 重放幂等不二次累计；
//! 历史时长为该集全部会话快照之和。同代次已有未结算会话时 start 直接复用且零写入，
//! 迟到重试不会覆盖用户主动回退；已暂停后同代恢复新会话以已保存位置为准，不用历史最大值。
//! 只有真实播放（start）才开会话并登记历史；分配代次与读取不算收听，收拢遗留会话不补离线时间。

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use uuid::Uuid;

use super::library::{now_ms, Store};
use super::PodcastEpisode;

// ==================== IPC 契约 ====================

/// 结算原因。ended 仅限媒体自然到达末尾；switched/stopped 会使当前代次失效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettleReason {
  /// 暂停：立即保存位置与会话累计时长
  Paused,
  /// 自然播放结束：标记已听完
  Ended,
  /// 切换到其他单集：先结算旧集
  Switched,
  /// 停止播放
  Stopped,
}

impl SettleReason {
  fn as_str(self) -> &'static str {
    match self {
      SettleReason::Paused => "paused",
      SettleReason::Ended => "ended",
      SettleReason::Switched => "switched",
      SettleReason::Stopped => "stopped",
    }
  }
}

/// 播放状态/会话/历史的统一请求（唯一 IPC 入口的载荷）。
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaybackRequest {
  /// 读取续播状态并分配新播放代次；分配与读取不算收听，不开会话、不产生历史。
  Prepare { episode_id: String },
  /// 真实播放开始（playing 事件）：开会话并登记历史；同代次已有未结算会话直接复用且
  /// 不写任何位置、时长、修订与时间（缓冲恢复/迟到重试零副作用）。
  /// 同代次恢复新会话以已保存位置为准；新代次首次 start 才允许任意合法起点（如重听从 0）。
  Start {
    episode_id: String,
    generation: i64,
    position_ms: i64,
  },
  /// 播放中检查点：位置与累计收听时长均为快照；seq 递增，旧 seq 拒绝、同 seq 幂等重放。
  /// `listened_ms` 是本次会话内从 0 开始的实际播放，不携带其他会话或跨会话总和。
  Checkpoint {
    episode_id: String,
    generation: i64,
    session_id: String,
    seq: i64,
    position_ms: i64,
    listened_ms: i64,
  },
  /// 暂停/自然结束/切集/停止：结算会话并保存快照；switched/stopped 使旧代次失效。
  /// `listened_ms` 同检查点：本次会话内从 0 开始的实际播放快照。首次结算的 seq 必须
  /// 严格大于检查点已用序号；已结算的同请求重放幂等。
  Settle {
    episode_id: String,
    generation: i64,
    session_id: String,
    seq: i64,
    position_ms: i64,
    listened_ms: i64,
    reason: SettleReason,
  },
  /// 手动标记已听：只改状态，不虚构播放时长；使旧代次失效。
  MarkFinished { episode_id: String },
  /// 手动标记未听：位置归零、回到未听，历史收听会话保留；使旧代次失效。
  MarkUnplayed { episode_id: String },
  /// 重置进度：与标记未听语义分离的明确入口（清位置与状态，历史会话保留）。
  ResetProgress { episode_id: String },
  /// 移除单条历史：删除该集会话，保留进度；使旧代次失效，再次真实播放才重建历史。
  RemoveHistory { episode_id: String },
  /// 清空历史：删除全部会话，保留全部进度；使所有旧代次失效。
  ClearHistory,
  /// 收听历史：按单集聚合去重，支持标题/节目名子串搜索，保留已退订节目。
  History {
    query: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
  },
  /// 继续收听：基于 progress 的收听中条目，按最近实际收听时间倒序。
  ContinueListening { limit: Option<u32> },
}

/// 历史条目：单集聚合后的最近收听信息；episode 复用 P1 单集 DTO。
#[derive(Debug, Serialize)]
pub struct HistoryEntry {
  pub episode: PodcastEpisode,
  pub subscription_id: String,
  pub subscription_title: String,
  /// active / cancelled：取消订阅不删除历史，历史入口保留原节目
  pub subscription_status: String,
  pub last_played_at: i64,
  pub position_ms: i64,
  pub status: String,
  /// 该集全部会话的实际播放快照之和（每段会话从 0 起算）
  pub listened_ms: i64,
}

/// 继续收听条目（收听中，按最近实际收听排序）。
#[derive(Debug, Serialize)]
pub struct ContinueEntry {
  pub episode: PodcastEpisode,
  pub subscription_id: String,
  pub subscription_title: String,
  pub last_played_at: i64,
  pub position_ms: i64,
  pub status: String,
}

/// 统一响应（与请求的 kind 对应）。
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaybackReply {
  Prepared {
    episode: PodcastEpisode,
    generation: i64,
    position_ms: i64,
    status: String,
    total_listened_ms: i64,
  },
  Started {
    session_id: String,
    generation: i64,
  },
  Applied {
    position_ms: i64,
    listened_ms: i64,
    status: String,
    revision: i64,
  },
  Settled {
    position_ms: i64,
    listened_ms: i64,
    status: String,
  },
  Marked {
    status: String,
    position_ms: i64,
  },
  HistoryRemoved {
    episode_id: String,
  },
  HistoryCleared {
    sessions_removed: usize,
  },
  History {
    entries: Vec<HistoryEntry>,
    total: i64,
  },
  ContinueListening {
    entries: Vec<ContinueEntry>,
  },
}

// ==================== 分发 ====================

/// 当前进程的播放运行标识：收拢遗留会话时只认非本进程打开的会话。
static RUN_TOKEN: OnceLock<String> = OnceLock::new();
/// 遗留会话收拢每进程只执行一次；失败不置位，下一次命令重试。
static RECOVERED: OnceLock<()> = OnceLock::new();

fn run_token() -> &'static str {
  RUN_TOKEN.get_or_init(|| Uuid::new_v4().to_string())
}

/// 分发入口；进程首次调用时先收拢上个运行周期遗留的未结束会话（仅一次，幂等）。
pub fn handle(store: &Store, req: PlaybackRequest) -> Result<PlaybackReply, String> {
  if RECOVERED.get().is_none() {
    store.recover_abandoned_sessions(run_token())?;
    let _ = RECOVERED.set(());
  }
  match req {
    PlaybackRequest::Prepare { episode_id } => {
      let state = store.prepare_episode(&episode_id)?;
      Ok(PlaybackReply::Prepared {
        episode: state.episode,
        generation: state.generation,
        position_ms: state.position_ms,
        status: state.status,
        total_listened_ms: state.total_listened_ms,
      })
    }
    PlaybackRequest::Start {
      episode_id,
      generation,
      position_ms,
    } => {
      let session_id = store.start_session(&episode_id, generation, position_ms)?;
      Ok(PlaybackReply::Started {
        session_id,
        generation,
      })
    }
    PlaybackRequest::Checkpoint {
      episode_id,
      generation,
      session_id,
      seq,
      position_ms,
      listened_ms,
    } => {
      let state = store.checkpoint(
        &episode_id,
        generation,
        &session_id,
        seq,
        position_ms,
        listened_ms,
      )?;
      Ok(PlaybackReply::Applied {
        position_ms: state.position_ms,
        listened_ms: state.listened_ms,
        status: state.status,
        revision: state.revision,
      })
    }
    PlaybackRequest::Settle {
      episode_id,
      generation,
      session_id,
      seq,
      position_ms,
      listened_ms,
      reason,
    } => {
      let state = store.settle_session(
        &episode_id,
        generation,
        &session_id,
        seq,
        position_ms,
        listened_ms,
        reason,
      )?;
      Ok(PlaybackReply::Settled {
        position_ms: state.position_ms,
        listened_ms: state.listened_ms,
        status: state.status,
      })
    }
    PlaybackRequest::MarkFinished { episode_id } => {
      let (status, position_ms) = store.mark_episode_status(&episode_id, MarkStatus::Finished)?;
      Ok(PlaybackReply::Marked {
        status,
        position_ms,
      })
    }
    PlaybackRequest::MarkUnplayed { episode_id } => {
      let (status, position_ms) = store.mark_episode_status(&episode_id, MarkStatus::Unplayed)?;
      Ok(PlaybackReply::Marked {
        status,
        position_ms,
      })
    }
    PlaybackRequest::ResetProgress { episode_id } => {
      let (status, position_ms) = store.mark_episode_status(&episode_id, MarkStatus::Unplayed)?;
      Ok(PlaybackReply::Marked {
        status,
        position_ms,
      })
    }
    PlaybackRequest::RemoveHistory { episode_id } => {
      store.remove_history(&episode_id)?;
      Ok(PlaybackReply::HistoryRemoved { episode_id })
    }
    PlaybackRequest::ClearHistory => {
      let sessions_removed = store.clear_history()?;
      Ok(PlaybackReply::HistoryCleared { sessions_removed })
    }
    PlaybackRequest::History {
      query,
      limit,
      offset,
    } => {
      let pattern = query.unwrap_or_default();
      let limit = limit.unwrap_or(50).clamp(1, 200) as i64;
      let offset = offset.unwrap_or(0) as i64;
      let (entries, total) = store.query_history(&pattern, limit, offset)?;
      Ok(PlaybackReply::History { entries, total })
    }
    PlaybackRequest::ContinueListening { limit } => {
      let limit = limit.unwrap_or(20).clamp(1, 200) as i64;
      let entries = store.query_continue_listening(limit)?;
      Ok(PlaybackReply::ContinueListening { entries })
    }
  }
}

// ==================== Store 播放操作 ====================

/// 手动状态种类；重置进度与标记未听共用 Unplayed 分支。
#[derive(Clone, Copy)]
enum MarkStatus {
  Finished,
  Unplayed,
}

/// prepare 读回的续播状态。
struct ResumeState {
  episode: PodcastEpisode,
  generation: i64,
  position_ms: i64,
  status: String,
  total_listened_ms: i64,
}

/// 检查点应用后的状态。
struct AppliedState {
  position_ms: i64,
  listened_ms: i64,
  status: String,
  revision: i64,
}

/// 结算后的状态。
struct SettledState {
  position_ms: i64,
  listened_ms: i64,
  status: String,
}

impl Store {
  /// 读取续播状态并分配新代次；不算收听：不开会话、不记历史、不改位置与状态。
  fn prepare_episode(&self, episode_id: &str) -> Result<ResumeState, String> {
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    let episode = load_episode(&tx, episode_id)?;
    // upsert 与读回合并为单语句 RETURNING，避免重复查询
    let (generation, position_ms, status): (i64, i64, String) = tx
      .query_row(
        "INSERT INTO playback_progress (episode_id, position_ms, status, progress_updated_at, \
         generation, revision) VALUES (?1, 0, 'unplayed', 0, 1, 1) \
         ON CONFLICT(episode_id) DO UPDATE SET \
         generation = generation + 1, revision = revision + 1 \
         RETURNING generation, position_ms, status",
        params![episode_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
      )
      .map_err(|e| format!("分配播放代次失败: {}", e))?;
    let total_listened_ms: i64 = tx
      .query_row(
        "SELECT COALESCE(SUM(listened_ms), 0) FROM playback_sessions WHERE episode_id = ?1",
        params![episode_id],
        |row| row.get(0),
      )
      .map_err(|e| format!("读取收听时长失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交播放代次失败: {}", e))?;
    Ok(ResumeState {
      episode,
      generation,
      position_ms,
      status,
      total_listened_ms,
    })
  }

  /// 真实播放开始：开会话并登记历史；同代次已有未结算会话直接复用且零写入（缓冲恢复/
  /// 迟到重试无副作用），迟到 start 无法覆盖用户主动回退（AC-03）。
  /// 无未结算会话时：新代次首次 start 允许任意合法起点（如重听从 0）；
  /// 已暂停后同代恢复新会话以已保存位置为准，主动 seek 由按序检查点承接，不用历史最大值。
  fn start_session(
    &self,
    episode_id: &str,
    generation: i64,
    position_ms: i64,
  ) -> Result<String, String> {
    require_non_negative("position_ms", position_ms)?;
    let now = now_ms();
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    require_generation(&tx, episode_id, generation)?;
    // 一次查询同时识别未结算会话与本代次是否已开过会话
    let session: Option<(String, bool)> = tx
      .query_row(
        "SELECT id, ended_at IS NULL AS is_open FROM playback_sessions \
         WHERE episode_id = ?1 AND generation = ?2 ORDER BY is_open DESC LIMIT 1",
        params![episode_id, generation],
        |row| Ok((row.get(0)?, row.get(1)?)),
      )
      .optional()
      .map_err(|e| format!("读取收听会话失败: {}", e))?;
    if let Some((session_id, true)) = session {
      // 同代次未结算会话直接复用：不写位置、时长、修订与时间
      tx.commit()
        .map_err(|e| format!("提交收听会话失败: {}", e))?;
      return Ok(session_id);
    }
    let start_position = if session.is_none() {
      position_ms
    } else {
      // 同代次恢复：以已保存位置为准（迟到 start 携带更高位置也不前跳）
      tx.query_row(
        "SELECT position_ms FROM playback_progress WHERE episode_id = ?1",
        params![episode_id],
        |row| row.get(0),
      )
      .map_err(|e| format!("读取播放进度失败: {}", e))?
    };
    let id = Uuid::new_v4().to_string();
    tx.execute(
      "INSERT INTO playback_sessions (id, episode_id, generation, run_token, started_at, \
       updated_at, start_position_ms, last_position_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?6)",
      params![id, episode_id, generation, run_token(), now, start_position],
    )
    .map_err(|e| format!("打开收听会话失败: {}", e))?;
    tx.execute(
      "UPDATE playback_progress SET position_ms = ?2, status = 'in_progress', \
       last_played_at = ?3, progress_updated_at = ?3, revision = revision + 1 WHERE episode_id = ?1",
      params![episode_id, start_position, now],
    )
    .map_err(|e| format!("更新播放进度失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交收听会话失败: {}", e))?;
    Ok(id)
  }

  /// 播放中检查点：位置与累计时长为快照；seq 单调，旧 seq 拒绝、同 seq 幂等重放。
  fn checkpoint(
    &self,
    episode_id: &str,
    generation: i64,
    session_id: &str,
    seq: i64,
    position_ms: i64,
    listened_ms: i64,
  ) -> Result<AppliedState, String> {
    require_non_negative("position_ms", position_ms)?;
    require_non_negative("listened_ms", listened_ms)?;
    require_seq(seq)?;
    let now = now_ms();
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    require_generation(&tx, episode_id, generation)?;
    let open: Option<(i64, i64, i64)> = tx
      .query_row(
        "SELECT last_seq, listened_ms, generation FROM playback_sessions \
         WHERE id = ?1 AND episode_id = ?2 AND ended_at IS NULL",
        params![session_id, episode_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
      )
      .optional()
      .map_err(|e| format!("读取收听会话失败: {}", e))?;
    let (last_seq, session_listened, session_generation) =
      open.ok_or_else(|| "收听会话不存在或已结算".to_string())?;
    if session_generation != generation {
      return Err("播放代次已失效，请重新获取续播状态".to_string());
    }
    if seq < last_seq {
      return Err(format!(
        "已拒绝过期的播放写入（修订号 {} 落后于 {}）",
        seq, last_seq
      ));
    }
    if seq == last_seq {
      // 幂等重放：快照语义直接回读当前值，不重复累计（AC-15）
      let (position_ms, status, revision): (i64, String, i64) = tx
        .query_row(
          "SELECT position_ms, status, revision FROM playback_progress WHERE episode_id = ?1",
          params![episode_id],
          |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|e| format!("读取播放进度失败: {}", e))?;
      return Ok(AppliedState {
        position_ms,
        listened_ms: session_listened,
        status,
        revision,
      });
    }
    if listened_ms < session_listened {
      // 会话内实际播放单调不减：迟到/异常客户端携带的更低快照不得回减已确认累计
      return Err(format!(
        "已拒绝累计收听时长回退的写入（快照 {} 小于已确认 {}）",
        listened_ms, session_listened
      ));
    }
    tx.execute(
      "UPDATE playback_sessions SET last_position_ms = ?2, listened_ms = ?3, last_seq = ?4, \
       updated_at = ?5 WHERE id = ?1",
      params![session_id, position_ms, listened_ms, seq, now],
    )
    .map_err(|e| format!("保存播放检查点失败: {}", e))?;
    // 进度更新与读回合并为单语句 RETURNING
    let (position_ms, status, revision): (i64, String, i64) = tx
      .query_row(
        "UPDATE playback_progress SET position_ms = ?2, status = 'in_progress', \
         last_played_at = ?3, progress_updated_at = ?3, revision = revision + 1 \
         WHERE episode_id = ?1 RETURNING position_ms, status, revision",
        params![episode_id, position_ms, now],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
      )
      .map_err(|e| format!("更新播放进度失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交播放检查点失败: {}", e))?;
    Ok(AppliedState {
      position_ms,
      listened_ms,
      status,
      revision,
    })
  }

  /// 暂停/自然结束/切集/停止：结算会话并保存快照；switched/stopped 使旧代次失效。
  /// 未结算会话的首次结算 seq 必须严格大于检查点已用序号：同序号携带冲突数据不得覆盖
  /// 检查点结果（AC-15 并发约束）。已结算会话的同/更旧修订号请求视为重试回放，不重复结算。
  #[allow(clippy::too_many_arguments)]
  fn settle_session(
    &self,
    episode_id: &str,
    generation: i64,
    session_id: &str,
    seq: i64,
    position_ms: i64,
    listened_ms: i64,
    reason: SettleReason,
  ) -> Result<SettledState, String> {
    require_non_negative("position_ms", position_ms)?;
    require_non_negative("listened_ms", listened_ms)?;
    require_seq(seq)?;
    let now = now_ms();
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    require_generation(&tx, episode_id, generation)?;
    let row: Option<(i64, i64, i64, Option<i64>, Option<i64>)> = tx
      .query_row(
        "SELECT last_seq, listened_ms, generation, ended_at, end_position_ms \
         FROM playback_sessions WHERE id = ?1 AND episode_id = ?2",
        params![session_id, episode_id],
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
      .optional()
      .map_err(|e| format!("读取收听会话失败: {}", e))?;
    let (last_seq, stored_listened, session_generation, ended_at, end_position_ms) =
      row.ok_or_else(|| "收听会话不存在".to_string())?;
    if session_generation != generation {
      return Err("播放代次已失效，请重新获取续播状态".to_string());
    }
    if ended_at.is_some() {
      if seq <= last_seq {
        let (position_ms, status, _): (i64, String, i64) = tx
          .query_row(
            "SELECT position_ms, status, revision FROM playback_progress WHERE episode_id = ?1",
            params![episode_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
          )
          .map_err(|e| format!("读取播放进度失败: {}", e))?;
        return Ok(SettledState {
          position_ms: end_position_ms.unwrap_or(position_ms),
          listened_ms: stored_listened,
          status,
        });
      }
      return Err("收听会话已结算，无法接受更新的修订号".to_string());
    }
    if seq <= last_seq {
      // 首次结算的 seq 必须严格大于已用序号：该序号已被检查点占用，同序号冲突数据不得覆盖
      return Err(format!(
        "已拒绝过期或同序号的结算写入（修订号 {} 必须严格大于已确认 {}）",
        seq, last_seq
      ));
    }
    if listened_ms < stored_listened {
      // 结算同样不允许把会话累计回减：异常快照整体拒绝，事务内无半完成状态
      return Err(format!(
        "已拒绝累计收听时长回退的结算（快照 {} 小于已确认 {}）",
        listened_ms, stored_listened
      ));
    }
    let status = if reason == SettleReason::Ended {
      "finished"
    } else {
      "in_progress"
    };
    let invalidate = matches!(reason, SettleReason::Switched | SettleReason::Stopped);
    tx.execute(
      "UPDATE playback_sessions SET ended_at = ?2, end_position_ms = ?3, listened_ms = ?4, \
       last_seq = ?5, end_reason = ?6, updated_at = ?2 WHERE id = ?1",
      params![
        session_id,
        now,
        position_ms,
        listened_ms,
        seq,
        reason.as_str()
      ],
    )
    .map_err(|e| format!("结算收听会话失败: {}", e))?;
    tx.execute(
      "UPDATE playback_progress SET position_ms = ?2, status = ?3, last_played_at = ?4, \
       progress_updated_at = ?4, generation = CASE WHEN ?5 THEN generation + 1 ELSE generation END, \
       revision = revision + 1 WHERE episode_id = ?1",
      params![episode_id, position_ms, status, now, invalidate],
    )
    .map_err(|e| format!("更新播放进度失败: {}", e))?;
    tx.commit().map_err(|e| format!("提交结算失败: {}", e))?;
    Ok(SettledState {
      position_ms,
      listened_ms,
      status: status.to_string(),
    })
  }

  /// 手动状态：标记已听/未听（重置进度共用未听分支）。不是一次收听：不改会话累计与
  /// 最近收听时间；使旧代次失效；正在播放的会话按最后检查点收拢，不遗留永久打开的会话。
  fn mark_episode_status(
    &self,
    episode_id: &str,
    status: MarkStatus,
  ) -> Result<(String, i64), String> {
    let now = now_ms();
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    let exists: Option<String> = tx
      .query_row(
        "SELECT id FROM episodes WHERE id = ?1",
        params![episode_id],
        |row| row.get(0),
      )
      .optional()
      .map_err(|e| format!("读取单集失败: {}", e))?;
    if exists.is_none() {
      return Err(format!("单集不存在或尚未入库: {}", episode_id));
    }
    let (next_status, reset_position) = match status {
      MarkStatus::Finished => ("finished", false),
      MarkStatus::Unplayed => ("unplayed", true),
    };
    // upsert 与读回合并为单语句 RETURNING
    let position_ms: i64 = tx
      .query_row(
        "INSERT INTO playback_progress (episode_id, position_ms, status, progress_updated_at, \
         generation, revision) VALUES (?1, 0, ?2, ?3, 1, 1) \
         ON CONFLICT(episode_id) DO UPDATE SET \
         position_ms = CASE WHEN ?4 THEN 0 ELSE position_ms END, status = ?2, \
         progress_updated_at = ?3, generation = generation + 1, revision = revision + 1 \
         RETURNING position_ms",
        params![episode_id, next_status, now, reset_position],
        |row| row.get(0),
      )
      .map_err(|e| format!("更新播放状态失败: {}", e))?;
    tx.execute(
      "UPDATE playback_sessions SET ended_at = updated_at, end_position_ms = last_position_ms, \
       end_reason = 'manual_status' WHERE episode_id = ?1 AND ended_at IS NULL",
      params![episode_id],
    )
    .map_err(|e| format!("收拢收听会话失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交播放状态失败: {}", e))?;
    Ok((next_status.to_string(), position_ms))
  }

  /// 移除单条历史：删除该集会话，保留进度；使旧代次失效，旧异步事件无法复活历史（AC-12）。
  fn remove_history(&self, episode_id: &str) -> Result<(), String> {
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    tx.execute(
      "DELETE FROM playback_sessions WHERE episode_id = ?1",
      params![episode_id],
    )
    .map_err(|e| format!("移除收听历史失败: {}", e))?;
    tx.execute(
      "UPDATE playback_progress SET generation = generation + 1, revision = revision + 1 \
       WHERE episode_id = ?1",
      params![episode_id],
    )
    .map_err(|e| format!("更新播放进度失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交历史移除失败: {}", e))?;
    Ok(())
  }

  /// 清空全部历史：删除全部会话，保留全部进度；使所有旧代次失效。
  fn clear_history(&self) -> Result<usize, String> {
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    let removed = tx
      .execute("DELETE FROM playback_sessions", [])
      .map_err(|e| format!("清空收听历史失败: {}", e))?;
    tx.execute(
      "UPDATE playback_progress SET generation = generation + 1, revision = revision + 1",
      [],
    )
    .map_err(|e| format!("更新播放进度失败: {}", e))?;
    tx.commit()
      .map_err(|e| format!("提交历史清理失败: {}", e))?;
    Ok(removed)
  }

  /// 收听历史：会话按单集聚合（天然去重），标题/节目名子串搜索，保留退订节目。
  fn query_history(
    &self,
    query: &str,
    limit: i64,
    offset: i64,
  ) -> Result<(Vec<HistoryEntry>, i64), String> {
    let sql = "SELECT e.id AS id, e.guid AS guid, e.audio_url AS audio_url, e.title AS title, \
       e.description AS description, e.show_notes AS show_notes, e.link AS link, \
       e.image_url AS image_url, e.author AS author, e.episode_number AS episode_number, \
       e.pub_date AS pub_date, e.duration AS duration, e.chapters AS chapters, \
       e.is_paid AS is_paid, sub.title AS podcast_name, \
       sub.id AS subscription_id, sub.title AS subscription_title, sub.status AS subscription_status, \
       MAX(s.updated_at) AS last_played_at, COALESCE(SUM(s.listened_ms), 0) AS listened_ms, \
       COALESCE(p.position_ms, 0) AS position_ms, COALESCE(p.status, 'unplayed') AS status \
       FROM playback_sessions s \
       JOIN episodes e ON e.id = s.episode_id \
       JOIN subscriptions sub ON sub.id = e.subscription_id \
       LEFT JOIN playback_progress p ON p.episode_id = e.id \
       WHERE (?1 = '' OR instr(lower(e.title), lower(?1)) > 0 OR instr(lower(sub.title), lower(?1)) > 0) \
       GROUP BY e.id \
       ORDER BY last_played_at DESC, e.rowid DESC \
       LIMIT ?2 OFFSET ?3";
    let mut stmt = self
      .conn()
      .prepare(sql)
      .map_err(|e| format!("读取收听历史失败: {}", e))?;
    let entries = stmt
      .query_map(params![query, limit, offset], |row| {
        Ok(HistoryEntry {
          episode: episode_from_row(row)?,
          subscription_id: row.get("subscription_id")?,
          subscription_title: row.get("subscription_title")?,
          subscription_status: row.get("subscription_status")?,
          last_played_at: row.get("last_played_at")?,
          position_ms: row.get("position_ms")?,
          status: row.get("status")?,
          listened_ms: row.get("listened_ms")?,
        })
      })
      .map_err(|e| format!("读取收听历史失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取收听历史失败: {}", e))?;
    let total: i64 = self
      .conn()
      .query_row(
        "SELECT COUNT(*) FROM (SELECT s.episode_id FROM playback_sessions s \
         JOIN episodes e ON e.id = s.episode_id \
         JOIN subscriptions sub ON sub.id = e.subscription_id \
         WHERE (?1 = '' OR instr(lower(e.title), lower(?1)) > 0 \
                OR instr(lower(sub.title), lower(?1)) > 0) \
         GROUP BY s.episode_id)",
        params![query],
        |row| row.get(0),
      )
      .map_err(|e| format!("读取收听历史失败: {}", e))?;
    Ok((entries, total))
  }

  /// 继续收听：progress 的收听中条目，按最近实际收听倒序（退订节目保留）。
  fn query_continue_listening(&self, limit: i64) -> Result<Vec<ContinueEntry>, String> {
    let sql = "SELECT e.id AS id, e.guid AS guid, e.audio_url AS audio_url, e.title AS title, \
       e.description AS description, e.show_notes AS show_notes, e.link AS link, \
       e.image_url AS image_url, e.author AS author, e.episode_number AS episode_number, \
       e.pub_date AS pub_date, e.duration AS duration, e.chapters AS chapters, \
       e.is_paid AS is_paid, sub.title AS podcast_name, \
       sub.id AS subscription_id, sub.title AS subscription_title, \
       COALESCE(p.last_played_at, p.progress_updated_at) AS last_played_at, \
       p.position_ms AS position_ms, p.status AS status \
       FROM playback_progress p \
       JOIN episodes e ON e.id = p.episode_id \
       JOIN subscriptions sub ON sub.id = e.subscription_id \
       WHERE p.status = 'in_progress' \
       ORDER BY last_played_at DESC, e.rowid DESC \
       LIMIT ?1";
    let mut stmt = self
      .conn()
      .prepare(sql)
      .map_err(|e| format!("读取继续收听失败: {}", e))?;
    let entries = stmt
      .query_map(params![limit], |row| {
        Ok(ContinueEntry {
          episode: episode_from_row(row)?,
          subscription_id: row.get("subscription_id")?,
          subscription_title: row.get("subscription_title")?,
          last_played_at: row.get("last_played_at")?,
          position_ms: row.get("position_ms")?,
          status: row.get("status")?,
        })
      })
      .map_err(|e| format!("读取继续收听失败: {}", e))?
      .collect::<Result<Vec<_>, _>>()
      .map_err(|e| format!("读取继续收听失败: {}", e))?;
    Ok(entries)
  }

  /// 收拢上个运行周期遗留的未结束会话（启动仅一次，幂等）：按最后检查点结算，
  /// 不补离线时间；同时提升相关单集代次，使崩溃前的旧代次写入失效（AC-14）。
  pub(super) fn recover_abandoned_sessions(&self, run_token: &str) -> Result<usize, String> {
    let tx = self
      .conn()
      .unchecked_transaction()
      .map_err(|e| format!("开启播放事务失败: {}", e))?;
    let leftovers: Vec<(String, String)> = {
      let mut stmt = tx
        .prepare(
          "SELECT id, episode_id FROM playback_sessions WHERE ended_at IS NULL AND run_token != ?1",
        )
        .map_err(|e| format!("读取遗留收听会话失败: {}", e))?;
      let rows = stmt
        .query_map(params![run_token], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| format!("读取遗留收听会话失败: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("读取遗留收听会话失败: {}", e))?;
      rows
    };
    for (session_id, episode_id) in &leftovers {
      tx.execute(
        "UPDATE playback_sessions SET ended_at = updated_at, end_position_ms = last_position_ms, \
         end_reason = 'interrupted' WHERE id = ?1",
        params![session_id],
      )
      .map_err(|e| format!("收拢遗留收听会话失败: {}", e))?;
      tx.execute(
        "UPDATE playback_progress SET generation = generation + 1, revision = revision + 1 \
         WHERE episode_id = ?1",
        params![episode_id],
      )
      .map_err(|e| format!("更新播放进度失败: {}", e))?;
    }
    tx.commit()
      .map_err(|e| format!("提交遗留会话收拢失败: {}", e))?;
    Ok(leftovers.len())
  }
}

// ==================== 内部辅助 ====================

/// 读取单集 DTO（含节目名），不存在时报错；稳定 episode_id 必须先经资料库入库。
fn load_episode(conn: &Connection, episode_id: &str) -> Result<PodcastEpisode, String> {
  let sql = "SELECT e.id AS id, e.subscription_id AS subscription_id, e.guid AS guid, \
     e.audio_url AS audio_url, e.title AS title, \
     e.description AS description, e.show_notes AS show_notes, e.link AS link, \
     e.image_url AS image_url, e.author AS author, e.episode_number AS episode_number, \
     e.pub_date AS pub_date, e.duration AS duration, e.chapters AS chapters, \
     e.is_paid AS is_paid, sub.title AS podcast_name \
     FROM episodes e JOIN subscriptions sub ON sub.id = e.subscription_id WHERE e.id = ?1";
  conn
    .query_row(sql, params![episode_id], |row| episode_from_row(row))
    .optional()
    .map_err(|e| format!("读取单集失败: {}", e))?
    .ok_or_else(|| format!("单集不存在或尚未入库: {}", episode_id))
}

/// 从带别名的查询行构造单集 DTO（复用 P1 结构；节目名来自订阅标题）。
fn episode_from_row(row: &rusqlite::Row) -> rusqlite::Result<PodcastEpisode> {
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

/// 校验代次一致：代次不一致或进度行不存在都视为过期写入。
fn require_generation(conn: &Connection, episode_id: &str, generation: i64) -> Result<(), String> {
  let current: Option<i64> = conn
    .query_row(
      "SELECT generation FROM playback_progress WHERE episode_id = ?1",
      params![episode_id],
      |row| row.get(0),
    )
    .optional()
    .map_err(|e| format!("读取播放进度失败: {}", e))?;
  match current {
    Some(current) if current == generation => Ok(()),
    Some(_) => Err("播放代次已失效，请重新获取续播状态".to_string()),
    None => Err("该单集尚未获取续播状态，无法定位播放代次".to_string()),
  }
}

fn require_non_negative(name: &str, value: i64) -> Result<(), String> {
  if value < 0 {
    Err(format!("非法播放参数：{} 不能为负数", name))
  } else {
    Ok(())
  }
}

fn require_seq(seq: i64) -> Result<(), String> {
  if seq < 1 {
    Err("非法播放参数：修订号必须为正整数".to_string())
  } else {
    Ok(())
  }
}
