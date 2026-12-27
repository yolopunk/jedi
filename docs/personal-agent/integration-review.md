# Personal Agent 集成交叉复审（X3，共享入口收尾）

- 日期：2026-12-27
- 依据：[cross-review.md](cross-review.md)（X1）与 [podcast-sqlite-review.md](podcast-sqlite-review.md)（X2）收尾，
  专查共享入口 `src/App.vue`、`src-tauri/src/main.rs`：监听与清理、定时启动、正常退出回执、
  隐藏到托盘、截图、双线（Personal Agent 调度 / Podcast 数据与播放）互不干扰。
- 方式：真实代码静态走查 + 全仓 grep 验证唯一接线点；对照 delivery.md P5 记录的
  「明确退出时原生侧等待主窗口回执，最长三秒」与 development-plan.md A10/A11。
- 结论：**六项关注点均核对通过，未发现可证实的共享入口缺陷，本轮零代码改动**；
  `src/App.vue` 与 `src-tauri/src/main.rs` 保持工作区现状（既有的双线接入本身核对为正确）。

## 1. 逐项结论

| 关注点 | 结论 | 证据 |
| --- | --- | --- |
| 监听与清理 | 通过 | App.vue 非bare挂载注册 6 个监听（podcast-exit-flush、personal-task-changed、tray-navigate、screenshot-captured、screenshot-ocr、screenshot-edit）与 beforeunload，`onUnmounted`（377–387 行）成对清理；单条 `listen` 失败走 catch/`.catch(() => null)`，无悬挂句柄。grep 确认每个事件全仓仅此一个前端监听点 |
| 定时启动 | 通过 | `TaskService::start` 仅在 setup 调一次（`personal_tasks.rs:49` 起：异步 spawn，init 失败记日志后退出循环，不阻塞建窗）；Podcast `startAutoRefresh` 仅 App.vue onMounted 调一次（内部先 `stopAutoRefresh()` 防重复计时器），卸载时 stop。两线定时器互不引用 |
| 正常退出回执 | 通过 | 托盘退出 `app.exit(-1)`（`config/app.rs`）→ `ExitRequested(Some)` → `defer_playback_exit`（`api/podcast.rs:657`）仅在有过播放会话（`ExitFlush::Ready`）时延迟：emit `podcast-exit-flush` → 前端 `flushPodcastOnExit` + `acknowledgePodcastExit`（仅 main 窗口可回执，`podcast_exit_flush_done`）→ 3 秒上限 → 置 `Done` 后 `app.exit(code)` 二次触发；未播放时 Idle 直接放行（不打开/迁移库）。重复退出请求合并（Waiting 返回 true）；RESTART_EXIT_CODE 跳过延迟为注释明示的既有决策 |
| 隐藏到托盘 | 通过 | release 下仅 main 窗口 `prevent_close` + `hide`；截图覆盖窗/悬浮条真关闭（避免 label 冲突）；`ExitRequested(None)` 在 release 拦下常驻托盘；dev 真退出（WebView2 用户数据目录锁定），均有注释 |
| 截图 | 通过 | 快捷键 setup 注册一次（默认 F1，前端启动后按保存值覆盖）；`screenshot_record::shutdown` + `teardown_all` 恰在真实退出通过执行——回执延迟的第一通过提前 return 跳过、二次通过执行，时序正确 |
| 双线互不干扰 | 通过 | 事件名不相交；Agent 任务库（AgentGroupManagerState）与 Podcast 资料库独立存储；`EXIT_FLUSH` 状态机仅 podcast 命令触碰；`personal_tasks` 命令与 `personal-task-changed` 事件均限 main 窗口；snackbar 仅对 `notify+kind+runId` 终态弹出，文案键 `taskInbox.complete/failed`、`automation.noticeBlocked` 在 zh/en 均存在（automation 经 `automation-zh/en` 命名空间注入） |

## 2. 核对为既有设计而非缺陷（不改，供负责人确认）

1. **启动早期事件竞态**：`TaskService::start` 的首个 tick 可能在 App.vue 注册 `personal-task-changed`
   监听之前发出（前端 onMounted 先 await 存储/语言读取）。后果仅限错过一次 snackbar/收件箱版本
   推进；未读记录随终态落库（A12/PA-06），任务中心打开时从库读取，可追溯性不受影响。
2. **回执只覆盖 Podcast 线**：Personal Agent 线无退出结算——队列由单进程持有，每步事务落库，
   中断由下次启动 `task_queue::init` 恢复为 interrupted（A11），与 delivery.md「应用退出后的
   常驻服务超出本版范围」一致。
3. **框架重启跳过 3 秒回执**（`exit_code != RESTART_EXIT_CODE` 才延迟）：重启路径最多丢失一个
   检查点间隔（约 5 秒）的收听进度，由下次访问按最后成功检查点恢复，属注释明示的取舍。
4. **beforeunload 在开发热重载也触发结算**：按「异常卸载只尝试发起结算」设计，模块级会话
   状态随重载重建，无跨代次泄漏。

## 3. 测试执行状态（未测不报通过）

本会话 `node`（podcast 两套回放）与 `cargo`（Rust 测试）执行均被权限拒绝（沿用
jedi-personal-agent-replay-protocol，未绕过），`pnpm verify` 未跑。以上全部为静态自审结论。
本机独立验收命令：

```bash
node scripts/podcast-player-replay.cjs && node scripts/podcast-library-replay.cjs
node scripts/run-agent-replays.mjs
pnpm verify
cd src-tauri && cargo fmt --all --check && cargo clippy --locked --all-targets && cargo test --locked
```

未证实项：上述命令全部未跑；X1/X2 已列的真机项（真实托盘退出时序、A17 端到端、
D3 命令边界脱敏的真实网络场景）继续待验——本轮静态走查中「托盘退出 → 回执 → 二次退出收尾」
链路各分支（Idle 放行 / Ready 延迟 / Waiting 合并 / 超时放行）已逐一推演为一致，但真实时序
仍以实机为准。

## 4. 改动文件清单

| 文件 | 改动 |
| --- | --- |
| `docs/personal-agent/integration-review.md` | 本文档 |
| `src/App.vue`、`src-tauri/src/main.rs` | 无改动（审查通过，保持现状） |
