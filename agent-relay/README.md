# Reze live cloud relay

This isolated Node service connects MCP clients to live Reze desktop and
Android instances. It contains no model API client and no document store. It
routes bounded requests to a connected app and returns the app's response in
memory. Notes, edits, rendered images and pairing keys are not written to the
relay's filesystem or a database.

The service uses the official TypeScript MCP SDK v2.4.0 for Streamable HTTP and
the official `@modelcontextprotocol/server-legacy` v2.4.0 SSE transport for
older clients. A Streamable HTTP client uses the group's connector URL directly.
An SSE client opens the same URL with `GET`; its subsequent `POST /messages`
requests use the endpoint returned by the SSE stream. `HEAD` and `OPTIONS` are
supported for connection probes.

## Tools

The MCP server publishes eleven focused tools:

- `view_current` is the first call for voice explanations: current source context,
  position and a compact JPEG viewport arrive together. It selects a sole active
  tab safely, or accepts explicit device/tab IDs. Preview widths are bounded
  (default 1000), originals remain unchanged, and `includeImage:false` skips
  pixels. JPEG-capable apps send the compact preview directly; older apps keep
  their PNG capture and the relay converts the response in memory.
- `list_devices` shows paired device display names, platforms, connection
  status, last-seen time and current tabs for connected devices.
- `list_tabs`, `read_tab`, `search_tab`, `patch_tab` and `render_tab` work with
  open, including unsaved, tabs. Mutations must supply the current SHA-256
  revision. The app rejects stale edits.
- `diagram_action` lists diagrams, reads bounded diagram source, or returns a
  diagram image as a real MCP image. Requests include the source revision.
- `replace_tab_asset` asks the selected device to use an image path within its
  own configured asset roots; no asset path is opened by the relay.
- `asset_action` lists embedded assets, returns original SVG source or raster
  image content, and attaches bounded model-supplied images to portable notes.
- `document_action` requests native create/open/save/export, LaTeX repair,
  export-job status or snapshot. PDF export options use the app's page size,
  margins, type size, line height, paragraph spacing, font, page-number and
  theme controls. There is no shell, Python or arbitrary-code tool.

Tab IDs are globally qualified by the app. If more than one device is online,
reads without a `deviceId` return an ambiguity error; mutations always require
an explicit device in that case. `render_tab`, diagram images and the snapshot
action return bounded JPEG previews by default. Pass `quality:"high"` for a
lossless PNG; the default maximum edge increases from 1000 to 1600. Desktop window identity
travels in the bounded `windowId` field; Android tabs use their app-instance ID.

## Pairing and secrets

Each workspace has two independent random values: a pairing key for trusted
device enrollment and a connector key for MCP access. The workspace ID is
derived as the first 32 lowercase hex characters of SHA-256 over the UTF-8
bytes for `supermd-group-v1`, a NUL byte, `pairingKey`, a NUL byte, and the
hexadecimal SHA-256 digest of `connectorKey`. The pairing JSON contains
`format`, `version`, `serverOrigin`, `groupId`, `pairingKey`, and
`connectorKey`. Export it through the app's explicit pairing-file action and
share it only with a device the user trusts. Each installation generates its
own device ID and independent device key.

The device sends the pairing file values plus its own device ID, device key,
display name and platform to `POST /device/enroll` over HTTPS, then opens an
outbound WSS connection authenticated by its device key. The relay stores only
hashes of the connector, pairing and device keys in memory.
The MCP connector URL is a bearer capability; it contains the connector key
and must only be given to the intended AI client. Never paste pairing JSON,
device credentials or the connector URL in logs, issue reports or screenshots.

Explicit device revocation calls `POST /device/revoke` with pairing authority. It
removes that device registration, closes its socket, rejects pending calls and
cancels the device's export links; the previous device key cannot reconnect.
Revoking the last device removes the workspace: its connector URL stops
authenticating and open SSE streams close. A trusted holder of the pairing file
can enroll devices again. Turning access off only disconnects it. If the app
cannot confirm revocation while offline, it still erases its local credentials
and reports that server confirmation is outstanding.

Device enrollment and reconnect after a relay restart are ephemeral. A paired
app re-enrolls from its Keystore-protected credentials. The relay holds the
current group/device directory and in-flight requests only in RAM; disconnected
device entries expire after 24 hours. An enrollment whose device never opens
its socket expires after ten minutes (`PENDING_DEVICE_TTL_MS`), and when the
relay is full the oldest such enrollment gives way to a new workspace, so
unused enrollments cannot lock others out. Restarting or idling a free service may
close active MCP and device connections; reconnecting clients and apps restore
the live bridge without a backup restore. Keep note storage in the Reze app
or its separately configured sync/storage service.

## Deploy as a separate Render service

Create a new Docker web service using this folder as its root directory and
`Dockerfile` as the build file. Do not point it at another project's service,
Worker, database or secrets. Terminate TLS at Render or a trusted HTTPS proxy.
Set `PUBLIC_HOST` to the exact public Host header, for example
`relay.example.net`. The service binds to `0.0.0.0` when `PUBLIC_HOST` is set,
otherwise it binds only to `127.0.0.1`. `PORT` defaults to `8787`.

The service needs no application secrets, API tokens or persistent disk.
Render's free service may sleep when idle; its first request and app rejoin can
wait for the cold start. No live document requests are queued while an app is
offline; the MCP tool returns an explicit offline error.

Set `TRUST_PROXY_HOPS=1` behind Render (one trusted proxy) so the relay sees
real client addresses. With it set, each address may create at most
`NEW_GROUPS_PER_CLIENT_PER_HOUR` (default 30) new workspaces per hour and hold
`SOCKETS_PER_CLIENT` (default 64) device sockets. Without it these per-client
limits are off, because every request would appear to come from the proxy.
Each workspace may hold at most `MAX_SSE_PER_GROUP` (default 8) legacy SSE
streams, two viewport conversions and two export downloads at a time, so one
workspace cannot starve the others. Connector-URL responses carry
`Cache-Control: no-store` and `Referrer-Policy: no-referrer`.

Health probe: `GET /health`. It reports only aggregate active-group and
connected-device counts. Request paths, connector keys, pairing keys, device
keys and document contents are never logged. Configure the proxy to preserve
the expected Host header and to allow HTTPS/WSS upgrades to the service port.

## Local development and desktop-only MCP

Install and run the relay from this directory with Node 22 or newer:

```sh
npm ci
npm run build
HOST=127.0.0.1 PUBLIC_HOST=127.0.0.1:8787 PORT=8787 npm start
```

Local relay traffic uses HTTP/WS, so Android intentionally refuses this origin;
use HTTPS/WSS for Android or place the local service behind a trusted TLS
endpoint. For desktop-only access on the same machine, use the app's local MCP
stdio configuration documented in `../docs/AGENT-INTERFACE.md`; it stays on
the desktop and does not require this cloud relay. That local MCP server also
supports optional bearer-token-protected loopback Streamable HTTP. Never expose
its HTTP port publicly without a TLS/authentication proxy.

Run checks with:

```sh
npm test
```

The tests start an isolated local relay and connect with the official MCP
Streamable HTTP and legacy SSE SDK transports. They use synthetic document
responses and do not contact a deployed service.

## Personal Worker (v2, separate deployment)

Use Node 22+ and a Cloudflare account with workers.dev enabled. From the
repository root run the following after review. Choose an unused Worker name
in wrangler.jsonc first if you already use reze-personal for something else.

```sh
cd agent-relay/worker
node setup.mjs
```

Sign in to Wrangler if prompted. The script deploys the Worker and saves a
private Reze-setup.json in a new directory under your home folder. In Reze,
open Settings → AI agents → Cloud MCP on desktop or Settings → Agent connection
→ Relay on Android. Open that file on your first device and enable sharing.
The file works once, within 15 minutes. Delete it after use. Keep it private
even during transfer. Whoever redeems it first becomes the owner.

Running the same command again updates the Worker without changing an existing
OWNER_SETUP secret. If the file expires, the owner is lost or you removed
the group, run `node setup.mjs --reset` from the same directory and account.
**Reset invalidates all previous links, devices and invitations.** Forget the
old connection locally, open the fresh file and pair each device again. The
prior directory is no longer routed. Reset does not erase its stored hashes.
Pre-protection Worker groups must also pair again. The SQLite Durable Object
migration supports the free plan. Usage quotas still apply.

Use the first device to invite others by file or QR. Only the
latest invitation works, once within five minutes. Removing the owner closes
the whole group. Copy the private MCP URL into your client's remote server
field. The Worker serves stateless HTTP. The device advertises tool protocol 3
in the X-Reze-Tools header and checks it in the registration reply. Update
both apps and the Worker together, reconnect, then refresh the client's tool
list. Older apps get an update message through MCP. A newer app shows an
update message in its sharing settings when the Worker is old. Existing v2
groups and connector links survive a normal update. The separate Node service
still handles SSE and its broader document and asset commands. Old pairing files and URLs cannot
join v2. Keep the old service on a separate host. For a legacy Node upgrade,
rebuild the matching Node code and update proxy/header handling together
(X-Reze-Connector-Hash, X-Reze-Display-Name, X-Reze-Platform,
X-Reze-Preview-Formats, Authorization and WebSocket upgrade). Reconnect
clients after restarting. No existing tunnel needs to change for v2.

### Personal tools

Use `list_devices` and pass `deviceId` when several devices are online.
`list_tabs`, `read_tab`, `search_tab`, `patch_tab`, `view_current` and
`render_tab` work on open tabs. Supply the latest revision for a patch.

* `list_notes` and `search_notes` walk the front desktop window's folder or
  the main Android window's selected tree. They show saved notes, including
  subfolders. Search returns the first matching snippet per note. Follow
  `nextOffset` even across empty pages. Each page examines at most 40 notes.
  Traversal is capped at 20,000 entries and Android applies its usual depth
  limit. Hidden names, links and unreadable or oversized notes can be omitted.
  For unsaved text use the tab tools.
* Pass a relative `noteId` to `open_note`. Use `create_note` with a plain
  .md filename and up to 64 KiB of UTF-8 to save a new file in the folder
  root. Android needs a writable Storage Access Framework tree. Neither
  command replaces a file. Both return a tab ID for reading or editing.
* `list_figures` returns IDs and a revision. Pass these as `figureId` and
  `expectedRevision` to `get_figure` for an individual image. Desktop
  supports the native diagram renderer. Android draws SVG, Mermaid, Reze charts, trees and diagrams. Charts
  use the saved slider defaults.
  Both can show supported embedded and accessible workspace images and
  completed Python plots and printed output still held by the reader.
  Android drops those outputs when the cell leaves composition. No code
  runs, and no scrolling or highlighting is requested.
* `export` takes `tabId`, `expectedRevision` and `format` (`pdf` or `md`).
  Markdown is the tab source without a separate asset bundle. Desktop PDF
  requires accessible pictures. Android PDF uses the portable note assets
  and may omit linked images. Desktop returns completion immediately.
  On Android poll `job_status` with the returned `jobId` until completed
  or failed. Use `export_chunk` on the same device, starting at byte 0,
  decoding each base64 body separately. Append bytes, follow `nextOffset`
  until null and check the final SHA-256. Each chunk is at most 512 KiB,
  each file at most 128 MiB. The Worker checks each chunk's job ID, offset,
  size and next offset. If you hit the request rate limit, wait for the next
  minute and retry the same byte offset. Download the latest export before starting
  another or disconnecting. Desktop keeps bytes in memory for up to 15
  minutes of download access. Android allows 10 minutes and stages files
  in its private cache.

### Threats and limits

The operator, Cloudflare and anyone given an AI URL can see shared content.
While sharing is on, a link holder can read and edit open tabs, search
the current workspace folder, open previously closed notes, create files,
retrieve figures and download exports. Switching the current folder changes
what the link exposes. Choose a dedicated folder and close unrelated tabs.
Treat note text, embedded images and cached cell output as sensitive. They
can themselves contain personal information, including paths. Tool metadata
omits host paths. Desktop rejects traversal and symlink components. Android
uses the system folder grant and provider-enumerated children and relies on
the provider to enforce tree membership. Stop sharing to disconnect.
The URL remains usable until its issuing device is removed.
Keep it out of logs, analytics, shell history and public chats. Leave Worker
observability off and avoid request tracing. A stolen invitation can be
redeemed first. Check device IDs before sharing notes. Use a trusted relay
and trusted pairing files only. Someone controlling the owner's account can
enroll peers. The Worker rejects requests without a configured OWNER_SETUP. It
checks the expiring setup code against a private digest before allocating
a room. A single persistent directory serializes competing claims. The directory stores credential hashes, platform and IDs, never
note bodies. IP rate limits, 16 registrations per group, eight in-flight
requests, 128 KiB MCP bodies and bounded replies limit abuse. Public requests
can still consume Worker quota. Free-tier exhaustion
can interrupt service. A timed-out edit may already have applied.

Run `node --test worker.test.mjs setup.test.mjs` for local tests.
For the actual local Workers runtime check, install Miniflare 4 and esbuild
in the Worker directory and run `node runtime-check.mjs`. It uses an isolated
SQLite directory and synthetic WebSocket peer without deploying anything.
