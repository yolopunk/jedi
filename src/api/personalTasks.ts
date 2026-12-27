import { invoke } from '@tauri-apps/api/core'

export interface Rule {
  kind: 'once' | 'daily' | 'weekdays' | 'weekly'
  time: string
  timezone: string
  weekdays: number[]
  date: string | null
}

export interface Plan {
  id: string
  name: string
  groupId: string
  memberId: string
  rule: Rule
  missed: 'latest' | 'skip'
  notify: 'always' | 'failure' | 'silent'
}

export interface PlanView extends Plan {
  enabled: boolean
  nextDue: number | null
  issue: string | null
}

export interface Run {
  id: string
  planId: string | null
  groupId: string
  memberId: string
  name: string
  due: number
  finishedAt?: number | null
  status:
    | 'queued'
    | 'running'
    | 'completed'
    | 'failed'
    | 'stopped'
    | 'skipped'
    | 'interrupted'
    | 'pending'
  trigger: 'trial' | 'manual' | 'scheduled'
  output: string
  error: string
  delivered: boolean
  /** 站内通知种类：'' 无通知；'done'/'failed'/'blocked'（A12/PA-06）。 */
  notice?: '' | 'done' | 'failed' | 'blocked'
  /** 站内未读：仅显式查看该记录（op:'read'）后由后端按 runId 清除。 */
  noticeUnread?: boolean
}

export interface TaskList {
  plans: PlanView[]
  runs: Run[]
}

/** 服务端预检实测过的探针证据；字段与 hub 的 EngineProbeEvidence 对齐。 */
export interface AutomationEvidence {
  engineId: string
  agentId: string
  host: string
  exe: string
  probedVersion: string
  verification: 'verified'
  auth: 'authenticated'
  restrictedGroupPolicyVerified: boolean
  readOnlyRunVerified: boolean
}

/** `op: 'capability'` 的返回：自动化能力由后端预检唯一裁定。 */
export interface AutomationCapability {
  enabled: boolean
  /** 已验证执行者的引擎 id（codex@<host>），仅 enabled 时存在。 */
  engineId?: string
  /** 绑定到该安装的实测证据；未启用时不存在。 */
  evidence?: AutomationEvidence
  /** 未启用时给人看的原因。 */
  reason?: string
}

export function personalTasks<T>(payload: Record<string, unknown>): Promise<T> {
  return invoke<T>('personal_tasks', { payload })
}
