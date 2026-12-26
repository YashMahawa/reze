import { createHash, randomBytes } from 'node:crypto'
const code = randomBytes(32).toString('hex')
const digest = createHash('sha256').update(code).digest('hex')
const binding = digest + ':' + (Date.now() + 900000)
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { DatabaseSync } from 'node:sqlite'
import worker, { Room } from './worker.mjs'

test('one-use invitation, owner permissions, socket routing and persistent removal', async () => {
  const db = new DatabaseSync(':memory:')
  const sockets = new Map()
  const ctx = { storage: { sql: {} }, getWebSockets: (id) => (sockets.has(id) ? [sockets.get(id)] : []) }
  ctx.storage.sql.exec = (q, ...args) => {
    const rows = db.prepare(q).all(...args)
    return { toArray: () => rows }
  }
  let room = new Room(ctx)
  const allow = { limit: () => ({ success: true }) }
  const env = {
    TRAFFIC: allow,
    CREATE: allow,
    ROOMS: { getByName: () => ({ fetch: (req, init) => room.fetch(new Request(req, init)) }) },
  }
  const post = (path, key, data = {}) =>
    worker.fetch(
      new Request('https://example.org/' + path, {
        method: 'POST',
        headers: { Authorization: 'Bearer ' + key, 'Content-Type': 'application/json' },
        body: JSON.stringify(data),
      }),
      env,
    )
  assert.equal((await post('v2/create', code)).status, 403)
  env.OWNER_SETUP = digest + ':' + (Date.now() - 1)
  assert.equal((await post('v2/create', code)).status, 403)
  env.OWNER_SETUP = binding
  assert.equal((await post('v2/create')).status, 403)
  assert.equal((await post('v2/create', randomBytes(32).toString('hex'))).status, 403)
  const claims = await Promise.all([post('v2/create', code), post('v2/create', code)])
  assert.deepEqual(claims.map(r => r.status).sort(), [200, 403])
  const owner = await claims.find(r => r.ok).json()
  const base = 'v2/' + owner.groupId + '/'
  const expired = await (await post(base + 'invite', owner.deviceKey)).json()
  const clock = Date.now
  try {
    const issued = clock()
    Date.now = () => issued + 301000
    assert.equal((await post(base + 'join', '', expired)).status, 403)
  } finally {
    Date.now = clock
  }
  const replaced = await (await post(base + 'invite', owner.deviceKey)).json()
  const invite = await (await post(base + 'invite', owner.deviceKey)).json()
  assert.equal((await post(base + 'join', '', replaced)).status, 403)
  const results = await Promise.all([post(base + 'join', '', invite), post(base + 'join', '', invite)])
  assert.deepEqual(results.map((r) => r.status).sort(), [200, 403])
  const peer = await results.find((r) => r.ok).json()
  assert.equal((await post(base + 'invite', peer.deviceKey)).status, 403)
  const ws = {
    readyState: 1,
    close() {
      this.readyState = 3
    },
    send(raw) {
      const { action, requestId } = JSON.parse(raw)
      room.webSocketMessage(ws, JSON.stringify({ type: 'reply', requestId, result: { action } }))
    },
  }
  sockets.set(peer.deviceId, ws)
  const call = () =>
    post('mcp/' + owner.groupId + '/' + peer.connectorKey, '', {
      jsonrpc: '2.0',
      id: 1,
      method: 'tools/call',
      params: { name: 'list_tabs' },
    })
  assert.match(JSON.stringify(await (await call()).json()), /list_tabs/)
  assert.equal((await post(base + 'remove', owner.deviceKey, peer)).status, 200)
  assert.equal(ws.readyState, 3)
  room = new Room(ctx)
  assert.equal((await call()).status, 403)
  assert.equal((await post(base + 'devices', peer.deviceKey)).status, 403)
  assert.equal((await post(base + 'devices', owner.deviceKey, { x: 'a'.repeat(3000) })).status, 400)
  assert.equal((await post('v2/create', code)).status, 403)
  env.OWNER_SETUP = randomBytes(32).toString('hex') + ':' + (Date.now() + 900000)
  assert.equal((await post(base + 'devices', owner.deviceKey)).status, 404)
  assert.equal((await post('v2/create', code)).status, 403)
})
