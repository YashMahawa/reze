package dev.agichaos.reze

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Pictures linked from the web (`![alt](https://…)`), as on the desktop and in
 * Obsidian: the note keeps the link, Read and Live show the picture from a
 * disposable cache. The rules (which links count, the cache, its 200 MB LRU,
 * the 60 s pause after a failure, which bytes are pictures) are the shared
 * core's `reze_portable::web_image`; this side only downloads, through the
 * same public-address checks as every other request the app makes.
 */
internal object WebImages {
    private const val PREFERENCE = "webImages"
    private val shown = mutableStateOf<Boolean?>(null)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val listeners = CopyOnWriteArraySet<() -> Unit>()
    @Volatile private var directory: File? = null

    /** Bumped when a download ends or the setting changes: web pictures look again. */
    val generation = mutableIntStateOf(0)

    sealed interface State {
        data class Cached(val file: File) : State
        /** The placeholder card: loading (or the setting is off) or [failed]. */
        data class Card(val url: String, val failed: Boolean) : State
    }

    fun init(context: Context) {
        if (directory == null) directory = File(context.applicationContext.cacheDir, "web-images")
    }

    /** Settings › Show web images (on by default). */
    fun enabled(context: Context): Boolean =
        shown.value ?: context.getSharedPreferences("studio", 0).getBoolean(PREFERENCE, true).also { shown.value = it }

    fun setEnabled(context: Context, on: Boolean) {
        shown.value = on
        context.getSharedPreferences("studio", 0).edit().putBoolean(PREFERENCE, on).apply()
        changed()
    }

    /** Whether [target] may be a web picture (the core decides): a cheap test before any work. */
    fun maybeWeb(target: String): Boolean = target.startsWith("//") || target.regionMatches(0, "http", 0, 4, ignoreCase = true)

    /** Called on the main thread whenever web pictures may look different. */
    fun addListener(listener: () -> Unit) { listeners += listener }
    fun removeListener(listener: () -> Unit) { listeners -= listener }

    /**
     * What [target] shows now, or null when it is no web picture. The first
     * viewer of an uncached picture starts its download; everyone hears
     * (through [generation] and the listeners) when it ends. Blocking I/O.
     */
    fun state(context: Context, target: String): State? {
        if (!maybeWeb(target)) return null
        init(context)
        val dir = directory ?: return null
        val reply = runCatching { JSONObject(NativeRender.webImage(dir.path, target, enabled(context))) }.getOrNull() ?: return null
        val url = reply.optString("url")
        return when (reply.optString("state")) {
            "cached" -> State.Cached(File(reply.getString("path")))
            "start" -> { download(dir, url); State.Card(url, failed = false) }
            "pending", "off" -> State.Card(url, failed = false)
            "failed" -> State.Card(url, failed = true)
            else -> null
        }
    }

    /** The cached file of a web picture, starting its download when it is not cached yet. */
    fun cachedFile(context: Context, target: String): File? = (state(context, target) as? State.Cached)?.file

    /** The cache folder for the PDF engine once [targets] are downloaded (waiting up to 20 s each);
     *  "" when web pictures are off. */
    suspend fun forExport(context: Context, targets: List<String>): String = withContext(Dispatchers.IO) {
        if (!enabled(context)) return@withContext ""
        for (target in targets.filter(::maybeWeb).distinct()) {
            var waited = 0
            while (waited < 20_000) {
                val now = state(context, target)
                if (now !is State.Card || now.failed) break
                delay(250); waited += 250
            }
        }
        directory?.path.orEmpty()
    }

    private fun download(dir: File, url: String) {
        scope.launch {
            var bytes: ByteArray? = null
            try {
                bytes = download(url, MAX_WEB_IMAGE_BYTES)
            } catch (_: Exception) {
            } finally {
                // Always report back: an unreported download would stay "loading" for good.
                runCatching { NativeRender.webImageFinish(dir.path, url, bytes) }
                withContext(Dispatchers.Main) { changed() }
            }
        }
    }

    private fun changed() {
        generation.intValue++
        listeners.forEach { it() }
    }

    /**
     * The placeholder card, as the desktop draws it: a picture glyph, the alt
     * text at the body size, then the reason and site a step smaller, laid out
     * by the shared core for a column [width] px wide whose body text is [em] px.
     */
    fun card(url: String, alt: String, failed: Boolean, failedText: String, width: Int, em: Float, density: Float,
        surface: Int, text: Int, muted: Int, typeface: Typeface = Typeface.DEFAULT): Bitmap? = runCatching {
        val layout = JSONObject(NativeRender.webImageCard(url, alt, failed, failedText, width / density, em / density))
        drawCard(layout, width, density, surface, text, muted, typeface)
    }.getOrNull()

    internal fun drawCard(layout: JSONObject, width: Int, density: Float, surface: Int, text: Int, muted: Int, typeface: Typeface): Bitmap {
        val height = (layout.getDouble("height") * density).toInt().coerceAtLeast(1)
        val bitmap = Bitmap.createBitmap(width.coerceAtLeast(1), height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = surface
        canvas.drawRoundRect(RectF(0f, 0f, width.toFloat(), height.toFloat()), 16 * density, 16 * density, paint)
        // The picture glyph: a frame, a hill and a sun on a 34 × 28 grid.
        val k = layout.getDouble("scale").toFloat() * density
        val centre = width / 2f
        canvas.save()
        canvas.translate(centre - 17 * k, layout.getDouble("glyphTop").toFloat() * density)
        canvas.scale(k, k)
        paint.style = Paint.Style.STROKE; paint.strokeWidth = 2f; paint.color = muted
        paint.strokeJoin = Paint.Join.ROUND; paint.strokeCap = Paint.Cap.ROUND
        canvas.drawRoundRect(RectF(1f, 1f, 33f, 27f), 6f, 6f, paint)
        canvas.drawPath(Path().apply { moveTo(2f, 23f); rLineTo(9f, -9f); rLineTo(7f, 6f); rLineTo(5f, -4f); rLineTo(10f, 8f) }, paint)
        paint.style = Paint.Style.FILL
        canvas.drawCircle(23f, 9f, 3f, paint)
        canvas.restore()
        paint.textAlign = Paint.Align.CENTER
        fun lines(name: String, middles: List<Float>, size: Float, color: Int, face: Typeface) {
            val list = layout.getJSONArray(name)
            paint.textSize = size * density; paint.color = color; paint.typeface = face
            val metrics = paint.fontMetrics
            for (i in 0 until minOf(list.length(), middles.size)) {
                // Centred on its middle, as SVG's dominant-baseline: central.
                canvas.drawText(list.getString(i), centre, middles[i] * density - (metrics.ascent + metrics.descent) / 2, paint)
            }
        }
        val titleMiddles = layout.getJSONArray("titleMiddles").let { m -> List(m.length()) { m.getDouble(it).toFloat() } }
        val strong = if (android.os.Build.VERSION.SDK_INT >= 28) Typeface.create(typeface, 600, false) else Typeface.create(typeface, Typeface.BOLD)
        lines("title", titleMiddles, layout.getDouble("titleSize").toFloat(), text, strong)
        val detailMiddle = layout.getDouble("detailMiddle").toFloat()
        lines("detail", List(layout.getJSONArray("detail").length()) { detailMiddle }, layout.getDouble("detailSize").toFloat(), muted, typeface)
        return bitmap
    }
}

/** The largest web picture kept (the core's MAX_IMAGE). */
internal const val MAX_WEB_IMAGE_BYTES = 25_000_000
