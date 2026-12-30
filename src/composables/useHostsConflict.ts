import type { ComputedRef, Ref } from 'vue'
import { computed, ref, watch } from 'vue'
import type { Group } from '@/types/hosts'

/**
 * Hosts 冲突检查：对真实已启用的映射做确定性分析。
 *
 * 规则与设计稿（HostAI.dc.html）一致：
 * - 只比较「已启用」的条目，禁用条目不参与；
 * - 同一域名（大小写不敏感）在启用状态下指向不同 IP 才算冲突，
 *   同域名同 IP 的重复条目无解析歧义，不算冲突；
 * - 冲突按扫描顺序（分组顺序 → 条目顺序）输出，保留首条、停用后续重复项，
 *   确认后只停用目标条目，其余条目不动。
 *
 * 纯函数全部以 const 导出（回放脚本直接驱动模块级导出）；
 * 组合式状态统一从 useHostsConflict 返回。
 */

/** 参与冲突分析的单条启用映射 */
export interface EnabledMapping {
  /** 所属分组名（即映射来源） */
  group: string
  domain: string
  ip: string
  /** 是否来自远程订阅分组（内容只读，启用状态保留在本地） */
  remote: boolean
}

/** 冲突中某一侧的映射（来源分组 + 该侧 IP） */
export interface ConflictSide {
  group: string
  ip: string
  remote: boolean
}

/** 一处冲突：同一域名下的多个不同指向，sides[0] 为建议保留侧 */
export interface HostsConflict {
  domain: string
  sides: ConflictSide[]
}

/** 冲突处理目标：确认后仅停用这一条 */
export interface ConflictTarget {
  group: string
  domain: string
  ip: string
}

export type ConflictResolutionFailure = 'no-conflict' | 'busy' | 'target-missing' | 'persist-failed'

export interface ConflictResolutionResult {
  ok: boolean
  reason?: ConflictResolutionFailure
  error?: unknown
}

/** 域名比较键：hosts 域名大小写不敏感，统一小写 + 去首尾空白 */
export const normalizeHostsDomain = (domain: string): string => domain.trim().toLowerCase()

/** IP 比较键：保留字面量，仅去空白（不同写法视为不同指向，不做数值归并） */
export const normalizeHostsIp = (ip: string): string => ip.trim()

/** 展平所有分组中已启用的条目，并按远程订阅分组名标记 remote */
export const collectEnabledMappings = (
  groups: Group[],
  remoteGroupNames: readonly string[] = []
): EnabledMapping[] => {
  const remote = new Set(remoteGroupNames)
  const mappings: EnabledMapping[] = []
  for (const group of groups) {
    for (const host of group.hosts) {
      if (host.disabled) continue
      mappings.push({
        group: group.name,
        domain: host.domain,
        ip: host.ip,
        remote: remote.has(group.name),
      })
    }
  }
  return mappings
}

/**
 * 确定性冲突分析：只统计启用条目中「同域名 → 多个不同 IP」的域名。
 * 输出顺序 = 域名在扫描顺序中的首次出现位置；每个冲突内 sides 亦按扫描顺序。
 */
export const analyzeHostsConflicts = (
  groups: Group[],
  remoteGroupNames: readonly string[] = []
): HostsConflict[] => {
  const mappings = collectEnabledMappings(groups, remoteGroupNames)
  const byDomain = new Map<string, EnabledMapping[]>()
  for (const mapping of mappings) {
    const key = normalizeHostsDomain(mapping.domain)
    const bucket = byDomain.get(key)
    if (bucket) bucket.push(mapping)
    else byDomain.set(key, [mapping])
  }

  const conflicts: HostsConflict[] = []
  const reported = new Set<string>()
  for (const mapping of mappings) {
    const key = normalizeHostsDomain(mapping.domain)
    if (reported.has(key)) continue
    const bucket = byDomain.get(key) ?? []
    const distinctIps = new Set(bucket.map(item => normalizeHostsIp(item.ip)))
    if (distinctIps.size < 2) continue
    reported.add(key)
    conflicts.push({
      domain: mapping.domain,
      sides: bucket.map(item => ({ group: item.group, ip: item.ip, remote: item.remote })),
    })
  }
  return conflicts
}

/** 同 IP 的重复映射不冲突，单次确认只处理第一个不同地址。 */
export const conflictTargetIndex = (conflict: HostsConflict): number => {
  const keep = conflict.sides[0]
  if (!keep) return -1
  return conflict.sides.findIndex(side => normalizeHostsIp(side.ip) !== normalizeHostsIp(keep.ip))
}

export const resolveConflictTarget = (conflict: HostsConflict): ConflictTarget | null => {
  const side = conflict.sides[conflictTargetIndex(conflict)]
  if (!side) return null
  return { group: side.group, domain: conflict.domain, ip: side.ip }
}

/** 提案中的目标展示串（与设计稿一致：分组 · IP） */
export const formatConflictTarget = (target: { group: string; ip: string }): string =>
  `${target.group} · ${target.ip}`

/**
 * 纯函数：返回「仅目标条目被停用」的新分组数组。
 * 目标不存在或已停用时返回 null（不产生部分修改）；输入数组原样保留。
 */
export const disableConflictTarget = (groups: Group[], target: ConflictTarget): Group[] | null => {
  const matches = (host: { domain: string; ip: string; disabled: boolean }): boolean =>
    normalizeHostsDomain(host.domain) === normalizeHostsDomain(target.domain) &&
    host.ip === target.ip &&
    !host.disabled
  const group = groups.find(item => item.name === target.group)
  const entry = group?.hosts.find(matches)
  if (!group || !entry) return null

  const next = JSON.parse(JSON.stringify(groups)) as Group[]
  const nextGroup = next.find(item => item.name === target.group)
  const nextEntry = nextGroup?.hosts.find(matches)
  if (!nextGroup || !nextEntry) return null
  nextEntry.disabled = true
  return next
}

/** 是否仍有启用条目（用于同步全局开关状态） */
export const hasEnabledEntries = (groups: Group[]): boolean =>
  groups.some(group => group.hosts.some(host => !host.disabled))

export interface UseHostsConflictOptions {
  /** 页面持有的分组状态（useHostsData 返回的同一引用） */
  groups: Ref<Group[]>
  /** 远程订阅分组名列表 */
  remoteGroupNames?: ComputedRef<string[]> | Ref<string[]>
  /** 把停用后的完整分组写入系统 hosts（由调用方注入，便于回放替换） */
  persist: (groups: Group[]) => Promise<void>
}

/**
 * 冲突检查面板的组合式状态。
 *
 * applyResolution 采用乐观更新 + 失败回滚：先替换 groups 为「仅目标停用」的
 * 新数组，persist 失败时恢复快照，保证界面与系统 hosts 端到端一致。
 * 结果以结构化 reason 返回，提示文案统一由视图层用 i18n 生成后 notify。
 */
export function useHostsConflict(options: UseHostsConflictOptions) {
  const { groups, persist } = options

  const panelOpen = ref(false)
  const activeIndex = ref(0)
  const proposalVisible = ref(false)
  const resolving = ref(false)

  const remoteGroupNames = computed(() => options.remoteGroupNames?.value ?? [])

  // 写入期间保持确认面板对应原目标，避免提前展示下一条冲突的停用方案。
  const pendingGroups = ref<Group[] | null>(null)
  const scanGroups = computed(() => pendingGroups.value ?? groups.value)
  const conflicts = computed(() => analyzeHostsConflicts(scanGroups.value, remoteGroupNames.value))

  const activeConflict = computed(() => conflicts.value[activeIndex.value] ?? null)

  // 订阅刷新可能在同一索引替换域名、保留侧或停用侧。旧确认不能用于新方案。
  watch(
    () => (proposalVisible.value ? JSON.stringify(activeConflict.value) : null),
    (_, previous) => {
      if (previous !== null) cancelProposal()
    },
    { flush: 'sync' }
  )

  /** 检查范围摘要：启用映射总数与涉及分组数 */
  const scanSummary = computed(() => {
    const mappings = collectEnabledMappings(scanGroups.value, remoteGroupNames.value)
    return {
      entries: mappings.length,
      groups: new Set(mappings.map(mapping => mapping.group)).size,
    }
  })

  function openPanel() {
    panelOpen.value = true
    activeIndex.value = 0
    proposalVisible.value = false
  }

  function closePanel() {
    panelOpen.value = false
    proposalVisible.value = false
  }

  function goToConflict(index: number) {
    if (index < 0 || index >= conflicts.value.length) return
    activeIndex.value = index
    proposalVisible.value = false
  }

  function showProposal() {
    if (!panelOpen.value || !activeConflict.value || resolving.value) return
    proposalVisible.value = true
  }

  function cancelProposal() {
    proposalVisible.value = false
  }

  async function applyResolution(): Promise<ConflictResolutionResult> {
    if (resolving.value) return { ok: false, reason: 'busy' }
    const conflict = activeConflict.value
    if (!conflict) return { ok: false, reason: 'no-conflict' }
    if (!proposalVisible.value) return { ok: false, reason: 'target-missing' }

    const target = resolveConflictTarget(conflict)
    if (!target) return { ok: false, reason: 'no-conflict' }

    const snapshot = groups.value
    const next = disableConflictTarget(snapshot, target)
    if (!next) return { ok: false, reason: 'target-missing' }

    resolving.value = true
    pendingGroups.value = snapshot
    groups.value = next
    try {
      await persist(groups.value)
      proposalVisible.value = false
      return { ok: true }
    } catch (error) {
      // 写入系统 hosts 失败即回滚，界面回到操作前状态
      groups.value = snapshot
      return { ok: false, reason: 'persist-failed', error }
    } finally {
      pendingGroups.value = null
      activeIndex.value = Math.min(activeIndex.value, Math.max(0, conflicts.value.length - 1))
      resolving.value = false
    }
  }

  return {
    // State
    panelOpen,
    activeIndex,
    proposalVisible,
    resolving,
    conflicts,
    activeConflict,
    scanSummary,
    remoteGroupNames,

    // Actions
    openPanel,
    closePanel,
    goToConflict,
    showProposal,
    cancelProposal,
    applyResolution,
  }
}
