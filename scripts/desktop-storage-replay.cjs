const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')

const source = fs.readFileSync(require.resolve('../src/composables/useStorage.ts'), 'utf8')
const code = ts.transpile(source, { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 })
const local = new Map()
const disk = new Map([['mode', 'light'], ['engine', 'old']])
let fail = false

function start(available) {
  const memory = new Map(disk)
  const store = {
    get: async key => memory.get(key),
    set: async (key, value) => memory.set(key, value),
    delete: async key => memory.delete(key),
    async save() {
      if (fail) throw new Error('disk unavailable')
      disk.clear()
      for (const [key, value] of memory) disk.set(key, value)
    },
  }
  const modules = {
    '@tauri-apps/api/core': { isTauri: () => true },
    '@tauri-apps/plugin-store': { Store: { load: async () => store } },
    '@/api/app': { ensureJediDir: async () => {
      if (!available) throw new Error('offline')
      return 'fixture'
    }},
  }
  const exports = {}
  const storage = {
    setItem: (key, value) => local.set(key, value),
    getItem: key => local.get(key) ?? null,
    removeItem: key => local.delete(key),
  }
  new Function('exports', 'require', 'localStorage', 'console', code)(
    exports, name => modules[name], storage, { error() {} }
  )
  return exports.useStorage()
}

async function test() {
  local.set('mode', JSON.stringify('legacy'))
  assert.equal(await start(true).getItem('mode'), 'light')
  const offline = start(false)
  await offline.setItem('mode', 'dark')
  await offline.removeItem('engine')
  assert.equal(disk.get('mode'), 'light')
  assert.equal(disk.get('engine'), 'old')
  fail = true
  const retry = start(true)
  assert.equal(await retry.getItem('mode'), 'dark')
  assert.equal(await retry.getItem('engine'), null)
  assert.equal(disk.get('engine'), 'old')
  fail = false
  const recovered = start(true)
  assert.equal(await recovered.getItem('mode'), 'dark')
  assert.equal(await recovered.getItem('engine'), null)
  assert.equal(disk.has('engine'), false)
  assert.equal(disk.get('mode'), 'dark')
  assert.equal(local.size, 0)
  await offline.setItem('mode', 'system')
  const next = start(true)
  const [read] = await Promise.all([next.getItem('mode'), next.setItem('mode', 'light')])
  assert.equal(read, 'system')
  assert.equal(await start(true).getItem('mode'), 'light')
  assert.equal(local.size, 0)
  console.log('PASS offline preference update, delete, retry and ordered recovery')
}
test().catch(error => {
  console.error(error)
  process.exitCode = 1
})
