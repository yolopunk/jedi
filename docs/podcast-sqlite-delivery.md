# Podcast SQLite 交付审计（P6）

- 日期：2026-12-27
- 依据：[podcast-sqlite-requirements.md](podcast-sqlite-requirements.md)（含 §6 验收标准 AC-01～AC-15）
- 状态：代码与测试已就位；本文仅陈述审计结论与测试映射，**不代表已上线，不代称测试通过**——本会话内测试执行被权限拒绝，未绕过，需在本机按「使用步骤」独立验收。
- 实施约束：最小改动、不新建通用框架。本轮未删除任何生产或测试逻辑（见「重复职责审计」）。

## 1. 本轮改动

| 文件 | 改动 |
| --- | --- |
| `src-tauri/src/api/podcast/library_tests.rs` | 新增 2 个用例：`future_schema_version_refuses_to_open_and_keeps_data`、`duplicate_urls_in_legacy_json_migrate_first_entry_only` |
| `src-tauri/src/api/podcast/playback_tests.rs` | 新增 1 个用例：`history_removal_during_playback_rejects_stale_writes_and_rebuilds` |
| `scripts/podcast-player-replay.cjs` | 新增 1 个回放用例：`testEdgeResumeOutOfRangeFallsBackSafely`（E8），并入 `runAll` |
| `docs/podcast-sqlite-delivery.md` | 本文档（新建） |

新增用例的选择依据：按优先级清单（迁移失败回滚、同 URL 冲突、旧代次、切集与清历史竞态、退出落盘、付费保护）逐项对照既有测试后的真实缺口，全部为可离线复现（临时目录/内存库/虚构 fixture/模拟媒体事件），未降低任何断言。

- **迁移失败回滚**：既有 5 个迁移用例覆盖损坏/空白/不可读/中途损坏/缺文件，缺「库 schema 版本比应用更新」的拒绝路径——补 `future_schema_version_refuses_to_open_and_keeps_data`（拒绝打开、库文件与稳定 ID 原样，防旧程序覆盖新库）。
- **同 URL 冲突**：AC-08 的单集身份冲突已有 8 个 Rust 用例；缺迁移侧的订阅地址重复——补 `duplicate_urls_in_legacy_json_migrate_first_entry_only`（旧 JSON 重复地址只迁首条；后续 upsert 复用同一订阅 ID）。
- **切集与清历史竞态**：前端回放已有 E2（start 在途切集）/ E4（在播清历史）；后端级缺「正在播放时移除单条/清空全部历史」的直测——补 `history_removal_during_playback_rejects_stale_writes_and_rebuilds`（旧代次在途写入被拒、进度默认保留、删除点后的真实播放重建会话且只计新收听）。
- **退出落盘**：AC-01（暂停→退出→重开，文件库）与回放 E1/E5/E7/AC-01 已覆盖；本轮无新增。
- **付费保护**：`failed_pay_fetch_preserves_known_paid_state`、`guidless_paid_mark_survives_unverifiable_pay_info` 已覆盖订阅与单集两层；本轮无新增。
- **旧代次**：prepare/切集/停止/手动状态/历史删除/崩溃收拢的代次失效与旧写入拒绝已有成网用例；本轮无新增。
- **补充项（§3.2）**：回放缺「保存位置因音频长度变化无法恢复」——补 E8（安全位置 0 + `podcast.resumeOutOfRange` 提示 + 历史/收听时长不丢）。

## 2. AC-01～AC-15 → 测试映射

约定：`playback_tests::*` = `src-tauri/src/api/podcast/playback_tests.rs`，`library_tests::*`、`refresh_tests::*` 同理；`player-replay` = `scripts/podcast-player-replay.cjs`，`library-replay` = `scripts/podcast-library-replay.cjs`。

| AC | Rust（cargo test --locked podcast） | 前端回放（node scripts/*.cjs） |
| --- | --- | --- |
| AC-01 | `playback_tests::ac01_resume_position_and_unique_history_survive_restart` | player-replay `testAc01ResumeAndUniqueHistory` |
| AC-02 | `playback_tests::ac02_positions_independent_and_late_writes_rejected` | player-replay `testAc02IndependentPositions` |
| AC-03 | `playback_tests::ac03_user_rollback_wins_over_stale_write`、`ac03_late_retry_start_after_rollback_writes_nothing`、`same_generation_start_cannot_rewind_position`（恢复不用历史最大值） | player-replay `testAc03SeekBackBeatsLateWrite`、`testEdgePausedSeekSurvivesExit`（E7 暂停期 seek 退出承接） |
| AC-04 | `playback_tests::ac04_listened_time_excludes_pause_seek_and_buffers` | player-replay `testAc04ListenedTimeExcludesGaps` |
| AC-05 | `playback_tests::ac05_no_session_without_real_playback_and_rebuffer_reuses_session` | player-replay `testAc05InterceptAndBufferResume` |
| AC-06 | `playback_tests::ac06_status_transitions_follow_rules` | player-replay `testAc06StatusRules`（含媒体错误保留进度）、`testEdgeFinishedReplaysFromZero`（E6） |
| AC-07 | `library_tests::refresh_with_same_guid_keeps_stable_episode_identity`、`refresh_tests::metadata_refresh_preserves_progress_and_history` | library-replay `testAc07GuidIdentitySurvivesRssChange` |
| AC-08 | `library_tests::ambiguous_guid_and_url_identity_is_not_merged`、`guidless_item_matching_ambiguous_guid_rows_stays_independent`、`two_guids_sharing_url_do_not_inherit_legacy_guidless_row`、`mixed_guid_batch_sharing_url_is_order_independent`、`mixed_guid_batch_with_legacy_guidless_row_is_order_independent`、`identical_guidless_twins_stay_independent_and_do_not_pile_up`、`divergent_content_on_ambiguous_key_inserts_instead_of_overwriting`、`duplicate_guid_within_batch_produces_single_row` | library-replay `testAc08IdentityConflictsDoNotMerge`；player-replay `testSharedAudioUrl` |
| AC-09 | `refresh_tests::conditional_refresh_uses_validators_and_304_touches_check_time_only`、`incremental_refresh_marks_new_once_and_eviction_keeps_old_rows` | library-replay `testAc09IncrementalRefreshAnd304AndEviction` |
| AC-10 | `refresh_tests::refresh_failure_keeps_cache_and_sanitizes_error`、`concurrent_same_url_refresh_merges_into_one_fetch`、`library_refresh_shares_chain_and_limits_concurrency`、`check_time_and_failure_recording_use_injected_clock`、`refresh_states_flag_stale_subscriptions` | library-replay `testAc10OfflineCacheAndOutOfOrderResponses`、`testStaleRefreshCycle`（§3.4 启动/周期过期刷新） |
| AC-11 | `library_tests::migrates_legacy_json_once_and_preserves_file`、`migration_failure_rolls_back_and_can_retry`、`missing_legacy_json_starts_with_empty_library`、`blank_or_unreadable_legacy_json_fails_migration_and_can_retry`、`mid_file_corruption_fails_migration_without_touching_file`、`future_schema_version_refuses_to_open_and_keeps_data`（本轮新增）、`duplicate_urls_in_legacy_json_migrate_first_entry_only`（本轮新增） | —（迁移为 Rust 职责） |
| AC-12 | `playback_tests::ac12_removed_history_not_resurrected_by_stale_writes`、`history_removal_during_playback_rejects_stale_writes_and_rebuilds`（本轮新增，在播竞态） | player-replay `testAc12RemoveHistoryBarrier`、`testEdgeClearHistoryWhilePlaying`（E4）；library-replay `testAc12RemoveAndClearHistoryBarrier` |
| AC-13 | `library_tests::resubscribe_reuses_subscription_and_episode_ids`、`playback_tests::ac13_history_kept_for_cancelled_subscription`、`refresh_tests::resubscribe_restores_history_and_progress`、`cancelled_subscription_is_never_resurrected_by_refresh` | library-replay `testAc13UnsubscribeResubscribeKeepsIdentity` |
| AC-14 | `playback_tests::ac14_recovery_closes_leftover_sessions_without_offline_time`、`recovery_and_manual_reset_do_not_reopen_sessions` | player-replay `testAc14CrashRecovery` |
| AC-15 | `playback_tests::ac15_write_failure_is_atomic_and_retries_are_safe`、`settle_seq_must_be_strictly_new_and_replay_stays_idempotent`、`late_lower_listened_snapshot_cannot_decrease_totals`、`same_seq_replay_is_readonly_snapshot`、`rejects_invalid_params_and_cross_episode_writes` | player-replay `testAc15RetryIdempotency`；library-replay `testAc15FailureFeedbackAndIdempotency` |

需求其他条目的对应测试（非 AC 行）：

- 付费保护（§3.4）：`library_tests::failed_pay_fetch_preserves_known_paid_state`、`guidless_paid_mark_survives_unverifiable_pay_info`。
- 元数据安全恢复（§3.2）：player-replay `testEdgeResumeOutOfRangeFallsBackSafely`（本轮新增 E8）。
- 代次分配不算收听（§3.3）：`playback_tests::prepare_assigns_generation_without_listening`；暂停保留会话、退出统一结算：player-replay `testEdgeRepeatedPlaying`（E3）、`testEdgePauseResumeRace`（E5）、`testEdgeEarlyExitDuringStart`（E1）、`testEdgeFastSwitchDuringStart`（E2）。
- 排序与查询（§3.1/§3.5）：`playback_tests::history_query_dedups_and_searches`、`continue_listening_follows_progress_state`、`history_ordering_follows_actual_playback_only`；`refresh_tests::local_reads_and_recent_updates_are_pub_date_ordered`；library-replay `testHomeOrderingAndDetailFilterStates`。
- 错误脱敏（§4.2）：`refresh_tests::refresh_failure_keeps_cache_and_sanitizes_error`（断言错误不含完整地址与凭据）。

## 3. 使用步骤

Rust 离线验收（三平台一致；数据库/迁移/事务测试归入 Rust）：

```bash
cd src-tauri
cargo fmt --all --check
cargo clippy --locked --all-targets
cargo test --locked podcast   # podcast 相关离线验收（其余模块测试不受影响）
```

前端回放（`pnpm verify` 经 `test:agents` 自动发现 `scripts/*-replay.cjs`，含以下两份）：

```bash
node scripts/podcast-player-replay.cjs    # 播放器落盘/恢复/竞态（AC-01～06、12、14、15 + E1～E8）
node scripts/podcast-library-replay.cjs   # 资料库/刷新/历史（AC-07～10、12、13、15）
```

全部为离线虚构数据：临时目录 + 固定 RSS/JSON fixture + 可控单调时钟 + 模拟媒体事件；不访问真实播客站点、真实 Codex、用户数据或网络；无 ignored 用例参与（唯一 `#[ignore]` 为 `podcast.rs` 内显式标注的真实 RSS 集成用例，默认不跑）。

## 4. 恢复步骤（数据面，与实现行为一致）

1. **迁移失败**：应用打开报错并提示修复后重试；此时 `podcast.sqlite3` 事务已回滚（user_version 仍为 0、无半成品表），旧 `subscriptions.json` 未被写入或删除。修复（或从外部备份恢复）该 JSON 后重启应用即重试成功；若 JSON 确实不可修复，需用户自行移除该文件（会按空库启动，旧收听数据本就不在 JSON 中）。迁移成功后 JSON 原样保留为备份，应用不再读写它。
2. **schema 版本过新**：应用拒绝打开并提示升级应用；不会降级迁移或覆盖数据。升级应用后恢复可用。
3. **崩溃/异常退出**：下次首次播放命令时收拢遗留会话（`interrupted`，按最后检查点，不计离线时间），旧代次失效，从最近成功检查点续播。
4. **刷新失败/断网**：本地缓存与历史可浏览，错误脱敏展示（不含完整订阅地址），可手动/自动重试；重试成功后清错。
5. **写失败**：前端串行写队列按同 seq/同参数重试（幂等，不重复累计）；持续失败给出明确错误反馈（`podcast.saveFailed`），恢复后写入继续。
6. **历史删除/清空**：仅删除会话，进度与完成状态保留（界面文案需说明该区别）；再次真实播放重建历史；删除点之后的收听才计入新会话。
7. **取消订阅/重订**：取消仅改状态；重订复用同一订阅与单集 ID，历史与进度恢复。

## 5. 未实测项（如实）

本会话内 `node`/`cargo` 执行被权限拒绝（未绕过），以下均未在本次会话实际运行：

1. **本轮新增 4 个用例**未经实际执行，为静态自审结果；需本机按 §3 命令验证。
2. **既有测试**在既有工作区状态下的当前通过性未重新验证（前序阶段产物）。
3. **三平台桌面实机验收**（Windows/macOS/Linux）全部未做：真实音频续播、退出落盘的实际窗口链路、断网缓存 UI、迁移失败 UI 提示、历史/筛选/继续收听的真实界面。CI 编译与单元测试通过不等于桌面交互验收。
4. **退出落盘等待状态机**（`podcast.rs` 的 `EXIT_FLUSH`/`defer_playback_exit`/`podcast_exit_flush_done`）：依赖 AppHandle 与窗口事件，无离线测试；其数据面语义由 AC-01 与回放 E1/E5/E7 间接覆盖。
5. **真实网络边界**：`refresh.rs::http_conditional_get` 的真实 HTTP/304/ETag 行为、`fetch_pay_info` 的真实抓取，离线测试全部注入虚构结果。
6. **UI 文案与 i18n**（§3.5 界面说明，如「清历史保留进度」提示）：无自动化。

## 6. 已知偏差与观察项（如实，不属已证实缺陷）

1. `podcast-library-replay.cjs` 模拟后端的 `clear_history` 返回 `sessions_removed` 恒为 0（Rust 实现返回真实计数）；前端未依赖该计数做语义断言，属模拟器保真度小缺口。
2. 两份回放的后端模拟（`createBackend`/`createLibraryBackend`）是 Rust 语义的忠实对照而非同一实现，存在语义漂移风险；以 Rust 测试为权威，回放负责前端装配与媒体事件时序。
3. `refresh_tests::sync_via_chain` 走 `refresh_one` 会调用 `fetch_pay_info(channel.link)`；当前 fixture 的 `channel.link` 均为 `example.com`，小宇宙域名正则不命中即短路返回 `None`，无真实网络。若日后 fixture 改用 `xiaoyuzhoufm.com` 链接会引入网络访问，需改为注入。
4. 实现层 `podcast.rs` 的 `refresh_subscription` 与 `save_subscription` 各自实现同一「confirmed_pay 付费保护」模式；语义一致，本轮实现文件只读未合并。
