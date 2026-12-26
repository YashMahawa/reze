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
  const result = await mf.dispatchFetch(site + '/device?groupId=' + owner.groupId + '&deviceId=' + peer.deviceId, {
    headers: { Authorization: 'Bearer ' + peer.deviceKey, Upgrade: 'websocket' },
  })
  assert.equal(result.status, 101)
  const ws = result.webSocket
  const registered = new Promise((resolve) =>
    ws.addEventListener('message', ({ data }) => {
      const msg = JSON.parse(data)
      if (msg.type === 'registered') return resolve(msg.deviceId)
      ws.send(JSON.stringify({ type: 'reply', requestId: msg.requestId, result: { tabs: [{ id: 'example' }] } }))
    }),
  )
  ws.accept()
  assert.equal(await registered, peer.deviceId)
  const url = '/mcp/' + owner.groupId + '/' + peer.connectorKey
  const rpc = (method, params) => post(url, { jsonrpc: '2.0', id: 1, method, params })
  assert.equal((await rpc('initialize', {})).result.serverInfo.name, 'Reze')
  assert.equal((await rpc('tools/list', {})).result.tools.length, 7)
  const response = await rpc('tools/call', { name: 'list_tabs' })
  assert.equal(JSON.parse(response.result.content[0].text).tabs[0].id, 'example')
  await post(base + '/remove', { deviceId: peer.deviceId }, owner.deviceKey)
  assert.equal((await mf.dispatchFetch(site + url, { method: 'HEAD' })).status, 403)
  console.log('Worker socket, MCP and revocation passed')
} finally {
  await mf.dispose()
}
