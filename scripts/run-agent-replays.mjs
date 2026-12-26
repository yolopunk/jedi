import { readdirSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'

const dir = fileURLToPath(new URL('.', import.meta.url))
const replays = readdirSync(dir).filter(name => /-replay\.(?:cjs|ts)$/.test(name)).sort()
if (!replays.length) throw new Error('No agent replay tests found')
for (const name of replays) {
  console.log('\n--- ' + name)
  const result = spawnSync(process.execPath, [join(dir, name)], { stdio: 'inherit' })
  if (result.error) throw result.error
  if (result.status !== 0) process.exit(result.status ?? 1)
}
console.log(`Passed ${replays.length} replay suites.`)
