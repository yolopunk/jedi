import { isTauri } from '@tauri-apps/api/core'
import { Store } from '@tauri-apps/plugin-store'

// Keep one backend per document so a failed open cannot split a session across two stores.
let opening: Promise<Store | null> | undefined

async function openStore(): Promise<Store | null> {
  if (!isTauri()) return null
  try {
    const { ensureJediDir } = await import('@/api/app')
    const directory = await ensureJediDir()
    return await Store.load(`${directory}/settings.json`, { autoSave: true, defaults: {} })
  } catch (error) {
    console.error('初始化存储失败:', error)
    return null
  }
}

function initStore() {
  opening ??= openStore()
  return opening
}

// A pending change is newer than the native entry. Unmarked legacy values are not.
type Change = { op: 'set'; value: unknown } | { op: 'delete' }
const pendingKey = (key: string) => `jedi:pending:${key}`
const queue = new Map<string, Promise<unknown>>()

function ordered<T>(key: string, task: () => Promise<T>) {
  const previous = queue.get(key) ?? Promise.resolve()
  const next = previous.then(task, task)
  queue.set(key, next)
  return next.finally(() => {
    if (queue.get(key) === next) queue.delete(key)
  })
}

async function persist(store: Store, key: string, change: Change) {
  if (change.op === 'delete') await store.delete(key)
  else await store.set(key, change.value)
  await store.save()
  localStorage.removeItem(key)
  localStorage.removeItem(pendingKey(key))
}

async function write(key: string, change: Change) {
  const store = await initStore()
  if (store) {
    try {
      await persist(store, key, change)
      return
    } catch (error) {
      console.error('原生存储写入失败，将在下次读取时重试', error)
    }
  }
  if (isTauri()) localStorage.setItem(pendingKey(key), JSON.stringify(change))
  if (change.op === 'delete') localStorage.removeItem(key)
  else localStorage.setItem(key, JSON.stringify(change.value))
}

async function read<T>(key: string): Promise<T | null> {
  const store = await initStore()
  const pending = isTauri() && localStorage.getItem(pendingKey(key))
  if (pending) {
    const change: Change = JSON.parse(pending)
    if (change.op !== 'delete' && change.op !== 'set') throw new Error('无效的待同步设置')
    if (store) {
      try {
        await persist(store, key, change)
      } catch (error) {
        console.error('设置尚未同步到原生存储', error)
      }
    }
    return change.op === 'delete' ? null : (change.value as T)
  }
  const saved = await store?.get<T>(key)
  if (saved !== undefined) return saved
  const value = localStorage.getItem(key)
  return value === null ? null : JSON.parse(value)
}

export function useStorage() {
  const getItem = <T>(key: string): Promise<T | null> =>
    ordered(key, () => read<T>(key)).catch(error => {
      console.error(`获取存储项 ${key} 失败:`, error)
      return null
    })
  const update = (key: string, change: Change) =>
    ordered(key, () => write(key, change)).catch(error => {
      console.error(`更新存储项 ${key} 失败:`, error)
    })
  const setItem = <T>(key: string, value: T) => update(key, { op: 'set', value })
  const removeItem = (key: string) => update(key, { op: 'delete' })
  return { getItem, setItem, removeItem }
}
