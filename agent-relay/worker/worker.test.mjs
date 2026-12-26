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
  assert.deepEqual(claims.map((r) => r.status).sort(), [200, 403])
  const owner = await claims.find((r) => r.ok).json()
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
    deserializeAttachment: () => ({ protocol: 3 }),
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

test('workspace routes, version gate, isolated figures and export chunks', async () => {
  const messages = []
  let protocol = 2
  const ws = {
    readyState: 1,
    deserializeAttachment: () => ({ protocol }),
    send(raw) {
      const request = JSON.parse(raw)
      messages.push(request)
      const result =
        request.action === 'get_figure'
          ? { mime_type: 'image/png', data: 'Zm9v' }
          : request.action === 'export_chunk'
            ? {
                jobId: 'a',
                bytes: 524289,
                offset: 0,
                sha256: 'b'.repeat(64),
                body: Buffer.alloc(524288).toString('base64'),
                nextOffset: 524288,
              }
            : { action: request.action }
      room.webSocketMessage(ws, JSON.stringify({ type: 'reply', requestId: request.requestId, result }))
    },
  }
  const room = new Room({ storage: { sql: { exec() {} } }, getWebSockets: () => [ws] })
  const call = (name, args = {}) =>
    room.call({ name, arguments: args }, [{ connected: true, deviceId: 'one' }])
  assert.match((await call('list_notes')).content[0].text, /Update the Reze app/)
  assert.equal(messages.length, 0)
  protocol = 3
  for (const noteId of ['../x.md', '/x.md', 'dir/../x.md', 'x\\y.md', 'C:/x.md', 'hidden/.secret.md'])
    await assert.rejects(call('open_note', { noteId }))
  for (const filename of ['sub/x.md', '../x.md', 'x.pdf', 'x.md:secret'])
    await assert.rejects(call('create_note', { filename, content: '' }))
  await assert.rejects(call('create_note', { filename: 'x.md', content: 'é'.repeat(33000) }))
  await assert.rejects(call('export_chunk', { jobId: 'a', limit: 524289 }))
  await assert.rejects(call('export', { tabId: 't', format: 'pdf', expectedRevision: 'stale' }))
  await assert.rejects(call('get_figure', { tabId: 't', figureId: 'diagram:1' }))
  assert.equal(messages.length, 0)
  const tab = { tabId: 't', expectedRevision: 'a'.repeat(64) }
  for (const [name, args] of [
    ['list_notes', { offset: 20 }],
    ['search_notes', { query: 'test' }],
    ['create_note', { filename: 'new.md', content: '# New' }],
    ['open_note', { noteId: 'sub/n.md' }],
    ['list_figures', { tabId: 't' }],
    ['export', { ...tab, format: 'pdf' }],
    ['job_status', { jobId: 'a' }],
  ]) {
    const response = await call(name, args)
    assert.equal(JSON.parse(response.content[0].text).action, name)
    for (const [key, value] of Object.entries(args)) assert.equal(messages.at(-1)[key], value)
  }
  const image = await call('get_figure', { ...tab, figureId: 'diagram:5' })
  assert.deepEqual(image.content, [{ type: 'image', data: 'Zm9v', mimeType: 'image/png' }])
  await assert.rejects(call('export_chunk', { jobId: 'wrong' }))
  await assert.rejects(call('export_chunk', { jobId: 'a', offset: 1 }))
  await assert.rejects(call('export_chunk', { jobId: 'a', limit: 1 }))
  const chunk = await call('export_chunk', { jobId: 'a', offset: 0, limit: 524288 })
  assert.equal(Buffer.from(JSON.parse(chunk.content[0].text).body, 'base64').length, 524288)
})
