// Run from this directory. Never pass setup material in command arguments.
import { createHash, randomBytes } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'

function wrangler(args, input) {
  const result = spawnSync('npx', ['--yes', 'wrangler@4', ...args], {
    shell: process.platform === 'win32',
    encoding: 'utf8', input,
    stdio: [input ? 'pipe' : 'inherit', 'pipe', 'inherit'],
    env: { ...process.env, NO_COLOR: '1' },
  })
  if (result.status !== 0) throw Error('Wrangler failed. Check your Cloudflare login and Worker name.')
  return result.stdout
}
const reset = process.argv[2] === '--reset'
if (process.argv.length !== (reset ? 3 : 2)) throw Error('Usage: node setup.mjs [--reset]')
const deployed = wrangler(['deploy'])
const serverOrigin = deployed.match(/https:\/\/[a-z0-9-]+\.[a-z0-9-]+\.workers\.dev\b/i)?.[0]
if (!serverOrigin) throw Error('Enable the workers.dev address for this Worker and try again.')
const secrets = JSON.parse(wrangler(['secret', 'list']))
if (!reset && secrets.some(s => s.name === 'OWNER_SETUP')) {
  console.log('Updated without changing devices. Use --reset only to invalidate all devices and links.')
} else {
  const code = randomBytes(32).toString('hex')
  const path = join(mkdtempSync(join(homedir(), 'Reze-')), 'Reze-setup.json')
  const digest = createHash('sha256').update(code).digest('hex')
  wrangler(['secret', 'put', 'OWNER_SETUP'], digest + ':' + (Date.now() + 900000))
  writeFileSync(path, JSON.stringify({ format: 'reze-owner-setup', version: 2, serverOrigin, code }),
    { mode: 0o600, flag: 'wx' })
  console.log('Open this private file in Reze within 15 minutes, then delete it.\n' + path)
}
