package dev.agichaos.reze

import androidx.compose.runtime.compositionLocalOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/** One stop of Find in Read: a row, and for a step deck the step in it, with the matches it holds. */
internal data class FindHit(val row: Int, val step: Int?, val count: Int)

/** The step deck (by its text) or callout (by its place) Find stands on: a deck turns to [step], a callout opens. [request] tells two visits apart. */
internal data class FindStep(val deck: String, val step: Int, val request: Int)
internal val LocalFindStep = compositionLocalOf<FindStep?> { null }

internal fun isDeck(item: ReadItem): Boolean =
    (item as? ReadItem.Single)?.block?.let { it.kind == "code" && fenceLanguage(it.language) == "reze-steps" } == true

internal fun parseDeck(source: String): StepDeck? = runCatching {
    val result = NativeRender.edit(JSONObject().put("op", "steps").put("text", source).toString())
    if (result == "null") null else decodeStepDeck(JSONObject(result))
}.getOrNull()

/** Where [query] shows in a drawing's words: left, top, width and height as fractions of its size. */
internal fun wordsInDrawing(svg: String, query: String): List<FloatArray> = runCatching {
    if (query.isBlank() || "<text" !in svg) return emptyList()
    val request = JSONObject().put("op", "svgFind").put("text", svg).put("term", query)
        .put("case", FindOptions.matchCase).put("word", FindOptions.wholeWord).put("regex", FindOptions.regex)
    val rects = JSONArray(NativeRender.edit(request.toString()))
    List(rects.length()) { index -> rects.getJSONArray(index).let { rect -> FloatArray(4) { rect.getDouble(it).toFloat() } } }
}.getOrDefault(emptyList())

/** The SVG a picture, or a diagram's fence, is drawn from; its words are the same whatever the theme. */
internal fun drawingSvg(source: String, mermaid: String?, svg: String?, openAsset: (String) -> ReaderAssetSource?): String? = runCatching {
    when {
        mermaid != null -> NativeRender.themedDiagramSvg(mermaid, 0xffffffff.toInt(), 0xff444444.toInt()).ifEmpty { null }
        svg != null -> svg
        isDrawing(source) -> openAsset(source)?.takeIf { "svg" in it.mime }?.let { asset -> asset.open().use { it.readBytes().toString(Charsets.UTF_8) } }
        else -> null
    }
}.getOrNull()

/** What a diagram's fence draws, or null for any other fence. */
internal fun fenceSvg(language: String, source: String): String? = when (language) {
    "mermaid" -> drawingSvg("", source, null) { null }
    "svg", "reze-tree", "reze-diagram" -> runCatching { org.json.JSONTokener(NativeRender.edit(
        JSONObject().put("op", "diagramSvg").put("kind", language).put("text", source).toString())).nextValue() as? String }.getOrNull()
    else -> null
}

/** The rows (and steps) of a page that hold [pattern], as they read: a drawing by its words, not its source. */
internal suspend fun findHits(items: List<ReadItem>, pattern: FindPattern, query: String, openAsset: (String) -> ReaderAssetSource?): List<FindHit> = withContext(Dispatchers.Default) {
    fun picture(run: NativeReadRun): Int {
        val words = run.target?.takeIf { run.link == null && isDrawing(it) }
            ?.let { source -> drawingSvg(source, null, null, openAsset)?.let { wordsInDrawing(it, query).size } } ?: 0
        return if (words > 0) words else minOf(1, findMatches(run.text, pattern).size)
    }
    // Counted as the page marks them: a text at a time, a formula as one.
    fun count(block: NativeReadBlock): Int {
        if (block.kind == "code") {
            val svg = fenceSvg(fenceLanguage(block.language), block.plainText)
            return if (svg != null) wordsInDrawing(svg, query).size else findMatches(block.plainText.trimEnd('\n'), pattern).size
        }
        var total = 0
        val text = ArrayList<NativeReadRun>()
        fun flush() { total += runMatches(text, pattern).size; text.clear() }
        // The marker (and a task's box after its number) is not the note's text.
        val marked = if (block.listDepth > 0) listMarker(block)?.second?.runs else null
        val runs = marked?.let { runs -> if (runs[0].text.startsWith("☐ ") || runs[0].text.startsWith("☑ ")) listOf(runs[0].copy(text = runs[0].text.drop(2))) + runs.drop(1) else runs } ?: block.runs
        runs.forEach { run -> if (run.kind == "displayMath" || run.kind == "image") { flush(); total += if (run.kind == "image") picture(run) else minOf(1, findMatches(run.text, pattern).size) } else text += run }
        flush()
        return total
    }
    fun count(item: ReadItem): Int = when (item) {
        is ReadItem.Single -> count(item.block)
        is ReadItem.Table -> item.rows.sumOf { row -> tableCells(row).sumOf { runMatches(it, pattern).size } }
        is ReadItem.Quote -> item.blocks.sumOf { count(it) }
    }
    items.flatMapIndexed { row, item ->
        val deck = if (isDeck(item)) parseDeck((item as ReadItem.Single).block.plainText) else null
        if (deck == null) listOf(FindHit(row, null, count(item)))
        else deck.steps.mapIndexed { step, it -> FindHit(row, step, findMatches(it.label, pattern).size + StepItems.parse(it.body).sumOf { item -> count(item) }) }
    }.filter { it.count > 0 }
}
