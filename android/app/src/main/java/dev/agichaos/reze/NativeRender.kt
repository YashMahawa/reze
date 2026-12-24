package dev.agichaos.reze

import android.content.ComponentCallbacks2
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.InputStream
import java.nio.ByteBuffer

/** The shared Rust core (reze-core): document blocks, maths and diagrams. */
internal object NativeRender {
    init { System.loadLibrary("reze_core") }
    @JvmStatic external fun document(markdown: String): String
    @JvmStatic external fun exportObsidian(markdown: String, name: String, paths: String, output: String): String
    @JvmStatic external fun live(markdown: String): String
    /** The shared code lexer: flat (start, end, kind) triples, kind as [TOKEN_KEYWORD]… */
    @JvmStatic external fun codeSpans(language: String, code: String): IntArray?
    @JvmStatic external fun formulas(snippets: String, pxPerPt: Float, ink: String): ByteArray
    @JvmStatic external fun picture(source: String, mermaid: Boolean, dark: Boolean, width: Float, density: Float, body: Float): ByteArray
    /** A Mermaid diagram drawn in the theme's own colours (`android_native::themed_diagram`), as GTK draws it. */
    @JvmStatic external fun themedDiagram(source: String, paper: Int, accent: Int, width: Float, density: Float, body: Float): ByteArray
    @JvmStatic external fun themedPicture(source: String, paper: Int, ink: Int, monochrome: Boolean, width: Float, density: Float, body: Float): ByteArray
    @JvmStatic external fun themedSvgText(source: String, paper: Int, ink: Int, monochrome: Boolean): String
    @JvmStatic external fun themedDiagramSvg(source: String, paper: Int, accent: Int): String
    @JvmStatic external fun svgRegion(source: String, fullWidth: Float, x: Float, y: Float, width: Int, height: Int): ByteArray
    /** An agent document operation on [content]: `{"result": …}` or `{"error": "…"}`. */
    @JvmStatic external fun agent(request: String, content: String): String
    /** An editing transform of the shared core (`android_native::edit_json`); offsets are UTF-16. */
    @JvmStatic external fun edit(request: String): String
    /** A GIF's `[width, height, frames]`, or an empty array when it is not a well-formed GIF. */
    @JvmStatic external fun gifFrames(bytes: ByteArray): IntArray
    /** A web picture's `{"url", "state", "path"}` (`android_native::web_image_json`). */
    @JvmStatic external fun webImage(dir: String, target: String, enabled: Boolean): String
    /** Ends a download the core asked for: the picture's bytes, or null when it failed. */
    @JvmStatic external fun webImageFinish(dir: String, url: String, bytes: ByteArray?): String
    /** A web picture's placeholder card laid out by the shared core (`web_image_card_json`). */
    @JvmStatic external fun webImageCard(url: String, alt: String, failed: Boolean, failedText: String, width: Float, em: Float): String
}

/** A drawn picture; [baseline] is pixels from the top (maths only). */
internal class Drawn(val bitmap: Bitmap, val baseline: Float, val sharp: Float = 1f, private val plain: Drawn? = null) {
    /**
     * Layout size: a formula drawn [sharp] times finer for a zoomed page keeps
     * the size of the [plain] one exactly (dividing the finer pixels rounds
     * differently, which moved lines as the zoom passed 100%).
     */
    val width: Float get() = plain?.width ?: (bitmap.width / sharp)
    val height: Float get() = plain?.height ?: (bitmap.height / sharp)
    val base: Float get() = plain?.base ?: (baseline / sharp)
}

/**
 * Every bitmap the reader shows, in one LRU bounded to 1/8 of the heap and
 * drawn on two worker threads, so scrolling a long note never grows memory
 * and the main thread never decodes or typesets.
 */
internal object Pictures {
    private val cache = object : LruCache<String, Drawn>((Runtime.getRuntime().maxMemory() / 8).toInt()) {
        override fun sizeOf(key: String, value: Drawn) = value.bitmap.allocationByteCount
    }
    /** Pixels per CSS pixel: diagrams and SVGs show at their natural size. */
    private val density = android.content.res.Resources.getSystem().displayMetrics.density
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    private val worker = Dispatchers.Default.limitedParallelism(2)

    private val typeset = Semaphore(1)

    fun cached(key: String): Drawn? = cache.get(key)

    fun store(key: String, drawn: Drawn) { keep(key, drawn) }

    /** What was drawn while the page was magnified, up to nine times the pixels it needs at 100%. */
    private val zoomed = HashSet<String>()
    @Volatile private var magnified = false
    private fun keep(key: String, drawn: Drawn) {
        cache.put(key, drawn)
        if (magnified) synchronized(zoomed) { zoomed += key }
    }

    /** The page is [on] a zoom above 100%, or back from one: its large drawings are let go. */
    fun magnify(on: Boolean) {
        magnified = on
        if (!on) synchronized(zoomed) { zoomed.toList().also { zoomed.clear() } }.forEach(cache::remove)
    }

    /** Drops every drawn picture (a note closed: the open ones redraw what they show). */
    fun evictAll() = cache.evictAll()

    fun trim(level: Int) {
        if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) LastDrawn.evictAll()
        if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) cache.evictAll()
        else if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) cache.trimToSize(cache.maxSize() / 2)
    }

    /** Device pixels per typesetting point: formulas are set at 18 pt and
     *  shown 1.19× the body size, as KaTeX's 1.21em in the Qt reader. */
    fun mathScale(emPx: Float) = emPx / 18f * 1.19f

    fun mathKey(tex: String, display: Boolean, pxPerPt: Float, ink: Int) = "m|$display|$pxPerPt|$ink|$tex"

    /** Typesets the uncached formulas of one block in a single engine run. */
    suspend fun formulas(items: List<Pair<String, Boolean>>, pxPerPt: Float, ink: Int): List<Drawn?> {
        val keys = items.map { (tex, display) -> mathKey(tex, display, pxPerPt, ink) }
        val pictures = arrayOfNulls<Drawn>(items.size)
        val color = "#%06x".format(ink and 0xffffff)
        for (positions in items.indices.chunked(16)) {
            withContext(worker) {
                typeset.withPermit {
                    val missing = positions.filter { cache.get(keys[it]) == null }.distinctBy { keys[it] }
                    if (missing.isNotEmpty()) {
                        fun draw(indices: List<Int>): List<Drawn?> {
                            val snippets = JSONArray(indices.map { JSONObject().put("tex", items[it].first).put("display", items[it].second) })
                            return unpack(NativeRender.formulas(snippets.toString(), pxPerPt, color))
                        }
                        val batch = draw(missing)
                        ensureActive()
                        missing.forEachIndexed { slot, position ->
                            val picture = batch.getOrNull(slot) ?: if (missing.size > 1) draw(listOf(position)).firstOrNull() else null
                            ensureActive()
                            if (picture != null) keep(keys[position], picture)
                        }
                    }
                    positions.forEach { pictures[it] = cache.get(keys[it]) }
                }
            }
        }
        return pictures.asList()
    }

    /**
     * A Mermaid diagram or SVG source, fitted to [width] pixels. [sharp] draws
     * it that many times finer (a zoomed page): its natural size times the
     * screen density is the cap, so a small diagram re-drawn only wider came
     * back the same size and blurred when magnified.
     */
    suspend fun vector(source: String, mermaid: Boolean, dark: Boolean, width: Int, sharp: Float = 1f, body: Float = 0f): Drawn? {
        val key = "v|$mermaid|$dark|$width|$sharp|$body|${source.hashCode()}|${source.length}"
        cache.get(key)?.let { return it }
        return withContext(worker) {
            unpack(NativeRender.picture(source, mermaid, dark, width.toFloat(), density * sharp, body)).firstOrNull()?.also { keep(key, it) }
        }
    }

    /**
     * A Mermaid diagram drawn straight in the theme ([paper] page, its text
     * tone and [accent]), fitted to [width] pixels, as GTK draws it. It needs
     * no recolouring: recolouring a diagram drawn in the warm built-in palette
     * left half-tinted text on half-tinted node fills in dark themes.
     */
    suspend fun mermaid(source: String, paper: Int, accent: Int, width: Int, sharp: Float = 1f, body: Float = 0f): Drawn? {
        val key = "m|$paper|$accent|$width|$sharp|$body|${source.hashCode()}|${source.length}"
        cache.get(key)?.let { return it }
        return withContext(worker) {
            // [sharp] as for [vector]: a zoomed page draws the diagram finer, not only wider.
            unpack(NativeRender.themedDiagram(source, paper, accent, width.toFloat(), density * sharp, body)).firstOrNull()?.also { keep(key, it) }
        }
    }

    /** Whether Settings › Images & diagrams themes SVG pictures paint by paint, as GTK does. */
    fun themesSvg(mode: String): Boolean = mode == "auto" || mode == "monochrome"

    /**
     * An SVG picture recoloured for the theme paint by paint, as GTK does
     * (shared `svg_theme`): neutral paper and ink follow [paper] and [ink],
     * coloured shapes keep their colour and each label is made to read on
     * the shape under it. Recolouring the drawn pixels instead left grey
     * labels on orange and teal boxes in dark themes.
     */
    suspend fun themedVector(source: String, paper: Int, ink: Int, mode: String, width: Int, sharp: Float = 1f, body: Float = 0f): Drawn? {
        val key = "tv|$paper|$ink|$mode|$width|$sharp|$body|${source.hashCode()}|${source.length}"
        cache.get(key)?.let { return it }
        return withContext(worker) {
            unpackOne(NativeRender.themedPicture(source, paper, ink, mode == "monochrome", width.toFloat(), density * sharp, body))
                ?.also { keep(key, it) }
        }
    }

    /** An SVG file, [themedVector]. */
    suspend fun themedImage(paper: Int, ink: Int, mode: String, width: Int, open: () -> InputStream, sharp: Float = 1f, body: Float = 0f): Drawn? {
        val text = withContext(worker) { open().use { it.readBytes().toString(Charsets.UTF_8) } }
        return themedVector(text, paper, ink, mode, width, sharp, body)
    }

    /**
     * An SVG for the full-screen viewer, up to [maxSide] pixels, never cached,
     * with what the viewer needs to draw the part on screen sharp again once
     * zoomed in: the SVG and the recolouring of its pixels, if any.
     */
    suspend fun viewerSvg(svg: String, maxSide: Int, adapt: ((Bitmap) -> Bitmap)?): ViewerContent? = withContext(worker) {
        val drawn = unpackOne(NativeRender.picture(svg, false, false, maxSide.toFloat(), 8f, 0f)) ?: return@withContext null
        val bitmap = adapt?.let { runCatching { it(drawn.bitmap) }.getOrNull() } ?: drawn.bitmap
        ViewerContent.Still(bitmap, ViewerSharpen(svg, adapt))
    }

    /** A Mermaid diagram in the theme ([mermaid]) for the viewer, redrawn sharp when zoomed. */
    suspend fun viewerDiagram(source: String, paper: Int, accent: Int, maxSide: Int): ViewerContent? {
        val svg = withContext(worker) { NativeRender.themedDiagramSvg(source, paper, accent) }.takeIf { it.isNotEmpty() } ?: return null
        return viewerSvg(svg, maxSide, null)
    }

    /** An SVG recoloured for the theme ([themedVector]) for the viewer, redrawn sharp when zoomed. */
    suspend fun viewerThemedSvg(source: String, paper: Int, ink: Int, mode: String, maxSide: Int): ViewerContent? {
        val svg = withContext(worker) { NativeRender.themedSvgText(source, paper, ink, mode == "monochrome") }.takeIf { it.isNotEmpty() } ?: source
        return viewerSvg(svg, maxSide, null)
    }

    /**
     * The [width] x [height] pixels at ([x], [y]) of [sharpen]'s SVG drawn
     * [fullWidth] pixels across, recoloured as the viewer's picture is.
     */
    suspend fun region(sharpen: ViewerSharpen, fullWidth: Float, x: Float, y: Float, width: Int, height: Int): Bitmap? = withContext(worker) {
        val drawn = unpackOne(NativeRender.svgRegion(sharpen.svg, fullWidth, x, y, width, height)) ?: return@withContext null
        sharpen.adapt?.let { runCatching { it(drawn.bitmap) }.getOrNull() } ?: drawn.bitmap
    }

    /** A note picture, decoded no larger than [width] pixels across. */
    suspend fun image(key: String, width: Int, svg: Boolean, body: Float = 0f, open: () -> InputStream): Drawn? {
        val sized = "i|$width|${if (svg) body else 0f}|$key"
        cache.get(sized)?.let { return it }
        return withContext(worker) {
            val drawn = if (svg) {
                val text = open().use { it.readBytes().toString(Charsets.UTF_8) }
                unpack(NativeRender.picture(text, false, false, width.toFloat(), density, body)).firstOrNull()
            } else {
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                open().use { BitmapFactory.decodeStream(it, null, bounds) }
                var sample = 1
                while (bounds.outWidth / (sample * 2) >= width) sample *= 2
                // Never hold more than 16 MiB for one picture, whatever its size.
                while (bounds.outWidth.toLong() * bounds.outHeight * 4 / (sample.toLong() * sample) > 16L shl 20) sample *= 2
                val options = BitmapFactory.Options().apply { inSampleSize = sample }
                open().use { BitmapFactory.decodeStream(it, null, options) }?.let { Drawn(it, 0f) }
            }
            drawn?.also { keep(sized, it) }
        }
    }

    fun unpackOne(bytes: ByteArray): Drawn? = unpack(bytes).firstOrNull()

    /** Reads `[width, height, baseline]` headers and premultiplied RGBA rows. */
    private fun unpack(bytes: ByteArray): List<Drawn?> {
        val buffer = ByteBuffer.wrap(bytes)
        val out = ArrayList<Drawn?>()
        while (buffer.remaining() >= 12) {
            val width = buffer.int
            val height = buffer.int
            val baseline = Float.fromBits(buffer.int)
            val length = width * height * 4
            if (length == 0 || buffer.remaining() < length) { out.add(null); continue }
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(bytes, buffer.position(), length))
            buffer.position(buffer.position() + length)
            out.add(Drawn(bitmap, baseline))
        }
        return out
    }
}
