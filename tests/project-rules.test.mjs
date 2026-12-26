import test from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  inspectFrontend, localeKeys, compareLocales, commandNames, registeredNames,
  compareCommands, compareVersions, excessDiagnostics, baselineGrowth,
} from '../scripts/check-project-rules.mjs'

const rules = (file, text, registered) => inspectFrontend(file,text,registered).map(d=>d.rule)
test('native boundary detects aliases, dynamic access and extra calls; convertFileSrc stays allowed', () => {
  const vue = script => '<template><div /></template><script setup lang="ts">' + script + '</script>'
  assert.deepEqual(rules('src/views/X.vue',vue("import { convertFileSrc } from '@tauri-apps/api/core'")),[])
  assert.deepEqual(rules('src/stores/x.ts',"import { invoke as call } from '@tauri-apps/api/core'; call('a')",new Set(['a'])),['native-boundary','native-call'])
  assert.deepEqual(rules('src/stores/x.ts',"import * as core from '@tauri-apps/api/core'; core.invoke('missing')",new Set()),['native-boundary','native-call','native-command'])
  assert.deepEqual(rules('src/stores/x.ts',"await import('@tauri-apps/api/core')"),['native-boundary'])
  assert.deepEqual(rules('src/api/x.ts',"import { invoke } from '@tauri-apps/api/core'; invoke('valid')",new Set(['valid'])),[])
  assert.deepEqual(rules('src/agent/hub/drivers/x.ts',"import { invoke } from '@tauri-apps/api/core'; invoke('valid')",new Set(['valid'])),[])
  assert.deepEqual(rules('src/stores/x.ts',"// import { invoke } from '@tauri-apps/api/core'"),[])
})
test('Vue checks naming, setup, CSS and static user strings',()=>{
  let bad = '<template><button title="新增">Save</button></template><script>export default {}</script><style>button{color:red}</style>'
  let found = rules('src/components/new-button.vue',bad)
  for(const rule of ['component-name','vue-setup','component-style','ui-literal']) assert.ok(found.includes(rule))
  assert.deepEqual(rules('src/components/NewButton.vue','<template><button :title="t(\'x\')">{{t(\'x\')}}</button></template><script setup lang="ts">const t=(v:string)=>v</script><style scoped>button{color:red}</style>'),[])
  assert.ok(rules('src/composables/use-test.ts','export function wrong() {}').includes('composable-name'))
  assert.ok(rules('src/composables/useTest.ts','export function wrong() {}').includes('composable-export'))
  assert.ok(rules('src/components/NewButton.vue', '<template><button @click="$emit(\'go\')"/></template><script setup lang="ts">const x=1</script>').includes('component-event'))
})
test('locale contracts: static nested import, missing/extra keys, interpolation and duplicates',()=>{
  const root=mkdtempSync(join(tmpdir(),'jedi-rule-test-'))
  try {
    mkdirSync(join(root,'locale'))
    writeFileSync(join(root,'locale','en.ts'),"import agents from './agents'; export default { agents, label: 'Hello {user}' }")
    writeFileSync(join(root,'locale','agents.ts'),"export default { title: 'Agents' }")
    const en=localeKeys(root,'locale/en.ts')
    assert.deepEqual([...en],[['agents.title','Agents'],['label','Hello {user}']])
    assert.deepEqual(compareLocales(en,new Map([['label','Hi {name}'],['other','Other']])),['Missing zh key: agents.title','Interpolation placeholders differ: label','Missing en key: other'])
    writeFileSync(join(root,'locale','bad.ts'),"export default { a: '1', a: '2' }")
    assert.throws(()=>localeKeys(root,'locale/bad.ts'),/Duplicate/)
  } finally { rmSync(root,{recursive:true,force:true}) }
})
test('command registration and synchronized release versions',()=>{
  const commands=commandNames('#[tauri::command(rename_all = "camelCase")]\npub async fn a() {}\n#[tauri::command]\npub fn b() {}')
  assert.deepEqual(commands,['a','b'])
  assert.deepEqual(registeredNames('tauri::generate_handler![\n a, // comment\n api::b,\n]'),['a','b'])
  assert.deepEqual(compareCommands(commands,['a','a','c']),['Unregistered command: b','Unknown registered command: c','Duplicate registration: a'])
  assert.deepEqual(compareVersions(['1.2.3','1.2.3','1.2.3','1.2.3']),[])
  assert.equal(compareVersions(['1.2.3','1.2.4','1.2.3','1.2.3']).length,1)
  assert.equal(compareVersions(['1.2','1.2']).length,1)
})
test('legacy baseline is exact and cannot silently grow; obsolete entries fail',()=>{
  const d={rule:'native-call',file:'src/stores/a.ts',detail:'a'}
  const allowed=[{...d,count:1,reason:'legacy'}]
  assert.deepEqual(excessDiagnostics([d],allowed),{excess:[],stale:[]})
  assert.deepEqual(excessDiagnostics([d,d],allowed).excess,[d])
  assert.equal(excessDiagnostics([],allowed).stale.length,1)
  assert.deepEqual(excessDiagnostics([{...d,detail:'b'}],allowed).excess,[{...d,detail:'b'}])
  assert.throws(()=>excessDiagnostics([], [{...d,count:1}]),/Invalid/)
  assert.deepEqual(baselineGrowth(allowed,[{...allowed[0],count:2}]),[{...allowed[0],count:2}])
  assert.deepEqual(baselineGrowth(allowed,[]),[])
})
