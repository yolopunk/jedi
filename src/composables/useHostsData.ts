import { computed, ref, shallowRef } from 'vue'
import {
  fetchRemoteConfig,
  getHostsSources,
  initializeDefaultConfig as initDefaultConfig,
  readSystemHosts,
  removeHostsSource,
  revertHosts,
  saveHostsSource,
  updateHostsWithGroups,
} from '@/api/hosts'
import type { Group, HostEntry, HostsSource } from '@/types/hosts'
import {
  disableAllHosts,
  enableAllHosts,
  findHostEntry,
  updateHostEntryStatus,
} from '@/utils/hostsUtils'

export type NotifyFunction = (text: string, color: 'success' | 'error' | 'info' | 'warning') => void

/** 条目变更的结果：ok 为 false 表示数据未变或已回滚到操作前。 */
export interface HostMutationResult {
  ok: boolean
  /** 成功时指向分组里的那条真实条目；其余情况为 null，界面不要按域名 + IP 反查。 */
  host: HostEntry | null
}

const MUTATION_REJECTED: HostMutationResult = { ok: false, host: null }

/**
 * 条目的内容指纹（顺序无关）。
 *
 * hosts 文件写入时会按域名重排，因此不能按数组下标比较；用它判断
 * 「远端合并结果是否与当前一致」，避免数据没变时也重写 hosts 文件。
 */
function hostsSignature(hosts: HostEntry[]): string {
  return hosts
    .map(host => `${host.ip} ${host.domain} ${host.disabled ? 1 : 0}`)
    .sort()
    .join('\n')
}

export function useHostsData(notify: NotifyFunction) {
  // ===== 状态变量 =====
  const groups = ref<Group[]>([])
  const selectedGroup = ref<string>('')
  const hostsResolveSwitch = ref(false)
  const loading = shallowRef(false)
  // 远程数据源（URL），与分组一一对应
  const remoteSources = ref<HostsSource[]>([])
  const syncing = shallowRef(false)
  // 正在手动刷新的分组名（用于按钮转圈/禁用，与后台批量同步的 syncing 区分）
  const syncingSource = ref<string | null>(null)

  // 批量更新状态
  const pendingUpdates = ref(false)
  const updateDebounceTimeout = ref<NodeJS.Timeout | null>(null)

  // ===== 计算属性 =====
  const currentGroup = computed(() => {
    return groups.value.find((g: Group) => g.name === selectedGroup.value)
  })

  // ===== 内部辅助方法 =====

  function updateGlobalSwitchState(result: Group[]) {
    let hasEnabledEntries = false
    for (const group of result) {
      for (const host of group.hosts) {
        if (!host.disabled) {
          hasEnabledEntries = true
          break
        }
      }
      if (hasEnabledEntries) break
    }
    hostsResolveSwitch.value = hasEnabledEntries
  }

  function initializeEmptyGroups() {
    groups.value = []
    selectedGroup.value = ''
    hostsResolveSwitch.value = false
  }

  // ===== 条目变更的公共约束 =====

  /** 远程订阅分组只读：内容跟随订阅同步，本地不增改删。 */
  function isRemoteGroup(name: string): boolean {
    return remoteSources.value.some(source => source.name === name)
  }

  /** 同一分组同一条目的同类操作在途时，重复触发（双击、连点）直接忽略，不再排第二次写入。 */
  const inFlight = new Set<string>()
  function beginMutation(key: string): boolean {
    if (inFlight.has(key)) return false
    inFlight.add(key)
    return true
  }
  function endMutation(key: string) {
    inFlight.delete(key)
  }

  /** 目标分组：显式传入的名字优先；缺省才是当前选中分组。 */
  function resolveGroup(name?: string): Group | null {
    const target = name ?? selectedGroup.value
    const group = groups.value.find(g => g.name === target)
    if (!group) notify('未找到对应分组', 'error')
    return group ?? null
  }

  function rejectRemote(group: Group): boolean {
    if (!isRemoteGroup(group.name)) return false
    notify('远程订阅分组只读，条目由订阅同步维护', 'info')
    return true
  }

  /** 域名按 hosts 语义比较：去空白、不区分大小写。 */
  function sameDomain(a: string, b: string): boolean {
    return a.trim().toLowerCase() === b.trim().toLowerCase()
  }

  /**
   * 定位分组里的真实条目：优先对象本身，其次按域名 + IP 匹配。
   * 始终返回数组里的那一个（响应式代理），调用方传入原始对象时也能与遍历结果按身份比较。
   */
  function locateHost(group: Group, host: HostEntry): HostEntry | undefined {
    const index = group.hosts.indexOf(host)
    return index !== -1 ? group.hosts[index] : findHostEntry(group, host)
  }

  function entryKey(prefix: string, group: Group, host: HostEntry): string {
    return `${prefix}:${group.name}:${host.domain.trim().toLowerCase()}:${host.ip.trim()}`
  }

  // ===== 远程数据源同步 =====

  /** 拉取数据源并合并到对应分组：同域名保留本地禁用状态，远端新增进入、已删除移除 */
  async function refreshSource(
    source: HostsSource,
    options?: { silent?: boolean }
  ): Promise<boolean> {
    syncingSource.value = source.name
    try {
      const result = await fetchRemoteConfig(source.url)

      if (!Array.isArray(result)) {
        if (!options?.silent) notify('远程配置格式无效', 'error')
        return false
      }

      const matchedGroup =
        result.find((g: Group) => g.name === source.name) ||
        (result.length === 1 ? result[0] : null)
      // 返回了多个分组但没有一个叫这名：这是真的配置错误，不能当成「空数据」
      if (result.length > 0 && (!matchedGroup || !Array.isArray(matchedGroup?.hosts))) {
        if (!options?.silent) notify(`远程数据中未找到分组 ${source.name}`, 'error')
        return false
      }

      const localGroup = groups.value.find((g: Group) => g.name === source.name)
      const remoteHosts: HostEntry[] = (matchedGroup?.hosts ?? []).filter(
        (host: HostEntry) => host && host.domain && host.ip
      )
      const syncedAt = Math.floor(Date.now() / 1000)

      // 远端合法但当前没有任何条目（如集群里 ingress 全被删除）。
      // hosts 文件不保存空分组（Rust 侧读回时会丢弃），所以这里清掉该分组的
      // 条目让它在文件和 UI 中消失，但保留订阅 —— 远端恢复后会自动重建。
      if (remoteHosts.length === 0) {
        let removed = false
        if (localGroup) {
          const index = groups.value.findIndex((g: Group) => g.name === source.name)
          if (index !== -1) {
            groups.value.splice(index, 1)
            removed = true
            if (selectedGroup.value === source.name) {
              selectedGroup.value = groups.value[0]?.name ?? ''
            }
          }
        }
        if (removed) await debouncedUpdateHosts()
        remoteSources.value = await saveHostsSource({ ...source, lastSyncedAt: syncedAt })
        if (!options?.silent) {
          notify(
            removed ? `远端暂无条目，已清空分组 ${source.name}（订阅保留）` : '远端暂无条目',
            'info'
          )
        }
        return true
      }

      // 保留本地手动禁用/启用的状态，其余跟随远端
      const localDisabled = new Map<string, boolean>()
      if (localGroup) {
        for (const host of localGroup.hosts) {
          localDisabled.set(host.domain, host.disabled)
        }
      }

      // 全局解析开关处于「关闭」时（已有分组且无任何启用条目），
      // 远端新增条目也必须保持禁用，否则自动同步会把「全部关闭」状态悄悄打破
      const globalResolveOff = groups.value.length > 0 && !hostsResolveSwitch.value

      const mergedHosts: HostEntry[] = remoteHosts.map((host: HostEntry) => {
        if (localDisabled.has(host.domain)) {
          return {
            ip: host.ip,
            domain: host.domain,
            disabled: localDisabled.get(host.domain) as boolean,
          }
        }
        return {
          ip: host.ip,
          domain: host.domain,
          disabled: globalResolveOff ? true : !!host.disabled,
        }
      })

      // hosts 文件按域名唯一读回，重复域名会让我们每次都判定「有变化」而反复重写
      const seenDomains = new Set<string>()
      const uniqueHosts = mergedHosts.filter(host => {
        if (seenDomains.has(host.domain)) return false
        seenDomains.add(host.domain)
        return true
      })

      if (localGroup) {
        // 内容没变就不重写 hosts（写系统文件需要管理员权限，无谓的写入不该发生）
        if (hostsSignature(localGroup.hosts) === hostsSignature(uniqueHosts)) {
          remoteSources.value = await saveHostsSource({ ...source, lastSyncedAt: syncedAt })
          if (!options?.silent) {
            notify(`分组 ${source.name} 已是最新（${uniqueHosts.length} 条）`, 'success')
          }
          return true
        }
        localGroup.hosts = uniqueHosts
      } else {
        // 分组被手动清空过：按数据源重建
        groups.value.push({ name: source.name, hosts: uniqueHosts })
      }

      await debouncedUpdateHosts()

      remoteSources.value = await saveHostsSource({ ...source, lastSyncedAt: syncedAt })

      if (!options?.silent) {
        notify(`已同步分组 ${source.name}（${uniqueHosts.length} 条）`, 'success')
      }
      return true
    } catch (error) {
      console.error('同步远程数据源失败:', error)
      notify(`同步 ${source.name} 失败: ${(error as Error).message || error}`, 'error')
      return false
    } finally {
      if (syncingSource.value === source.name) syncingSource.value = null
    }
  }

  /** 加载远程数据源列表并后台自动同步一次（打开页面时调用，不阻塞加载） */
  async function syncRemoteSources() {
    try {
      remoteSources.value = await getHostsSources()
    } catch (error) {
      console.error('加载远程数据源失败:', error)
      return
    }
    if (remoteSources.value.length === 0) return

    syncing.value = true
    try {
      for (const source of remoteSources.value) {
        // 静默模式：成功不提示，失败仍提示（集群不可达时用户需要感知）
        await refreshSource(source, { silent: true })
      }
    } finally {
      syncing.value = false
    }
  }

  // ===== 核心业务方法 =====

  async function loadSystemHosts() {
    loading.value = true
    try {
      const result = await readSystemHosts()

      if (Array.isArray(result) && result.length > 0) {
        groups.value = result
        if (groups.value.length > 0) {
          selectedGroup.value = groups.value[0].name
        }
        updateGlobalSwitchState(result)
      } else {
        initializeEmptyGroups()
      }
    } catch (error) {
      console.error('加载系统 Hosts 失败:', error)
      notify(`加载系统 Hosts 失败: ${(error as Error).message}`, 'error')
      initializeEmptyGroups()
    } finally {
      loading.value = false
    }

    // 后台同步远程数据源（URL / K8s API），不阻塞页面加载
    void syncRemoteSources()
  }

  async function updateHosts() {
    loading.value = true
    try {
      await updateHostsWithGroups(groups.value)
    } catch (error) {
      console.error('更新hosts失败', error)
      throw error
    } finally {
      loading.value = false
    }
  }

  // 防抖写入：多次调用合并为一次落盘，且所有调用者的 promise 一起 settle。
  // 旧实现每次调用都会清掉上一个定时器，而被清掉那次调用的 promise 永远不会
  // settle —— 自动同步与用户操作并发时会让同步流程永久挂起（syncing 卡为 true）。
  let updateWaiters: Array<{ resolve: () => void; reject: (reason?: unknown) => void }> = []

  function debouncedUpdateHosts(): Promise<void> {
    pendingUpdates.value = true

    if (updateDebounceTimeout.value) {
      clearTimeout(updateDebounceTimeout.value)
    }

    return new Promise<void>((resolve, reject) => {
      updateWaiters.push({ resolve, reject })

      updateDebounceTimeout.value = setTimeout(async () => {
        updateDebounceTimeout.value = null
        pendingUpdates.value = false

        const waiters = updateWaiters
        updateWaiters = []

        try {
          loading.value = true
          await updateHostsWithGroups(groups.value)
          for (const waiter of waiters) waiter.resolve()
        } catch (error) {
          console.error('批量更新hosts失败', error)
          for (const waiter of waiters) waiter.reject(error)
        } finally {
          loading.value = false
        }
      }, 500)
    })
  }

  async function handleHostsSwitch(switchState: boolean) {
    loading.value = true
    try {
      if (switchState) {
        enableAllHosts(groups.value)
        await updateHosts()
        notify('Hosts解析已启用，所有条目已生效', 'success')
      } else {
        disableAllHosts(groups.value)
        await revertHosts()
        notify('Hosts解析已禁用，所有条目已暂停生效，但配置已保留', 'info')
      }
    } catch (error) {
      console.error('切换Hosts解析状态失败', error)
      notify(`操作失败: ${(error as Error).message}`, 'error')
      hostsResolveSwitch.value = !switchState
    } finally {
      loading.value = false
    }
  }

  async function initializeDefaultConfig() {
    loading.value = true
    try {
      await initDefaultConfig()
      notify('默认配置初始化成功', 'success')
      await loadSystemHosts()
    } catch (error) {
      console.error('初始化默认配置失败', error)
      notify(`初始化失败: ${(error as Error).message}`, 'error')
    } finally {
      loading.value = false
    }
  }

  // ===== CRUD 操作 =====

  async function addGroup(data: {
    name: string
    isRemote: boolean
    url?: string
    hosts?: HostEntry[]
  }): Promise<boolean> {
    const name = data.name.trim()
    if (!name) {
      notify('分组名称不能为空', 'error')
      return false
    }
    if (groups.value.some(g => g.name === name)) {
      notify('已存在同名分组', 'error')
      return false
    }

    const created: Group = {
      name,
      hosts: data.hosts || [],
    }
    groups.value.push(created)

    // 远程数据源持久化，供后续自动/手动同步
    let sourceSaved = false
    if (data.isRemote && data.url) {
      const source: HostsSource = {
        name,
        url: data.url,
        lastSyncedAt: Math.floor(Date.now() / 1000),
      }
      try {
        remoteSources.value = await saveHostsSource(source)
        sourceSaved = true
      } catch (error) {
        // 数据源保存失败不阻塞分组创建，仅无法自动刷新
        console.error('保存远程数据源失败:', error)
      }
    }

    try {
      await debouncedUpdateHosts()
      selectedGroup.value = name
      notify('分组添加成功', 'success')
      return true
    } catch (error) {
      console.error('添加分组失败:', error)
      notify(`添加失败: ${(error as Error).message}`, 'error')
      // 按对象回滚：期间若有别的分组变化，不会误删它们追加的分组
      const index = groups.value.indexOf(created)
      if (index !== -1) groups.value.splice(index, 1)
      if (sourceSaved) {
        try {
          remoteSources.value = await removeHostsSource(name)
        } catch (rollbackError) {
          console.error('回滚远程数据源失败:', rollbackError)
        }
      }
      return false
    }
  }

  async function addHost(data: {
    groupName: string
    ip: string
    domain: string
    /** 与 IP、域名一次写入的启用状态；缺省为启用（与旧行为一致）。 */
    enabled?: boolean
  }): Promise<HostMutationResult> {
    const group = resolveGroup(data.groupName)
    if (!group) return MUTATION_REJECTED
    if (rejectRemote(group)) return MUTATION_REJECTED

    const domain = data.domain.trim()
    const ip = data.ip.trim()
    if (!domain || !ip) {
      notify('IP 和域名不能为空', 'error')
      return MUTATION_REJECTED
    }
    // 域名重复只拒绝新增，绝不改动已有的那一行
    if (group.hosts.some(host => sameDomain(host.domain, domain))) {
      notify('该域名已存在于当前分组中', 'error')
      return MUTATION_REJECTED
    }

    const key = `add:${group.name}:${domain.toLowerCase()}`
    if (!beginMutation(key)) return MUTATION_REJECTED

    const entry: HostEntry = { domain, ip, disabled: data.enabled === false }
    group.hosts.push(entry)
    try {
      await debouncedUpdateHosts()
      updateGlobalSwitchState(groups.value)
      notify('条目添加成功', 'success')
      return { ok: true, host: entry }
    } catch (error) {
      console.error('添加条目失败', error)
      notify(`添加失败: ${(error as Error).message}`, 'error')
      // 按对象回滚到原位置，不误删期间其他变更追加的条目
      const index = group.hosts.indexOf(entry)
      if (index !== -1) group.hosts.splice(index, 1)
      return MUTATION_REJECTED
    } finally {
      endMutation(key)
    }
  }

  async function editHost(data: {
    originalHost: HostEntry
    ip: string
    domain: string
    /** 编辑器打开时的分组；切分组后不会把改动提交到新分组。缺省为当前分组。 */
    groupName?: string
    /** 与 IP、域名一次写入的启用状态；缺省保持原状态。 */
    enabled?: boolean
  }): Promise<HostMutationResult> {
    const group = resolveGroup(data.groupName)
    if (!group) return MUTATION_REJECTED
    if (rejectRemote(group)) return MUTATION_REJECTED

    // 先挡住在途的重复触发（保存期间双击），再定位条目：第一次已把原条目替换掉，
    // 否则第二次会报「未找到要编辑的条目」误导用户。
    const key = entryKey('edit', group, data.originalHost)
    if (!beginMutation(key)) return MUTATION_REJECTED
    try {
      const entry = locateHost(group, data.originalHost)
      if (!entry) {
        notify('未找到要编辑的条目', 'error')
        return MUTATION_REJECTED
      }

      const domain = data.domain.trim()
      const ip = data.ip.trim()
      if (!domain || !ip) {
        notify('IP 和域名不能为空', 'error')
        return MUTATION_REJECTED
      }
      if (group.hosts.some(host => host !== entry && sameDomain(host.domain, domain))) {
        notify('该域名已存在于当前分组中', 'error')
        return MUTATION_REJECTED
      }

      // 原位替换：条目不挪到末尾；IP、域名与启用状态只触发一次写入
      const index = group.hosts.indexOf(entry)
      const next: HostEntry = {
        domain,
        ip,
        disabled: data.enabled === undefined ? entry.disabled : !data.enabled,
      }
      group.hosts.splice(index, 1, next)
      try {
        await debouncedUpdateHosts()
        updateGlobalSwitchState(groups.value)
        notify('条目编辑成功', 'success')
        return { ok: true, host: next }
      } catch (error) {
        console.error('更新条目失败', error)
        notify(`更新失败: ${(error as Error).message}`, 'error')
        // 只在该位置仍是本次替换结果时还原，不覆盖期间别的变更
        if (group.hosts.indexOf(next) === index) group.hosts.splice(index, 1, entry)
        return MUTATION_REJECTED
      }
    } finally {
      endMutation(key)
    }
  }

  async function updateHostStatus(
    host: HostEntry,
    enabled?: boolean,
    groupName?: string
  ): Promise<HostMutationResult> {
    const group = resolveGroup(groupName)
    if (!group) return MUTATION_REJECTED
    if (rejectRemote(group)) return MUTATION_REJECTED

    return applyLocalStatus(group, host, enabled)
  }

  // A subscription owns its address and domain. Match the exact mapping before
  // changing its local enabled flag, since a refresh may have replaced the row.
  async function setSubscriptionOverride(
    groupName: string,
    domain: string,
    ip: string,
    enabled: boolean
  ): Promise<HostMutationResult> {
    const group = resolveGroup(groupName)
    if (!group || !isRemoteGroup(groupName)) return MUTATION_REJECTED
    const host = group.hosts.find(row => row.domain === domain && row.ip === ip)
    if (!host) return MUTATION_REJECTED
    return applyLocalStatus(group, host, enabled)
  }

  async function applyLocalStatus(
    group: Group,
    host: HostEntry,
    enabled?: boolean
  ): Promise<HostMutationResult> {
    const key = entryKey('status', group, host)
    if (!beginMutation(key)) return MUTATION_REJECTED
    try {
      const hostEntry = locateHost(group, host)
      if (!hostEntry) return MUTATION_REJECTED

      const isEnabled = enabled ?? !hostEntry.disabled
      const wasDisabled = hostEntry.disabled
      updateHostEntryStatus(hostEntry, isEnabled)
      try {
        await debouncedUpdateHosts()
        updateGlobalSwitchState(groups.value)
        notify(isEnabled ? '条目已启用' : '条目已禁用', isEnabled ? 'success' : 'info')
        return { ok: true, host: hostEntry }
      } catch (error) {
        console.error('更新状态失败', error)
        notify(`更新状态失败: ${(error as Error).message}`, 'error')
        hostEntry.disabled = wasDisabled
        return MUTATION_REJECTED
      }
    } finally {
      endMutation(key)
    }
  }

  async function confirmDeleteHost(
    host: HostEntry,
    groupName?: string
  ): Promise<HostMutationResult> {
    const group = resolveGroup(groupName)
    if (!group) return MUTATION_REJECTED
    if (rejectRemote(group)) return MUTATION_REJECTED

    const key = entryKey('delete', group, host)
    if (!beginMutation(key)) return MUTATION_REJECTED
    try {
      const hostEntry = locateHost(group, host)
      const hostIndex = hostEntry ? group.hosts.indexOf(hostEntry) : -1
      if (!hostEntry || hostIndex === -1) return MUTATION_REJECTED

      group.hosts.splice(hostIndex, 1)
      // 分组被删空时整组移除；记下位置与选中项，失败时原样放回
      const groupIndex = groups.value.indexOf(group)
      const groupRemoved = group.hosts.length === 0
      const wasSelected = selectedGroup.value === group.name
      if (groupRemoved) {
        groups.value.splice(groupIndex, 1)
        selectedGroup.value = groups.value[0]?.name ?? ''
      }
      try {
        await debouncedUpdateHosts()
      } catch (error) {
        console.error('删除条目失败', error)
        notify(`删除失败: ${(error as Error).message}`, 'error')
        group.hosts.splice(hostIndex, 0, hostEntry)
        if (groupRemoved) {
          groups.value.splice(Math.min(groupIndex, groups.value.length), 0, group)
          if (wasSelected) selectedGroup.value = group.name
        }
        return MUTATION_REJECTED
      }

      updateGlobalSwitchState(groups.value)
      notify('条目已删除', 'info')
      return { ok: true, host: hostEntry }
    } finally {
      endMutation(key)
    }
  }

  /** 删除整个分组；同时解除其远程数据源订阅，否则下次自动同步会把它重新建出来 */
  async function deleteGroup(name: string) {
    const index = groups.value.findIndex((g: Group) => g.name === name)
    if (index === -1) {
      notify('分组不存在', 'error')
      return
    }

    const wasSelected = selectedGroup.value === name
    const [removed] = groups.value.splice(index, 1)
    if (wasSelected) {
      selectedGroup.value = groups.value[0]?.name ?? ''
    }
    updateGlobalSwitchState(groups.value)

    try {
      await debouncedUpdateHosts()
    } catch (error) {
      // 写 hosts 失败就恢复分组，避免界面和文件不一致
      groups.value.splice(index, 0, removed)
      if (wasSelected) selectedGroup.value = name
      updateGlobalSwitchState(groups.value)
      notify(`删除分组失败: ${(error as Error).message}`, 'error')
      return
    }

    if (remoteSources.value.some((s: HostsSource) => s.name === name)) {
      try {
        remoteSources.value = await removeHostsSource(name)
      } catch (error) {
        console.error('移除远程数据源失败:', error)
      }
    }

    notify(`分组「${name}」已删除`, 'success')
  }

  async function renameGroup(oldName: string, newName: string) {
    const trimmed = newName.trim()
    if (!trimmed) {
      notify('分组名称不能为空', 'error')
      return
    }

    if (oldName === trimmed) {
      return
    }

    const existing = groups.value.find((g: Group) => g.name === trimmed)
    if (existing) {
      notify('已存在同名分组', 'error')
      return
    }

    const group = groups.value.find((g: Group) => g.name === oldName)
    if (!group) {
      notify('未找到对应分组', 'error')
      return
    }

    const previousName = group.name
    group.name = trimmed

    if (selectedGroup.value === oldName) {
      selectedGroup.value = trimmed
    }

    try {
      await debouncedUpdateHosts()
      const result = await readSystemHosts()
      if (Array.isArray(result) && result.length > 0) {
        groups.value = result
        const target = result.find((g: Group) => g.name === trimmed)
        if (target) {
          selectedGroup.value = target.name
        } else {
          selectedGroup.value = result[0].name
        }
        updateGlobalSwitchState(result)
      }
      // 远程数据源跟随分组重命名（保存新名 + 移除旧名）
      const source = remoteSources.value.find((s: HostsSource) => s.name === oldName)
      if (source) {
        try {
          remoteSources.value = await saveHostsSource({ ...source, name: trimmed })
          remoteSources.value = await removeHostsSource(oldName)
        } catch (sourceError) {
          console.error('更新远程数据源名称失败:', sourceError)
        }
      }
      notify('分组重命名成功', 'success')
    } catch (error) {
      console.error('重命名分组失败', error)
      notify(`重命名失败: ${(error as Error).message}`, 'error')
      group.name = previousName
      if (selectedGroup.value === trimmed) {
        selectedGroup.value = previousName
      }
    }
  }

  return {
    // State
    groups,
    selectedGroup,
    hostsResolveSwitch,
    loading,
    currentGroup,
    remoteSources,
    syncing,
    syncingSource,

    // Actions
    isRemoteGroup,
    loadSystemHosts,
    handleHostsSwitch,
    initializeDefaultConfig,
    addGroup,
    addHost,
    editHost,
    updateHostStatus,
    setSubscriptionOverride,
    confirmDeleteHost,
    deleteGroup,
    renameGroup,
    refreshSource,
    syncRemoteSources,
  }
}
