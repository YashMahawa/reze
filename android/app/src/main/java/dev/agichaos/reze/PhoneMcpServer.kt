package dev.agichaos.reze

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

/**
 * The phone's own MCP server for a quick link: the relay's tools, answered by
 * this app's agent bridge, over Streamable HTTP on 127.0.0.1 only. cloudflared
 * is its one client; every request must carry the access token, as a bearer
 * header or in the path (`/s/TOKEN/mcp`), as the desktops' servers accept it.
 */
internal class PhoneMcpServer(
    context: Context,
    private val token: String,
    /** The bridge (`MainActivity`'s agent handlers); called on the main thread. */
    private val dispatch: (JSONObject, (Any?, String?) -> Unit) -> Unit,
    /** Checks a bridge request as the relay client does before dispatching it. */
    private val validate: (JSONObject) -> Unit,
) {
    private val tools: JSONArray = context.assets.open("agent/tools.json").bufferedReader().use { JSONArray(it.readText()) }
    private val main = Handler(Looper.getMainLooper())
    private val workers = Executors.newFixedThreadPool(4)
    private var socket: ServerSocket? = null

    /** A finished export a download link may fetch; the random token in the link is its only key. */
    private class Lease(val jobId: String, val filename: String, val mime: String, val bytes: Long, val sha256: String, val expiresAt: Long)
    private val leases = java.util.concurrent.ConcurrentHashMap<String, Lease>()

    val port: Int get() = socket?.localPort ?: 0

    fun start(): Int {
        val server = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
        socket = server
        Thread({
            while (!server.isClosed) {
                val client = try { server.accept() } catch (_: SocketException) { break }
                workers.execute { client.use { serve(it) } }
            }
        }, "reze-mcp").apply { isDaemon = true }.start()
        return server.localPort
    }

    fun stop() {
        runCatching { socket?.close() }
        socket = null
        workers.shutdownNow()
    }

    private class Request(val method: String, val path: String, val headers: Map<String, String>, val body: ByteArray)

    private fun serve(client: Socket) {
        client.soTimeout = 30_000
        val input = BufferedInputStream(client.getInputStream())
        val request = runCatching { read(input) }.getOrNull() ?: return reply(client, 400, null)
        val target = request.path.substringBefore('?')
        if (target.startsWith("/download/") && request.method in setOf("GET", "HEAD"))
            return download(client, target.removePrefix("/download/"), headOnly = request.method == "HEAD")
        val path = authorized(request) ?: return reply(client, 401, JSONObject().put("error", "Unauthorized"))
        if (path != "/mcp") return reply(client, 404, null)
        when (request.method) {
            "POST" -> {
                val message = runCatching { JSONObject(String(request.body, Charsets.UTF_8)) }.getOrNull()
                    ?: return reply(client, 400, rpcError(null, -32700, "Parse error"))
                val answer = handle(message, origin(request.headers["host"]))
                if (answer == null) reply(client, 202, null) else reply(client, 200, answer)
            }
            // No server-initiated stream: a stateless server says so with 405.
            "GET" -> reply(client, 405, null)
            "DELETE" -> reply(client, 200, null)
            else -> reply(client, 405, null)
        }
    }

    /** The address the client reached this server by: the tunnel's, over HTTPS. */
    private fun origin(host: String?): String {
        if (host == null || !HOST.matches(host)) return "http://127.0.0.1:$port"
        val local = host.substringBefore(':').let { it == "127.0.0.1" || it == "localhost" }
        return (if (local) "http://" else "https://") + host
    }

    private fun download(client: Socket, token: String, headOnly: Boolean) {
        val lease = leases[token]?.takeIf { it.expiresAt > System.currentTimeMillis() }
            ?: return reply(client, 404, JSONObject().put("error", "This export download expired; check the job again."))
        fun chunk(offset: Long): ByteArray? {
            val limit = minOf(CHUNK.toLong(), lease.bytes - offset).toInt()
            val answer = rpc(JSONObject().put("action", "document_action").put("documentAction", "export_chunk")
                .put("jobId", lease.jobId).put("offset", offset).put("limit", limit))
            val item = answer.result as? JSONObject ?: return null
            if (item.optString("sha256") != lease.sha256 || item.optLong("offset", -1) != offset) return null
            return runCatching { java.util.Base64.getDecoder().decode(item.getString("body")) }.getOrNull()?.takeIf { it.size == limit }
        }
        val digest = MessageDigest.getInstance("SHA-256")
        var data = if (headOnly || lease.bytes == 0L) ByteArray(0)
            else chunk(0) ?: return reply(client, 404, JSONObject().put("error", "The export is no longer available; create it again."))
        val encoded = java.net.URLEncoder.encode(lease.filename, "UTF-8").replace("+", "%20").replace("*", "%2A")
        runCatching {
            val output = client.getOutputStream()
            output.write(("HTTP/1.1 200 OK\r\nContent-Type: ${lease.mime}\r\nContent-Length: ${lease.bytes}\r\n" +
                "Content-Disposition: attachment; filename*=UTF-8''$encoded\r\nX-Content-Type-Options: nosniff\r\n" +
                "Connection: close\r\nCache-Control: no-store\r\n\r\n").toByteArray(Charsets.ISO_8859_1))
            var offset = 0L
            while (!headOnly && offset < lease.bytes) {
                digest.update(data)
                offset += data.size
                // The last chunk waits for the checksum, so a damaged file never looks complete.
                if (offset == lease.bytes) check(digest.digest().joinToString("") { "%02x".format(it) } == lease.sha256)
                output.write(data)
                if (offset < lease.bytes) data = chunk(offset) ?: error("The export changed while downloading")
            }
            output.flush()
        }
    }

    /** A completed export's job status, with the link its file downloads from. */
    private fun exportResponse(reply: Reply, origin: String): JSONObject {
        val job = reply.result as? JSONObject
        if (reply.error != null || job == null || !job.optBoolean("downloadable") || job.optString("phase") != "completed") return toolResponse(reply)
        val now = System.currentTimeMillis()
        leases.values.removeAll { it.expiresAt <= now }
        val jobId = job.optString("jobId")
        val sha256 = job.optString("sha256")
        val token = leases.entries.firstOrNull { it.value.jobId == jobId && it.value.sha256 == sha256 }?.key ?: run {
            if (leases.size >= MAX_LEASES) leases.entries.minByOrNull { it.value.expiresAt }?.let { leases.remove(it.key) }
            val bytes = ByteArray(24).also(java.security.SecureRandom()::nextBytes)
            java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(bytes).also {
                leases[it] = Lease(jobId, job.optString("filename"), job.optString("mimeType"), job.optLong("bytes"), sha256, now + LEASE_MILLIS)
            }
        }
        val lease = leases.getValue(token)
        val url = "$origin/download/$token"
        val expires = java.time.Instant.ofEpochMilli(lease.expiresAt).toString()
        val metadata = JSONObject(job.toString()).put("download", JSONObject().put("url", url).put("expiresAt", expires)
            .put("mimeType", lease.mime).put("bytes", lease.bytes).put("sha256", sha256))
        return JSONObject().put("content", JSONArray()
            .put(JSONObject().put("type", "resource_link").put("uri", url).put("name", lease.filename).put("mimeType", lease.mime)
                .put("size", lease.bytes).put("description", "Private exported file; expires in ten minutes. Keep Reze open on the phone."))
            .put(text(metadata).getJSONArray("content").getJSONObject(0)))
    }

    /** The path after a valid token, or null when the request carries none that matches. */
    private fun authorized(request: Request): String? {
        val path = request.path.substringBefore('?')
        val bearer = request.headers["authorization"]?.takeIf { it.startsWith("Bearer ", ignoreCase = true) }?.substring(7)?.trim()
        if (bearer != null && same(bearer, token)) return path
        if (path.startsWith("/s/")) {
            val rest = path.removePrefix("/s/")
            val given = rest.substringBefore('/')
            if (same(given, token)) return "/" + rest.substringAfter('/', "")
        }
        return null
    }

    private fun same(a: String, b: String) = MessageDigest.isEqual(a.toByteArray(), b.toByteArray())

    private fun read(input: InputStream): Request? {
        val head = ByteArrayOutputStream()
        var last = 0
        while (true) {
            val byte = input.read()
            if (byte < 0) return null
            head.write(byte)
            last = (last shl 8) or byte
            if (last == 0x0d0a0d0a) break
            if (head.size() > 32 * 1024) return null
        }
        val lines = head.toString(Charsets.ISO_8859_1.name()).split("\r\n")
        val parts = lines.first().split(' ')
        if (parts.size < 2) return null
        val headers = lines.drop(1).filter { ':' in it }.associate { it.substringBefore(':').trim().lowercase() to it.substringAfter(':').trim() }
        val body = when {
            headers["transfer-encoding"]?.contains("chunked", ignoreCase = true) == true -> chunked(input)
            else -> {
                val length = headers["content-length"]?.toIntOrNull() ?: 0
                if (length !in 0..MAX_BODY) return null
                ByteArray(length).also { buffer ->
                    var at = 0
                    while (at < length) { val n = input.read(buffer, at, length - at); if (n < 0) return null; at += n }
                }
            }
        } ?: return null
        return Request(parts[0].uppercase(), parts[1], headers, body)
    }

    private fun chunked(input: InputStream): ByteArray? {
        val out = ByteArrayOutputStream()
        fun line(): String? {
            val text = StringBuilder()
            while (true) {
                val byte = input.read()
                if (byte < 0) return null
                if (byte == '\n'.code) return text.toString().trimEnd('\r')
                text.append(byte.toChar())
                if (text.length > 1024) return null
            }
        }
        while (true) {
            val size = line()?.substringBefore(';')?.trim()?.toIntOrNull(16) ?: return null
            if (size == 0) { line(); return out.toByteArray() }
            if (out.size() + size > MAX_BODY) return null
            val chunk = ByteArray(size)
            var at = 0
            while (at < size) { val n = input.read(chunk, at, size - at); if (n < 0) return null; at += n }
            out.write(chunk)
            line()
        }
    }

    private fun reply(client: Socket, status: Int, body: JSONObject?) {
        val bytes = body?.toString()?.toByteArray(Charsets.UTF_8) ?: ByteArray(0)
        val reason = mapOf(200 to "OK", 202 to "Accepted", 400 to "Bad Request", 401 to "Unauthorized", 404 to "Not Found", 405 to "Method Not Allowed")[status] ?: "OK"
        val head = buildString {
            append("HTTP/1.1 $status $reason\r\n")
            if (body != null) append("Content-Type: application/json\r\n")
            if (status == 405) append("Allow: POST, DELETE\r\n")
            if (status == 401) append("WWW-Authenticate: Bearer\r\n")
            append("Content-Length: ${bytes.size}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n")
        }
        runCatching {
            client.getOutputStream().apply { write(head.toByteArray(Charsets.ISO_8859_1)); write(bytes); flush() }
        }
    }

    // --- MCP ---

    /** The JSON-RPC answer to [message], or null for a notification. */
    internal fun handle(message: JSONObject, origin: String = "http://127.0.0.1:$port"): JSONObject? {
        val id = message.opt("id")
        val method = message.optString("method")
        if (id == null || id == JSONObject.NULL) return null
        return runCatching {
            when (method) {
                "initialize" -> {
                    val asked = message.optJSONObject("params")?.optString("protocolVersion").orEmpty()
                    rpcResult(id, JSONObject()
                        .put("protocolVersion", if (asked in PROTOCOLS) asked else PROTOCOLS.first())
                        .put("capabilities", JSONObject().put("tools", JSONObject().put("listChanged", false)))
                        .put("serverInfo", JSONObject().put("name", "reze-android").put("version", BuildConfig.VERSION_NAME)))
                }
                "ping" -> rpcResult(id, JSONObject())
                "tools/list" -> rpcResult(id, JSONObject().put("tools", tools))
                "tools/call" -> {
                    val params = message.optJSONObject("params") ?: JSONObject()
                    rpcResult(id, call(params.optString("name"), params.optJSONObject("arguments") ?: JSONObject(), origin))
                }
                "resources/list" -> rpcResult(id, JSONObject().put("resources", JSONArray()))
                "prompts/list" -> rpcResult(id, JSONObject().put("prompts", JSONArray()))
                else -> rpcError(id, -32601, "Method not found")
            }
        }.getOrElse { rpcError(id, -32603, it.message ?: "Internal error") }
    }

    private fun rpcResult(id: Any, result: JSONObject) = JSONObject().put("jsonrpc", "2.0").put("id", id).put("result", result)
    private fun rpcError(id: Any?, code: Int, text: String) = JSONObject().put("jsonrpc", "2.0").put("id", id ?: JSONObject.NULL)
        .put("error", JSONObject().put("code", code).put("message", text))

    private class Reply(val result: Any?, val error: String?)

    /** One bridge request, as the relay sends it, waited for. */
    private fun rpc(fields: JSONObject): Reply {
        val request = JSONObject(fields.toString()).put("requestId", UUID.randomUUID().toString().replace("-", ""))
        // Fields the tool left out stay absent, as JSON undefined does in the relay.
        request.keys().asSequence().toList().forEach { if (request.isNull(it)) request.remove(it) }
        runCatching { validate(request) }.onFailure { return Reply(null, it.message ?: "Invalid request") }
        val done = CountDownLatch(1)
        val answer = AtomicReference<Reply>()
        main.post {
            runCatching { dispatch(request) { result, error -> answer.compareAndSet(null, Reply(result, error)); done.countDown() } }
                .onFailure { answer.compareAndSet(null, Reply(null, it.message ?: "The app could not answer")); done.countDown() }
        }
        if (!done.await(RPC_TIMEOUT_SECONDS, TimeUnit.SECONDS)) return Reply(null, "Reze did not answer in time. Keep it open on a note and retry.")
        return answer.get()
    }

    private fun text(value: Any?, error: Boolean = false): JSONObject {
        var body = JSONObject.wrap(value)?.toString() ?: "null"
        if (value is String) body = JSONObject.quote(value)
        if (body.toByteArray(Charsets.UTF_8).size > MAX_TEXT_BYTES) body = JSONObject().put("error", "The app response exceeds the text result limit.").toString()
        return JSONObject().put("content", JSONArray().put(JSONObject().put("type", "text").put("text", body))).apply { if (error) put("isError", true) }
    }

    private fun toolResponse(reply: Reply): JSONObject {
        val error = reply.error ?: return text(reply.result)
        val detail = runCatching { JSONObject(error) }.getOrNull()
        return if (detail?.opt("error") is String) text(detail, true) else text(JSONObject().put("error", error), true)
    }

    private fun imageResponse(reply: Reply, extra: JSONObject? = null): JSONObject {
        reply.error?.let { return text(JSONObject().put("error", it), true) }
        val image = reply.result as? JSONObject ?: return text(JSONObject().put("error", "The app returned an invalid image response."), true)
        val mime = image.optString("mime_type")
        val data = image.optString("data")
        if (mime !in setOf("image/png", "image/jpeg") || data.isEmpty()) return text(JSONObject().put("error", "The app returned an invalid image response."), true)
        val info = JSONObject().put("mimeType", mime).put("width", image.opt("width")).put("height", image.opt("height")).put("revision", image.opt("revision"))
        image.optJSONObject("metadata")?.let { info.put("metadata", it) }
        extra?.keys()?.forEach { info.put(it, extra.get(it)) }
        return JSONObject().put("content", JSONArray()
            .put(JSONObject().put("type", "image").put("data", data).put("mimeType", mime))
            .put(JSONObject().put("type", "text").put("text", info.toString())))
    }

    /** The relay's single-device tab choice: the active tab, else the only one. */
    private fun currentTab(): Pair<String?, String?> {
        val listed = rpc(JSONObject().put("action", "list_tabs"))
        listed.error?.let { return null to it }
        val value = listed.result
        val tabs = (value as? JSONArray) ?: (value as? JSONObject)?.optJSONArray("tabs") ?: JSONArray()
        val rows = (0 until tabs.length()).mapNotNull { tabs.optJSONObject(it) }
        val active = rows.filter { it.optBoolean("active") }
        val row = if (active.size == 1) active[0] else if (rows.size == 1) rows[0] else null
        val id = row?.let { it.optString("tabId").ifEmpty { it.optString("id") } }?.takeIf { it.isNotEmpty() }
        return if (id != null) id to null else null to "Choose tabId from list_tabs; several tabs or no active document are open."
    }

    private fun capture(fields: JSONObject, quality: String): Reply =
        rpc(fields.apply { if (quality != "high") put("imageFormat", "jpeg") })

    private fun call(name: String, args: JSONObject, origin: String): JSONObject {
        fun opt(key: String): Any? = args.opt(key)?.takeIf { it != JSONObject.NULL }
        fun pass(action: String, vararg keys: String) = JSONObject().put("action", action).apply { keys.forEach { key -> opt(key)?.let { put(key, it) } } }
        return when (name) {
            "list_devices" -> {
                val tabs = rpc(JSONObject().put("action", "list_tabs"))
                text(JSONObject().put("devices", JSONArray().put(JSONObject()
                    .put("deviceId", "local").put("displayName", android.os.Build.MODEL ?: "Android").put("platform", "android").put("online", true)
                    .put("tabs", tabs.result ?: JSONObject().put("error", tabs.error)))))
            }
            "list_tabs" -> toolResponse(rpc(JSONObject().put("action", "list_tabs")))
            "read_tab" -> {
                val tab = (opt("tabId") as? String) ?: currentTab().let { (id, error) -> id ?: return text(JSONObject().put("error", error), true) }
                toolResponse(rpc(pass("read_tab", "heading", "view", "offset", "limit").put("tabId", tab)))
            }
            "search_tab" -> toolResponse(rpc(pass("search_tab", "tabId", "query", "offset", "limit", "context", "caseSensitive", "wholeWord", "regex", "excludeDiagrams")))
            "patch_tab" -> toolResponse(rpc(pass("patch_tab", "tabId", "expectedRevision", "operations")))
            "render_tab" -> {
                val quality = (opt("quality") as? String) ?: "standard"
                val edge = (opt("width") as? Number)?.toInt() ?: if (quality == "high") 1600 else 1000
                imageResponse(capture(pass("render_tab", "tabId").put("width", edge), quality), JSONObject().put("previewOnly", quality != "high"))
            }
            "view_current" -> viewCurrent(args)
            "diagram_action" -> {
                val action = opt("diagramAction") as? String
                if (action != "list" && opt("expectedRevision") == null) return text(JSONObject().put("error", "Diagram source/image needs expectedRevision from the inventory or reading context."), true)
                if (action == "image") {
                    val quality = (opt("quality") as? String) ?: "standard"
                    val edge = (opt("width") as? Number)?.toInt() ?: if (quality == "high") 1600 else 1000
                    return imageResponse(capture(pass("get_diagram_image", "tabId", "diagramId", "expectedRevision").put("width", edge), quality))
                }
                if (opt("quality") != null) return text(JSONObject().put("error", "quality is only supported for diagramAction image."), true)
                toolResponse(rpc(pass(if (action == "list") "list_diagrams" else "get_diagram", "tabId", "diagramId", "expectedRevision", "offset", "limit", "width")))
            }
            "replace_tab_asset" -> toolResponse(rpc(pass("replace_tab_asset", "tabId", "assetName", "assetPath", "expectedRevision")))
            "asset_action" -> {
                val reply = rpc(pass("asset_action", "tabId", "assetAction", "assetName", "mimeType", "body", "offset", "limit", "expectedRevision"))
                val value = reply.result as? JSONObject
                if (reply.error == null && opt("assetAction") == "source" && value != null && value.optString("mimeType") != "image/svg+xml" && value.optString("body").isNotEmpty())
                    JSONObject().put("content", JSONArray()
                        .put(JSONObject().put("type", "image").put("data", value.getString("body")).put("mimeType", value.getString("mimeType")))
                        .put(JSONObject().put("type", "text").put("text", JSONObject(value.toString()).apply { remove("body") }.toString())))
                else toolResponse(reply)
            }
            "document_action" -> documentAction(args, origin)
            else -> text(JSONObject().put("error", "Unknown tool $name"), true)
        }
    }

    private fun viewCurrent(args: JSONObject): JSONObject {
        val quality = args.optString("quality", "standard")
        val tab = args.optString("tabId").ifEmpty { null } ?: currentTab().let { (id, error) -> id ?: return text(JSONObject().put("error", error), true) }
        val context = rpc(JSONObject().put("action", "document_action").put("documentAction", "get_context").put("tabId", tab).put("options", JSONObject().put("limit", 4000)))
        context.error?.let { return toolResponse(context) }
        val reading = context.result as? JSONObject ?: return text(JSONObject().put("error", "The app returned invalid reading context for the selected tab."), true)
        val revision = reading.optString("revision")
        val result = JSONObject().put("deviceId", "local").put("tabId", tab).put("revision", revision).put("quality", quality)
            .put("readingContext", reading).put("readingContextSource", "context_read")
        val content = JSONArray()
        if (args.optBoolean("includeImage", true)) {
            val edge = if (args.has("width")) args.optInt("width") else if (quality == "high") 1600 else 1000
            val rendered = capture(JSONObject().put("action", "render_tab").put("tabId", tab).put("expectedRevision", revision).put("width", edge), quality)
            rendered.error?.let { return toolResponse(rendered) }
            val image = rendered.result as? JSONObject
            if (image == null || image.optString("revision") != revision) return text(JSONObject().put("error", "The reading tab changed while its viewport was being captured; request the current view again."), true)
            content.put(JSONObject().put("type", "image").put("data", image.optString("data")).put("mimeType", image.optString("mime_type")))
            result.put("imagePreview", JSONObject().put("mimeType", image.optString("mime_type")).put("width", image.opt("width")).put("height", image.opt("height")).put("previewOnly", quality != "high"))
            image.optJSONObject("metadata")?.let { result.put("captureContext", it) }
        }
        val body = result.toString()
        if (body.toByteArray(Charsets.UTF_8).size > 48 * 1024) return text(JSONObject().put("error", "The current reading context exceeds the bounded response size."), true)
        return JSONObject().put("content", content.put(JSONObject().put("type", "text").put("text", body)))
    }

    private fun documentAction(args: JSONObject, origin: String): JSONObject {
        val action = args.optString("documentAction")
        val options = args.optJSONObject("options")
        var tab: String? = args.optString("tabId").ifEmpty { null }
        if (action == "snapshot") {
            if (tab == null) return text(JSONObject().put("error", "tabId is required for snapshot."), true)
            val quality = options?.optString("quality")?.ifEmpty { null } ?: "standard"
            val width = options?.takeIf { it.has("width") }?.optInt("width") ?: if (quality == "high") 1600 else 1000
            return imageResponse(capture(JSONObject().put("action", "render_tab").put("tabId", tab).put("width", width).apply {
                args.optString("expectedRevision").ifEmpty { null }?.let { put("expectedRevision", it) }
            }, quality))
        }
        if (options?.has("quality") == true || options?.has("width") == true) return text(JSONObject().put("error", "Snapshot width and quality options are only supported for documentAction snapshot."), true)
        if ((action == "get_context" || action == "outline") && tab == null) {
            tab = currentTab().let { (id, error) -> id ?: return text(JSONObject().put("error", error), true) }
        }
        val request = JSONObject().put("action", "document_action").put("documentAction", action)
        tab?.let { request.put("tabId", it) }
        for (key in listOf("expectedRevision", "content")) args.opt(key)?.takeIf { it != JSONObject.NULL }?.let { request.put(key, it) }
        options?.let { request.put("options", it); it.optString("jobId").ifEmpty { null }?.let { job -> request.put("jobId", job) } }
        val reply = rpc(request)
        return if (action == "job_status") exportResponse(reply, origin) else toolResponse(reply)
    }

    companion object {
        private const val MAX_BODY = 3 * 1024 * 1024
        private const val MAX_TEXT_BYTES = 64 * 1024
        private const val CHUNK = 512 * 1024
        private const val MAX_LEASES = 16
        private const val LEASE_MILLIS = 10 * 60_000L
        private val HOST = Regex("[A-Za-z0-9.-]{1,253}(:[0-9]{1,5})?")
        private const val RPC_TIMEOUT_SECONDS = 90L
        private val PROTOCOLS = listOf("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
    }
}
