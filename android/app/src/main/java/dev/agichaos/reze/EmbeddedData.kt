package dev.agichaos.reze

import android.graphics.Canvas
import android.graphics.Paint
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ReplacementSpan

/** A `data:` address longer than this shows as a chip in the editors. */
internal const val EMBEDDED_LEAST = 2_000

/**
 * The long `data:` addresses (pictures written into the note) in [from]..[to]
 * of [text]: each from `data:` to the first character an address cannot hold.
 */
internal fun embeddedData(text: CharSequence, from: Int = 0, to: Int = text.length): List<IntRange> {
    if (to - from < EMBEDDED_LEAST) return emptyList()
    val out = ArrayList<IntRange>()
    var at = TextUtils.indexOf(text, "data:", from, to)
    while (at in 0 until to) {
        var end = at + 5
        while (end < to && text[end].let { it > ' ' && it !in "()<>\"'`" }) end++
        if (end - at >= EMBEDDED_LEAST) out += at until end
        at = TextUtils.indexOf(text, "data:", end, to)
    }
    return out
}

/**
 * Stands for a picture's data in the editors. As text, a megabyte on one line
 * is measured whole again each time its line changes, which froze the app for
 * as long as such a note was open. The note's own text is unchanged.
 */
internal class EmbeddedDataSpan(private val label: String) : ReplacementSpan() {
    /** A picture or hidden source laid over the line draws there instead. */
    private fun covered(text: CharSequence, start: Int, end: Int) = !startsAt(text, start) ||
        text is Spanned && text.getSpans(start, end, ReplacementSpan::class.java).any { it !== this }

    override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        if (covered(text, start, end)) return 0
        if (fm != null) paint.getFontMetricsInt(fm)
        return kotlin.math.ceil(paint.measureText(label)).toInt()
    }

    override fun draw(canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
        if (covered(text, start, end)) return
        val alpha = paint.alpha
        paint.alpha = alpha * 6 / 10
        canvas.drawText(label, x, y.toFloat(), paint)
        paint.alpha = alpha
    }
}

/** Whether [start] is where this span starts: other spans inside it split the run, and only the first piece draws. */
internal fun ReplacementSpan.startsAt(text: CharSequence, start: Int) = text !is Spanned || text.getSpanStart(this) == start

/** [source]'s part with its embedded data under chips, or null when it has none. */
internal fun withEmbeddedData(source: CharSequence, start: Int, end: Int): CharSequence? {
    val found = embeddedData(source, start, end)
    if (found.isEmpty()) return null
    val out = SpannableStringBuilder(source, start, end)
    found.forEach { range ->
        val from = range.first - start; val to = range.last + 1 - start
        if (out.getSpans(from, to, EmbeddedDataSpan::class.java).isNotEmpty()) return@forEach
        val type = source.subSequence(range.first, minOf(range.first + 40, range.last)).toString().substringBefore(',').substringBefore(';')
        out.setSpan(EmbeddedDataSpan("$type… ${(range.last + 1 - range.first + 1023) / 1024} KB"), from, to, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    return out
}

/** [source] in a cache key: a picture's own data by its length and hash, not a megabyte copied into every key. */
internal fun sourceKey(source: String): String = if (source.length < EMBEDDED_LEAST) source else "data|${source.length}|${source.hashCode()}"
