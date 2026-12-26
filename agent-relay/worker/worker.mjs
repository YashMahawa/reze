import { createHash, randomBytes } from 'node:crypto'
import manifest from '../../android/app/src/main/assets/agent/tools.json' with { type: 'json' }

const secret = () => randomBytes(32).toString('hex')
const hash = (key) => createHash('sha256').update(key).digest('hex')
const headers = { 'cache-control': 'no-store', 'referrer-policy': 'no-referrer' }
const reject = (status = 403) => new Response(null, { status, headers })
const json = (value) => Response.json(value, { headers })
const tools = manifest.filter((t) =>
  ['list_devices', 'list_tabs', 'read_tab', 'search_tab', 'patch_tab', 'render_tab', 'view_current'].includes(
    t.name,
  ),
)
tools[0] = { ...tools[0], description: 'List paired devices and connection status. Use list_tabs for open notes.' }

export default {
  async fetch(req, env) {
    try {
      const url = new URL(req.url)
      const origin = req.headers.get('Origin')
      if (url.protocol !== 'https:' || (origin && !['https://chatgpt.com', 'https://claude.ai'].includes(origin)))
        return reject()
      const key = req.headers.get('CF-Connecting-IP') || 'local'
      if (!(await env.TRAFFIC.limit({ key })).success) return reject(429)
      const create = url.pathname === '/v2/create'
      if (create && !(await env.CREATE.limit({ key })).success) return reject(429)
      // One room per deployment generation. A reset makes the old directory
      // unreachable, including through existing connector URLs.
      const setup = /^([a-f0-9]{64}):(\d{13})$/.exec(env.OWNER_SETUP ?? '')
      if (!setup) return reject()
      const room = hash(setup[1]).slice(0, 32)
      if (create) {
        const auth = req.headers.get('Authorization') ?? ''
        if (req.method !== 'POST' || !/^Bearer [a-f0-9]{64}$/.test(auth) ||
            hash(auth.slice(7)) !== setup[1] || Date.now() >= Number(setup[2])) return reject()
      }
      const group = create
        ? room
        : url.pathname === '/device'
          ? url.searchParams.get('groupId')
          : url.pathname.split('/')[2]
      if (group !== room) return reject(404)
      return await env.ROOMS.getByName(group).fetch(
        new Request(req, {
          headers: new Headers([...req.headers].filter(([k]) => k !== 'x-room').concat([['x-room', group]])),
        }),
      )
    } catch {
      return reject(400)
    }
  },
}

async function body(req, limit) {
  if (!req.headers.get('content-type')?.startsWith('application/json')) throw Error()
  const reader = req.body.getReader()
  const decoder = new TextDecoder()
  let text = ''
  while (true) {
    const { value, done } = await reader.read()
    if (done) return JSON.parse(text + decoder.decode())
    limit -= value.length
    if (limit < 0) {
      await reader.cancel()
      throw Error()
    }
    text += decoder.decode(value, { stream: true })
  }
}

export class Room {
  pending = new Map()
  frames = 0
  minute = 0
  constructor(ctx) {
    this.ctx = ctx
    this.sql = ctx.storage.sql
    this.sql.exec('CREATE TABLE IF NOT EXISTS directory (id INTEGER PRIMARY KEY, data TEXT)')
  }
  save(state) {
    this.sql.exec('INSERT OR REPLACE INTO directory VALUES (1,?)', JSON.stringify(state))
  }
  socket(id) {
    return this.ctx.getWebSockets(id).find((ws) => ws.readyState === 1)
  }
  drop(id) {
    for (const ws of this.ctx.getWebSockets(id)) {
      this.webSocketClose(ws)
      ws.close(1000, 'Disconnected')
    }
  }
  async fetch(req) {
    try {
      const url = new URL(req.url)
      const path = url.pathname
      const groupId = req.headers.get('x-room')
      const mcp = path.startsWith('/mcp/')
      const data = req.method === 'POST' ? await body(req, mcp ? 131072 : 2048) : {}
      // Synchronous read through write, including consuming the invitation.
      const row = this.sql.exec('SELECT data FROM directory').toArray()[0]
      const state = row ? JSON.parse(row.data) : { devices: [] }
      const devices = state.devices
      const route = '/v2/' + groupId + '/'
      if (req.method === 'POST' && (path === '/v2/create' || path === route + 'join')) {
        const owner = path === '/v2/create'
        if (owner ? row : !state.invite || state.until <= Date.now() || hash(data.invite) !== state.invite)
          return reject()
        if (devices.length >= 16) return reject(409)
        const deviceKey = secret(),
          connectorKey = secret(),
          deviceId = crypto.randomUUID()
        const platform = data.platform === 'android' ? 'android' : 'desktop'
        devices.push({ deviceId, platform, owner, key: hash(deviceKey), connector: hash(connectorKey) })
        delete state.invite
        this.save(state)
        return json({ groupId, deviceId, deviceKey, connectorKey, owner })
      }
      const directory = () =>
        devices.map(({ deviceId, platform, owner }) => ({
          deviceId,
          platform,
          owner,
          connected: !!this.socket(deviceId),
        }))
      if (mcp) {
        const token = path.split('/')[3]
        const caller = devices.find((d) => d.connector === hash(token))
        if (!caller || path !== '/mcp/' + groupId + '/' + token) return reject()
        if (req.method === 'HEAD') return reject(200)
        if (req.method !== 'POST') return reject(405)
        if (data.jsonrpc !== '2.0') return reject(400)
        if (data.id === undefined) return reject(202)
        const rpc = { jsonrpc: '2.0', id: data.id }
        if (data.method === 'initialize')
          rpc.result = {
            protocolVersion: ['2025-11-25', '2025-06-18', '2025-03-26'].includes(data.params?.protocolVersion)
              ? data.params.protocolVersion
              : '2025-06-18',
            capabilities: { tools: {} },
            serverInfo: { name: 'Reze', version: '2' },
          }
        else if (data.method === 'ping') rpc.result = {}
        else if (data.method === 'tools/list') rpc.result = { tools }
        else if (data.method === 'tools/call') {
          try {
            rpc.result = await this.call(data.params, directory())
          } catch {
            rpc.result = {
              isError: true,
              content: [
                {
                  type: 'text',
                  text: 'Check the device, tab, arguments and current revision. Refresh before retrying.',
                },
              ],
            }
          }
          if (!this.sql.exec('SELECT data FROM directory').toArray()[0]?.data.includes(caller.connector))
            return reject()
        } else rpc.error = { code: -32601, message: 'Unknown method' }
        return json(rpc)
      }
      const auth = req.headers.get('Authorization') || ''
      const me = devices.find((d) => auth.startsWith('Bearer ') && d.key === hash(auth.slice(7)))
      if (!me) return reject()
      if (
        path === '/device' &&
        req.headers.get('Upgrade') === 'websocket' &&
        url.searchParams.get('deviceId') === me.deviceId
      ) {
        this.drop(me.deviceId)
        const [client, server] = Object.values(new WebSocketPair())
        this.ctx.acceptWebSocket(server, [me.deviceId])
        server.send(JSON.stringify({ type: 'registered', groupId, deviceId: me.deviceId }))
        return new Response(null, { status: 101, webSocket: client })
      }
      if (req.method !== 'POST') return reject(405)
      if (path === route + 'devices') return json({ devices: directory() })
      if (me.owner && path === route + 'invite') {
        const invite = secret()
        state.invite = hash(invite)
        state.until = Date.now() + 300000
        this.save(state)
        return json({ version: 2, format: 'reze-agent-pairing', serverOrigin: url.origin, groupId, invite })
      }
      if (path === route + 'remove' && (me.owner || data.deviceId === me.deviceId)) {
        const target = devices.find((d) => d.deviceId === data.deviceId)
        if (!target) return reject()
        for (const d of devices) if (target.owner || target === d) this.drop(d.deviceId)
        state.devices = target.owner ? [] : devices.filter((d) => d !== target)
        delete state.invite
        this.save(state)
        return json({ groupId, revoked: true })
      }
      return reject()
    } catch {
      return reject(400)
    }
  }
  async call({ name, arguments: a = {} }, devices) {
    const text = (value) => ({ type: 'text', text: JSON.stringify(value) })
    if (name === 'list_devices') return { content: [text({ devices })] }
    const tool = tools.find((t) => t.name === name)
    if (!tool || Object.keys(a).some((k) => !Object.hasOwn(tool.inputSchema.properties, k))) throw Error()
    const matches = devices.filter((d) => d.connected && (!a.deviceId || a.deviceId === d.deviceId))
    if (matches.length !== 1) throw Error()
    const ws = this.socket(matches[0].deviceId)
    const ask = (action, args = {}) =>
      new Promise((resolve, reject) => {
        if (this.pending.size >= 8 || ws.readyState !== 1) return reject()
        const requestId = crypto.randomUUID()
        const finish = (reply) => {
          clearTimeout(timer)
          this.pending.delete(requestId)
          if (reply?.error || reply?.result == null) reject()
          else resolve(reply.result)
        }
        const timer = setTimeout(finish, 15000)
        this.pending.set(requestId, { ws, finish })
        ws.send(JSON.stringify({ ...args, type: 'request', action, requestId }))
      })
    if (name === 'list_tabs') return { content: [text(await ask(name))] }
    let tabId = a.tabId
    if (!tabId && ['view_current', 'read_tab'].includes(name)) {
      const tabs = (await ask('list_tabs')).tabs
      const active = tabs.length === 1 ? tabs : tabs.filter((t) => t.active)
      if (active.length === 1) tabId = active[0].id
    }
    if (typeof tabId !== 'string' || !tabId) throw Error()
    if (name === 'patch_tab' && !/^[a-f0-9]{64}$/.test(a.expectedRevision)) throw Error()
    if (!['render_tab', 'view_current'].includes(name))
      return { content: [text(await ask(name, { ...a, tabId }))] }
    const content = []
    if (name === 'view_current') content.push(text(await ask('get_context', { tabId })))
    if (a.includeImage !== false) {
      const img = await ask('render_tab', {
        tabId,
        width: a.width ?? 1000,
        imageFormat: a.quality === 'high' ? 'png' : 'jpeg',
      })
      if (!['image/png', 'image/jpeg'].includes(img.mime_type)) throw Error()
      content.push({ type: 'image', data: img.data, mimeType: img.mime_type })
    }
    return { content }
  }
  webSocketMessage(ws, message) {
    try {
      const minute = Math.floor(Date.now() / 60000)
      if (this.minute !== minute) {
        this.minute = minute
        this.frames = 0
      }
      if (++this.frames > 240) throw Error()
      if (typeof message !== 'string' || message.length > 5 * 1024 * 1024) throw Error()
      const reply = JSON.parse(message)
      const pending = this.pending.get(reply.requestId)
      if (reply.type !== 'reply' || pending?.ws !== ws) throw Error()
      pending.finish(reply)
    } catch {
      ws.close(1008, 'Invalid reply')
    }
  }
  webSocketClose(ws) {
    for (const p of this.pending.values()) if (p.ws === ws) p.finish()
  }
  webSocketError(ws) {
    this.webSocketClose(ws)
  }
}
