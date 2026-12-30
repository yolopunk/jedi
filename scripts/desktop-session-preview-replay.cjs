const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const api = {}
const code = ts.transpileModule(fs.readFileSync('src/components/personal/activity.ts', 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true }
}).outputText
vm.compileFunction(code, ['exports', 'require'])(api, name => {
  if (name === '@/api/personalTasks') return {}
  if (name === 'markdown-it') return require(name)
  throw Error(name)
})
const now = new Date(2026, 11, 30, 9, 12).getTime()
const due = now / 1000 - 600
assert.equal(api.runTime({due}), now - 600000)
assert.equal(api.runTime({due, finishedAt: now / 1000}), now)
assert.equal(api.planTime({nextDue: null}), 0)
assert.equal(api.planTime({nextDue: due}), now - 600000)
assert.equal(api.formatItemTime(api.runTime({due}), now).text, '09:02')
assert.ok(api.runTime({due}) > api.sessionTime({updated_at: new Date(now - 700000).toISOString()}))
const preview = content => api.sessionSnippet({messages:[{ role:'assistant', content }]})
const report = preview('**同步完成**\n\n[详情](https://example.test)\n\n| 域名 | 地址 |\n| --- | --- |\n| abc.test | 127.0.0.1 |')
assert.equal(report.detail, '同步完成 详情')
assert.ok(report.searchable.includes('127.0.0.1'))
assert.ok(report.searchable.includes('https://example.test'))
assert.equal(preview('| A | B |\n| - | - |\n| 1 | 2 |').detail, 'A B 1 2')
assert.equal(preview([{ text:'**第一段**' }, {text:'第二段'}]).detail, '第一段 第二段')
assert.equal(preview('🚀'.repeat(200)).detail, '🚀'.repeat(160))
const last = api.sessionSnippet({messages:[
  {role:'user', content:'**literal**'},
  {role:'system', content:'internal context'}
]})
assert.deepEqual(last,{detail:'**literal**', searchable:'**literal**'})
console.log('PASS session previews and searchable source')
