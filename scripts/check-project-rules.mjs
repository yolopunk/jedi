import { readFileSync, readdirSync, existsSync } from 'node:fs'
import { resolve, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'
import { parse } from 'vue/compiler-sfc'

const root = fileURLToPath(new URL('../', import.meta.url))
const read = (base, file) => readFileSync(resolve(base, file), 'utf8')
const slash = value => value.split(sep).join('/')
function files(base, dir) {
  if (!existsSync(resolve(base, dir))) return []
  return readdirSync(resolve(base, dir), { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name)).flatMap(entry => {
    const name = slash(relative(base, resolve(base, dir, entry.name)))
    return entry.isDirectory() ? files(base, name) : entry.isFile() ? [name] : []
  })
}
const values = node => {
  const result = []
  function visit(n) { result.push(n); ts.forEachChild(n, visit) }
  visit(node)
  return result
}
function source(text, name) {
  return ts.createSourceFile(name + '.ts', text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS)
}
const string = n => n && ts.isStringLiteralLike(n) ? n.text : undefined
const propName = n => n && (ts.isIdentifier(n) || ts.isStringLiteralLike(n) || ts.isNumericLiteral(n)) ? n.text : undefined
const nativeCore = '@tauri-apps/api/core'
const allowedNative = /^(src\/api\/|src\/agent\/hub\/drivers\/|src\/agent\/tools\/)/
const uiText = text => /[\p{Script=Han}]|[A-Za-z]{2,}/u.test(text.trim().replace(/\s+/g, ' '))

export function inspectFrontend(file, text, registered) {
  const errors = []
  const add = (rule, detail) => errors.push({ rule, file, detail })
  let scripts = [{ content: text, lang: 'ts' }]
  if (file.endsWith('.vue')) {
    const parsed = parse(text, { filename: file })
    for (const error of parsed.errors) add('vue-parse', String(error))
    const { descriptor: d } = parsed
    scripts = [d.script, d.scriptSetup].filter(Boolean)
    if (!d.scriptSetup || d.scriptSetup.lang !== 'ts') add('vue-setup', 'Use <script setup lang="ts">')
    if (file.startsWith('src/components/')) {
      if (!/^[A-Z][A-Za-z0-9]*\.vue$/.test(file.split('/').at(-1))) add('component-name', 'Component filename must use PascalCase')
      if (d.styles.some(style => !style.scoped && !style.module)) add('component-style', 'Component stylesheet must be scoped or a CSS module')
    }
    // Only literal template UI text, not code, comments, dynamic data or translations.
    // The reviewed baseline records brands, symbols and old literals individually.
    function visitTemplate(n) {
      if (n.type === 2 && uiText(n.content)) add('ui-literal', n.content.trim().replace(/\s+/g, ' '))
      for (const p of n.props ?? []) {
        if (p.type === 6 && ['title','label','placeholder','aria-label','alt','text','hint'].includes(p.name) && p.value && uiText(p.value.content)) {
          add('ui-literal', p.name + '=' + p.value.content.trim().replace(/\s+/g, ' '))
        }
      }
      for (const child of n.children ?? []) visitTemplate(child)
    }
    if (d.template?.ast) visitTemplate(d.template.ast)
  }
  if (file.startsWith('src/composables/') && file.endsWith('.ts') && !/^use[A-Z][A-Za-z0-9]*\.ts$/.test(file.split('/').at(-1))) {
    add('composable-name', 'Composable filename must use usePascalCase.ts')
  }
  for (const script of scripts) {
    const ast = source(script.content, file)
    const invokeBindings = new Set()
    const coreNamespaces = new Set()
    for (const n of ast.statements.filter(ts.isImportDeclaration)) {
      if (string(n.moduleSpecifier) !== nativeCore || n.importClause?.isTypeOnly) continue
      const named = n.importClause?.namedBindings
      if (named && ts.isNamespaceImport(named)) coreNamespaces.add(named.name.text)
      if (named && ts.isNamedImports(named)) for (const e of named.elements) {
        if (!e.isTypeOnly && (e.propertyName ?? e.name).text === 'invoke') invokeBindings.add(e.name.text)
      }
    }
    // Check imports (including aliases, namespace and dynamic imports), not strings in comments.
    for (const n of values(ast)) {
      if (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) {
        if (string(n.moduleSpecifier) !== nativeCore) continue
        const clause = n.importClause
        if (clause?.isTypeOnly || n.isTypeOnly) continue
        const named = clause?.namedBindings ?? n.exportClause
        const importsInvoke = !named || ts.isNamespaceImport(named) || !ts.isNamedImports(named) && !ts.isNamedExports(named)
          || named.elements.some(e => !e.isTypeOnly && (e.propertyName ?? e.name).text === 'invoke')
        if (importsInvoke && !allowedNative.test(file)) add('native-boundary', 'invoke from ' + nativeCore)
      }
      if (ts.isCallExpression(n)) {
        const called = n.expression
        const directInvoke = ts.isIdentifier(called) && invokeBindings.has(called.text)
          || ts.isPropertyAccessExpression(called) && ts.isIdentifier(called.expression)
          && coreNamespaces.has(called.expression.text) && called.name.text === 'invoke'
        if (directInvoke) {
          const command = string(n.arguments[0])
          if (!allowedNative.test(file)) add('native-call', command ?? 'dynamic command')
          if (command && registered && !registered.has(command)) add('native-command', command)
        }
        const dynamic = called.kind === ts.SyntaxKind.ImportKeyword || ts.isIdentifier(called) && called.text === 'require'
        if (dynamic && string(n.arguments[0]) === nativeCore && !allowedNative.test(file)) add('native-boundary', 'dynamic access to ' + nativeCore)
      }
      if (file.startsWith('src/composables/') && ts.isFunctionDeclaration(n) && n.modifiers?.some(m => m.kind === ts.SyntaxKind.ExportKeyword) && n.name && !/^use[A-Z]/.test(n.name.text)) {
        add('composable-export', n.name.text)
      }
    }
    if (file.startsWith('src/components/') && file.endsWith('.vue')) {
      const calls = values(ast).filter(n => ts.isCallExpression(n) && ts.isIdentifier(n.expression))
      const declared = calls.some(n => n.expression.text === 'defineEmits')
      if (!declared && /\$emit\s*\(/.test(text)) add('component-event', 'Declare emitted events with defineEmits')
    }
  }
  return errors
}

// Static locale parser: no evaluation of imported TypeScript. This repository's
// locales are literal objects with one relative imported subtree (agents).
export function localeKeys(base, file, prefix = '', ancestry = new Set()) {
  if (ancestry.has(file)) throw new Error('Cyclic locale import: ' + file)
  const ast = source(read(base, file), file)
  const imports = new Map()
  for (const n of ast.statements) if (ts.isImportDeclaration(n) && n.importClause?.name) {
    const spec = string(n.moduleSpecifier)
    if (spec?.startsWith('./')) imports.set(n.importClause.name.text, slash(relative(base, resolve(base, file, '..', spec + (spec.endsWith('.ts') ? '' : '.ts')))))
  }
  const exp = ast.statements.find(ts.isExportAssignment)
  const map = new Map()
  function walk(node, path) {
    if (ts.isObjectLiteralExpression(node)) {
      for (const p of node.properties) {
        const name = propName(p.name)
        if (name === undefined) throw new Error('Unsupported locale property in ' + file)
        const next = path ? path + '.' + name : name
        if (ts.isPropertyAssignment(p)) walk(p.initializer, next)
        else if (ts.isShorthandPropertyAssignment(p) && imports.has(name)) {
          for (const [k,v] of localeKeys(base, imports.get(name), next, new Set([...ancestry, file]))) put(k,v)
        } else throw new Error('Unsupported locale property: ' + next)
      }
    } else if (ts.isStringLiteralLike(node)) put(path,node.text)
    else throw new Error('Expected literal translation: ' + path)
  }
  function put(key, value) {
    if (map.has(key)) throw new Error('Duplicate locale key: ' + key)
    map.set(key,value)
  }
  if (!exp) throw new Error('Missing locale default export: ' + file)
  walk(exp.expression,prefix)
  return map
}
export function compareLocales(a,b) {
  const errors = []
  const placeholders = text => (text.match(/\{[\w]+\}/g) ?? []).sort().join(',')
  for (const [k,v] of a) {
    if (!b.has(k)) errors.push('Missing zh key: ' + k)
    else if (placeholders(v) !== placeholders(b.get(k))) errors.push('Interpolation placeholders differ: ' + k)
  }
  for (const k of b.keys()) if (!a.has(k)) errors.push('Missing en key: ' + k)
  return errors
}

// Source-level check of the project's current #[tauri::command] declarations
// and flat generate_handler! list. Rust compilation remains the authority for
// actual macro expansion, conditional compilation and type correctness.
export function commandNames(text) {
  return [...text.matchAll(/^\s*#\[tauri::command(?:\([^\n]*\))?\]\s*(?:#\[[^\n]+\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/gm)].map(m => m[1])
}
export function registeredNames(text) {
  const body = text.match(/tauri::generate_handler!\s*\[([\s\S]*?)\]/)?.[1]
  if (!body) throw new Error('Missing generate_handler! list')
  return body.replace(/\/\/[^\n]*/g,'').split(',').map(s => s.trim()).filter(Boolean).map(s => s.split('::').at(-1))
}
export function compareCommands(commands, registered) {
  const errors = []
  for (const name of new Set(commands)) if (!registered.includes(name)) errors.push('Unregistered command: ' + name)
  for (const name of new Set(registered)) if (!commands.includes(name)) errors.push('Unknown registered command: ' + name)
  for (const name of new Set(registered)) if (registered.filter(n => n === name).length > 1) errors.push('Duplicate registration: ' + name)
  return errors
}
export function compareVersions(versions) {
  return versions.some(v => !/^\d+\.\d+\.\d+$/.test(v ?? '')) || new Set(versions).size !== 1 ? ['Version mismatch: ' + versions.join(' / ')] : []
}

export function inspectProject(base = root) {
  const errors = []
  const add = (rule,file,detail) => errors.push({rule,file,detail})
  const registered = registeredNames(read(base,'src-tauri/src/main.rs'))
  for (const file of files(base,'src').filter(f => /\.(ts|vue)$/.test(f) && !f.endsWith('.d.ts'))) errors.push(...inspectFrontend(file,read(base,file),new Set(registered)))
  const en = localeKeys(base,'src/i18n/locales/en.ts'), zh = localeKeys(base,'src/i18n/locales/zh.ts')
  for (const error of compareLocales(en,zh)) add('locale-contract','src/i18n/locales',error)
  const commands = files(base,'src-tauri/src').filter(f => f.endsWith('.rs')).flatMap(f => commandNames(read(base,f)))
  for (const error of compareCommands(commands,registered)) add('tauri-registration','src-tauri/src/main.rs',error)
  const version = JSON.parse(read(base,'package.json')).version
  const cargoVersion = read(base,'src-tauri/Cargo.toml').match(/^version\s*=\s*"([^"]+)"/m)?.[1]
  const cargoLock = read(base,'src-tauri/Cargo.lock').match(/^name = "Jedi"\s*\nversion = "([^"]+)"/m)?.[1]
  const tauriVersion = JSON.parse(read(base,'src-tauri/tauri.conf.json')).version
  for (const error of compareVersions([version,tauriVersion,cargoVersion,cargoLock])) add('release-version','package.json',error)
  for (const file of ['package-lock.json','npm-shrinkwrap.json','yarn.lock','bun.lock','bun.lockb']) if (existsSync(resolve(base,file))) add('package-manager',file,'Only pnpm lockfile is supported')
  if (!existsSync(resolve(base,'pnpm-lock.yaml'))) add('package-manager','pnpm-lock.yaml','Missing pnpm lockfile')
  return errors
}
export function excessDiagnostics(errors, exceptions) {
  const remaining = new Map()
  for (const entry of exceptions) {
    const {rule,file,detail,count,reason} = entry
    if (!reason || !Number.isInteger(count) || count < 1) throw new Error('Invalid reviewed exception: ' + file)
    const key = JSON.stringify([rule,file,detail])
    if (remaining.has(key)) throw new Error('Duplicate reviewed exception: ' + key)
    remaining.set(key,count)
  }
  const excess = []
  for (const e of errors) {
    const key = JSON.stringify([e.rule,e.file,e.detail])
    const count = remaining.get(key) ?? 0
    if (count > 0) remaining.set(key,count-1)
    else excess.push(e)
  }
  return { excess, stale: [...remaining].filter(([,count]) => count > 0) }
}
export function baselineGrowth(previous, current) {
  const old = new Map(previous.map(e => [JSON.stringify([e.rule,e.file,e.detail]),e.count]))
  return current.filter(e => e.count > (old.get(JSON.stringify([e.rule,e.file,e.detail])) ?? 0))
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const errors = inspectProject()
  const exceptions = JSON.parse(read(root,'scripts/project-rule-exceptions.json'))
  const {excess,stale} = excessDiagnostics(errors,exceptions)
  const baseIndex = process.argv.indexOf('--baseline')
  const growth = baseIndex === -1 ? [] : baselineGrowth(JSON.parse(readFileSync(process.argv[baseIndex + 1],'utf8')),exceptions)
  for (const e of growth) console.error(`[baseline-growth] ${e.file}: ${e.rule} ${e.detail}`)
  for (const e of excess) console.error(`[${e.rule}] ${e.file}: ${e.detail}`)
  for (const [key,count] of stale) console.error(`[stale-exception] Remove or reduce ${key} by ${count}`)
  if (excess.length || stale.length || growth.length) process.exitCode = 1
  else console.log(`Project rules passed (${errors.length} existing reviewed occurrences).`)
}
