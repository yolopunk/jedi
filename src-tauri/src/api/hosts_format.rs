//! Hosts text format only. No filesystem access or elevation.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HostEntry {
  pub ip: String,
  pub domain: String,
  pub disabled: bool,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GroupHosts {
  pub name: String,
  pub hosts: Vec<HostEntry>,
}

pub(super) const START: &str = "# === JEDI HOSTS MANAGER ===";
pub(super) const END: &str = "# === END JEDI HOSTS MANAGER ===";

/// 只允许改写完整段。缺少结束标记时，后续内容可能是用户自己的记录。
fn managed_ranges(content: &str) -> Result<Vec<std::ops::Range<usize>>, String> {
  let body = content.trim_start_matches('\u{feff}');
  let mut offset = content.len() - body.len();
  let mut start = None;
  let mut ranges = Vec::new();
  let malformed = || "Hosts 管理段标记不完整或嵌套，已取消写入".to_string();
  for line in body.split_inclusive('\n') {
    match line.trim() {
      START if start.is_some() => return Err(malformed()),
      START => start = Some(offset),
      END => ranges.push(start.take().ok_or_else(malformed)?..offset + line.len()),
      _ => {}
    }
    offset += line.len();
  }
  if start.is_some() {
    return Err(malformed());
  }
  Ok(ranges)
}

pub(crate) fn render_hosts_content(content: &str, groups: &[GroupHosts]) -> Result<String, String> {
  let ranges = managed_ranges(content)?;
  let newline = if content.contains("\r\n") {
    "\r\n"
  } else {
    "\n"
  };
  let mut lines = vec![START.to_string()];
  for group in groups {
    if group.name.trim().is_empty() || group.name.contains(['\r', '\n', '\0']) {
      return Err("Hosts 分组名无效".into());
    }
    lines.push(format!("# +{}+", group.name));
    let mut hosts: Vec<_> = group.hosts.iter().collect();
    hosts.sort_by(|a, b| a.domain.cmp(&b.domain));
    for host in hosts {
      if host.ip.parse::<std::net::IpAddr>().is_err()
        || host.domain.is_empty()
        || host.domain.contains(['#', '\0'])
        || host.domain.contains(char::is_whitespace)
      {
        return Err("Hosts 地址或域名无效".into());
      }
      let prefix = if host.disabled { "# " } else { "" };
      lines.push(format!("{prefix}{} {}", host.ip, host.domain));
    }
  }
  lines.push(END.into());
  let mut section = lines.join(newline);
  let mut result = content.to_owned();
  // 与读取规则一致，最后一段生效。保留用户记录相对顺序及原有行尾。
  if let Some((last, older)) = ranges.split_last() {
    if content[last.clone()].ends_with('\n') {
      section.push_str(newline);
    }
    result.replace_range(last.clone(), &section);
    for range in older.iter().rev() {
      result.replace_range(range.clone(), "");
    }
  } else {
    if !content.trim_start_matches('\u{feff}').is_empty() && !content.ends_with('\n') {
      result.push_str(newline);
    }
    result.push_str(&section);
    result.push_str(newline);
  }
  Ok(result)
}

pub(crate) fn disable_managed_hosts(content: &str) -> Result<Option<String>, String> {
  let ranges = managed_ranges(content)?;
  if ranges.is_empty() {
    return Ok(None);
  }
  let mut result = content.to_owned();
  for range in ranges.into_iter().rev() {
    let mut section = String::new();
    for line in content[range.clone()].split_inclusive('\n') {
      let trimmed = line.trim();
      if !trimmed.is_empty() && !trimmed.starts_with('#') {
        section.push_str("# ");
      }
      section.push_str(line);
    }
    result.replace_range(range, &section);
  }
  Ok(Some(result))
}

/// 保存当前累积的分组（空分组直接丢弃），解析与收尾共用。
fn flush_group(
  result: &mut Vec<GroupHosts>,
  current_group: &mut Option<String>,
  current_hosts: &mut Vec<HostEntry>,
) {
  if let Some(name) = current_group.take() {
    if !current_hosts.is_empty() {
      result.push(GroupHosts {
        name,
        hosts: std::mem::take(current_hosts),
      });
    }
  }
  current_hosts.clear();
}

/// 解析 hosts 文件内容里 Jedi 管理的分组。
///
/// 只认 `# === JEDI HOSTS MANAGER ===` 与结束标记之间的内容；文件里没有这一段、
/// 或者这一段没有任何条目时返回空列表 —— 不再凭空造一个 "System Default" 分组：
/// 那会让界面显示文件里并不存在的条目，并在下一次写入时把它们真的写进 hosts。
pub(crate) fn parse_hosts_groups(hosts_content: &str) -> Vec<GroupHosts> {
  let mut result: Vec<GroupHosts> = Vec::new();

  let mut current_group: Option<String> = None;
  let mut current_hosts: Vec<HostEntry> = Vec::new();
  let mut in_jedi_section = false;

  // 解析hosts文件内容
  for line in hosts_content.trim_start_matches('\u{feff}').lines() {
    let trimmed = line.trim();

    // 检查是否进入Jedi管理的部分
    if trimmed == START {
      // 出现新的起始标记（例如手工追加过重复段）：只认最后一段
      flush_group(&mut result, &mut current_group, &mut current_hosts);
      result.clear();
      in_jedi_section = true;
      continue;
    }

    // 检查是否离开Jedi管理的部分
    if trimmed == END {
      in_jedi_section = false;
      flush_group(&mut result, &mut current_group, &mut current_hosts);
      continue;
    }

    // 如果不在Jedi管理的部分，跳过
    if !in_jedi_section {
      continue;
    }

    // 解析分组行
    if trimmed.starts_with("# +") && trimmed.ends_with('+') && trimmed.len() > 3 {
      // 保存之前的分组数据（如果有）
      flush_group(&mut result, &mut current_group, &mut current_hosts);

      // 从分组行提取分组名称（去掉 "# +" 前缀与末尾的 "+"）
      let start_idx = "# +".len();
      let end_idx = trimmed.len() - 1;
      current_group = Some(trimmed[start_idx..end_idx].trim().to_string());
      continue;
    }

    // 解析hosts条目 - 处理注释行和非注释行
    if current_group.is_some()
      && !trimmed.is_empty()
      && !trimmed.starts_with("# +")
      && !trimmed.starts_with("# ===")
    {
      // 检查是否是注释行（已禁用的条目）
      let (line_to_parse, is_disabled) = if trimmed.starts_with("# ")
        && !trimmed.starts_with("# +")
        && !trimmed.starts_with("# ===")
      {
        // 如果是普通注释行，去除注释符号
        (trimmed[2..].to_string(), true)
      } else if trimmed.starts_with('#')
        && !trimmed.starts_with("#+")
        && !trimmed.starts_with("#===")
      {
        // 如果只有#没有空格，也去除
        (trimmed[1..].to_string(), true)
      } else {
        (trimmed.to_string(), false)
      };

      // 解析IP和域名
      let parts: Vec<&str> = line_to_parse.split_whitespace().collect();
      if parts.len() >= 2 && parts[0].parse::<std::net::IpAddr>().is_ok() {
        let ip = parts[0].to_string();

        // 支持一行多个域名 (Aliases)
        for part in parts.iter().skip(1) {
          let domain = part.to_string();
          // 跳过注释部分（如果在行尾有注释）
          if domain.starts_with('#') {
            break;
          }

          // 同域名可有 IPv4、IPv6 或冲突映射，不能按域名单独去重
          let domain_exists = current_hosts
            .iter()
            .any(|h| h.domain == domain && h.ip == ip && h.disabled == is_disabled);
          if !domain_exists {
            current_hosts.push(HostEntry {
              ip: ip.clone(),
              domain,
              disabled: is_disabled,
            });
          }
        }
      }
    }
  }

  // 文件结束时收尾（最后一段可能缺少结束标记）
  flush_group(&mut result, &mut current_group, &mut current_hosts);

  result
}
