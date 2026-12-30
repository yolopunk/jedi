const assert = require('node:assert/strict')
const fs = require('node:fs')
const ts = require('typescript')
const source = fs.readFileSync(require.resolve('../src/composables/useScreenshotHotkey.ts'), 'utf8')
const code = ts.transpile(source, { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 })

function fixture(current, saved, bind) {
  const writes = []
  const calls = []
  const view = {}
  const deps = {
    vue: require('vue'),
    '@/api/screenshot': {
      getCaptureHotkey: async () => current,
      setCaptureHotkey: async key => {
        calls.push(key)
        await bind(key)
        current = key
      },
    },
    '@/composables/useStorage': {
      useStorage: () => ({
        getItem: async () => saved,
        setItem: async (_, value) => writes.push(value),
      }),
    },
  }
  new Function('exports', 'require', code)(view, name => deps[name])
  return { ...view.useScreenshotHotkey(), writes, calls }
}

async function test() {
  for (const previous of ['F1', '']) {
    const state = fixture(previous, 'Ctrl+F3', () => { throw Error('occupied') })
    await state.initScreenshotHotkey()
    assert.equal(state.hotkey.value, previous)
    assert.match(state.hotkeyError.value, /occupied/)
    assert.deepEqual(state.writes, [])
    assert.equal(state.hotkeyBusy.value, false)
  }
  let resolve
  const slow = new Promise(done => { resolve = done })
  const state = fixture('F1', slow, () => {})
  const opening = state.initScreenshotHotkey()
  assert.equal(await state.applyHotkey('Ctrl+Alt+S'), true)
  resolve('F2')
  await opening
  assert.equal(state.hotkey.value, 'Ctrl+Alt+S')
  assert.deepEqual(state.calls, ['Ctrl+Alt+S'])
  assert.deepEqual(state.writes, ['Ctrl+Alt+S'])

  const pending = new Promise(done => { resolve = done })
  const busy = fixture('F1', 'F1', () => pending)
  await busy.initScreenshotHotkey()
  const first = busy.applyHotkey('F2')
  assert.equal(await busy.applyHotkey('F4'), false)
  assert.equal(busy.hotkeyBusy.value, true)
  resolve()
  assert.equal(await first, true)
  assert.deepEqual(busy.writes, ['F2'])
  console.log('PASS actual binding, rejected shortcut, delayed startup and concurrent capture bindings')
}
const timeout = setTimeout(() => { throw Error('hotkey operation stalled') }, 5000)
test().finally(() => clearTimeout(timeout)).catch(error => {
  console.error(error)
  process.exitCode = 1
})
