//! 项目日报的只读 Git 提交元数据采集器（P0-02）。
//!
//! 设计约束（docs/personal-agent/architecture.md §执行边界）：
//! - 固定参数调用 git，只读取当前 HEAD 可达的提交；分支、哈希等从不作为外部输入
//!   拼进命令，仓库路径只经 `-C` 参数传递，不经过 shell。
//! - 按提交者时间（`%ct`，UTC 秒）在 Rust 侧做 `[start, end)` 左闭右开精确过滤，
//!   计数不依赖 git 的 `--since/--until` 遍历剪枝语义。
//! - 输出只含哈希、短哈希、提交者时间与标题；不含补丁、作者邮箱、远端 URL 与
//!   工作区文件内容。标题按字符数截断。
//! - 每条 git 命令都有超时与字节限额；遍历条数、返回条数另设上限，截断显式标注。
//!   超限宁可失败（显式错误），不返回不可复核的部分计数。
//! - 加固子进程环境：剥离继承的 `GIT_*` 变量、跳过系统/全局配置、禁用
//!   credential helper、终端交互与签名验证、禁止 replace 对象改写历史。
//!   所有调用均为只读，从不写仓库。
//! - "无提交"（空仓库或区间内无提交）返回 `Ok` 且计数为 0；读取失败返回 `Err`，
//!   两者绝不混淆（验收 A15：零提交与读取失败可区分）。

use serde::Serialize;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// git 日志格式：完整哈希、短哈希、提交者时间（UTC 秒）、标题。
/// 字段用 `\x1f`（单元分隔符）隔开，记录用 `\x1e`（记录分隔符）终结。
const LOG_FORMAT: &str = "%H%x1f%h%x1f%ct%x1f%s%x1e";

/// 子进程 stderr 捕获上限（用于错误诊断，防止病态仓库刷屏）。
const STDERR_CAP: usize = 8 * 1024;
/// 错误信息中保留的 stderr 摘要长度。
const DETAIL_CAP: usize = 400;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 采集限额。公开字段便于测试注入更小的界限；由 [`Self::validate`] 校验。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorLimits {
  /// 单条 git 命令的时间上限。
  pub command_timeout: Duration,
  /// `git log` 输出的字节上限，超过即终止进程并报错。
  pub max_output_bytes: usize,
  /// 单次采集可遍历的提交条数上限（历史体积护栏，超过则显式失败）。
  pub max_walk_commits: usize,
  /// 报告里返回的提交条数上限；超出部分仅计入 `commit_count`。
  pub max_listed: usize,
  /// 单条标题的字符数上限。
  pub max_title_chars: usize,
}

impl Default for CollectorLimits {
  fn default() -> Self {
    Self {
      command_timeout: Duration::from_secs(30),
      max_output_bytes: 16 * 1024 * 1024,
      max_walk_commits: 100_000,
      max_listed: 200,
      max_title_chars: 120,
    }
  }
}

impl CollectorLimits {
  fn validate(&self) -> Result<(), DailyGitError> {
    if self.command_timeout.is_zero() {
      return Err(DailyGitError::InvalidInput(
        "command_timeout 必须大于 0".into(),
      ));
    }
    if self.max_output_bytes < 1024 {
      return Err(DailyGitError::InvalidInput(
        "max_output_bytes 不能小于 1024".into(),
      ));
    }
    if self.max_walk_commits == 0 {
      return Err(DailyGitError::InvalidInput(
        "max_walk_commits 必须大于 0".into(),
      ));
    }
    if self.max_listed == 0 {
      return Err(DailyGitError::InvalidInput("max_listed 必须大于 0".into()));
    }
    if self.max_title_chars == 0 {
      return Err(DailyGitError::InvalidInput(
        "max_title_chars 必须大于 0".into(),
      ));
    }
    Ok(())
  }
}

/// 单条提交元数据（不含补丁、作者邮箱等敏感或大体积内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DailyGitCommit {
  /// 完整 40 位十六进制哈希。
  pub hash: String,
  /// git 计算的短哈希（`%h`，唯一且为完整哈希前缀）。
  pub short_hash: String,
  /// 提交者时间，UTC 秒。
  pub committer_time: i64,
  /// 单行标题，已按 [`CollectorLimits::max_title_chars`] 截断。
  pub title: String,
}

/// 日报采集结果。
///
/// `commit_count` 是区间内提交的准确总数（按提交者时间左闭右开、当前 HEAD 可达）；
/// `commits` 按新到旧排列、最多 `max_listed` 条。被截断时 `truncated` 必为 true，
/// 但计数仍然准确。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DailyGitReport {
  pub repo_dir: PathBuf,
  /// 统计区间左端（含），UTC 秒。
  pub start_utc: i64,
  /// 统计区间右端（不含），UTC 秒。
  pub end_utc: i64,
  /// 当前分支名；分离 HEAD 时为 `None`。
  pub branch: Option<String>,
  /// HEAD 完整哈希；空仓库（未出生分支）时为 `None`。
  pub head: Option<String>,
  /// 区间内提交的准确总数。
  pub commit_count: usize,
  /// 提交列表（新到旧，已截断到 `max_listed`）。
  pub commits: Vec<DailyGitCommit>,
  /// `commits` 是否因条数上限被截断。
  pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum OutputLimitKind {
  /// `git log` 输出超过字节上限。
  Bytes { limit: usize },
  /// 可达提交条数超过遍历上限。
  Commits { limit: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DailyGitError {
  /// 参数或限额配置不合法（区间倒置、目录不存在等）。
  InvalidInput(String),
  /// 目录存在但不是 git 仓库。
  NotARepository(PathBuf),
  /// 找不到可执行的 git。
  GitUnavailable(String),
  /// git 以非零状态退出，或输出不符合约定格式。
  GitFailed {
    command: &'static str,
    status: Option<i32>,
    detail: String,
  },
  /// git 超出时限，进程已被终止。
  Timeout {
    command: &'static str,
    timeout_secs: u64,
  },
  /// 输出或遍历超过限额，进程已被终止。
  OutputLimitExceeded {
    command: &'static str,
    kind: OutputLimitKind,
  },
}

impl fmt::Display for DailyGitError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::InvalidInput(msg) => write!(f, "输入不合法: {msg}"),
      Self::NotARepository(path) => write!(f, "目录不是 git 仓库: {}", path.display()),
      Self::GitUnavailable(detail) => write!(f, "找不到可用的 git 命令: {detail}"),
      Self::GitFailed {
        command,
        status,
        detail,
      } => write!(f, "git 命令失败 ({command}, 退出状态 {status:?}): {detail}"),
      Self::Timeout {
        command,
        timeout_secs,
      } => write!(f, "git 命令超时被终止 ({command}，上限 {timeout_secs} 秒)"),
      Self::OutputLimitExceeded { command, kind } => match kind {
        OutputLimitKind::Bytes { limit } => {
          write!(f, "git 输出超过字节上限 ({command}，{limit} 字节)")
        }
        OutputLimitKind::Commits { limit } => {
          write!(f, "提交遍历超过条数上限 ({command}，{limit} 条)")
        }
      },
    }
  }
}

impl std::error::Error for DailyGitError {}

/// 用默认限额采集当前分支在 `[start_utc, end_utc)` 内（提交者时间，UTC 秒）的提交元数据。
pub async fn collect_daily_git(
  repo_dir: &Path,
  start_utc: i64,
  end_utc: i64,
) -> Result<DailyGitReport, DailyGitError> {
  collect_daily_git_with_limits(repo_dir, start_utc, end_utc, &CollectorLimits::default()).await
}

/// 指定限额的采集入口，语义同 [`collect_daily_git`]。
pub async fn collect_daily_git_with_limits(
  repo_dir: &Path,
  start_utc: i64,
  end_utc: i64,
  limits: &CollectorLimits,
) -> Result<DailyGitReport, DailyGitError> {
  // 边界检查：先于一切子进程调用。
  if end_utc <= start_utc {
    return Err(DailyGitError::InvalidInput(format!(
      "统计区间必须满足 start < end（左闭右开）: [{start_utc}, {end_utc})"
    )));
  }
  limits.validate()?;
  if !repo_dir.is_dir() {
    return Err(DailyGitError::InvalidInput(format!(
      "仓库目录不存在或不是目录: {}",
      repo_dir.display()
    )));
  }

  let probe = run_git(
    repo_dir,
    &["rev-parse", "--show-prefix"],
    limits,
    "rev-parse",
  )
  .await?;
  if probe.status != Some(0) {
    return Err(if stderr_mentions_not_a_repository(&probe.stderr) {
      DailyGitError::NotARepository(repo_dir.to_path_buf())
    } else {
      git_failed("rev-parse", probe.status, &probe.stderr)
    });
  }

  // 当前分支：分离 HEAD 时 `--quiet` 下退出码非 0 且无输出。
  if !probe
    .stdout
    .iter()
    .all(|byte| matches!(byte, b'\r' | b'\n'))
  {
    return Err(DailyGitError::InvalidInput(
      "请直接绑定 Git 仓库根目录".into(),
    ));
  }
  let branch_run = run_git(
    repo_dir,
    &["symbolic-ref", "--quiet", "--short", "HEAD"],
    limits,
    "symbolic-ref",
  )
  .await?;
  if !matches!(branch_run.status, Some(0 | 1)) {
    return Err(git_failed(
      "symbolic-ref",
      branch_run.status,
      &branch_run.stderr,
    ));
  }
  let branch = if branch_run.status == Some(0) {
    let name = String::from_utf8_lossy(&branch_run.stdout)
      .trim()
      .to_string();
    (!name.is_empty()).then_some(name)
  } else {
    None
  };

  // HEAD：空仓库（未出生分支）解析失败属于"无提交"，不是错误。
  let head_run = run_git(
    repo_dir,
    &["rev-parse", "--verify", "--quiet", "HEAD"],
    limits,
    "rev-parse",
  )
  .await?;
  let head = if head_run.status == Some(0) {
    let hash = String::from_utf8_lossy(&head_run.stdout).trim().to_string();
    if !is_full_hash(&hash) {
      return Err(git_failed(
        "rev-parse",
        head_run.status,
        "HEAD 哈希格式异常".as_bytes(),
      ));
    }
    Some(hash)
  } else if head_run.status == Some(1) && branch.is_some() && head_run.stderr.is_empty() {
    None
  } else {
    return Err(git_failed("rev-parse", head_run.status, &head_run.stderr));
  };
  let Some(head) = head else {
    return Ok(DailyGitReport {
      repo_dir: repo_dir.to_path_buf(),
      start_utc,
      end_utc,
      branch,
      head: None,
      commit_count: 0,
      commits: Vec::new(),
      truncated: false,
    });
  };

  // 遍历 HEAD 可达提交，格式固定，避免任何可配置输出。
  let format_arg = format!("--format={LOG_FORMAT}");
  let max_count = format!("--max-count={}", limits.max_walk_commits.saturating_add(1));
  let log_args = [
    "log",
    "--no-color",
    "--no-show-signature",
    "--no-notes",
    "--encoding=UTF-8",
    &format_arg,
    &max_count,
    &head,
    "--",
  ];
  let log_out = run_git(repo_dir, &log_args, limits, "git log").await?;
  if log_out.status != Some(0) {
    return Err(git_failed("git log", log_out.status, &log_out.stderr));
  }
  let walked = parse_log_output(&log_out.stdout)?;
  if walked.len() > limits.max_walk_commits {
    return Err(DailyGitError::OutputLimitExceeded {
      command: "git log",
      kind: OutputLimitKind::Commits {
        limit: limits.max_walk_commits,
      },
    });
  }

  // 提交者时间左闭右开，在 Rust 侧精确过滤；git log 默认新到旧，顺序保持。
  let in_range: Vec<&RawCommit> = walked
    .iter()
    .filter(|c| c.committer_time >= start_utc && c.committer_time < end_utc)
    .collect();
  let in_range_count = in_range.len();
  let truncated = in_range_count > limits.max_listed;
  let commits = in_range
    .into_iter()
    .take(limits.max_listed)
    .map(|c| DailyGitCommit {
      hash: c.hash.clone(),
      short_hash: c.short_hash.clone(),
      committer_time: c.committer_time,
      title: bound_title(&c.title, limits.max_title_chars),
    })
    .collect();

  Ok(DailyGitReport {
    repo_dir: repo_dir.to_path_buf(),
    start_utc,
    end_utc,
    branch,
    head: Some(head),
    commit_count: in_range_count,
    commits,
    truncated,
  })
}

/// 固定参数构造加固后的 git 命令；仓库路径只作为 `-C` 参数传递。
fn hardened_command(repo_dir: &Path, args: &[&str]) -> Command {
  let mut cmd = Command::new("git");
  cmd.arg("-C").arg(repo_dir);
  // 显式清空凭据 helper 列表，杜绝外部进程介入。
  cmd.args([
    "-c",
    "credential.helper=",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "protocol.allow=never",
  ]);
  cmd.args(args);
  apply_hardened_env(&mut cmd);
  cmd
}

/// 隔离子进程环境：剥离继承的 `GIT_*` 变量（`GIT_DIR` 等会重定向仓库、
/// `GIT_CONFIG_COUNT` 等会注入配置），再设置只读采集所需的最小集合。
fn apply_hardened_env(cmd: &mut Command) {
  let mut to_remove: Vec<OsString> = std::env::vars_os()
    .map(|(k, _)| k)
    .chain(cmd.as_std().get_envs().map(|(k, _)| k.to_owned()))
    .filter(|k| k.to_string_lossy().to_uppercase().starts_with("GIT_"))
    .collect();
  to_remove.sort_unstable();
  to_remove.dedup();
  for key in to_remove {
    cmd.env_remove(key);
  }
  cmd.env("GIT_CONFIG_NOSYSTEM", "1"); // 跳过系统级配置
  cmd.env("GIT_CONFIG_GLOBAL", "/dev/null"); // 跳过用户全局配置（git >= 2.32）
  cmd.env("GIT_CONFIG_SYSTEM", "/dev/null"); // 同上，系统级（git >= 2.32）
  cmd.env("GIT_TERMINAL_PROMPT", "0"); // 永不交互询问凭据
  cmd.env("GIT_NO_LAZY_FETCH", "1");
  cmd.env("GIT_NO_REPLACE_OBJECTS", "1"); // replace 引用不得改写可见历史
  cmd.env("GIT_OPTIONAL_LOCKS", "0"); // 纯读，不做机会性索引更新
  cmd.env("LC_ALL", "C"); // 固定报错文案语言，便于错误分类
}

/// 运行一条只读 git 命令；stdin 固定为 null（采集永不交互）。
async fn run_git(
  repo_dir: &Path,
  args: &[&str],
  limits: &CollectorLimits,
  label: &'static str,
) -> Result<RunOutput, DailyGitError> {
  let mut cmd = hardened_command(repo_dir, args);
  cmd.stdin(Stdio::null());
  run_capped(cmd, limits, label).await
}

#[derive(Debug)]
struct RunOutput {
  stdout: Vec<u8>,
  stdout_truncated: bool,
  stderr: Vec<u8>,
  status: Option<i32>,
}

/// 带超时与字节限额地运行命令。超时或超限时杀死进程并返回显式错误。
async fn run_capped(
  mut cmd: Command,
  limits: &CollectorLimits,
  label: &'static str,
) -> Result<RunOutput, DailyGitError> {
  cmd
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
  #[cfg(windows)]
  cmd.creation_flags(CREATE_NO_WINDOW);

  let mut child = cmd.spawn().map_err(|e| {
    if e.kind() == std::io::ErrorKind::NotFound {
      DailyGitError::GitUnavailable(e.to_string())
    } else {
      DailyGitError::GitFailed {
        command: label,
        status: None,
        detail: format!("进程启动失败: {e}"),
      }
    }
  })?;
  let stdout = child.stdout.take().expect("stdout 已设为 piped");
  let stderr = child.stderr.take().expect("stderr 已设为 piped");

  let work = async {
    // 两侧并发读取，避免 stderr 写满管道时子进程阻塞在 stdout 上。
    let (out_res, err_res) = tokio::join!(
      read_capped(stdout, limits.max_output_bytes),
      read_capped(stderr, STDERR_CAP),
    );
    let (stdout, stdout_truncated) = out_res?;
    let (stderr, _stderr_truncated) = err_res?;
    let status = child.wait().await?.code();
    Ok::<RunOutput, std::io::Error>(RunOutput {
      stdout,
      stdout_truncated,
      stderr,
      status,
    })
  };
  match tokio::time::timeout(limits.command_timeout, work).await {
    // 超时：work 已随读取一起被丢弃，显式终止并回收子进程。
    Err(_) => {
      let _ = child.kill().await;
      let _ = child.wait().await;
      Err(DailyGitError::Timeout {
        command: label,
        timeout_secs: limits.command_timeout.as_secs(),
      })
    }
    Ok(work_result) => {
      // 读取异常同样显式终止并回收，避免遗留进程。
      let output = match work_result {
        Ok(output) => output,
        Err(e) => {
          let _ = child.kill().await;
          let _ = child.wait().await;
          return Err(DailyGitError::GitFailed {
            command: label,
            status: None,
            detail: format!("输出读取失败: {e}"),
          });
        }
      };
      // 输出限额优先于退出状态：提前停读可能让子进程以非零状态退出。
      if output.stdout_truncated {
        return Err(DailyGitError::OutputLimitExceeded {
          command: label,
          kind: OutputLimitKind::Bytes {
            limit: limits.max_output_bytes,
          },
        });
      }
      Ok(output)
    }
  }
}

/// 读取至多 `cap` 字节；缓冲达到上限即停止（视为触限）并返回 `(数据, 是否触限)`。
async fn read_capped<R: tokio::io::AsyncRead + Unpin>(
  mut reader: R,
  cap: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
  let mut buf = Vec::new();
  let mut chunk = [0u8; 16 * 1024];
  loop {
    let n = reader.read(&mut chunk).await?;
    if n == 0 {
      return Ok((buf, false));
    }
    let space = cap.saturating_sub(buf.len());
    let take = n.min(space);
    buf.extend_from_slice(&chunk[..take]);
    if buf.len() >= cap {
      return Ok((buf, true));
    }
  }
}

fn stderr_mentions_not_a_repository(stderr: &[u8]) -> bool {
  String::from_utf8_lossy(stderr)
    .to_lowercase()
    .contains("not a git repository")
}

fn git_failed(command: &'static str, status: Option<i32>, stderr: &[u8]) -> DailyGitError {
  let detail: String = String::from_utf8_lossy(stderr)
    .trim()
    .chars()
    .take(DETAIL_CAP)
    .collect();
  DailyGitError::GitFailed {
    command,
    status,
    detail,
  }
}

fn is_full_hash(s: &str) -> bool {
  s.len() == 40
    && s
      .chars()
      .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn is_short_hash(s: &str) -> bool {
  (4..=40).contains(&s.len())
    && s
      .chars()
      .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

struct RawCommit {
  hash: String,
  short_hash: String,
  committer_time: i64,
  title: String,
}

/// 解析固定格式日志输出；任何格式异常都是显式错误（拒绝虚构或错位的引用）。
fn parse_log_output(bytes: &[u8]) -> Result<Vec<RawCommit>, DailyGitError> {
  let text = String::from_utf8_lossy(bytes);
  let mut commits = Vec::new();
  // git log adds a newline after each formatted record. A separator embedded
  // in an untrusted title cannot introduce a new record.
  for line in text.lines() {
    let record = line
      .strip_suffix('\x1e')
      .filter(|s| !s.contains('\x1e'))
      .ok_or_else(|| git_failed("git log", Some(0), b"invalid record terminator"))?;
    let mut fields = record.split('\x1f');
    let parsed = match (fields.next(), fields.next(), fields.next(), fields.next()) {
      (Some(hash), Some(short), Some(ts), Some(title)) if fields.next().is_none() => {
        if is_full_hash(hash) && is_short_hash(short) && hash.starts_with(short) {
          ts.parse::<i64>().ok().map(|committer_time| RawCommit {
            hash: hash.to_string(),
            short_hash: short.to_string(),
            committer_time,
            title: title.to_string(),
          })
        } else {
          None
        }
      }
      _ => None,
    };
    let Some(commit) = parsed else {
      return Err(DailyGitError::GitFailed {
        command: "git log",
        status: Some(0),
        detail: "日志输出不符合约定格式，已拒绝解析".into(),
      });
    };
    commits.push(commit);
  }
  Ok(commits)
}

/// 标题净化：控制字符替换为空格、去首尾空白、按字符数截断。
fn bound_title(raw: &str, max_chars: usize) -> String {
  let cleaned: String = raw
    .chars()
    .map(|c| if c.is_control() { ' ' } else { c })
    .collect();
  cleaned.trim().chars().take(max_chars).collect()
}

#[cfg(test)]
pub(crate) mod tests {
  use super::*;
  use chrono::TimeZone;
  use std::ffi::OsStr;
  use std::process::Command as StdCommand;
  use tempfile::TempDir;

  fn git_available() -> bool {
    StdCommand::new("git").arg("--version").output().is_ok()
  }

  fn ts(y: i32, m: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
    chrono::FixedOffset::east_opt(8 * 3600)
      .unwrap()
      .with_ymd_and_hms(y, m, d, h, mi, s)
      .single()
      .expect("合法时间戳")
      .timestamp()
  }

  /// 运行 fixture git 命令；环境经 GIT_* 剥离与系统配置隔离，杜绝宿主配置干扰。
  fn fixture(repo: &Path, args: &[&str], env: &[(&str, String)]) {
    let mut cmd = StdCommand::new("git");
    for (key, _) in std::env::vars_os() {
      if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
        cmd.env_remove(key);
      }
    }
    cmd.arg("-C").arg(repo).args(args);
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null");
    cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    for (k, v) in env {
      cmd.env(k, v);
    }
    let out = cmd.output().expect("fixture git 可执行");
    assert!(
      out.status.success(),
      "fixture `git {:?}` 失败: {}",
      args,
      String::from_utf8_lossy(&out.stderr)
    );
  }

  fn init_repo(dir: &Path) -> PathBuf {
    fixture(dir, &["init"], &[]);
    fixture(dir, &["symbolic-ref", "HEAD", "refs/heads/main"], &[]);
    fixture(dir, &["config", "user.name", "Jedi Test"], &[]);
    fixture(
      dir,
      &["config", "user.email", "jedi-test@example.invalid"],
      &[],
    );
    fixture(dir, &["config", "core.hooksPath", ""], &[]);
    dir.to_path_buf()
  }

  fn commit_at(repo: &Path, msg: &str, at: i64) {
    let date = format!("{at} +0000"); // git 内部格式：<unix 秒> <时区偏移>
    fixture(
      repo,
      &["commit", "--allow-empty", "--no-gpg-sign", "-m", msg],
      &[
        ("GIT_AUTHOR_DATE", date.clone()),
        ("GIT_COMMITTER_DATE", date),
      ],
    );
  }

  fn checkout(repo: &Path, args: &[&str]) {
    fixture(repo, args, &[]);
  }

  fn rev_head(repo: &Path) -> String {
    let out = StdCommand::new("git")
      .arg("-C")
      .arg(repo)
      .args(["rev-parse", "HEAD"])
      .output()
      .expect("rev-parse 可执行");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
  }

  /// 日报固定样例（development-plan.md §日报固定样例）：
  /// 区间 [12-25 00:00:00, 12-26 00:00:00)，A 前一秒排除、B 边界起点计入、
  /// C 当日最后一秒计入、D 次日零点排除。
  pub(crate) fn build_sample_repo() -> (TempDir, PathBuf, i64, i64, String) {
    let dir = tempfile::tempdir().expect("创建隔离目录");
    let repo = init_repo(dir.path());
    let start = ts(2026, 12, 25, 0, 0, 0);
    let end = ts(2026, 12, 26, 0, 0, 0);
    commit_at(&repo, "A day-before boundary", start - 1);
    commit_at(&repo, "B midnight start", start);
    commit_at(&repo, "C last second of day", end - 1);
    commit_at(&repo, "D next midnight", end);
    let head = rev_head(&repo);
    (dir, repo, start, end, head)
  }

  #[tokio::test]
  #[ignore = "Uses one real Codex request with an isolated synthetic Git fixture"]
  async fn synthetic_codex_report() {
    assert_eq!(std::env::var("JEDI_SYNTHETIC_PROBE").as_deref(), Ok("1"));
    let (_dir, repo, start, end, _) = build_sample_repo();
    let report = collect_daily_git(&repo, start, end).await.unwrap();
    assert_eq!(report.commit_count, 2);
    let engine = crate::agent::detector::daily_codex_installation()
      .await
      .unwrap();
    let text = tokio::time::timeout(
      Duration::from_secs(175),
      crate::agent::daily_codex::summarize(&engine, &report),
    )
    .await
    .unwrap()
    .unwrap();
    for item in &report.commits {
      assert!(text.contains(&item.short_hash));
    }
    assert!(!text.contains("next midnight"));
    assert!(!text.contains("day-before"));
    eprintln!("synthetic report: {text}");
  }

  #[tokio::test]
  async fn sample_a_to_d_boundaries_and_count() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, start, end, head) = build_sample_repo();
    let report = collect_daily_git(&repo, start, end)
      .await
      .expect("采集成功");
    assert_eq!(report.branch.as_deref(), Some("main"));
    assert_eq!(report.head.as_deref(), Some(head.as_str()));
    assert_eq!(report.start_utc, start);
    assert_eq!(report.end_utc, end);
    assert_eq!(report.commit_count, 2);
    assert!(!report.truncated);
    assert_eq!(report.commits.len(), 2);
    // 新到旧：C 在前
    assert_eq!(report.commits[0].title, "C last second of day");
    assert_eq!(report.commits[0].committer_time, end - 1);
    assert_eq!(report.commits[1].title, "B midnight start");
    assert_eq!(report.commits[1].committer_time, start);
    for c in &report.commits {
      assert!(is_full_hash(&c.hash));
      assert!(is_short_hash(&c.short_hash));
      assert!(c.hash.starts_with(&c.short_hash));
    }
    assert_ne!(report.commits[0].hash, report.commits[1].hash);
  }

  #[tokio::test]
  async fn non_current_branch_commits_excluded() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, start, end, _head) = build_sample_repo();
    checkout(&repo, &["checkout", "-b", "feature/side"]);
    commit_at(&repo, "S side-branch commit", start + 60);
    checkout(&repo, &["checkout", "main"]);

    let on_main = collect_daily_git(&repo, start, end)
      .await
      .expect("采集成功");
    assert_eq!(on_main.commit_count, 2);
    assert!(on_main
      .commits
      .iter()
      .all(|c| c.title != "S side-branch commit"));

    // 同一区间切到 side 分支后包含它，证明范围确为"当前分支可达"。
    checkout(&repo, &["checkout", "feature/side"]);
    let on_side = collect_daily_git(&repo, start, end)
      .await
      .expect("采集成功");
    assert_eq!(on_side.branch.as_deref(), Some("feature/side"));
    assert_eq!(on_side.commit_count, 3);
    assert_eq!(on_side.commits[0].title, "S side-branch commit");
  }

  #[tokio::test]
  async fn detached_head_reports_branch_none() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, start, end, head) = build_sample_repo();
    checkout(&repo, &["checkout", "--detach"]);
    let report = collect_daily_git(&repo, start, end)
      .await
      .expect("采集成功");
    assert_eq!(report.branch, None);
    assert_eq!(report.head.as_deref(), Some(head.as_str()));
    assert_eq!(report.commit_count, 2);
  }

  #[tokio::test]
  async fn unborn_repo_is_empty_report_not_error() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let dir = tempfile::tempdir().expect("创建隔离目录");
    let repo = init_repo(dir.path());
    let start = ts(2026, 12, 25, 0, 0, 0);
    let report = collect_daily_git(&repo, start, start + 86_400)
      .await
      .expect("空仓库应成功返回零提交");
    assert_eq!(report.branch.as_deref(), Some("main"));
    assert_eq!(report.head, None);
    assert_eq!(report.commit_count, 0);
    assert!(report.commits.is_empty());
    assert!(!report.truncated);
  }

  #[tokio::test]
  async fn interval_without_commits_reports_zero() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, _start, end, _head) = build_sample_repo();
    let report = collect_daily_git(&repo, end + 3600, end + 7200)
      .await
      .expect("采集成功");
    assert_eq!(report.commit_count, 0);
    assert!(report.commits.is_empty());
    assert!(report.head.is_some());
    assert!(!report.truncated);
  }

  #[tokio::test]
  async fn invalid_inputs_rejected_before_spawning() {
    let missing = Path::new("Z:/definitely/not/here");
    let err = collect_daily_git(missing, 10, 10).await.unwrap_err();
    assert!(matches!(err, DailyGitError::InvalidInput(_)));
    let err = collect_daily_git(missing, 10, 5).await.unwrap_err();
    assert!(matches!(err, DailyGitError::InvalidInput(_)));

    let dir = tempfile::tempdir().expect("创建隔离目录");
    // 区间合法但目录不存在。
    let err = collect_daily_git(&dir.path().join("gone"), 10, 20)
      .await
      .unwrap_err();
    assert!(matches!(err, DailyGitError::InvalidInput(_)));
    // 非法限额在触达仓库前被拒。
    let limits = CollectorLimits {
      command_timeout: Duration::ZERO,
      ..Default::default()
    };
    let err = collect_daily_git_with_limits(dir.path(), 10, 20, &limits)
      .await
      .unwrap_err();
    assert!(matches!(err, DailyGitError::InvalidInput(_)));
  }

  #[tokio::test]
  async fn plain_directory_is_not_a_repository() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let dir = tempfile::tempdir().expect("创建隔离目录");
    let err = collect_daily_git(dir.path(), 1000, 2000).await.unwrap_err();
    assert!(matches!(err, DailyGitError::NotARepository(_)));
  }

  #[tokio::test]
  async fn byte_output_limit_enforced() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    // 样例仓库只有 4 条提交，日志输出不足 1024 字节；补足提交确保触限。
    let dir = tempfile::tempdir().expect("创建隔离目录");
    let repo = init_repo(dir.path());
    let start = ts(2026, 12, 25, 0, 0, 0);
    let end = start + 86_400;
    for i in 0..30 {
      commit_at(&repo, &format!("filler commit {i}"), start + 100 + i);
    }
    let limits = CollectorLimits {
      max_output_bytes: 1024,
      ..Default::default()
    };
    let err = collect_daily_git_with_limits(&repo, start, end, &limits)
      .await
      .unwrap_err();
    assert!(matches!(
      err,
      DailyGitError::OutputLimitExceeded {
        command: "git log",
        kind: OutputLimitKind::Bytes { limit: 1024 },
      }
    ));
  }

  #[tokio::test]
  async fn walk_commit_limit_enforced() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, start, end, _head) = build_sample_repo();
    let limits = CollectorLimits {
      max_walk_commits: 3,
      ..Default::default()
    };
    let err = collect_daily_git_with_limits(&repo, start, end, &limits)
      .await
      .unwrap_err();
    assert!(matches!(
      err,
      DailyGitError::OutputLimitExceeded {
        command: "git log",
        kind: OutputLimitKind::Commits { limit: 3 },
      }
    ));
  }

  #[tokio::test]
  async fn listed_commits_truncated_but_count_accurate() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let (_dir, repo, start, end, _head) = build_sample_repo();
    let limits = CollectorLimits {
      max_listed: 1,
      ..Default::default()
    };
    let report = collect_daily_git_with_limits(&repo, start, end, &limits)
      .await
      .expect("采集成功");
    assert_eq!(report.commit_count, 2);
    assert_eq!(report.commits.len(), 1);
    assert_eq!(report.commits[0].title, "C last second of day");
    assert!(report.truncated);
  }

  #[tokio::test]
  async fn titles_are_bounded_by_chars() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let dir = tempfile::tempdir().expect("创建隔离目录");
    let repo = init_repo(dir.path());
    let start = ts(2026, 12, 25, 0, 0, 0);
    let end = start + 86_400;
    let long = "长".repeat(300);
    commit_at(&repo, &long, end - 2);
    let limits = CollectorLimits {
      max_title_chars: 50,
      ..Default::default()
    };
    let report = collect_daily_git_with_limits(&repo, start, end, &limits)
      .await
      .expect("采集成功");
    assert_eq!(report.commit_count, 1);
    let title = &report.commits[0].title;
    assert_eq!(title.chars().count(), 50);
    assert!(title.starts_with("长长长"));
  }

  #[tokio::test]
  async fn run_capped_kills_on_timeout() {
    if !git_available() {
      eprintln!("跳过：git 不可用");
      return;
    }
    let mut cmd = Command::new("git");
    cmd.arg("hash-object").arg("--stdin");
    cmd.stdin(Stdio::piped()); // 保持 stdin 打开，进程将一直等待输入
    let limits = CollectorLimits {
      command_timeout: Duration::from_millis(300),
      ..Default::default()
    };
    let started = std::time::Instant::now();
    let err = run_capped(cmd, &limits, "hash-object").await.unwrap_err();
    match err {
      DailyGitError::Timeout {
        command: "hash-object",
        timeout_secs: 0,
      } => {}
      other => panic!("期望 Timeout，实际: {other:?}"),
    }
    // 给 kill_on_drop 的终止动作一点时间，并确认没有长时间挂起。
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(started.elapsed() < Duration::from_secs(5));
  }

  #[test]
  fn hardened_env_strips_inherited_git_vars() {
    let mut cmd = Command::new("git");
    cmd
      .env("GIT_DIR", "somewhere")
      .env("GIT_AUTHOR_NAME", "x")
      .env("GIT_CONFIG_COUNT", "5");
    apply_hardened_env(&mut cmd);
    let find = |key: &str| {
      cmd
        .as_std()
        .get_envs()
        .find(|(name, _)| *name == OsStr::new(key))
        .map(|(_, value)| value)
    };
    // 显式移除的变量在 get_envs 中以 `(名, None)` 出现。
    assert_eq!(find("GIT_DIR"), Some(None));
    assert_eq!(find("GIT_AUTHOR_NAME"), Some(None));
    assert_eq!(find("GIT_CONFIG_COUNT"), Some(None));
    assert_eq!(find("GIT_TERMINAL_PROMPT"), Some(Some(OsStr::new("0"))));
    assert_eq!(find("GIT_NO_REPLACE_OBJECTS"), Some(Some(OsStr::new("1"))));
    assert_eq!(find("LC_ALL"), Some(Some(OsStr::new("C"))));
  }

  #[test]
  fn parse_rejects_malformed_records() {
    let hash = format!("abcd123{}", "a".repeat(33));
    let malformed = |bytes: &[u8]| {
      matches!(
        parse_log_output(bytes),
        Err(DailyGitError::GitFailed {
          command: "git log",
          ..
        })
      )
    };
    assert!(parse_log_output(b"").unwrap().is_empty());

    // 合法单条记录（含末尾记录分隔符）。
    let ok = format!("{hash}\x1fabcd123\x1f1700000000\x1ftitle\x1e");
    let parsed = parse_log_output(ok.as_bytes()).expect("合法记录");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].short_hash, "abcd123");
    assert_eq!(parsed[0].committer_time, 1700000000);
    assert_eq!(parsed[0].title, "title");
    assert_eq!(
      parse_log_output(format!("{ok}\n{ok}\n").as_bytes())
        .unwrap()
        .len(),
      2
    );
    assert!(malformed(
      format!("{hash}\x1fdeadbee\x1f1\x1ft\x1e").as_bytes()
    ));

    // 字段缺失。
    assert!(malformed(b"abc\x1fabcd\x1f1700000000"));
    // 非法完整哈希。
    assert!(malformed(
      format!("zz\x1fabcd123\x1f1700000000\x1ft\x1e").as_bytes()
    ));
    // 非法短哈希。
    assert!(malformed(
      format!("{hash}\x1fzz\x1f1700000000\x1ft\x1e").as_bytes()
    ));
    // 非法时间戳。
    assert!(malformed(
      format!("{hash}\x1fabcd123\x1fnope\x1ft\x1e").as_bytes()
    ));
    // 多余字段。
    assert!(malformed(
      format!("{hash}\x1fabcd123\x1f1\x1ft\x1fextra\x1e").as_bytes()
    ));
    // 标题内嵌记录分隔符会拆坏记录 → 显式失败，绝不静默错位。
    assert!(malformed(
      format!("{hash}\x1fabcd123\x1f1\x1fti\x1etle\x1e").as_bytes()
    ));
  }

  #[test]
  fn titles_sanitized_and_truncated() {
    assert_eq!(bound_title("  a\nb\tc  ", 10), "a b c");
    assert_eq!(bound_title("标题很长很长很长", 4), "标题很长");
    assert_eq!(bound_title("short", 100), "short");
    assert_eq!(bound_title("", 10), "");
  }
}
