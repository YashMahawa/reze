import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, rmSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'

test('private file matches stdin digest, normal update preserves it and reset rotates it',
  { skip: process.platform === 'win32' }, () => {
    const home = mkdtempSync(join(tmpdir(), 'reze-test-'))
    try {
      // Only this stub is on PATH. Never invoke the real CLI.
      writeFileSync(join(home, 'npx'), `#!/bin/sh
case "$3 $4" in
  "deploy ") echo https://test.example.workers.dev ;;
  "secret list") if [ -f binding ]; then echo '[{"name":"OWNER_SETUP"}]'; else echo '[]'; fi ;;
  "secret put") [ "$5" = OWNER_SETUP ] && /bin/cat > binding ;;
  *) exit 1 ;;
esac`, { mode: 0o700 })
      const run = (...args) => {
        const result = spawnSync(process.execPath, [fileURLToPath(new URL('./setup.mjs', import.meta.url)), ...args],
          { cwd: home, env: { HOME: home, PATH: home }, encoding: 'utf8' })
        assert.equal(result.status, 0)
        return result.stdout
      }
      const output = run()
      const path = output.trim().split('\n').at(-1)
      const file = JSON.parse(readFileSync(path))
      assert.equal(statSync(path).mode & 0o077, 0)
      assert.equal(file.serverOrigin, 'https://test.example.workers.dev')
      assert.equal(file.format, 'reze-owner-setup')
      assert.ok(!output.includes(file.code))
      const binding = () => readFileSync(join(home, 'binding'), 'utf8')
      const first = binding()
      assert.ok(first.startsWith(createHash('sha256').update(file.code).digest('hex') + ':'))
      run()
      assert.ok(binding() === first)
      run('--reset')
      assert.ok(binding() !== first)
    } finally { rmSync(home, { recursive: true, force: true }) }
  })
