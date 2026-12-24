package dev.agichaos.reze

import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.text.TextLayoutResult

/** A table's cell, by the order of the table's cells. */
internal class FindCell(val table: Any, val index: Int)

/** One text, formula or drawing on the page with [count] matches; [area] outlines one, in its own place. */
internal class FindUnit(val page: FindPage?, val step: Int?, val cell: FindCell?, val count: Int, val area: (Int, Size) -> Path) {
    var place: LayoutCoordinates? = null
    val view = BringIntoViewRequester()
}

/** The match Find stands on: the [nth] of a row, or of a step of the deck there. */
internal data class FindStop(val row: Int, val step: Int?, val nth: Int)

/** What is marked on Read's page. Rows come and go as it scrolls, so the match stood on is looked up among those there. */
internal class FindPage {
    val rows = mutableStateMapOf<Int, List<FindUnit>>()
    var current by mutableStateOf<Pair<FindUnit, Int>?>(null)
    var list: LayoutCoordinates? = null

    fun resolve(stop: FindStop): Pair<FindUnit, Int>? {
        val units = rows[stop.row].orEmpty().filter { it.step == stop.step && it.place?.isAttached == true }
            .map { it to it.place!!.positionInRoot() }
            .sortedWith(compareBy({ kotlin.math.round(it.second.y) }, { it.second.x })).map { it.first }
        return nthMatch(units.map { it.count }, stop.nth)?.let { (unit, index) -> units[unit] to index }
    }
}

/** Which of texts holding [counts] matches has the [nth] of them all, and which of its own that is; past the end, the last. */
internal fun nthMatch(counts: List<Int>, nth: Int): Pair<Int, Int>? {
    var left = nth
    counts.forEachIndexed { index, count -> if (left < count) return index to left; left -= count }
    return counts.indexOfLast { it > 0 }.takeIf { it >= 0 }?.let { it to counts[it] - 1 }
}

/** The row (and step) of the page a text stands in; none where nothing is found by it (a preview, an unseen copy). */
internal class FindPlace(val page: FindPage, val row: Int, val step: Int? = null)
internal val LocalFindPlace = compositionLocalOf<FindPlace?> { null }
internal val LocalFindCell = compositionLocalOf<FindCell?> { null }

/** The marks for [count] matches in what [key] shows, known to the page while they are on it. */
@Composable
internal fun rememberFindUnit(count: Int, key: Any?, area: (Int, Size) -> Path): FindUnit? {
    if (count == 0) return null
    val place = LocalFindPlace.current
    val cell = LocalFindCell.current
    val unit = remember(count, key, place, cell) { FindUnit(place?.page, place?.step, cell, count, area) }
    DisposableEffect(unit) {
        if (place != null) place.page.rows[place.row] = place.page.rows[place.row].orEmpty() + unit
        onDispose {
            if (place != null) place.page.rows[place.row] = place.page.rows[place.row].orEmpty() - unit
        }
    }
    return unit
}

/** Washes the matches of [unit]: the one stood on in the accent, as the desktop. [over] what is drawn, for a picture that would hide them. */
internal fun Modifier.findMarks(unit: FindUnit?, context: ReadContext, over: Boolean = false): Modifier = if (unit == null) this else
    onPlaced { unit.place = it }.bringIntoViewRequester(unit.view).drawWithCache {
        val areas = List(unit.count) { unit.area(it, size) }
        onDrawWithContent {
            if (over) drawContent()
            val current = unit.page?.current?.takeIf { it.first === unit }?.second
            areas.forEachIndexed { index, area -> drawPath(area, if (index == current) context.currentColor else context.highlightColor) }
            if (!over) drawContent()
        }
    }

/** Matches in a laid-out text, as [ranges] of what it shows; a formula in one is boxed. */
internal class FoundText(val ranges: List<IntRange>) {
    var layout by mutableStateOf<TextLayoutResult?>(null)

    fun area(index: Int): Path {
        val path = Path()
        val laid = layout ?: return path
        val range = ranges[index]
        val end = (range.last + 1).coerceAtMost(laid.layoutInput.text.length)
        var from = range.first
        laid.layoutInput.placeholders.withIndex().sortedBy { it.value.start }.forEach { (index, formula) ->
            if (formula.start < from || formula.end > end) return@forEach
            if (formula.start > from) path.addPath(laid.getPathForRange(from, formula.start))
            laid.placeholderRects.getOrNull(index)?.let { path.addRoundRect(RoundRect(it, CornerRadius(it.height * 0.12f))) }
            from = formula.end
        }
        if (from < end) path.addPath(laid.getPathForRange(from, end))
        return path
    }
}

/** Find's matches in plain [text]. */
@Composable
internal fun rememberFoundText(text: String, context: ReadContext): Pair<FoundText, FindUnit?> {
    val found = remember(text, context.pattern) { FoundText(findMatches(text, context.pattern)) }
    return found to rememberFindUnit(found.ranges.size, found) { index, _ -> found.area(index) }
}

/** The whole of what is drawn, as one match. */
internal fun wholeArea(size: Size): Path = Path().apply { addRoundRect(RoundRect(Rect(0f, 0f, size.width, size.height), CornerRadius(size.height.coerceAtMost(48f) * 0.12f))) }

/**
 * [found] with every match touching one of [whole] (both in order) grown to
 * all of it, and matches that then overlap made one, as the desktop's
 * `widen`: a formula is found by its TeX and marked whole.
 */
internal fun widenMatches(found: List<IntRange>, whole: List<IntRange>): List<IntRange> {
    val out = ArrayList<IntRange>(found.size)
    found.forEach { match ->
        var range = match
        whole.forEach { if (it.first <= range.last && it.last >= range.first) range = minOf(range.first, it.first)..maxOf(range.last, it.last) }
        val last = out.lastOrNull()
        if (last != null && last.last >= range.first) out[out.lastIndex] = last.first..maxOf(last.last, range.last) else out += range
    }
    return out
}

/** The matches in [runs]' text, whole formulas where they touch one. */
internal fun runMatches(runs: List<NativeReadRun>, pattern: FindPattern?): List<IntRange> {
    if (pattern == null) return emptyList()
    var at = 0
    val whole = ArrayList<IntRange>()
    val text = buildString { runs.forEach { run ->
        if ((run.kind == "math" || run.kind == "displayMath") && run.text.isNotEmpty()) whole += at until at + run.text.length
        append(run.text); at += run.text.length
    } }
    return widenMatches(findMatches(text, pattern), whole)
}

/**
 * [found] in [runs]' text as ranges of [shown], where each run stands at its
 * [places]: a formula as its picture's place, code with break marks among it.
 */
internal fun shownMatches(found: List<IntRange>, runs: List<NativeReadRun>, places: List<IntRange>, shown: CharSequence): List<IntRange> {
    if (found.isEmpty()) return found
    val length = runs.sumOf { it.text.length }
    val from = IntArray(length); val to = IntArray(length)
    var at = 0
    runs.forEachIndexed { index, run ->
        val place = places[index]
        var next = place.first
        run.text.forEach { char ->
            if (run.kind == "math") { from[at] = place.first; to[at] = place.last + 1 }
            else {
                while (next < place.last && shown[next] == '\u200B' && char != '\u200B') next++
                from[at] = next; to[at] = ++next
            }
            at++
        }
    }
    return found.map { from[it.first] until to[it.last] }
}

/**
 * What the reader folded, opened or turned to in each note, by what the block
 * says: it outlives the row scrolling away, another mode, a rotation and edits
 * elsewhere in the note.
 */
internal object ReadFolds {
    private val notes = object : android.util.LruCache<String, SnapshotStateMap<String, Int>>(64) {}
    fun of(note: String): SnapshotStateMap<String, Int> = synchronized(notes) { notes.get(note) ?: mutableStateMapOf<String, Int>().also { notes.put(note, it) } }
}

/** For blocks saying the same as an earlier one of their kind: how many came before, by their place in the note. */
internal fun repeatedBlocks(blocks: List<NativeReadBlock>): Map<Int, Int> {
    val seen = HashMap<String, Int>()
    return buildMap { blocks.forEach { block ->
        if (block.kind != "code" && block.callout == null) return@forEach
        val before = seen.merge(foldKey(block, emptyMap()), 1, Int::plus)!! - 1
        if (before > 0) put(block.source, before)
    } }
}

internal fun foldKey(block: NativeReadBlock, repeats: Map<Int, Int>): String =
    "${repeats[block.source] ?: 0}/" + if (block.kind == "code") codeKey(fenceLanguage(block.language), block.plainText) else "callout/${block.plainText}"

/** What a code block's fold is kept under in Read and Live, after how many the same came before. */
internal fun codeKey(language: String, code: String): String = "code/$language/${code.trimEnd()}"

/** Fences drawn as something else (a diagram, chart, step cards or maths) never fold as code. */
internal fun foldsAsCode(language: String): Boolean = !language.startsWith("reze-") && language !in setOf("mermaid", "svg", "math")

/** A name for every `<details>` section of [blocks], in order, by its summary. */
internal fun detailsKeys(blocks: List<NativeReadBlock>): List<String> {
    val seen = HashMap<String, Int>()
    return blocks.filter { it.details != null }.map { "details/${seen.merge(it.plainText, 1, Int::plus)}/${it.plainText}" }
}

internal fun flippedDetails(keys: List<String>, folds: Map<String, Int>): Set<Int> = keys.indices.filterTo(HashSet()) { folds[keys[it]] == 1 }
