# Podcast SQLite 交叉复审（X2，Agent 调度与权限团队视角）

- 日期：2026-12-27
- 依据：[podcast-sqlite-requirements.md](podcast-sqlite-requirements.md) AC-01～AC-15 与 [podcast-sqlite-delivery.md](podcast-sqlite-delivery.md)
- 方式：独立复审真实代码（`src-tauri/src/api/podcast/*`、前端 composable/视图）与两份回放脚本（`podcast-player-replay.cjs` / `podcast-library-replay.cjs`），重点：回放与真实代码差异、迁移、同 URL 身份、异步代次、退出结算、单条删除后继续播放、失败重试、付费保护、缓存刷新乱序、UI 可达性与中英文案。
- 结论：整体实现与 AC 映射扎实（迁移回滚/稳定身份/代次屏障/串行写队列/付费保护均经成网用例覆盖，回放装配的是真实前端模块）。第一轮确认 **3 个可复现缺陷**（§1，D1～D3）；第二轮按负责人 `.zcode/personal-agent/check-detail-edges.cjs` 的复现再确认 **3 个详情页边界缺陷**（§1.5，D4～D6）并修复；第三轮（§6）按 X5 收敛双刷新链路；第四轮（§7）按负责人 `check-mark-order.cjs` / `check-mark-ui.py` 的复现修复 **2 个标记确认/反馈缺陷**（D8～D9）；第五轮（§8）手刷错误反馈闭环；第六轮（§9）并发首开迁移竞态；第七轮（§10）按负责人 `check-episode-identity.cjs` 修复 **单集身份贯穿播放归属与媒体绑定**。既有断言全部保留。

## 1. 确认的缺陷与修复

### D1 刷新合并把失败误当成功（并发，AC-10）

- 现象：`refresh_one` 的合并条件只看 `last_checked_at >= requested_at`，而 `record_refresh_failure` 也推进 `last_checked_at`。当另一路请求在排队期间等到的是一次**失败**刷新（如自动刷新与用户打开详情并发、或用户双击重试），排队方返回 `Ok(Merged)`：详情页错误横幅被当成功清空，失败反馈被吞。
- 回归（先确认在修复前失败）：`refresh_tests::queued_refresh_after_failure_retries_instead_of_masking`——第一路失败后，第二路必须重试抓取（fetch 调用数 = 2）并如实返回 `Synced`；修复前合并返回 `Merged`、只抓 1 次。用专属 RSS 地址，避免与其他用例共享的全局节目锁串扰。
- 修复（最小）：
  - `library.rs`：`RefreshPlan` 增加 `refresh_error`，`refresh_plan` 一并读出；
  - `refresh.rs`：合并条件改为「检查时间足够新 **且最后一次检查不是失败**」；
  - `library.rs::touch_refresh_check`：304 是一次成功检查，随检查清空上一次失败的过期错误——与 `PodcastRefreshState.refresh_error` 自述的「成功后清空」语义一致，同时保证 304 后的并发合并仍然成立；
  - 回放模拟器 `createLibraryBackend().refreshChain` 同步该语义（合并需 `!refresh_error`，304 清错）。
- 对既有用例的影响：逐一推演 `concurrent_same_url_refresh_merges_into_one_fetch`（成功后 error 为 NULL，仍合并）、`conditional_refresh_uses_validators_and_304_touches_check_time_only`、`refresh_failure_keeps_cache_and_sanitizes_error`、`refresh_states_flag_stale_subscriptions` 等均不变或语义更准。

### D2 退订节目的历史播放把指示灯挂到当前打开的节目（UI 状态错挂）

- 现象：`usePodcastManager.playEpisode` 的兜底 `subUrlForTitle(ep.podcast_name) ?? currentSub.value?.rss_url`。从「收听历史」播放已退订节目 A 的单集、而当前停在节目 B 的详情时，A 不在活跃订阅列表 → 兜底取到 B 的地址 → `currentPlayingSubUrl` 指向 B：节目库网格的播放指示灯亮在 B 上、B 详情页出现无效的「定位播放」按钮。
- 回归：`podcast-library-replay.cjs::testCancelledHistoryPlayDoesNotLightCurrentShow`（先确认修复前 `currentPlayingSubUrl === 'rss-b'` 失败）；用例内先 `stop()` 清空当前播放，避免触发「同集再点 = togglePlay」短路。
- 修复（一行级）：仅当单集确实属于当前详情列表（`episodes.value` 含该稳定 ID，或未入库预览）时才回退当前节目地址；否则传 `undefined`（无指示灯，不误挂）。保留原兜底对「订阅标题变更后仍在当前详情播放」的覆盖。

### D3 旧刷新命令的错误未脱敏（凭据保护，§4.2）

- 现象：统一刷新链（`refresh.rs`）对所有网络错误做 `sanitize_network_error`（reqwest 的 `error sending request for url (https://user:secret@…)` 会被剥成「订阅地址」），但同文件的旧命令边界 `refresh_subscription` / `fetch_rss_channel` / `resolve_xiaoyuzhou_podcast` 把原始 reqwest 错误直传前端通知与 `console.error`，自托管带凭据的订阅地址会随失败提示泄露到 UI/日志。交付文档 §4.2 声明的「错误信息与日志不携带订阅地址」在旧路径不成立。
- 修复：`sanitize_network_error` 提升为 `pub(super)`，三个命令边界统一接入；`import_opml` 的失败明细经 `fetch_rss_channel` 顺带覆盖。
- 测试说明：命令边界需真实网络，无法离线断言；脱敏函数本身已有链路级用例（`refresh_failure_keeps_cache_and_sanitizes_error`），此处为静态接入，列为待本机验证项。

### 回放保真度顺带修正（非缺陷）

- 交付 §6.1 记录的已知缺口：两份回放 `clear_history` 返回 `sessions_removed` 恒为 0，Rust 返回真实计数——本次在回放模拟器按删除前计数修正，消除一处已知语义漂移。

## 1.5 第二轮：负责人 check-detail-edges 三处失败（D4～D6）

负责人用真实前端 + 离线库在 `.zcode/personal-agent/check-detail-edges.cjs`（只读参照，未改动）复现 3 处失败；本轮按「先补正式回归断言、再最小修复」处理，并把该脚本的语义并入正式回放。

### D4 详情状态按节目标题查历史：无历史/删史/超 200 条/同名全部失真（§3.2，AC-06/AC-12）

- 现象：详情状态来源是 `loadEpisodeStates(title)` → 按节目标题查历史（limit 200）。未播放手动标已听不开会话 → 无历史行 → 重启后详情状态丢失；删除历史后同样丢失；>200 条被截断；同名节目共享查询。逐集 IPC 补读也不可接受。
- 修复（批量读随 `local_episodes` 同查，无逐集 IPC）：
  - Rust：`EpisodesPayload` 新增 `progress: Vec<EpisodeProgress>`（episode_id/position_ms/status/last_played_at/listened_ms）；`library.rs::episode_progress_rows` 单条 SQL 按订阅批量读（JOIN `playback_progress`，listened_ms 为该集全部会话快照之和），`local_episodes` 与刷新链的 Synced 载荷统一填充；预览（未入库）为空。
  - 前端：`usePodcastLibrary.mergeProgressStates` 按稳定 ID 合并快照；`selectSubscription`/`localEpisodeList` 随本地读合并；**删除** `loadEpisodeStates`（重复职责，200 上限源头）。
  - 标记失败回滚（负责人点名的「标记失败回滚」）：`useAudioPlayer` 新增 `markFailed`（标记重试耗尽时携带 episodeId）；`patchEpisodeState` 记录标记前快照，失败回滚、成功（libraryEpoch）清空——界面不再残留库里不存在的状态。
- 回归：
  - Rust `library_tests::local_episodes_batches_progress_by_stable_id`（无历史手动标记可读且不开会话、删史后进度保留可读、同名节目按 ID 归属不串、listened_ms 会话和、last_played_at）；
  - Rust `library_tests::local_episodes_progress_has_no_two_hundred_entry_cap`（220 集全部返回，旧 title 查历史会截断）；
  - 回放 `testDetailStateFromProgressAndSwitchIsolation` 的 D4 段（重启后无历史仍有 finished）；`testMarkFailureRollsBackOptimisticState`（失败回滚 + 回滚后可重试成功）；
  - 既有用例 `testAc15FailureFeedbackAndIdempotency`、`testHomeOrderingAndDetailFilterStates` 的状态读取改为同一批量进度路径（断言未变）。

### D5 刷新后第二次本地重读挂起，切 B 后释放 A 覆盖 B（AC-10 写前守卫缺口）

- 现象：`selectSubscription` 在刷新成功后 `episodes.value = await localEpisodeList(...)` 的**写前无守卫**（守卫在两个 await 之前）：重读在途期间切换节目，晚到的 A 重读覆盖 B 的列表。同文件 `refreshSub` 同构缺口；付费回填的 `saveSubscription(updated)` 用旧快照构造，取消订阅后到达也会 upsert（后端会把 status 复位 active）→ 复活已退订订阅/覆盖付费信息。
- 修复（每次异步后写前重查）：
  - `selectSubscription`：本地缓存读、`nextTick`、刷新后重读三处 await 之后均重查 token；付费回填块加 `token === detailToken && currentSub.value?.rss_url === sub.rss_url` 守卫，且快照改以订阅列表内最新行为基准（不再用进入详情时的旧对象）。
  - `refreshSub`：`localEpisodeList` await 之后重查 `currentSub`/token 再写 `currentSub`/`episodes`；订阅列表写入保持「不在列表即跳过」（取消订阅后 index=-1）。
- 回归：回放 `testDetailStateFromProgressAndSwitchIsolation` 的 D5 段（gate 第 2 次 rss-a 本地重读 → 切 B → 释放 → 列表仍是 B；含负责人脚本「B selected」「late local reread A cannot overwrite B」两条断言）。

### D6 切到无缓存且断网的节目仍展示上一节目（§3.4 切换清空）

- 现象：`selectSubscription` 仅在 `local.episodes.length > 0` 时写列表——切到无缓存节目（断网刷新又失败）时保留上一节目的单集，界面张冠李戴。
- 修复：缓存读成功即整列表替换（空列表也赋值，天然清空旧节目）；本地读失败时仅当当前列表属于**别的节目**（新增 `episodesSourceUrl` 归属标记）才清空——同节目重试保留已展示缓存，符合「切换清空旧集、同节目重试保留缓存」。
- 回归：回放 `testDetailStateFromProgressAndSwitchIsolation` 的 D6 段（断网空 C → `episodes.length === 0` 且失败反馈仍可达）。

### D7（顺带，负责人第 1 条的后半句）状态筛选被分页截断成假空态（§3.2）

- 现象：`PodcastDetail.vue` 在 `visibleEpisodes`（先切片）之后按状态过滤——前 30 集无匹配时筛选结果为空，后面页的单集看不到。
- 修复：筛选值上移到 `usePodcastManager`（`statusFilter`，`v-model:status-filter` 绑定），`filteredEpisodes` 先过滤整列表再切片；加载更多触发与空态按筛选后长度判断；切节目/返回时筛选复位。`PodcastDetail.vue` 消费已筛选 + 分页结果，删除本地重复过滤逻辑（重复职责消除）。
- 回归：回放 `testStatusFilterAppliesBeforePagination`（35 集、第 35 集标已听、筛选 finished 仍可见；恢复 all 回到 30 条分页）。

### 模拟器保真度同步（非缺陷）

- 回放模拟器 `localPayload`/`refreshChain` 同步 Rust 批量进度语义（订阅级单条读、仅已写进度行的单集出现、无 200 上限、未入库预览为空），与 Rust 保持逐分支对照。

## 2. 审查通过、无需改动的重点面

- **旧数据迁移**（AC-11）：损坏/空白/缺文件/中途损坏/过新版本/重复地址各有直测；失败回滚、原文件保留、`user_version` 门槛，未发现把错误当空库的路径。
- **同 URL 身份**（AC-08）：`match_existing` 的 GUID 优先、批次认领（claimed）、单身份补登、歧义只认内容完全一致行，Rust 8 个用例 + 回放覆盖；回放 `matchExisting` 与 Rust 逐分支一致（仅付费标记来源简化，见 §4）。
- **异步代次/退出结算/删除后播放/失败重试**（AC-01～06、12、14、15）：代次分配不算收听、切集先结算、FIFO 串行写队列 + 同 seq 幂等重试、在播删历史由代次屏障拒绝并按删除点后真实播放重建、退出经 `podcast-exit-flush`/`defer_playback_exit`（3s 上限 + 重复退出合并）排空写队列，均与后端语义闭环，回放 E1～E8 覆盖在途竞态。暂停保留会话为既定设计（UI 失活 ≠ 代次作废）。
- **付费保护**：`confirmed_pay` 门控在 `refresh_subscription`/`save_subscription`/`upsert_subscription`/条件刷新四处语义一致，缺 GUID 或抓取失败不误清。
- **缓存刷新乱序**：详情 `detailToken`、历史 `historySeq`、前端 Promise 级去重 + 后端同节目互斥/全库限流，AC-10 回放覆盖断网与乱序。
- **UI 可达与 i18n**：历史入口、清空（含保留进度说明的确认框）、单条两步确认、筛选、继续收听、重试按钮均可达；`podcast-zh/en` 键完全镜像，本次涉及的提示键（`resumeOutOfRange`/`saveFailed`/`loadProgressFailed`/`historyRemoved`/`clearHistory*`/`unplayable*`/筛选与状态文案）双语齐全。

## 3. 跨线与重复职责观察项（未改，交主线决策）

1. **双刷新链路**：`refresh_subscription`（节目元数据刷新）不走 `refresh_one` 的条件链/节目锁/失败落库/ETag 维护，与统一链并存；且 `refreshSub` 按钮一次点击对同一 RSS 先后发起两次抓取（元数据 + 内容）。属既有职责重叠，合并需动 UI 流程，超出本轮最小修复。
2. **自动重试节奏**：失败推进 `last_checked_at` 后，过期判定 60 分钟内不再自动重试该节目（仅手动）。需求未强制自动重试频率，记为观察。
3. **`is_new` 永不清零**：「最近更新」为「入库时间晚于存量的全部单集」按发布时间倒序取 20，无「已读」标记；与需求「新集 = 首次成功入库」一致，但长期列表会被旧新集占据，后续如做已读需迁移。
4. **回放付费模型简化**：`createLibraryBackend` 的单集付费标记直接取 fixture 的 `is_paid`，未建模 Rust 的 `pay.is_some() && guid` 覆盖规则；当前用例 fixture 均为免费，未掩盖差异。
5. ~~`loadEpisodeStates` 按节目标题查历史~~（第一轮观察项）：**已在第二轮 D4 消除**——详情状态改为随 `local_episodes` 按稳定 ID 批量读，`loadEpisodeStates` 已删除（见 §1.5）。

## 4. 测试与执行状态

新增（失败回归先行，修复后应转绿；既有断言未降低、未删除）：

第一轮（D1～D3）：

- Rust：`refresh_tests::queued_refresh_after_failure_retries_instead_of_masking`
- 回放：`podcast-library-replay.cjs::testCancelledHistoryPlayDoesNotLightCurrentShow`

第二轮（D4～D7）：

- Rust：`library_tests::local_episodes_batches_progress_by_stable_id`、`library_tests::local_episodes_progress_has_no_two_hundred_entry_cap`
- 回放：`podcast-library-replay.cjs::testDetailStateFromProgressAndSwitchIsolation`（D4/D5/D6 三段，check-detail-edges 的正式版）、`testStatusFilterAppliesBeforePagination`（D7）、`testMarkFailureRollsBackOptimisticState`（标记失败回滚），均已并入 runner
- 适配（断言不变）：`testAc15FailureFeedbackAndIdempotency`、`testHomeOrderingAndDetailFilterStates` 的状态读取改为批量进度路径

执行说明：本会话 `node` / `cargo` 执行被权限拒绝（未绕过），两轮均为静态自审结论。本机验收：

```bash
cd src-tauri && cargo fmt --all --check && cargo clippy --locked --all-targets && cargo test --locked podcast
node scripts/podcast-player-replay.cjs && node scripts/podcast-library-replay.cjs
pnpm verify
```

未证实项：上述命令与三平台桌面实机验收全部未跑；D3 的命令边界脱敏无离线自动化，需真实网络场景人工验证（失败提示中不得出现订阅地址）。第二轮补充未证实项：

1. 两轮新增 Rust/回放用例均未经实际执行（静态自审 + 与既有 fmt 风格逐行对齐）；本机先跑上表命令，任何失败按「回归先行」诊断。
2. 手写 Rust 新代码的 rustfmt 形态以仓库既有 fmt 样本逐行比对（含 chain_width/fn_call_width 折行），但未实际运行 `cargo fmt --all --check`。
3. D4 的 Rust 用例依赖 `playback::handle` 直连 Store（离线）；`podcast_local_episodes` 真实 IPC 层与 SQLite 文件库路径由 AC-01/AC-11 类用例间接覆盖，未单独实机验证。
4. D7 的视图层（`v-model:status-filter` 绑定与筛选 UI）无 Vue 组件级自动化，回放只覆盖 composable 层的过滤-分页顺序；需桌面实机点验筛选与加载更多。
5. 标记失败回滚依赖 Vue watch（flush: pre）微任务时序，回放以真实 sleep 排空验证；极端情况下（标记失败瞬间用户再标记同一集）以最新一次成功/失败为准，未单独构造该三重竞态用例。

## 5. 改动文件清单

第一轮（D1～D3）：

| 文件 | 改动 |
| --- | --- |
| `src-tauri/src/api/podcast/library.rs` | `RefreshPlan.refresh_error` 字段 + `refresh_plan` 读取 + 304 清空过期错误 |
| `src-tauri/src/api/podcast/refresh.rs` | 合并条件排除失败检查；`sanitize_network_error` 提升可见性；头注释更新 |
| `src-tauri/src/api/podcast.rs` | 三个旧命令边界接入错误脱敏 |
| `src-tauri/src/api/podcast/refresh_tests.rs` | 新增失败回归（合并不吞错） |
| `src/composables/usePodcastManager.ts` | 播放指示灯归属判定（退订节目不回退当前地址） |
| `scripts/podcast-library-replay.cjs` | 新增 D2 回归；模拟器合并/304/计数保真度同步 |
| `scripts/podcast-player-replay.cjs` | 模拟器 `clear_history` 计数保真度修正 |
| `docs/podcast-sqlite-review.md` | 本文档 |

第二轮（D4～D7，均为本轮改动）：

| 文件 | 改动 |
| --- | --- |
| `src-tauri/src/api/podcast.rs` | 新增 `EpisodeProgress`；`EpisodesPayload.progress` 字段 |
| `src-tauri/src/api/podcast/library.rs` | `episode_progress_rows` 订阅级批量进度读；`local_episodes`/同步链载荷填充；预览空列表 |
| `src-tauri/src/api/podcast/library_tests.rs` | 新增 2 个 D4 回归用例 |
| `src/api/podcast.ts` | `PodcastEpisodeProgress` 类型；`EpisodesPayload.progress?` |
| `src/composables/usePodcastLibrary.ts` | 新增 `mergeProgressStates`；删除 `loadEpisodeStates`（200 上限源头）；乐观快照 + `markFailed` 回滚 |
| `src/composables/useAudioPlayer.ts` | 新增 `markFailed` 信号（标记重试耗尽） |
| `src/composables/usePodcastManager.ts` | 每次异步后写前守卫（D5）；整列表替换/`episodesSourceUrl`（D6）；`statusFilter` + 筛选前置于分页（D7）；付费回填守卫与快照取最新行 |
| `src/views/podcast/PodcastDetail.vue` | 筛选改 `defineModel`；消费已筛选 + 分页结果；删除本地重复过滤 |
| `src/views/podcast/PodcastManager.vue` | `v-model:status-filter` 绑定 |
| `scripts/podcast-library-replay.cjs` | 模拟器 `progress` 批量读语义；新增 D4～D7 正式回归 3 用例；2 处既有用例状态读取适配 |
| `docs/podcast-sqlite-review.md` | 本文档（第二轮记录） |

未改动（本轮只读）：`.zcode/personal-agent/check-detail-edges.cjs`（负责人脚本）、`refresh.rs`/`refresh_tests.rs`/`playback.rs`/`playback_tests.rs`（本轮无缺陷涉及）、播放条组件、i18n 文案（无新增键）、podcast.css。

## 6. 第三轮（X5）：手动刷新收敛到统一条件链（AC-09 / AC-10 / AC-13）

按负责人 X5 指令消除 §3.1 观察项「双刷新链路」（该条即本轮闭环）。X2 时 `refresh_one` 已具备同节目互斥/合并/限流/防复活，但 `refresh_subscription` 命令仍直接抓取 + upsert：绕过互斥与 ETag 条件请求、`refreshSub` 一次点击先后发起两条 RSS 请求、网络等待期间的 upsert 把已取消订阅暗中复活。本轮改动：

- `library.rs`：`refresh_episodes_from_rss_with_conditions` 新增 `meta` 参数——频道级元数据（标题/描述/封面等，取自同一响应）与单集同步在同一短事务提交；只更新频道描述性字段，付费字段仍归 `pay` 管、status 绝不在刷新路径改动；测试包装 `refresh_episodes_from_rss` 签名不变（传 None，只读测试文件零影响）。
- `refresh.rs`：200 分支解析并传入频道元数据；preview 传 None；头注释同步。
- `podcast.rs::refresh_subscription`：收敛到 `refresh_one`（命令接口不变，不再自行抓取/解析/upsert）；未订阅地址先查库直接报错、不发网络；一次手动刷新至多一条有效 RSS 请求，与全库/自动刷新共享互斥、合并与限流；已退订节目走 Cancelled 分支不发起网络、绝不复活。
- `usePodcastManager.refreshSub`：只调 `refreshSubscription`，删除随后的 `refreshShowContent` 第二条请求；单集列表经既有本地重读承接（缓存优先，失败退回当前列表）；X2 的写前守卫与 `episodesSourceUrl` 归属保持不变。`src/api/podcast.ts` 仅更新注释。

回归（全部虚构离线响应；既有断言未删改，兼容 X2 的无历史状态读取与乱序修复）：

- Rust `refresh_tests::content_refresh_updates_channel_metadata_and_preserves_pay`：200 同事务更新频道元数据与单集、付费状态不误清、304/失败均不动元数据、失败错误脱敏落库、单次抓取；
- Rust `refresh_tests::cancel_during_in_flight_refresh_never_resurrects_subscription`：第二连接在网络等待中取消订阅，内容到达后不复活、不落元数据/单集/验证器/检查与成功时间，续播位置与历史保留，仅一次请求（`tokio::join!` 单线程确定性交错，专属地址避免全局节目锁串扰）；
- 回放 `podcast-library-replay.cjs::testManualRefreshSingleFetchAndCancelNeverRevives`：手刷恰好一条 RSS 请求、频道元数据与单集同刷更新、刷新在途退订不复活不落数据、重订恢复同 ID 与进度；模拟器 `refresh_subscription`/`syncEpisodes` 同步收敛语义与取消后同事务复查。

未验证项：本会话 `cargo` / `node` 执行被权限拒绝（未绕过，静态自审），上述用例与 `pnpm verify` 均未实际运行；`refresh_subscription` 的真实 IPC 边界与桌面实机交互（双击刷新、刷新中退订、304 与限流合并的实机表现）需本机验收。

## 7. 第四轮（AC15）：标记提交按操作隔离确认 + 无播放器的失败反馈（D8～D9）

负责人独立验收用 `.zcode/personal-agent/check-mark-order.cjs`、`check-mark-ui.py`（均只读参照，未改动）复现 2 处失败；本轮先补正式回放再最小修复，只动播放器/资料库 composable、播客语言包与回放，未回退前几轮任何更改。

### D8 任何 libraryEpoch 全清乐观快照：失败回滚目标被无关提交连带清空（AC-15，负责人点名）

- 现象：`usePodcastLibrary` 的 `watch(libraryEpoch)` 每次「任意」标记提交都 `pendingMarkSnapshots.clear()`。A 标记成功 → B（异集）标记失败 4 次：B 的快照已被 A 的提交清掉，失败回滚查无快照直接返回 → B 界面残留「已听完」而库未听；同一集 A 先成功再标未听失败：回滚目标也丢失 → 界面「未听」而库「已听」。两条都是 db≠ui，且依赖事件到达顺序，与 `check-mark-order.cjs` 断言一致。
- 修复（保持乐观交互，不新增第二套队列，复用播放器 FIFO 的 marked 回执）：
  - `useAudioPlayer`：标记写入获得操作身份 `nonce`（`requestPlaybackMutation` 分配并返回）；提交成功时发 `markCommitted = { episodeId, mark, nonce }`（与 `libraryEpoch` 并存）；`markFailed` 改携带同一 nonce。FIFO 保证同集操作按序落定。
  - `usePodcastLibrary`：`pendingMarkSnapshots` 替换为按单集隔离的 `pendingMarks`（`confirmed` = 最近一次提交确认的状态，`ops` = 按 FIFO 待落定的乐观补丁）。提交回执按 nonce **只确认本操作**；失败按 nonce 回滚到 `confirmed`（不再回滚过头）。`libraryEpoch` 触发的权威重读经 `pendingMarkOf` 保护，不覆盖任何未决乐观状态（其他集提交触发的重读也在内）。
- 回归：`podcast-library-replay.cjs::testMarkOrderCommitIsolation`（两场景：异集成功+失败 4 次 → B 回滚到未听、A 保持已听、`db===ui`；同集先成功后失败 → 回滚到已确认的「已听」而非越过它），即 `check-mark-order.cjs` 的正式版；修复前两场景均按断言失败（静态推演，执行状态见本节末）。

### D9 无播放器时手动标记/删历史/清空失败无任何可见反馈（§3.5，check-mark-ui 已证）

- 现象：写失败只写 `saveError`（播放条角标）；未打开播放器直接在详情标记，重试耗尽回滚但页面无提示。且角标文案 `saveFailed` 声称「下次播放将自动重试」——标记/删历史/清空重试耗尽后写入即被丢弃，该说法不成立。
- 修复：
  - `useAudioPlayer.failWrite`：标记类失败改用新文案键 `podcast.libraryWriteFailed`（进度类写入仍用 `saveFailed`）。
  - `usePodcastLibrary` 的 `markFailed` 处理：无论播放器是否打开都弹全局通知（`useAppNotification`），文案中英双语、不含自动重试承诺（zh「操作保存失败，收听数据保持不变；请重试。」/ en 对应）；删除与清空失败同样覆盖（无乐观补丁也反馈）。
- 回归：`podcast-library-replay.cjs::testMutationFailureNotifiesWithoutPlayer`（全程未 prepare/start：标记失败 → 全局通知可见、文案为新键且非 `saveFailed`、乐观状态仍回滚；清空失败同样通知）。

本轮改动文件：`src/composables/useAudioPlayer.ts`（nonce/markCommitted/失败文案）、`src/composables/usePodcastLibrary.ts`（pendingMarks 隔离、重读保护、全局反馈）、`src/i18n/locales/podcast-zh.ts` / `podcast-en.ts`（新增 `libraryWriteFailed`）、`scripts/podcast-library-replay.cjs`（两个正式回归 + 世界装配暴露通知单例）、本文档。`usePodcastManager`、视图、Rust 均未改动（本项缺陷不涉及）。

第四轮执行状态：本会话 `node` 执行被权限拒绝（未绕过），两个新回归与既有断言均为静态推演 + 逐行对照既有回放风格；修复前失败形态按旧代码逐事件推演确认（D8 两场景 UI 残留/回滚过头、D9 无可见反馈）。本机验收：`node scripts/podcast-library-replay.cjs`、`node scripts/podcast-player-replay.cjs`、`pnpm verify`，另按 `check-mark-ui.py` 的 UI 断言做一次实机点验（无播放器标记失败应弹通知且回滚，中英文各一遍）。

## 8. 第五轮（X5 收尾）：手刷错误反馈闭环 + 去掉刷新后的重复写入

负责人实机验收（只读 `.zcode/personal-agent/check-refresh-state.cjs`，未改动）复现 3 处遗留；本轮只动测试与前端展示态，后端统一条件链（第三轮已收敛）不再改动。

- `refresh_tests.rs` 编译错误（阻塞 X4 与 X2-3）：`cancel_during_in_flight_refresh` 里 `release_tx.send(...).unwrap()` 的 unwrap 需要 `Fetched: Debug`（oneshot 的 send 返回 `Result<(), T>`，错误变体携带原值）。改为 `assert!(released.is_ok(), …)` 保留「发送成功＝接收方仍在途等待」断言，不给生产枚举补派生。
- 同毫秒误合并：存量导入刚写入的 `last_checked_at` 与测试采样 `requested_at` 可能同毫秒，链路判定 `last_checked_at >= requested_at` 会直接走 Merged、fetch（oneshot 门）不执行。采样改为 `now_ms() + 1`（与本文件既有约定一致），在途窗口恢复。
- `usePodcastManager.selectSubscription`：删除刷新成功后的付费回填 upsert（旧实现拿列表内旧快照整体 `saveSubscription`，把库内刚同事务写入的新标题盖回旧值，且 upsert 会在在途取消下复活订阅）。SQLite 已是唯一写入源，展示态改为刷新成功后从权威订阅列表重读（标题/付费一并跟随），写前重查 token 与当前节目，晚到快照不覆盖切换。
- `usePodcastManager.refreshSub`：手刷成功清除该节目之前失败留下的详情横幅（`detailRefreshError = null`，仅在仍停留该节目详情时）——后端 200/304 均已随检查清空库内 `refresh_error`，前端不得滞留旧错误。

回归：回放新增 `testManualRefreshClearsErrorAndFollowsAuthoritativeState`（断网详情出横幅 → 手刷成功横幅清除、库内错误清空、刷新状态表一致；频道改版后详情/列表展示跟随库内新标题，且刷新路径零 `save_subscription` 调用）。既有 Rust 测试与既有断言未删改，X2 的无历史状态读取与乱序守卫保持不变；改动文件仅 `refresh_tests.rs`、`usePodcastManager.ts`、`podcast-library-replay.cjs` 与本文档。

未验证项：本会话 `cargo` / `node` 执行仍被权限拒绝（未绕过），上述修复为静态推演；本机需跑 `cargo test --locked podcast::`、`node scripts/podcast-library-replay.cjs`、`pnpm verify`，并按 `check-refresh-state.cjs` 复测「断网手刷成功后横幅清除」「改版标题不被旧快照覆盖」两条实机场景。

## 9. 第六轮（X7）：并发首开迁移竞态（P1，交叉回归 AC-11）

负责人在 `.zcode/personal-agent/check-concurrent-migration.rs`（只读参照，未改动）以真实 `Store::open` 复现：5 条并发首开命令迁移 180 条模拟旧 JSON，冷启动 3 条、预置 WAL 4 条报 `UNIQUE constraint failed: subscriptions.rss_url`。

- 根因：`migrate` 在取得写锁前于自动提交态读取 `user_version`，随后开 DEFERRED 事务——竞争者等待写锁期间赢者已提交完整迁移，竞争者却仍按事务外的旧版本判定执行导入，重复 INSERT 撞 UNIQUE 约束。
- 最小修复（沿用仓库既有 `TransactionBehavior::Immediate` 模式，与 `agents.rs`/`task_queue.rs` 同款）：
  - 新版库保持只读快路径（版本已到位即返回，零写锁开销）；
  - 需要迁移时先取 IMMEDIATE 写事务，再**在事务内重读判版**：版本读取与写入进入同一原子区间，取得写锁且版本仍旧的连接才执行迁移，等待者沿用其结果；失败依旧整体回滚、旧文件不动、可重试。未用忽略唯一约束、吞错误或改旧文件掩盖。
  - 首启 `PRAGMA journal_mode = WAL` 并发转换需要独占锁：新文件无转换 IO、已是 WAL 的库为无锁 no-op（负责人复现中的失败全部来自迁移竞态而非 pragma），仅存量回滚日志库（外部拷贝等异常来源）并发首开可能 BUSY——busy_timeout 之外加有限重试（6 次 × 100ms），耗尽仍失败如实报错。未引入跨日常业务持有的全局锁或同进程注册表。
- 回归（正式隔离用例，全部虚构离线数据，复用 tempfile 与 `raw_user_version`/`raw_table_count` 辅助，不自行删除文件）：
  - `library_tests::concurrent_first_open_migrates_legacy_json_exactly_once`：冷启动与预置 WAL 两种模式下 5 连接 Barrier 并发首启 180 条——所有调用成功、返回与库内均无重复、五条连接 rss_url→稳定 ID 映射逐条一致、原 JSON 字节不变、`user_version` 到位、顺序重开幂等；
  - `library_tests::concurrent_first_open_failure_rolls_back_every_connection`：损坏旧 JSON 下 5 连接并发首启——全部以「校验失败」如实失败（不误报锁定/UNIQUE）、全部回滚（版本 0、无表）、原文件不变，修复后重试成功。
- 执行状态：本会话 `cargo` 执行被权限拒绝（未绕过），以上为静态自审 + 与既有用例逐行对照；修复前失败形态按负责人脚本输出与代码路径推演确认。本机验收：`cd src-tauri && cargo fmt --all --check && cargo clippy --locked --all-targets && cargo test --locked podcast::`，另复跑 `check-concurrent-migration.rs`（预期两种模式全部 `Ok(180)`）。
- 改动文件：`src-tauri/src/api/podcast/library.rs`（migrate 改 IMMEDIATE + 事务内重读判版；journal_mode 有限重试；`schema_version`/`too_new_schema_error` 助手）、`src-tauri/src/api/podcast/library_tests.rs`（2 个并发首开回归）、本文档。`refresh.rs`/`playback.rs`/编排与记录均未改动。

### 9.1 编译修复（复入）：迁移事务借用

上一轮修复未能编译（`cargo test` 报 E0596：`transaction_with_behavior` 需要 `&mut Connection`，而 `migrate` 签名是 `&Connection`）。本轮仅修签名，无逻辑变更：`migrate` 改收 `&mut Connection`，`Store::open` / `open_in_memory` 两处本地连接改 `let mut conn` 并以 `&mut conn` 传入；事务内重读判版、只读快路径、WAL 有限重试与两条并发回归保持原样，未改测试期望。`migrate` 仅 `open`/`open_in_memory` 两个调用点，已同步。其余未验证项同上节：本会话 `cargo` 执行仍被权限拒绝（未绕过），借用法与 rusqlite 0.31 API（`transaction_with_behavior`、`Transaction: Deref<Target = Connection>`、`&mut T → &T` 传参协变）经静态核对；本机按上节命令验收。

## 10. 第七轮（X6）：单集身份贯穿播放归属与媒体绑定（P4/P5 交叉，AC-07/AC-08、需求 §4.1）

负责人用只读 `.zcode/personal-agent/check-episode-identity.cjs` 复现：A/B 两个同名节目，B 同 GUID 更新媒体地址后，从**旧详情快照**点击播放——`currentPlayingSubUrl` 错挂到 A（`subUrlForTitle` 按节目标题取首个命中），且 `player.currentPlaying.audio_url` 用旧媒体：后端 `prepared` 回执本就携带库内最新同 ID 载荷（`reply.episode`），前端 `preparePlayback` 一直忽略它，而 `currentPlaying` 在 prepare 之前就绑定了旧快照（`:src` 跟随 `currentPlaying.audio_url`，旧地址先于有效载荷进入音频元素）。

修复（先补正式回归断言，再最小修复）：

- **Rust**（`podcast.rs`/`library.rs`/`playback.rs`）：`PodcastEpisode` 新增稳定 `subscription_id`（`#[serde(default)]`；未入库预览为空），在 `load_episode_rows`（详情）、`recent_updates`（最近更新）、`load_episode`（prepare）、历史/继续收听查询与同步事务返回载荷中贯穿（后两处查询本就选出 `sub.id`，仅补进单集 DTO；同步事务的 `..ep` 展开补 `subscription_id: brief.id`）。只携带内部稳定 ID，不新增订阅地址暴露面（§4.2）。
- **`useAudioPlayer`**：prepare 成功后把回执的最新同 ID 载荷存入会话（仅认同稳定 ID，不一致不采纳）；`playEpisode` 重排为**先 prepare、后绑定**——`currentPlaying`（即媒体绑定）改用最新载荷，仅封面/节目名等展示兜底字段沿用调用方补齐值；prepare 失败绑定清空媒体地址的展示载荷以保证播放条可见，不开始播放也不加载旧地址（初版曾绑旧快照地址，经复核由 §10.1 修正）。切集/迟到回复由 `chosen !== selection`（prepare 后、nextTick 后各一次）与 `session !== s || s.closed` 双重守卫拦截，晚到的 prepare 不覆盖已切换的绑定。在播路径（playing 事件恢复/重建会话）不重新绑定，**刷新不打断正在播放的音频**（§4.1）；下一次加载自然取到最新地址。同 URL 不同 GUID 的「src 未变复位」不受影响：该场景 `:src` watch 不触发，复位由 `applyPendingResume`（未听位置 0）承接，`testSharedAudioUrl` 断言不变。
- **`usePodcastManager`**：播放指示灯归属改为只按单集携带的稳定订阅 ID 反查活跃订阅——已退订节目不在活跃列表 → 无指示灯（D2 语义不变）；未入库预览无订阅 ID，保留 `inCurrentShow` 回退当前详情节目。**删除 `subUrlForTitle`**（按标题查收的重复归属职责，同名节目正是它的盲区）。
- **回放**：模拟器 `episodeDto`/`subscriptionDto` 补 `subscription_id`/`id`（与 Rust DTO 逐字段对照）；新增正式回归 `testEpisodeIdentityFollowsLatestPayload`（owner 脚本的正式版，另以 `src` 赋值序列观察 `:src` 绑定）：同名 A/B 双节目 + 稳定 ID 断言、旧快照点播 → 归属 rss-b 且媒体/标题用最新同 ID 载荷、`srcLog` 证明旧地址从未进入音频元素、在播刷新不换源、停止后再点播绑定 v3、B 的 prepare 在途时切到 A 的两集 → 迟到回复不重绑（目标集刻意避开当前绑定集，否则 `sameEpisode` 走 togglePlay 短路）。
- **Rust 回归**：`library_tests::episode_dtos_carry_stable_subscription_id_across_paths`——同名双节目各归各订阅 ID；先刷改址再 prepare 返回最新同 ID 载荷（AC-07 同 ID + 新地址）；历史/继续收听/最近更新条目内单集同样携带订阅 ID。

未改动（本轮只读）：`refresh.rs`/`refresh_tests.rs`、`usePodcastLibrary.ts`、`PodcastDetail.vue`（`isActiveEpisode` 已按稳定 ID 判同）、`PlayerBar.vue`、`App.vue`（`:src` 绑定点，行为经回放观察点验证）、i18n（无新增键）、`.zcode` 编排与记录。

执行状态：本会话 `node` / `cargo` 执行被权限拒绝（未绕过），以上为静态自审 + 与既有用例逐条推演；修复前失败形态按旧代码推演确认（`subUrlForTitle('Twin')` 命中 rss-a、`preparePlayback` 丢弃 `reply.episode`、`currentPlaying` 先绑旧快照地址）。本机验收：

```bash
cd src-tauri && cargo fmt --all --check && cargo clippy --locked --all-targets && cargo test --locked podcast
node scripts/podcast-player-replay.cjs && node scripts/podcast-library-replay.cjs
node .zcode/personal-agent/check-episode-identity.cjs   # 预期 target=rss-b、url=新地址、exit 0
pnpm verify
```

剩余风险与未测项：

1. 新增 Rust 用例与回放用例均未经实际执行（静态推演 + 逐行对照既有风格）；先跑上表命令，任何失败按「回归先行」诊断。
2. ~~播放条失败可见性~~：复核确认 prepare 失败曾绑定调用方旧快照（含旧地址），`:src` 跟随 + App.vue 音频元素带 `autoplay`，浏览器会实际加载并起播旧地址（该风险并非「极首次使用才可能」）；已按 §10.1 改为绑定清空媒体地址的展示载荷——「播放条 + 保存失败角标」反馈保留，旧地址不进音频元素。
3. `subscription_id` 依赖活跃订阅列表反查 rss_url：列表来自 `get_subscriptions`/`save_subscription` 快照，极端时序下列表滞后一拍时指示灯可能短暂缺失（宁缺勿错挂），下一轮列表刷新自愈。
4. 三平台桌面实机验收（真实媒体事件、`:src` 切源中断行为、同名节目实机点播）全部未做；CI 编译与单元测试通过不等于桌面交互验收。

### 10.1 复入（负责人验收遗留）：最近更新入口按稳定订阅 ID + prepare 失败不加载旧媒体

负责人确认 `check-episode-identity` 通过，但指出最近更新入口未贯穿稳定 ID：`PodcastManager.vue` 的 `openRecentUpdate` 仍按 `s.title === ep.podcast_name` 找订阅——两个同名节目时点 B 的更新会打开 A 的详情（§4.1「勿凭标题改投」的最后一处标题匹配）。另复核 prepare 失败路径发现：失败分支把调用方旧快照原样绑进 `currentPlaying`，`:src` 跟随 + App.vue 音频元素带 `autoplay`，用户点击后浏览器会直接**加载并起播旧媒体地址**（§10 风险 2 的「理论上」实为必然）。本轮修复：

- **`usePodcastManager`**：新增 `activeSubscriptionOf`（稳定订阅 ID → 活跃订阅的按 ID 查询，`subUrlForEpisode` 与入口共用）与 `openRecentUpdate` 动作——按单集携带的 `subscription_id` 打开对应详情（复用缓存优先加载链）；找不到对应活跃订阅（ID 缺失/已退订）时退回直接播放该单集，绝不按节目标题猜另一个节目。
- **`PodcastManager.vue`**：删除按标题匹配的本地 `openRecentUpdate`（重复归属职责的最后一块），改用 composable 动作；顺带清理仅剩的类型导入。
- **`useAudioPlayer`**：prepare 失败分支改绑 `{ ...ep, audio_url: '' }`——空地址不触发媒体资源选择（networkState 停在 NETWORK_EMPTY），旧地址不再加载/起播；「播放条 + 保存失败角标」可见性不变；失败已清空 `session`，同集再点走完整加载路径重试。
- 复核切集迟到：prepare 回复（无论成功失败）由 `chosen !== selection` 与 `session !== s || s.closed` 双守卫拦截，不绑定、不起播；`testEpisodeIdentityFollowsLatestPayload` 既有断言全部保留、未改期望。

回归（`podcast-library-replay.cjs`，全部虚构离线数据）：

- `testRecentUpdateEntryOpensByStableSubscriptionId`：同名 A/B 双节目各出一条最近更新（条目标题完全一致）——点 B 开 B 详情、点 A 开 A 详情（旧实现按标题命中 A）；订阅 ID 缺失时不打开任何详情、退回直接播放；
- `testPrepareFailureNeverLoadsOldMediaOrAutoplays`：prepare 失败（模拟数据库不可用）——角标/播放条可见、旧地址从不进入音频元素（srcLog 观察点）、不自动播放；恢复后同一点击路径重试成功并绑定最新同 ID 载荷；在途失败 prepare 被切集作废后不重绑、不起播。

未改动（本轮只读）：`refresh.rs`/`refresh_tests.rs`、`library.rs` 系（Rust 侧 `subscription_id` 贯穿已由 §10 完成，本轮核对 `recent_updates` 查询与 DTO 映射无缺口）、`usePodcastLibrary.ts`、`PodcastDetail.vue`、`PodcastHistory.vue`、播放条组件、App.vue、i18n（无新增键）、`.zcode` 编排与记录。

执行状态：本会话 `node` 执行被权限拒绝（未绕过），以上为静态推演 + 与既有回放逐行对照；修复前失败形态按旧代码推演确认（标题命中首个同名订阅、失败分支把旧地址送进 `:src` 触发 autoplay）。本机验收：

```bash
node scripts/podcast-library-replay.cjs && node scripts/podcast-player-replay.cjs
node .zcode/personal-agent/check-episode-identity.cjs   # 预期保持 target=rss-b、exit 0
pnpm verify
```

剩余风险：prepare 失败后播放条上的播放按钮会得到「播放失败」提示（浏览器对空源的 `play()` 拒绝），属预期反馈而非缺陷；`openRecentUpdate` 的已退订分支与缺失分支同样退回直接播放（最近更新查询只含活跃订阅，已退订分支为防御路径）；桌面实机点验（同名节目最近更新点 B 开 B、prepare 失败时播放条反馈不加载旧媒体）待本机完成。
