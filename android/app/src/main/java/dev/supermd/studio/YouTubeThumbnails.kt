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

    /** The video id when [target] is a YouTube thumbnail URL (Live's card element). */
    fun thumbnailId(target: String): String? =
        THUMBNAIL.find(target)?.groupValues?.get(1)
    private val THUMBNAIL = Regex("^https://(?:img\\.youtube\\.com|i\\.ytimg\\.com)/vi/([A-Za-z0-9_-]{11})/")

    /**
     * Live's card, drawn as Read's: 16:9 at [width], rounded, the thumbnail
     * cropped from the middle (never recoloured for the theme), and the red play badge.
     */
    fun card(thumbnail: android.graphics.Bitmap?, width: Int, density: Float, surface: Int): android.graphics.Bitmap {
        val w = width.coerceAtLeast(1); val h = (w * 9 / 16).coerceAtLeast(1)
        val out = android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(out)
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG or android.graphics.Paint.FILTER_BITMAP_FLAG)
        val radius = 16 * density
        val clip = android.graphics.Path().apply { addRoundRect(0f, 0f, w.toFloat(), h.toFloat(), radius, radius, android.graphics.Path.Direction.CW) }
        canvas.clipPath(clip)
        paint.color = surface
        canvas.drawRect(0f, 0f, w.toFloat(), h.toFloat(), paint)
        if (thumbnail != null && thumbnail.width > 0 && thumbnail.height > 0) {
            // Crop fills the card from the middle: a 4:3 thumbnail loses its letterbox bars.
            val scale = maxOf(w.toFloat() / thumbnail.width, h.toFloat() / thumbnail.height)
            val sw = w / scale; val sh = h / scale
            val left = (thumbnail.width - sw) / 2; val top = (thumbnail.height - sh) / 2
            canvas.drawBitmap(thumbnail, android.graphics.Rect(left.toInt(), top.toInt(), (left + sw).toInt(), (top + sh).toInt()),
                android.graphics.RectF(0f, 0f, w.toFloat(), h.toFloat()), paint)
        }
        val bw = 64 * density; val bh = 44 * density
        val bx = (w - bw) / 2; val by = (h - bh) / 2
        paint.color = 0xE6FF0033.toInt()
        canvas.drawRoundRect(bx, by, bx + bw, by + bh, 14 * density, 14 * density, paint)
        paint.color = android.graphics.Color.WHITE
        val cx = w / 2f + 2 * density; val cy = h / 2f; val t = 9 * density
        canvas.drawPath(android.graphics.Path().apply { moveTo(cx - t * 0.8f, cy - t); lineTo(cx + t, cy); lineTo(cx - t * 0.8f, cy + t); close() }, paint)
        return out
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
