import { createHash, randomBytes } from 'node:crypto'
const code = randomBytes(32).toString('hex')
const digest = createHash('sha256').update(code).digest('hex')
const binding = digest + ':' + (Date.now() + 900000)
// Optional integration check. Install miniflare@4 and esbuild
// locally and run with Node 22+. No Cloudflare credentials or network service.
import { Miniflare, Log, LogLevel } from 'miniflare'
import { build } from 'esbuild'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
const config = JSON.parse(readFileSync(new URL('./wrangler.jsonc', import.meta.url)))
const bundle = await build({
  entryPoints: [new URL(config.main, import.meta.url).pathname],
  write: false,
  bundle: true,
  format: 'esm',
  platform: 'node',
})
const mf = new Miniflare({
  bindings: { OWNER_SETUP: binding },
  log: new Log(LogLevel.NONE),
  modules: true,
  script: bundle.outputFiles[0].text,
  compatibilityDate: config.compatibility_date,
  compatibilityFlags: config.compatibility_flags,
  durableObjects: { ROOMS: { className: 'Room', useSQLite: true } },
  ratelimits: Object.fromEntries(
    config.ratelimits.map(({ name, namespace_id, simple }) => [name, { namespace_id, simple }]),
  ),
})
try {
  const site = 'https://relay.example.org'
  const post = async (path, data = {}, key = '') => {
    const res = await mf.dispatchFetch(site + path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + key },
      body: JSON.stringify(data),
    })
    assert.equal(res.status, 200)
    return res.json()
  }
  const owner = await post('/v2/create', {}, code)
  const base = '/v2/' + owner.groupId
  const invite = await post(base + '/invite', {}, owner.deviceKey)
  const peer = await post(base + '/join', invite)
  const result = await mf.dispatchFetch(
    site + '/device?groupId=' + owner.groupId + '&deviceId=' + peer.deviceId,
    {
      headers: { 'X-Reze-Tools': '3', Authorization: 'Bearer ' + peer.deviceKey, Upgrade: 'websocket' },
    },
  )
  assert.equal(result.status, 101)
  const pdf = Buffer.concat([Buffer.from('%PDF-1.7\n'), randomBytes(1100000), Buffer.from('\n%%EOF')])
  const meta = { jobId: 'example', bytes: pdf.length, sha256: createHash('sha256').update(pdf).digest('hex') }
  const ws = result.webSocket
  const registered = new Promise((resolve) =>
    ws.addEventListener('message', ({ data }) => {
      const msg = JSON.parse(data)
      if (msg.type === 'registered') return resolve([msg.deviceId, msg.protocol])
      if (msg.action === 'export' || msg.action === 'job_status') {
        const result =
          msg.action === 'export' ? { accepted: true, jobId: meta.jobId } : { ...meta, phase: 'completed' }
        return ws.send(JSON.stringify({ type: 'reply', requestId: msg.requestId, result }))
      }
      if (msg.action === 'export_chunk') {
        const offset = msg.offset ?? 0
        const end = Math.min(offset + msg.limit, pdf.length)
        const result = {
          ...meta,
          offset,
          body: pdf.subarray(offset, end).toString('base64'),
          nextOffset: end < pdf.length ? end : null,
        }
        return ws.send(JSON.stringify({ type: 'reply', requestId: msg.requestId, result }))
      }
      ws.send(
        JSON.stringify({
          type: 'reply',
          requestId: msg.requestId,
          result: { tabs: [{ id: 'example', path: '/private/test.md', uri: 'file:///private/test.md' }] },
        }),
      )
    }),
  )
  ws.accept()
  assert.deepEqual(await registered, [peer.deviceId, 3])
  const url = '/mcp/' + owner.groupId + '/' + peer.connectorKey
  const rpc = (method, params) => post(url, { jsonrpc: '2.0', id: 1, method, params })
  assert.equal((await rpc('initialize', {})).result.serverInfo.name, 'Reze')
  const inventory = (await rpc('tools/list', {})).result.tools
  assert.deepEqual(
    inventory.map((t) => t.name).sort(),
    [
      'list_devices',
      'list_tabs',
      'read_tab',
      'search_tab',
      'patch_tab',
      'render_tab',
      'view_current',
      'list_notes',
      'search_notes',
      'open_note',
      'create_note',
      'list_figures',
      'get_figure',
      'export',
      'job_status',
      'export_chunk',
    ].sort(),
  )
  for (const item of inventory)
    assert.doesNotMatch(item.description, /resource link|document_action|\.reze export/)
  const response = await rpc('tools/call', { name: 'list_tabs' })
  assert.deepEqual(JSON.parse(response.result.content[0].text).tabs, [{ id: 'example' }])
  const call = async (name, args) => {
    const { result } = await rpc('tools/call', { name, arguments: args })
    assert.ok(!result.isError, result.content[0].text.slice(0, 120))
    return JSON.parse(result.content[0].text)
  }
  const { jobId } = await call('export', {
    tabId: 'example',
    format: 'pdf',
    expectedRevision: 'a'.repeat(64),
  })
  const status = await call('job_status', { jobId })
  assert.equal(status.phase, 'completed')
  const chunks = []
  let offset = 0
  do {
    const part = await call('export_chunk', { jobId, offset, limit: 524288 })
    chunks.push(Buffer.from(part.body, 'base64'))
    offset = part.nextOffset
  } while (offset !== null && chunks.length < 4)
  assert.equal(chunks.length, 3)
  const downloaded = Buffer.concat(chunks)
  assert.equal(createHash('sha256').update(downloaded).digest('hex'), status.sha256)
  assert.deepEqual(downloaded, pdf)
  const legacy = await mf.dispatchFetch(
    site + '/device?groupId=' + owner.groupId + '&deviceId=' + peer.deviceId,
    {
      headers: { Authorization: 'Bearer ' + peer.deviceKey, Upgrade: 'websocket' },
    },
  )
  legacy.webSocket.accept()
  const mismatch = await rpc('tools/call', { name: 'list_notes' })
  assert.equal(mismatch.result.isError, true)
  assert.match(mismatch.result.content[0].text, /Update the Reze app/)
  await post(base + '/remove', { deviceId: peer.deviceId }, owner.deviceKey)
  assert.equal((await mf.dispatchFetch(site + url, { method: 'HEAD' })).status, 403)
  console.log('Worker socket, MCP and revocation passed')
} finally {
  await mf.dispose()
}
