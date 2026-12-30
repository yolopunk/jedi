const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')

const source = fs.readFileSync('src/composables/usePodcastLater.ts', 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
}).outputText

function boot(storage) {
  const api = {}
  vm.compileFunction(code, ['exports', 'require'])(api, id =>
    id === '@/composables/useStorage' ? { useStorage: () => storage } : require(id)
  )
  return api.usePodcastLater()
}

async function check() {
  let resume
  let reads = 0
  const writes = []
  const storage = {
    getItem: () => {
      reads++
      return new Promise(resolve => { resume = resolve })
    },
    setItem: async (key, value) => {
      assert.equal(key, 'podcastLaterList')
      writes.push(JSON.parse(JSON.stringify(value)))
    },
  }
  const later = boot(storage)
  let finished = false
  const pending = later.load().then(() => { finished = true })
  await Promise.resolve()
  assert.equal(finished, false, 'all callers must wait for the first read')
  assert.equal(reads, 1)
  const episode = { id: 'b', title: 'Same', audio_url: 'https://example.invalid/b' }
  assert.equal(later.toggle(episode), false)
  assert.equal(writes.length, 0)
  const saved = { key: 'id:a', id: 'a', title: 'Same', audioUrl: 'https://example.invalid/a', savedAt: 1 }
  resume([saved, saved, null])
  await pending
  assert.equal(later.ready.value, true)
  assert.equal(later.entries.value.length, 1)
  assert.equal(writes.length, 0)
  assert.equal(later.toggle(episode), true)
  assert.equal(writes.length, 1, 'enqueue the change without a timer')
  const cold = boot({ ...storage, getItem: async () => writes.at(-1) })
  await cold.load()
  assert.deepEqual(cold.entries.value.map(row => row.id), ['b', 'a'])
  assert.equal(cold.toggle({ ...episode, audio_url: 'https://example.invalid/new' }), false)
  assert.deepEqual(writes.at(-1).map(row => row.id), ['a'])
  console.log('PASS later startup, immediate save, cold reload, same title and changed URL')
}
check().catch(error => {
  console.error(error)
  process.exitCode = 1
})
