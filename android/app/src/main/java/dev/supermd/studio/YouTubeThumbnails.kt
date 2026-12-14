package dev.supermd.studio

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * YouTube card thumbnails (the best size YouTube has): fetched once from i.ytimg.com (the only remote
 * request a note makes, and only with Settings › Load web previews on),
 * kept in the cache directory and drawn through the shared picture cache.
 */
internal object YouTubeThumbnails {
    private const val MAX_BYTES = 2L shl 20
    private const val PREFERENCE = "webPreviews"
    private val ID = Regex("^[A-Za-z0-9_-]{6,20}$")
    private val previews = androidx.compose.runtime.mutableStateOf<Boolean?>(null)

    /** Settings › Load web previews (on by default); cards read it, so a change shows at once. */
    fun enabled(context: Context): Boolean =
        previews.value ?: context.getSharedPreferences("studio", 0).getBoolean(PREFERENCE, true).also { previews.value = it }

    fun setEnabled(context: Context, on: Boolean) {
        previews.value = on
        context.getSharedPreferences("studio", 0).edit().putBoolean(PREFERENCE, on).apply()
    }

    suspend fun load(context: Context, id: String, width: Int): Drawn? {
        if (!ID.matches(id) || !enabled(context)) return null
        val file = withContext(Dispatchers.IO) { fetch(context, id) } ?: return null
        return runCatching { Pictures.image("yt-$id-${file.length()}", width, false) { file.inputStream() } }.getOrNull()
    }

    /** The card's widest at 100% (dp), from the shared rules. */
    val maxWidth: Float by lazy { MarkdownEditing.youtubeThumbnailRules("dQw4w9WgXcQ")?.maxWidth ?: 760f }

    /**
     * The best thumbnail YouTube has, as every app picks it (shared rules):
     * 1280×720, else 640×480, else 480×360. A 404 is missing, and so is a
     * picture narrower than the rules allow (YouTube's 120×90 grey
     * placeholder, served with 200 OK). Cached as `<id>.hd.jpg`.
     */
    private fun fetch(context: Context, id: String): File? {
        val dir = File(context.cacheDir, "youtube").apply { mkdirs() }
        val rules = MarkdownEditing.youtubeThumbnailRules(id)
        val file = File(dir, rules?.file ?: "$id.hd.jpg")
        val minWidth = rules?.minWidth ?: 320
        if (file.length() > 0 && width(file) >= minWidth) return file
        val candidates = rules?.candidates ?: listOf("https://i.ytimg.com/vi/$id/hqdefault.jpg")
        val partial = File(dir, "$id.part")
        for (url in candidates) {
            if (!download(url, partial)) continue
            if (width(partial) >= minWidth && partial.renameTo(file)) {
                File(dir, "$id.jpg").delete() // the 480×360 copy older versions kept
                return file
            }
            partial.delete()
        }
        return null
    }

    private fun width(file: File): Int = runCatching {
        val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
        android.graphics.BitmapFactory.decodeFile(file.path, bounds)
        bounds.outWidth
    }.getOrDefault(-1)

    private fun download(url: String, target: File): Boolean = runCatching {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = 8000; connection.readTimeout = 8000
        connection.instanceFollowRedirects = false
        try {
            if (connection.responseCode != 200 || connection.contentLengthLong > MAX_BYTES) return false
            connection.inputStream.use { input ->
                target.outputStream().use { output ->
                    val buffer = ByteArray(16 * 1024); var total = 0L
                    while (true) {
                        val read = input.read(buffer); if (read < 0) break
                        total += read; if (total > MAX_BYTES) { target.delete(); return false }
                        output.write(buffer, 0, read)
                    }
                }
            }
            true
        } finally { connection.disconnect() }
    }.getOrDefault(false)
}
