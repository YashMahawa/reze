package dev.agichaos.reze

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextDirectionHeuristics
import android.text.style.ReplacementSpan

/** Cells of a Markdown table row, without its outer pipes; `\|` stays text. */
internal fun tableRow(line: String): List<String> {
    val cells = ArrayList<String>()
    val cell = StringBuilder()
    var index = 0
    val body = line.trim().removePrefix("|").let { if (it.endsWith("|") && !it.endsWith("\\|")) it.dropLast(1) else it }
    while (index < body.length) {
        val character = body[index]
        if (character == '\\' && body.getOrNull(index + 1) == '|') { cell.append('|'); index += 2; continue }
        if (character == '|') { cells += cell.toString().trim(); cell.clear() } else cell.append(character)
        index++
    }
    cells += cell.toString().trim()
    return cells
}

private val inlineMath = Regex("""\$([^$\n]+)\$""")

/** The inline formulas in a table's source, to typeset before drawing it. */
internal fun tableFormulas(source: String) = inlineMath.findAll(source).map { it.groupValues[1] }.distinct().toList()

/** A typeset formula inside a table cell, sitting on the text baseline. */
private class CellMath(val drawn: Drawn) : ReplacementSpan() {
    override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        if (fm != null) {
            fm.ascent = minOf(fm.ascent, -drawn.baseline.toInt()); fm.top = fm.ascent
            fm.descent = maxOf(fm.descent, drawn.bitmap.height - drawn.baseline.toInt()); fm.bottom = fm.descent
        }
        return drawn.bitmap.width
    }
    override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
        if (!drawn.bitmap.isRecycled) c.drawBitmap(drawn.bitmap, x, y - drawn.baseline, null)
    }
}

private val cellInline = Regex("""\*\*(.+?)\*\*|`([^`]+)`|\$([^$\n]+)\$""")

/** A cell's text as Read shows it: **bold**, `code` and typeset formulas. */
private fun cellText(cell: String, maths: Map<String, Drawn>): CharSequence {
    if ('*' !in cell && '`' !in cell && '$' !in cell) return cell
    val out = SpannableStringBuilder()
    var last = 0
    cellInline.findAll(cell).forEach { match ->
        out.append(cell, last, match.range.first)
        val start = out.length
        when {
            match.groups[1] != null -> {
                out.append(cellText(match.groupValues[1], maths))
                out.setSpan(android.text.style.StyleSpan(Typeface.BOLD), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            match.groups[2] != null -> {
                out.append(match.groupValues[2])
                out.setSpan(android.text.style.TypefaceSpan("monospace"), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            else -> {
                val drawn = maths[match.groupValues[3]]
                if (drawn == null) out.append(match.value) else {
                    out.append('\uFFFC')
                    out.setSpan(CellMath(drawn), out.length - 1, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
            }
        }
        last = match.range.last + 1
    }
    return out.append(cell, last, cell.length)
}

private val delimiter = Regex("""^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$""")

/**
 * A Live table drawn as a grid fitted to [width]: header row in bold, long
 * cells wrapped. Null when it would pass the bitmap budget, so a very long
 * table stays as (monospace) source instead of costing memory.
 */
internal fun drawTable(source: String, width: Int, textSize: Float, look: LiveLook, density: Float, maths: Map<String, Drawn> = emptyMap()): Drawn? {
    val rows = source.lines().filter { it.isNotBlank() && !delimiter.matches(it) }.map(::tableRow)
    val columns = rows.maxOfOrNull { it.size } ?: return null
    if (columns == 0 || width <= 0) return null
    val pad = 8 * density
    val plain = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { this.textSize = textSize; color = look.ink }
    val bold = TextPaint(plain).apply { typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD) }
    val text = { cell: String -> cellText(cell, maths) }
    // The shared rule (tableColumnWidths, as Read and the desktops): words
    // and formulas stay whole, prose wraps before anything squeezes. A table
    // too wide even then keeps that layout and the picture is scaled down to
    // the column, never cut.
    val measures = List(columns) { column ->
        var word = 0f; var formula = 0f; var line = 0f
        rows.forEachIndexed { row, cells ->
            val paint = if (row == 0) bold else plain
            val content = text(cells.getOrElse(column) { "" })
            line = maxOf(line, Layout.getDesiredWidth(content, paint))
            var start = 0
            for (end in 0..content.length) {
                if (end == content.length || content[end].isWhitespace()) {
                    if (end > start) {
                        val piece = content.subSequence(start, end)
                        val w = Layout.getDesiredWidth(piece, paint)
                        if (piece is android.text.Spanned && piece.getSpans(0, piece.length, CellMath::class.java).isNotEmpty()) formula = maxOf(formula, w)
                        else word = maxOf(word, w)
                    }
                    start = end + 1
                }
            }
        }
        ColumnMeasure(word + 2 * pad, if (formula > 0f) formula + 2 * pad else 0f, line + 2 * pad)
    }
    // Rounded up: a column cut a fraction short of its words wraps the last letter.
    val widths = tableColumnWidths(measures, width.toFloat(), textSize).first.map { kotlin.math.ceil(it).toInt() + 1 }
    val layouts = rows.mapIndexed { row, cells ->
        List(columns) { column ->
            val content = text(cells.getOrElse(column) { "" })
            StaticLayout.Builder.obtain(content, 0, content.length, if (row == 0) bold else plain, maxOf(1, widths[column] - (2 * pad).toInt()))
                .setAlignment(Layout.Alignment.ALIGN_NORMAL).setTextDirection(TextDirectionHeuristics.FIRSTSTRONG_LTR).setIncludePad(false).build()
        }
    }
    // A table written in a right-to-left language reads its columns from the right.
    val header = rows.first().joinToString(" ")
    val rtl = TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(header, 0, header.length)
    val heights = layouts.map { cells -> cells.maxOf { it.height } + (2 * pad).toInt() }
    val total = widths.sum() + 1
    val height = heights.sum() + 1
    if (total.toLong() * height * 4 > 16L shl 20) return null
    val bitmap = Bitmap.createBitmap(total, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    // Read's table card: rounded 16 dp, the header on the surface, the body
    // a lighter wash of it, rows divided, no column lines.
    val radius = 16 * density
    val card = android.graphics.Path().apply { addRoundRect(android.graphics.RectF(0f, 0f, total.toFloat(), height.toFloat()), radius, radius, android.graphics.Path.Direction.CW) }
    canvas.save()
    canvas.clipPath(card)
    canvas.drawColor((look.surface and 0x00ffffff) or (0x66 shl 24))
    canvas.drawRect(0f, 0f, total.toFloat(), heights[0].toFloat(), Paint().apply { color = look.surface })
    val line = Paint().apply { color = (look.faint and 0x00ffffff) or (0x40 shl 24); strokeWidth = maxOf(1f, density) }
    var y = 0f
    layouts.forEachIndexed { row, cells ->
        var x = 0f
        cells.forEachIndexed { column, layout ->
            val left = if (rtl) total - x - widths[column] else x
            canvas.save()
            canvas.clipRect(left, y, left + widths[column], y + heights[row])
            // Centred in its row, as Read's cells.
            canvas.translate(left + pad, y + (heights[row] - layout.height) / 2f)
            layout.draw(canvas)
            canvas.restore()
            x += widths[column]
        }
        y += heights[row]
        if (row < layouts.size - 1) canvas.drawLine(0f, y, total.toFloat(), y, line)
    }
    canvas.restore()
    if (look.paper == android.graphics.Color.BLACK) canvas.drawPath(card, Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE; strokeWidth = 2 * density; color = (look.faint and 0x00ffffff) or (0x66 shl 24)
    })
    return Drawn(bitmap, 0f)
}
