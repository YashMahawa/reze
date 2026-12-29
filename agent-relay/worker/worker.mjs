import { Buffer } from 'node:buffer'
import { createHash, randomBytes } from 'node:crypto'
import manifest from '../../android/app/src/main/assets/agent/tools.json' with { type: 'json' }

const secret = () => randomBytes(32).toString('hex')
const hash = (key) => createHash('sha256').update(key).digest('hex')
const headers = { 'cache-control': 'no-store', 'referrer-policy': 'no-referrer' }
const reject = (status = 403) => new Response(null, { status, headers })
const json = (value) => Response.json(value, { headers })
const protocol = 3
const deviceId = manifest.find((t) => t.name === 'list_tabs').inputSchema.properties.deviceId
const tabId = manifest.find((t) => t.name === 'search_tab').inputSchema.properties.tabId
const expectedRevision = { type: 'string', pattern: '^[a-f0-9]{64}$' }
const jobId = { type: 'string', pattern: '^[a-zA-Z0-9_-]{1,96}$' }
const maxExportBytes = 128 * 1024 * 1024
const maxChunkBytes = 524288
const offset = { type: 'integer', minimum: 0, maximum: 20000000 }
const page = { offset, limit: { type: 'integer', minimum: 1, maximum: 40 } }
const noteId = {
  type: 'string',
  maxLength: 1024,
  description: 'Exact relative name returned by list_notes or search_notes.',
}
function tool(name, description, properties, required = []) {
  return {
    name,
    description,
    inputSchema: {
      type: 'object',
      properties: { deviceId, ...properties },
      required,
      additionalProperties: false,
    },
  }
}
const descriptions = {
  list_devices: 'List paired devices and connection status. Use list_tabs for open notes.',
  list_tabs: 'List open tabs and revisions on one device. Use list_notes for the current workspace folder.',
  read_tab:
    'Read a page of an open note. Omit tabId only with one active tab. Use view source for editable Markdown, prose to skip SVG bodies. Use export for PDF or Markdown.',
  search_tab: 'Search an open note by code-point offset. Follow nextOffset for more matches.',
  patch_tab:
    'Apply operations sequentially to an open tab. Supply its latest expectedRevision. Read again before retrying a conflict.',
  render_tab: 'Capture the visible tab viewport. Use get_figure for one complete figure.',
  view_current:
    'Get current reading context and available selection. Set includeImage to false to skip the viewport capture.',
}
const tools = manifest
  .filter((t) => Object.hasOwn(descriptions, t.name))
  .map((t) => ({ ...t, description: descriptions[t.name] }))
tools.push(
  tool(
    'list_notes',
    'List saved notes under the current workspace folder, including subfolders. Follow nextOffset.',
    page,
  ),
  tool(
    'search_notes',
    'Search saved note text in the current folder tree. Returns relative note IDs and snippets. Follow nextOffset even on empty pages.',
    { ...page, query: { type: 'string', minLength: 1, maxLength: 500 } },
    ['query'],
  ),
  tool('open_note', 'Open a listed note as a tab for read_tab and patch_tab.', { noteId }, ['noteId']),
  tool(
    'create_note',
    'Save a new Markdown note in the workspace root and open it. Use a plain .md filename and at most 64 KiB of UTF-8. Never overwrites.',
    { filename: { type: 'string', maxLength: 200 }, content: { type: 'string' } },
    ['filename', 'content'],
  ),
  tool(
    'list_figures',
    'List diagrams, images and available cached cell outputs in an open tab. Use the returned revision and figure ID with get_figure.',
    { tabId, ...page },
    ['tabId'],
  ),
  tool(
    'get_figure',
    'Get one complete figure as an image, without running code. Supports SVG, Mermaid, Reze charts, trees, diagrams, accessible images and cached outputs. Charts use saved defaults.',
    {
      tabId,
      expectedRevision,
      figureId: { type: 'string', maxLength: 128 },
      width: { type: 'integer', minimum: 64, maximum: 1600 },
    },
    ['tabId', 'expectedRevision', 'figureId'],
  ),
  tool(
    'export',
    'Export an open tab to PDF or Markdown. If pending poll job_status. Fetch completed bytes with export_chunk on the same device.',
    { tabId, expectedRevision, format: { type: 'string', enum: ['pdf', 'md'] } },
    ['tabId', 'expectedRevision', 'format'],
  ),
  tool(
    'job_status',
    'Check an export job on the device that created it. On completion call export_chunk.',
    { jobId },
    ['jobId'],
  ),
  tool(
    'export_chunk',
    'Download the latest completed export before disconnecting or starting another. Use up to 524288 bytes per call and retry the same offset after rate limiting. Decode each base64 body separately and concatenate in byte offset order. Follow nextOffset until null and verify sha256.',
    {
      jobId,
      offset: { ...offset, maximum: maxExportBytes },
      limit: { type: 'integer', minimum: 1, maximum: maxChunkBytes },
    },
    ['jobId'],
  ),
)

function validName(name) {
  return (
    !name.startsWith('~') &&
    !/[\\:\x00-\x1f]/.test(name) &&
    name.split('/').every((part) => part && !part.startsWith('.') && !/[. ]$/.test(part))
  )
}
export default {
  async fetch(req, env) {
    try {
      const url = new URL(req.url)
      const origin = req.headers.get('Origin')
      if (
        url.protocol !== 'https:' ||
        (origin && !['https://chatgpt.com', 'https://claude.ai'].includes(origin))
      )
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
        if (
          req.method !== 'POST' ||
          !/^Bearer [a-f0-9]{64}$/.test(auth) ||
          hash(auth.slice(7)) !== setup[1] ||
          Date.now() >= Number(setup[2])
        )
          return reject()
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
        const platform = ['android', 'ios'].includes(data.platform) ? data.platform : 'desktop'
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
            serverInfo: { name: 'Reze', version: '3' },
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
        server.serializeAttachment({ protocol: Number(req.headers.get('X-Reze-Tools')) || 0 })
        server.send(JSON.stringify({ type: 'registered', protocol, groupId, deviceId: me.deviceId }))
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
    const text = (value) => ({
      type: 'text',
      text: JSON.stringify(value, (key, item) =>
        ['path', 'uri', 'filePath', 'assetReference', 'outputPath'].includes(key) ? undefined : item,
      ),
    })
    const tool = tools.find((t) => t.name === name)
    if (!tool || Object.keys(a).some((k) => !Object.hasOwn(tool.inputSchema.properties, k))) throw Error()
    if (name === 'list_devices') return { content: [text({ devices })] }
    const matches = devices.filter((d) => d.connected && (!a.deviceId || a.deviceId === d.deviceId))
    if (matches.length !== 1) throw Error()
    const ws = this.socket(matches[0].deviceId)
    const failure = (text) => ({ isError: true, content: [{ type: 'text', text }] })
    if (ws.deserializeAttachment()?.protocol !== protocol)
      return failure('Incompatible relay tools. Update the Reze app and reconnect to this Worker.')
    if (tool.inputSchema.required?.some((key) => !Object.hasOwn(a, key))) throw Error()
    for (const [key, value] of Object.entries(a)) {
      const spec = tool.inputSchema.properties[key]
      if (
        spec.type === 'string' &&
        (typeof value !== 'string' || value.length > spec.maxLength || value.length < spec.minLength)
      )
        throw Error()
      if (spec.type === 'boolean' && typeof value !== 'boolean') throw Error()
      if (
        spec.type === 'integer' &&
        (!Number.isSafeInteger(value) || value < spec.minimum || value > spec.maximum)
      )
        throw Error()
      if (spec.pattern && !new RegExp(spec.pattern).test(value)) throw Error()
      if (spec.enum && !spec.enum.includes(value)) throw Error()
    }
    if (
      name === 'open_note' &&
      (!validName(a.noteId) || !/\.(md|markdown|txt|smd|fmd|reze)$/i.test(a.noteId))
    )
      throw Error()
    if (
      name === 'create_note' &&
      (!validName(a.filename) ||
        a.filename.includes('/') ||
        !/\.md$/i.test(a.filename) ||
        new TextEncoder().encode(a.content).length > 65536)
    )
      throw Error()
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
        const timer = setTimeout(finish, name === 'export' ? 60000 : 15000)
        this.pending.set(requestId, { ws, finish })
        ws.send(JSON.stringify({ ...args, type: 'request', action, requestId }))
      })
    if (name === 'list_tabs' || !Object.hasOwn(descriptions, name)) {
      const result = await ask(name, a).catch(() => null)
      if (!result)
        return failure(
          {
            get_figure:
              'Figure unavailable. Check revision, supported format, size and workspace image access.',
            export: 'Export failed. Check revision, size and image access.',
            job_status: 'Unknown or expired export job.',
            export_chunk: 'Check job completion, device, expiry and byte offset.',
          }[name] ||
            'Check sharing, the current workspace folder, filename, tab and size. Existing notes cannot be replaced.',
        )
      if (name === 'export_chunk') {
        // Only forward a contiguous chunk of the requested job. A client may
        // retry this offset after a lost response without skipping any bytes.
        const { jobId, bytes, offset, body, nextOffset, sha256 } = result
        if (
          jobId !== a.jobId ||
          offset !== (a.offset ?? 0) ||
          !Number.isSafeInteger(bytes) ||
          bytes < offset ||
          bytes > maxExportBytes ||
          !/^[a-f0-9]{64}$/.test(sha256) ||
          typeof body !== 'string' ||
          body.length > 4 * Math.ceil(maxChunkBytes / 3)
        )
          throw Error()
        const decoded = Buffer.from(body, 'base64')
        const end = offset + decoded.length
        if (
          decoded.toString('base64') !== body ||
          decoded.length > (a.limit ?? maxChunkBytes) ||
          end > bytes ||
          (end < bytes && !decoded.length) ||
          nextOffset !== (end < bytes ? end : null)
        )
          throw Error()
      }
      if (name !== 'get_figure') return { content: [text(result)] }
      if (!['image/png', 'image/jpeg'].includes(result.mime_type) || !result.data) throw Error()
      return { content: [{ type: 'image', mimeType: result.mime_type, data: result.data }] }
    }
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
      if (
        typeof message !== 'string' ||
        message.length > 5 * 1024 * 1024 ||
        new TextEncoder().encode(message).length > 5 * 1024 * 1024
      )
        throw Error()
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
