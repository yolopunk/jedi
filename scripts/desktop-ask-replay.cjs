const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const vm = require('node:vm')
const api = {}
const code = ts.transpileModule(fs.readFileSync('src/agent/desktopAsk.ts', 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
}).outputText
const routes = []
vm.compileFunction(code, ['exports', 'require'])(api, name => {
  if (name === 'vue') return require('vue')
  if (name === '@/router') return { default: { currentRoute: { value: { path: '/' } }, push: path => routes.push(path) } }
  if (name === '@/composables/useStorage') return {}
  throw Error(name)
})
api.projectDir.value = 'C:/unrelated'
const ask = { title: 'demo', text: 'OCR excerpt', imagePath: 'fixture.png' }
for (const image of [true, false]) {
  for (const excerpt of [true, false]) {
    api.openAsk(ask)
    assert.equal(api.consumeDesktopPrompt(), undefined)
    assert.equal(api.sendAsk(' ', { image, excerpt }), false)
    assert.equal(api.sendAsk('why?', { image, excerpt }), true)
    assert.deepEqual(api.consumeDesktopPrompt(), {
      text: excerpt ? 'why?\n\nOCR excerpt' : 'why?',
      ...(image ? { imagePath: ask.imagePath } : {})
    })
    assert.equal(api.consumeDesktopPrompt(), undefined)
  }
}
api.openAsk(ask)
api.dismissAsk()
assert.equal(api.sendAsk('why?', { image: true, excerpt: true }), false)
assert.equal(api.consumeDesktopPrompt(), undefined)
const first = { text:'first', workspace:'C:/one', originSessionId:'one' }
const second = { text:'second', imagePath:'two.png', originSessionId:'two' }
api.stageDesktopPrompt(first)
api.stageDesktopPrompt(second)
assert.deepEqual(api.consumeDesktopPrompt(), first)
assert.deepEqual(api.consumeDesktopPrompt(), second)
assert.equal(api.consumeDesktopPrompt(), undefined)
async function checkWorkspaceRestore(choice) {
  const state = {}
  let complete
  let reads = 0
  const storage = {
    getItem: () => {
      reads++
      return new Promise(resolve => { complete = resolve })
    },
    setItem: async () => {}
  }
  vm.compileFunction(code, ['exports', 'require'])(state, name => {
    if (name === 'vue') return require('vue')
    if (name === '@/composables/useStorage') return { useStorage: () => storage }
    throw Error(name)
  })
  const first = state.initProjectWorkspace()
  let resolved = false
  const second = state.initProjectWorkspace().then(() => { resolved = true })
  await Promise.resolve()
  const early = resolved
  if (choice !== undefined) state.setProjectDir(choice)
  complete('C:/previous')
  await Promise.all([first, second])
  assert.equal(state.projectDir.value, choice === undefined ? 'C:/previous' : choice)
  assert.equal(early, false)
  assert.equal(reads, 1)
}
setImmediate(async () => {
  for (const choice of ['C:/current', null, undefined]) await checkWorkspaceRestore(choice)
  assert.equal(routes.filter(path => path.endsWith('compose=1')).length, 4)
  console.log('PASS desktop question context selection, isolation and cancellation')
})
