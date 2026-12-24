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

/** The rows (and steps) of a page that hold [pattern], as they read: a drawing by its words, not its source. */
internal suspend fun findHits(items: List<ReadItem>, pattern: Regex, query: String, openAsset: (String) -> ReaderAssetSource?): List<FindHit> = withContext(Dispatchers.Default) {
    fun count(item: ReadItem): Int {
        val block = (item as? ReadItem.Single)?.block
        if (block?.kind == "code") {
            val language = fenceLanguage(block.language)
            val svg = when (language) {
                "mermaid" -> drawingSvg("", block.plainText, null, openAsset)
                "svg", "reze-tree", "reze-diagram" -> runCatching { org.json.JSONTokener(NativeRender.edit(
                    JSONObject().put("op", "diagramSvg").put("kind", language).put("text", block.plainText).toString())).nextValue() as? String }.getOrNull()
                else -> null
            }
            if (svg != null) return wordsInDrawing(svg, query).size
        }
        val pictures = when (item) {
            is ReadItem.Single -> item.block.runs
            is ReadItem.Table -> item.rows.flatMap { it.runs }
            is ReadItem.Quote -> item.blocks.flatMap { it.runs }
        }.filter { it.kind == "image" && it.link == null }.mapNotNull { it.target }.filter(::isDrawing)
        return findMatches(itemText(item), pattern).size +
            pictures.sumOf { source -> drawingSvg(source, null, null, openAsset)?.let { wordsInDrawing(it, query).size } ?: 0 }
    }
    items.flatMapIndexed { row, item ->
        val deck = if (isDeck(item)) parseDeck((item as ReadItem.Single).block.plainText) else null
        if (deck == null) listOf(FindHit(row, null, count(item)))
        else deck.steps.mapIndexed { step, it -> FindHit(row, step, findMatches(it.label, pattern).size + StepItems.parse(it.body).sumOf(::count)) }
    }.filter { it.count > 0 }
}

/** A fence's language, with the `smd-` names older notes use read as today's. */
internal fun fenceLanguage(language: String): String =
    language.lowercase(java.util.Locale.ROOT).let { if (it.startsWith("smd-")) "reze-" + it.removePrefix("smd-") else it }
