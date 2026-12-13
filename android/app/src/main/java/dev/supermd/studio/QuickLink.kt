package dev.supermd.studio

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/**
 * The desktops' Cloud MCP quick link on the phone: a free Cloudflare quick
 * tunnel to [PhoneMcpServer], with no account and no Reze server.
 *
 * cloudflared is not in the APK. The first link downloads Reze's Android
 * build of it (pinned by SHA-256) into the app's files, as Python packages
 * arrive, and runs it through the system loader: Android lets an app load
 * code from its own files but not execute them directly.
 */
internal object QuickLink {
    sealed interface State {
        data object Off : State
        data class Downloading(val done: Long, val total: Long) : State
        data object Starting : State
        data class Online(val url: String) : State
        data class Failed(val reason: String) : State
    }

    var state: State by mutableStateOf(State.Off)
        private set

    private val main = Handler(Looper.getMainLooper())
    private var generation = 0
    private var server: PhoneMcpServer? = null
    private var process: Process? = null

    private const val PREFS = "quick_link"
    private const val TOKEN = "token"
    private const val TOKEN_IN_LINK = "token_in_link"
    private const val LAST_URL = "last_url"

    /** The access token every request must carry, made once per install. */
    fun token(context: Context): String {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.getString(TOKEN, null)?.let { return it }
        return newToken(context)
    }

    fun newToken(context: Context): String {
        val bytes = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val token = android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(TOKEN, token).apply()
        return token
    }

    fun tokenInLink(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(TOKEN_IN_LINK, true)
    fun setTokenInLink(context: Context, on: Boolean) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(TOKEN_IN_LINK, on).apply()

    /** The link an agent is given: with the token in its path when that is on (`/s/TOKEN/mcp`). */
    fun shareLink(context: Context, url: String): String =
        if (tokenInLink(context)) "${url.trimEnd('/')}/s/${token(context)}/mcp" else "${url.trimEnd('/')}/mcp"

    /** The last link, once it has stopped working (quick links never come back). */
    fun expiredUrl(context: Context): String? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(LAST_URL, null)?.takeIf { state !is State.Online }

    /** The window answering agents now (the last one resumed); null while none is open. */
    @Volatile var router: ((JSONObject, (Any?, String?) -> Unit) -> Unit)? = null
    @Volatile var validator: ((JSONObject) -> Unit)? = null

    private fun route(request: JSONObject, reply: (Any?, String?) -> Unit) {
        val to = router ?: return reply(null, "Reze is not showing a note. Open it on a note and retry.")
        to(request, reply)
    }

    fun start(context: Context) {
        if (state is State.Online || state is State.Starting || state is State.Downloading) return
        val app = context.applicationContext
        val run = ++generation
        state = State.Starting
        Thread({
            try {
                val binary = install(app, run)
                if (run != generation) return@Thread
                val mcp = PhoneMcpServer(app, token(app), ::route) { request -> validator?.invoke(request) }
                val port = mcp.start()
                server = mcp
                launch(app, binary, port, run)
            } catch (error: Throwable) {
                post(run) { stopProcesses(); state = State.Failed(error.message ?: error.javaClass.simpleName) }
            }
        }, "reze-quick-link").apply { isDaemon = true }.start()
    }

    /** Ends the link. [forget] (a Stop in Settings) also drops it from the "last link" note, which is for links Reze's closing ended. */
    fun stop(forget: Context? = null) {
        forget?.getSharedPreferences(PREFS, Context.MODE_PRIVATE)?.edit()?.remove(LAST_URL)?.apply()
        generation++
        stopProcesses()
        state = State.Off
    }

    private fun stopProcesses() {
        process?.destroy()
        process = null
        server?.stop()
        server = null
    }

    private fun post(run: Int, block: () -> Unit) = main.post { if (run == generation) block() }

    // --- cloudflared ---

    private data class Download(val asset: String, val sha256: String)

    /** Reze's builds of cloudflared [CLOUDFLARED_VERSION] for Android, one per ABI. */
    private val BUILDS = mapOf(
        "arm64-v8a" to Download("cloudflared-android-arm64", "01f5fbe1edd93965b634ea68223ae32e97a16b13cb1ccaecc38f1fb418c9d5d0"),
        "armeabi-v7a" to Download("cloudflared-android-arm", "6195077a23dc4d8a6bf08669ca7319e863b3f29da408f13def4ab2da5874ff43"),
        "x86_64" to Download("cloudflared-android-amd64", "f9570076e439f4bd625875c49b781e5307ae8ce0ab781e22891c2a9daefb7165"),
    )
    private const val CLOUDFLARED_VERSION = "2026.12.0"
    private const val RELEASE = "https://github.com/YashMahawa/reze/releases/download/cloudflared-android-$CLOUDFLARED_VERSION"

    private fun install(context: Context, run: Int): File {
        val abi = android.os.Build.SUPPORTED_ABIS.firstOrNull { it in BUILDS } ?: error("Quick links are not available for this phone's processor.")
        val build = BUILDS.getValue(abi)
        val folder = File(context.filesDir, "tools").apply { mkdirs() }
        val target = File(folder, "cloudflared-$CLOUDFLARED_VERSION")
        if (target.isFile && sha256(target) == build.sha256) return target
        folder.listFiles()?.filter { it.name.startsWith("cloudflared") }?.forEach { it.delete() }
        val partial = File(folder, "cloudflared.part")
        val client = OkHttpClient.Builder().connectTimeout(20, TimeUnit.SECONDS).readTimeout(60, TimeUnit.SECONDS).build()
        client.newCall(Request.Builder().url("$RELEASE/${build.asset}").build()).execute().use { response ->
            check(response.isSuccessful) { "Could not download the tunnel tool (HTTP ${response.code})." }
            val body = response.body ?: error("Could not download the tunnel tool.")
            val total = body.contentLength()
            var done = 0L
            var shown = 0L
            body.byteStream().use { input ->
                partial.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        if (run != generation) error("Stopped")
                        val read = input.read(buffer)
                        if (read < 0) break
                        output.write(buffer, 0, read)
                        done += read
                        if (done - shown > 256 * 1024) { shown = done; val now = done; post(run) { state = State.Downloading(now, total) } }
                    }
                }
            }
        }
        check(sha256(partial) == build.sha256) { partial.delete(); "The downloaded tunnel tool did not match its checksum." }
        partial.setExecutable(true, true)
        check(partial.renameTo(target)) { "Could not install the tunnel tool." }
        post(run) { state = State.Starting }
        return target
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) { val read = input.read(buffer); if (read < 0) break; digest.update(buffer, 0, read) }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun launch(context: Context, binary: File, port: Int, run: Int) {
        val linker = if (android.os.Process.is64Bit()) "/system/bin/linker64" else "/system/bin/linker"
        val origin = "127.0.0.1:$port"
        val builder = ProcessBuilder(linker, binary.absolutePath, "tunnel", "--no-autoupdate", "--config", "/dev/null",
            "--url", "http://$origin", "--http-host-header", origin)
            .redirectErrorStream(true)
            .directory(binary.parentFile)
        builder.environment().apply {
            put("HOME", binary.parentFile!!.absolutePath)
            // Android has no /etc/resolv.conf: names go through its own resolver.
            put("GODEBUG", "netdns=cgo")
        }
        val started = builder.start()
        process = started
        val deadline = System.currentTimeMillis() + 45_000
        main.postDelayed({ if (run == generation && state is State.Starting) { stopProcesses(); state = State.Failed("Cloudflare did not answer in time. Check the connection and try again.") } }, deadline - System.currentTimeMillis())
        var url: String? = null
        val tail = ArrayDeque<String>()
        started.inputStream.bufferedReader().useLines { lines ->
            for (line in lines) {
                if (run != generation) break
                tail.addLast(line); if (tail.size > 12) tail.removeFirst()
                if (url == null) url = quickTunnelUrl(line)
                if (line.contains("Registered tunnel connection") && url != null && state !is State.Online) {
                    val link = url!!
                    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(LAST_URL, link).apply()
                    // A new name takes a moment to resolve publicly: showing it
                    // early invites a resolver to cache "no such host".
                    main.postDelayed({ if (run == generation) state = State.Online(link) }, 2500)
                }
            }
        }
        val reason = readableError(tail.joinToString("\n"))
        post(run) { stopProcesses(); state = State.Failed(reason) }
    }

    /** The public quick-tunnel address in a cloudflared log line (the desktops' rule). */
    internal fun quickTunnelUrl(line: String): String? {
        val at = line.indexOf("https://").takeIf { it >= 0 } ?: return null
        val candidate = line.substring(at).takeWhile { it.isLetterOrDigit() && it.code < 128 || it in ":/.-" }
        val host = candidate.removePrefix("https://").trimEnd('/')
        val name = host.removeSuffix(".trycloudflare.com").takeIf { it != host } ?: return null
        return if (name.isNotEmpty() && name != "api" && name.all { it.isLetterOrDigit() && it.code < 128 || it == '-' }) "https://$host" else null
    }

    private fun readableError(log: String): String = when {
        log.contains("429") || log.contains("Too Many Requests", ignoreCase = true) -> "Cloudflare is limiting new quick links from this network. Wait a few minutes and try again."
        log.contains("no such host", ignoreCase = true) || log.contains("dial tcp", ignoreCase = true) -> "Could not reach Cloudflare. Check the connection and try again."
        else -> "The tunnel stopped. Try again."
    }
}
