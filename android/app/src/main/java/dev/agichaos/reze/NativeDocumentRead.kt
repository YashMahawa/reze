package dev.agichaos.reze

import androidx.compose.foundation.layout.ime
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withTimeoutOrNull
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.TaskAlt
import androidx.compose.material.icons.outlined.FormatQuote
import androidx.compose.material.icons.outlined.Summarize
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.automirrored.outlined.ListAlt
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Close
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.ui.focus.focusRequester
import androidx.compose.material3.Surface
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.foundation.BorderStroke
import kotlinx.coroutines.flow.first
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.foundation.layout.offset
import androidx.compose.material3.LocalTextStyle
import kotlin.math.roundToInt
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.animation.animateContentSize
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.BaselineShift
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection

internal data class NativeReadRun(val text: String, val kind: String, val marks: Int, val target: String?, val link: String? = null,
    /** A display equation's `\\tag` number, "(1)", and its `\\label`s as `eq-` anchors. */
    val tag: String? = null, val anchors: List<String> = emptyList())

/** A run as Markdown again, so copying a table gives its source: $maths$, `code`, emphasis and links. */
internal fun runMarkdown(run: NativeReadRun): String {
    if (run.kind == "math") return run.link ?: "$" + run.text + "$"
    var out = if (run.kind == "code") "`" + run.text + "`" else run.text
    if (run.marks and 4 != 0) out = "~~$out~~"
    if (run.marks and 64 != 0) out = "==$out=="
    if (run.marks and 2 != 0) out = "*$out*"
    if (run.marks and 1 != 0) out = "**$out**"
    if (run.target != null) out = "[$out](${run.target})"
    return out
}
internal data class NativeReadBlock(
    val kind: String,
    val level: Int,
    val quoteDepth: Int,
    val listDepth: Int,
    val runs: List<NativeReadRun>,
    val language: String = "",
    val callout: String? = null,
    val tableHeader: Boolean = false,
    /** Where the block starts in the note (UTF-16), or -1. */
    val source: Int = -1,
    /** A foldable callout's first state, "folded" (`[!kind]-`) or "open" (`[!kind]+`); null cannot fold. */
    val calloutFold: String? = null,
    /** The last block of a callout. */
    val calloutEnd: Boolean = false,
    /** Raw HTML `align`: "start", "center" or "end". */
    val align: String = "start",
    /** On a `<details>` summary: whether it starts open and how many blocks it folds. */
    val details: NativeDetails? = null,
    /** `<img width height>` sizes in CSS px, by run index. */
    val imageSizes: Map<Int, NativeImageSize> = emptyMap(),
    /** Set by [foldDetails] on a shown summary: its section number (by order), else -1. */
    val summary: Int = -1,
    val summaryOpen: Boolean = false,
) {
    val plainText get() = runs.joinToString(separator = "") { it.text }
}

internal data class NativeDetails(val open: Boolean, val body: Int)
internal data class NativeImageSize(val width: Int?, val height: Int?) {
    /** The width asked for, in CSS px, given the picture's aspect (as GTK's `html_width`). */
    fun widthFor(aspect: Float): Float? = width?.toFloat() ?: height?.takeIf { aspect.isFinite() && aspect > 0f }?.let { it * aspect }
}

/** Compose's text alignment for a block's raw HTML `align`. */
internal fun textAlignFor(align: String): TextAlign = when (align) {
    "center" -> TextAlign.Center
    "end" -> TextAlign.End
    else -> TextAlign.Unspecified
}

/**
 * The blocks Read shows with `<details>` sections folded: a closed section's
 * body is left out (nested sections with it), and each shown summary carries
 * its section number and state. [toggled] holds the sections flipped from
 * their default (`<details open>` starts open, others closed), numbered by
 * order in the note as GTK numbers them.
 */
internal fun foldDetails(blocks: List<NativeReadBlock>, toggled: Set<Int>): List<NativeReadBlock> {
    if (blocks.none { it.details != null }) return blocks
    val out = ArrayList<NativeReadBlock>(blocks.size)
    var seen = 0
    var hiddenUntil = 0
    blocks.forEachIndexed { index, block ->
        val details = block.details
        val number = if (details != null) seen++ else -1
        if (index < hiddenUntil) return@forEachIndexed
        if (details == null) { out += block; return@forEachIndexed }
        val open = details.open != (number in toggled)
        if (!open) hiddenUntil = index + 1 + details.body
        out += block.copy(summary = number, summaryOpen = open)
    }
    return out
}

internal fun decodeNativeDocument(payload: String): List<NativeReadBlock> {
    val blocks = JSONArray(payload)
    return List(blocks.length()) { index ->
        val block = blocks.getJSONObject(index)
        val runs = block.getJSONArray("runs")
        NativeReadBlock(block.getString("kind"), block.getInt("level"), block.getInt("quoteDepth"), block.getInt("listDepth"),
            List(runs.length()) { runIndex ->
                val run = runs.getJSONObject(runIndex)
                NativeReadRun(run.getString("text"), run.getString("kind"), run.getInt("marks"), run.optString("target").ifEmpty { null }, run.optString("link").ifEmpty { null },
                    run.optString("tag").ifEmpty { null }, run.optJSONArray("anchors")?.let { list -> List(list.length()) { list.getString(it) } }.orEmpty())
            },
            block.optString("language"), block.optString("callout").takeIf { block.has("callout") && !block.isNull("callout") },
            block.optBoolean("tableHeader"), block.optInt("source", -1), block.optString("calloutFold").ifEmpty { null }, block.optBoolean("calloutEnd"),
            block.optString("align").ifEmpty { "start" },
            block.optJSONObject("details")?.let { NativeDetails(it.optBoolean("open"), it.optInt("body")) },
            block.optJSONArray("imageSizes")?.let { sizes ->
                (0 until sizes.length()).associate { at ->
                    val size = sizes.getJSONObject(at)
                    fun dimension(name: String) = if (size.has(name) && !size.isNull(name)) size.getInt(name) else null
                    size.getInt("run") to NativeImageSize(dimension("width"), dimension("height"))
                }
            }.orEmpty())
    }
}

/** What one list row shows: a block, a whole table, or a quote/callout box. */
internal sealed interface ReadItem {
    data class Single(val block: NativeReadBlock) : ReadItem
    data class Table(val rows: List<NativeReadBlock>) : ReadItem
    data class Quote(val blocks: List<NativeReadBlock>, val callout: String?) : ReadItem
}

/** Groups table rows and quoted blocks so each draws as one box. */
internal fun readItems(blocks: List<NativeReadBlock>): List<ReadItem> {
    val items = ArrayList<ReadItem>()
    var index = 0
    while (index < blocks.size) {
        val block = blocks[index]
        var end = index + 1
        items += when {
            block.kind == "tableRow" -> {
                while (end < blocks.size && blocks[end].kind == "tableRow") end++
                ReadItem.Table(blocks.subList(index, end))
            }
            block.quoteDepth > 0 -> {
                // One box per callout: it ends at its last block, and a new
                // callout straight after starts its own box.
                if (!(block.callout != null && block.calloutEnd))
                    while (end < blocks.size && blocks[end].quoteDepth > 0 && blocks[end].callout == null) {
                        end++
                        if (blocks[end - 1].calloutEnd) break
                    }
                ReadItem.Quote(blocks.subList(index, end), block.callout)
            }
            else -> ReadItem.Single(block)
        }
        index = end
    }
    return items
}

/** A table row's cells: GFM cells are separated by tabs in text runs. */
internal fun tableCells(row: NativeReadBlock): List<List<NativeReadRun>> {
    val cells = mutableListOf(mutableListOf<NativeReadRun>())
    row.runs.forEach { run ->
        if (run.kind != "text" || '\t' !in run.text) { cells.last() += run; return@forEach }
        run.text.split('\t').forEachIndexed { part, text ->
            if (part > 0) cells += mutableListOf<NativeReadRun>()
            if (text.isNotEmpty()) cells.last() += run.copy(text = text)
        }
    }
    return cells
}

private val headingScale = floatArrayOf(2f, 1.5f, 1.17f, 1f, 0.83f, 0.67f)

internal fun canOpenNativeAndroidRead(note: Note): Boolean = note.id.isNotEmpty() && note.content.length <= 4_000_000

/** What of the page's height a picture may take, leaving its frame and a little text. */
internal const val PICTURE_SHARE = 0.92f

/** Reading settings and services every block needs. */
internal data class ReadContext(
    val size: Float,
    val lineHeight: Float,
    val dark: Boolean,
    val ink: Color,
    val accent: Color,
    val openLink: (String) -> Unit,
    val openAsset: (String) -> ReaderAssetSource?,
    val runPython: (suspend (String) -> JSONObject)?,
    val openViewer: ((ViewerRequest) -> Unit)? = null,
    val peekLink: ((String) -> Unit)? = null,
    val presentSteps: ((StepPresentation) -> Unit)? = null,
    val motion: Boolean = true,
    /** Find-in-note text, and what it looks for: every match is marked, the one stood on in [currentColor]. */
    val highlight: String = "",
    val highlightColor: Color = Color.Unspecified,
    val currentColor: Color = Color.Unspecified,
    val pattern: FindPattern? = null,
    /** What the reader folded or turned to in this note ([ReadFolds]), and its blocks that repeat another. */
    val folds: MutableMap<String, Int> = androidx.compose.runtime.mutableStateMapOf(),
    val repeats: Map<Int, Int> = emptyMap(),
    /** Image / diagram appearance: original, invert-dark, auto, monochrome or contrast. */
    val imageMode: String = "auto",
    val svgMode: String = "auto",
    val paper: Color = Color.White,
    /** Settings › Break wide equations: off by default, wide equations scroll sideways. */
    val breakEquations: Boolean = false,
    /** Opens or closes `<details>` section N. */
    val toggleDetails: (Int) -> Unit = {},
    /** Ticks or unticks the task whose block starts at this source offset (UTF-16); null when Read cannot edit. */
    val toggleTask: ((Int) -> Unit)? = null,
    /** Tallest a picture is drawn, in px (the page's or step's room); diagrams are drawn again at that size, not scaled down. */
    val pictureMaxHeight: Float = Float.POSITIVE_INFINITY,
    /** The page's height under the bars, in px: a landscape step card fits it. */
    val pageHeight: Float = Float.POSITIVE_INFINITY,
    /** Labelled diagrams are sized to the text, as in the PDF; not in the presenter. */
    val sizeByLabels: Boolean = true,
    /** On a step card, not the page. */
    val onCard: Boolean = false,
    /** A cell's plots take the theme's colours, not Matplotlib's own. No default: every page has to pass the setting on. */
    val plotsThemed: Boolean,
)

@Composable
internal fun NativeDocumentRead(
    note: Note,
    chromeHeight: Dp,
    size: Float,
    lineHeight: Float,
    query: String,
    fontFamily: FontFamily = FontFamily.Default,
    widthPercent: Float = 90f,
    searchRequest: Int,
    searchDirection: Int,
    jump: Int?,
    anchor: String?,
    onJumped: () -> Unit,
    onMatches: (Int, Int) -> Unit = { _, _ -> },
    onOutline: (JSONArray) -> Unit,
    onLink: (String) -> Unit,
    dark: Boolean = false,
    openAsset: (String) -> ReaderAssetSource? = { null },
    runPython: (suspend (String) -> JSONObject)? = null,
    span: FloatArray? = null,
    openViewer: ((ViewerRequest) -> Unit)? = null,
    peekLink: ((String) -> Unit)? = null,
    presentSteps: ((StepPresentation) -> Unit)? = null,
    motion: Boolean = true,
    initialReadingOffset: Int = 0,
    linkedReadingOffset: Int? = null,
    onReadingOffsetChanged: (Int) -> Unit = {},
    onSourceTap: ((Int) -> Unit)? = null,
    /** A plain tap anywhere on the page: full screen shows its toolbar. */
    onPageTap: (() -> Unit)? = null,
    onToggleTask: ((Int) -> Unit)? = null,
    zoom: Float = 1f,
    centerLock: Boolean = true,
    imageAppearance: String = "auto",
    svgAppearance: String = "auto",
    plotsThemed: Boolean = true,
    onZoom: (Float) -> Unit = {},
    /** Counts the times this pane is shown: a new one goes to [initialReadingOffset]. */
    visit: Int = 0,
    /** The page is laid out, at its place, for this visit. */
    onReady: (Int) -> Unit = {},
) {
    // The content the blocks came from, by identity: a stale page is not ready.
    val parsedFrom = remember { arrayOfNulls<String>(1) }
    val result by produceState<Result<List<NativeReadBlock>>?>(null, note.id, note.content) {
        val content = note.content
        value = withContext(Dispatchers.Default) {
            try {
                Result.success(decodeNativeDocument(NativeRender.document(content)))
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                Result.failure(error)
            } catch (error: LinkageError) {
                Result.failure(error)
            }
        }
        parsedFrom[0] = content
    }
    // `<details>` sections opened or closed by the reader, by order in the note.
    val folds = remember(note.id) { ReadFolds.of(note.id) }
    val blocks = result?.getOrNull()
    val sections = remember(blocks) { detailsKeys(blocks.orEmpty()) }
    val toggledDetails by remember(sections, folds) { androidx.compose.runtime.derivedStateOf { flippedDetails(sections, folds) } }
    val repeats = remember(blocks) { repeatedBlocks(blocks.orEmpty()) }
    val items = remember(blocks, toggledDetails) { blocks?.let { readItems(foldDetails(it, toggledDetails)) } }
    if (items == null) {
        Box(Modifier.fillMaxSize().padding(top = chromeHeight), contentAlignment = Alignment.Center) {
            if (result != null) {
                Text(stringResource(R.string.reader_failed))
                LaunchedEffect(visit) { onReady(visit) }
            }
        }
        return
    }
    // Where this view opens; later edits and folds keep the list's own place.
    val openAt = remember(note.id) { initialReadingOffset }
    val initialIndex = remember(note.id) { itemIndexForOffset(items, openAt) }
    val properties = remember(note.content) { noteProperties(note.content) }
    val list = rememberLazyListState(initialFirstVisibleItemIndex = initialIndex)
    val trackReadingOffset by rememberUpdatedState(onReadingOffsetChanged)
    var linkedIndex by remember(list) { mutableStateOf<Int?>(null) }
    // The place within the first row, as a share of it: a long block holds many lines.
    var placed by remember(list) { mutableStateOf(openAt <= 0) }
    suspend fun placeAt(offset: Int) {
        val index = itemIndexForOffset(items, offset)
        if (offset <= 0) list.scrollToItem(0)
        else if (list.firstVisibleItemIndex != index) list.scrollToItem(index)
        val start = items.getOrNull(index)?.let(::readItemOffset) ?: -1
        val next = readNextOffset(items, index, note.content.length)
        if (start >= 0 && next > start && offset > start) {
            val row = snapshotFlow { list.layoutInfo.visibleItemsInfo.firstOrNull { it.index == index } }.first { it != null }!!
            list.scrollToItem(index, (row.size.toLong() * (offset - start).coerceAtMost(next - start) / (next - start)).toInt().coerceAtMost(row.size - 1))
        }
    }
    LaunchedEffect(list) {
        if (placed) return@LaunchedEffect
        placeAt(openAt)
        placed = true
    }
    // Shown again after another mode: to where that one was left.
    val placedVisit = remember(list) { intArrayOf(visit) }
    val lastPlace = remember(list) { intArrayOf(-1) }
    LaunchedEffect(list, visit, items) {
        if (parsedFrom[0] !== note.content) return@LaunchedEffect
        snapshotFlow { placed && list.layoutInfo.visibleItemsInfo.isNotEmpty() }.first { it }
        if (placedVisit[0] != visit) {
            placedVisit[0] = visit
            if (initialReadingOffset != lastPlace[0]) placeAt(initialReadingOffset)
        }
        onReady(visit)
    }
    LaunchedEffect(linkedReadingOffset, items) {
        val offset = linkedReadingOffset ?: return@LaunchedEffect
        val index = itemIndexForOffset(items, offset)
        if (index != list.firstVisibleItemIndex && index in items.indices) {
            linkedIndex = index
            list.scrollToItem(index)
        }
    }
    LaunchedEffect(list, items) {
        snapshotFlow {
            val index = list.firstVisibleItemIndex
            val row = list.layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
            val start = items.getOrNull(index)?.let(::readItemOffset) ?: -1
            val into = list.firstVisibleItemScrollOffset
            index to when {
                !placed || start < 0 || row == null || row.size <= 0 -> -1
                index == 0 && into == 0 -> 0
                else -> start + ((readNextOffset(items, index, note.content.length) - start).coerceAtLeast(0).toLong() * into.coerceIn(0, row.size - 1) / row.size).toInt()
            }
        }.collect { (index, offset) ->
            val fromLinkedPane = linkedIndex == index
            if (!fromLinkedPane) linkedIndex = null
            if (offset >= 0) lastPlace[0] = offset
            if (!fromLinkedPane && offset >= 0) trackReadingOffset(offset)
        }
    }
    // The visible rows as fractions of the note, for agents asking what is on screen.
    if (span != null) LaunchedEffect(list, items) {
        snapshotFlow { list.firstVisibleItemIndex to (list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) }.collect { (first, last) ->
            span[0] = first / items.size.coerceAtLeast(1).toFloat(); span[1] = (last + 1) / items.size.coerceAtLeast(1).toFloat()
        }
    }
    val headings = remember(items) {
        items.withIndex().filter { (it.value as? ReadItem.Single)?.block?.kind == "heading" }
            .map { (index, item) -> index to (item as ReadItem.Single).block }
    }
    LaunchedEffect(headings, visit) {
        onOutline(JSONArray(headings.map { (index, block) ->
            JSONObject().put("id", "native:$index").put("title", block.plainText).put("level", block.level).put("offset", index)
        }))
    }
    LaunchedEffect(jump, anchor, items) {
        if (jump == null && anchor == null) return@LaunchedEffect
        val resolved = jump ?: anchor?.takeIf { it.startsWith("^") }?.let { blockAnchorItem(note.content, it.removePrefix("^"), items) }
            ?: anchor?.takeIf { it.startsWith("eq-") }?.let { equationItem(it, items) }
            ?: anchor?.let { wanted -> headingForFragment(headings.map { it.second.plainText }, wanted)?.let { headings[it].first } }
        if (resolved != null && resolved in items.indices) list.scrollToItem(resolved)
        onJumped()
    }
    // Find in note, as GTK's find bar: every row holding the text, a running
    // "n of total" count, and next/previous stepping through the rows.
    val pattern = remember(query, FindOptions.matchCase, FindOptions.wholeWord, FindOptions.regex) { if (query.isBlank()) null else findPattern(query) }
    val findAsset by rememberUpdatedState(openAsset)
    val hits by produceState(emptyList<FindHit>(), pattern, items) {
        value = if (pattern == null) emptyList() else findHits(items, pattern, query.trim()) { findAsset(it) }
    }
    var findStep by remember { mutableStateOf<FindStep?>(null) }
    val found = remember(note.id) { FindPage() }
    var stop by remember(note.id) { mutableStateOf<FindStop?>(null) }
    // The match stood on, of all of them.
    var hit by remember(query, items) { androidx.compose.runtime.mutableIntStateOf(-1) }
    val density = LocalDensity.current
    val keyboard = rememberUpdatedState(androidx.compose.foundation.layout.WindowInsets.ime.getBottom(density))
    val zoomed = rememberUpdatedState(zoom)
    val findVisits = remember { intArrayOf(0) }
    val chromeHeightPx = with(density) { chromeHeight.roundToPx() }
    LaunchedEffect(searchRequest, hits) {
        if (hits.isEmpty()) { stop = null; onMatches(0, 0); return@LaunchedEffect }
        val total = hits.sumOf { it.count }
        hit = if (hit < 0) hits.takeWhile { it.row < list.firstVisibleItemIndex }.sumOf { it.count }.let { if (it >= total) 0 else it }
            else if (searchRequest == 0) hit.coerceAtMost(total - 1) else Math.floorMod(hit + searchDirection, total)
        val (at, nth) = nthMatch(hits.map { it.count }, hit)!!
        val target = FindStop(hits[at].row, hits[at].step, nth)
        if (stop != target) { found.current = null; stop = target }
        findVisits[0]++
        // A step out of sight is turned to, as on the desktop.
        // A folded callout opens.
        findStep = when (val item = items[target.row]) {
            is ReadItem.Single -> target.step?.let { FindStep(item.block.plainText, it, findVisits[0]) } ?: FindStep("code:${item.block.source}", 0, findVisits[0])
            is ReadItem.Quote -> FindStep(item.blocks.firstOrNull()?.source.toString(), 0, findVisits[0])
            is ReadItem.Table -> null
        }
        onMatches(hit + 1, total)
        val there = list.layoutInfo.visibleItemsInfo.any { it.index == target.row }
        if (!there) list.animateScrollToItem(target.row, -(chromeHeightPx + 24))
        val shown = withTimeoutOrNull(1_500) { snapshotFlow { found.current }.first { it != null } }
        if (shown == null) { if (there) list.animateScrollToItem(target.row, -(chromeHeightPx + 24)); return@LaunchedEffect }
        val (unit, index) = shown
        // A deck may still be turning to its step.
        var was = androidx.compose.ui.geometry.Offset.Unspecified
        var still = 0
        for (frame in 0 until 90) {
            val now = unit.place?.takeIf { it.isAttached }?.positionInRoot() ?: return@LaunchedEffect
            still = if (now == was) still + 1 else 0
            if (still >= 2) break
            was = now
            androidx.compose.runtime.withFrameNanos {}
        }
        val room = unit.place?.takeIf { it.isAttached }?.size ?: return@LaunchedEffect
        val area = unit.area(index, androidx.compose.ui.geometry.Size(room.width.toFloat(), room.height.toFloat())).getBounds()
        // Sideways in a wide table, equation or code, and down inside a card.
        unit.view.bringIntoView(area.inflate(12 * density.density))
        val page = found.list?.takeIf { it.isAttached } ?: return@LaunchedEffect
        val place = unit.place?.takeIf { it.isAttached } ?: return@LaunchedEffect
        val top = page.localPositionOf(place, area.topLeft).y
        val bottom = page.localPositionOf(place, area.bottomRight).y
        // Clear of the title bar, and of the find bar and keyboard over the page.
        val floor = page.size.height - (keyboard.value + 96 * density.density) / zoomed.value
        if (top < chromeHeightPx || bottom > floor) list.animateScrollBy(top - chromeHeightPx - (floor - chromeHeightPx).coerceAtLeast(0f) * 0.14f)
    }
    // The match stood on, among the rows now on the page: they are built anew as it scrolls.
    LaunchedEffect(found, stop) {
        val target = stop
        if (target == null) { found.current = null; return@LaunchedEffect }
        snapshotFlow { found.rows[target.row] }.collectLatest { units ->
            if (units.isNullOrEmpty()) { found.current = null; return@collectLatest }
            androidx.compose.runtime.withFrameNanos {}
            androidx.compose.runtime.withFrameNanos {}
            found.current = found.resolve(target)
        }
    }
    val palette = MaterialTheme.colorScheme
    val inks = themeInk()
    val openLink by rememberUpdatedState(onLink)
    val tickTask by rememberUpdatedState(onToggleTask)
    val ticks = onToggleTask != null
    // A picture or diagram is on screen whole: no taller than the page under the
    // bars (the viewer has the detail). The window's height, so the keyboard
    // coming up does not redraw them all.
    val pageHeight = (androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.height - chromeHeightPx).toFloat()
    val pictureRoom = (pageHeight * PICTURE_SHARE)
        .let { if (it > 0f) it else Float.POSITIVE_INFINITY }
    val context = remember(size, lineHeight, dark, palette.onSurface, palette.primary, inks, runPython, openAsset, openViewer, peekLink, presentSteps, motion, query, pattern, folds, repeats, sections, imageAppearance, svgAppearance, plotsThemed, ticks, pictureRoom) {
        ReadContext(size, lineHeight, dark, palette.onSurface, palette.primary, { openLink(it) }, openAsset, runPython, openViewer, peekLink, presentSteps, motion,
            query.trim(), inks.find, inks.findCurrent, pattern, folds, repeats, imageAppearance, svgAppearance, palette.surface,
            toggleDetails = { number -> sections.getOrNull(number)?.let { folds[it] = 1 - (folds[it] ?: 0) } },
            toggleTask = if (ticks) { offset -> tickTask?.invoke(offset) } else null,
            pictureMaxHeight = pictureRoom, pageHeight = if (pageHeight > 0f) pageHeight else Float.POSITIVE_INFINITY, plotsThemed = plotsThemed)
    }
    val magnified = formulaSharpness(zoom) > 1f
    LaunchedEffect(magnified) {
        // Once the rows on screen show their 100% drawings again.
        if (!magnified) kotlinx.coroutines.delay(500)
        Pictures.magnify(magnified)
    }
    val selection = androidx.compose.foundation.text.selection.TextSelectionColors(palette.primary, inks.selection)
    androidx.compose.runtime.CompositionLocalProvider(androidx.compose.foundation.text.selection.LocalTextSelectionColors provides selection) { SelectionContainer { ZoomablePage(zoom, onZoom, list, chromeHeight, centerLock, onTap = onPageTap) { androidx.compose.runtime.CompositionLocalProvider(LocalFormulaSharpness provides formulaSharpness(zoom), LocalFindStep provides findStep) {
        androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize()) {
        // The reading width setting sets the column; the rest is even margins.
        val side = ((maxWidth.value - readingColumn(maxWidth.value, widthPercent)) / 2f).coerceAtLeast(12f).dp
        androidx.compose.material3.ProvideTextStyle(LocalTextStyle.current.copy(fontFamily = fontFamily)) {
        LazyColumn(
            state = list,
            // Transparent, so the theme's artwork and pattern show behind the page.
            modifier = Modifier.fillMaxSize().onPlaced { found.list = it },
            contentPadding = PaddingValues(start = side, end = side, top = chromeHeight + 18.dp, bottom = 64.dp),
        ) {
            // Content types by block kind, so a scrolled-off heading's slot is
            // reused for a heading, not rebuilt as a code card.
            items(items.size, key = { "${readItemOffset(items[it])}:$it" }, contentType = { readContentType(items[it]) }) { index ->
                // Front matter shows as a properties card above the first block (indices stay jump targets).
                Column(if (onSourceTap == null) Modifier else Modifier.pointerInput(index) {
                    // Split: a plain tap (not a link, button or selection) shows the
                    // block's source in the editor pane, as desktop's click-to-source.
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Final)
                        val up = waitForUpOrCancellation(PointerEventPass.Final) ?: return@awaitEachGesture
                        if (!up.isConsumed && (up.position - down.position).getDistance() < viewConfiguration.touchSlop)
                            readItemOffset(items[index]).takeIf { it >= 0 }?.let(onSourceTap)
                    }
                }) {
                    if (index == 0) properties?.let {
                        PropertiesCard(it, context.size)
                        // GTK's card keeps `margin: 0 0 1.65em` at its max(13px, .86em)
                        // size, collapsing with the first block's top (the card pads 16 dp).
                        val below = maxOf(1.65f * maxOf(13f, 0.86f * context.size), readMargins(items[0], context.size).first) - 16f
                        if (below > 0f) androidx.compose.foundation.layout.Spacer(Modifier.height(below.dp))
                    }
                    ReadGap(items.getOrNull(index - 1), items[index], context.size)
                    androidx.compose.runtime.CompositionLocalProvider(LocalFindPlace provides remember(found, index) { FindPlace(found, index) }) {
                        ReadItemView(items[index], context)
                    }
                }
            }
        }
        } }
    } } }
    ReadScrollbar(list, chromeHeight) }
}

/** A short note excerpt drawn like Read (maths, lists, quotes), for the link preview card. */
@Composable
internal fun ReadExcerpt(markdown: String, modifier: Modifier = Modifier) {
    val items by produceState<List<ReadItem>?>(null, markdown) {
        value = withContext(Dispatchers.Default) {
            runCatching { readItems(foldDetails(decodeNativeDocument(NativeRender.document(markdown)), emptySet())) }.getOrNull()
        }
    }
    val palette = MaterialTheme.colorScheme
    val dark = palette.surface.luminance() < 0.5f
    val context = remember(palette.onSurfaceVariant, palette.primary, palette.surface, dark) {
        ReadContext(15f, 1.5f, dark, palette.onSurfaceVariant, palette.primary, {}, { null }, null, paper = palette.surface, plotsThemed = true)
    }
    val shown = items
    if (shown == null) Text(markdown, modifier, color = palette.onSurfaceVariant)
    else Column(modifier) {
        shown.forEachIndexed { index, item -> ReadGap(shown.getOrNull(index - 1), item, context.size); ReadItemView(item, context) }
    }
}

internal fun itemIndexForOffset(items: List<ReadItem>, offset: Int): Int =
    items.indexOfLast { readItemOffset(it) in 0..offset }.coerceAtLeast(0)

private fun readContentType(item: ReadItem): Any = when (item) {
    is ReadItem.Single -> item.block.kind + if (item.block.listDepth > 0) "/list" else ""
    is ReadItem.Table -> "table"
    is ReadItem.Quote -> if (item.callout != null) "callout" else "quote"
}

internal fun readNextOffset(items: List<ReadItem>, index: Int, end: Int): Int {
    for (i in index + 1 until items.size) readItemOffset(items[i]).let { if (it >= 0) return it }
    return end
}

internal fun readItemOffset(item: ReadItem): Int = when (item) {
    is ReadItem.Single -> item.block.source
    is ReadItem.Table -> item.rows.first().source
    is ReadItem.Quote -> item.blocks.first().source
}

internal fun itemText(item: ReadItem): String = when (item) {
    is ReadItem.Single -> item.block.plainText
    is ReadItem.Table -> item.rows.joinToString("\n") { it.plainText }
    is ReadItem.Quote -> item.blocks.joinToString("\n") { it.plainText }
}

@Composable
private fun ReadBlock(block: NativeReadBlock, context: ReadContext) {
    val palette = MaterialTheme.colorScheme
    if (block.summary >= 0) return DetailsSummary(block, context)
    when (block.kind) {
        "rule" -> HorizontalDivider(Modifier.padding(vertical = (context.size * 0.75f).dp), color = context.ink.copy(alpha = .72f))
        "code" -> ReadCode(block, context)
        "heading" -> {
            val scale = headingScale[(block.level - 1).coerceIn(0, 5)]
            val ink = themeInk().heading
            val own = remember(context, ink) { if (ink == null) context else context.copy(ink = ink) }
            // Headings get room above them, as on the desktop apps, so sections read apart.
            Column(Modifier.semantics { heading() }) {
                androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides (ink ?: androidx.compose.material3.LocalContentColor.current)) {
                    Paragraph(block.runs, own, context.size * scale, Modifier,
                        weight = if (block.level == 1) FontWeight.ExtraBold else FontWeight.Bold, leading = 1.23f, align = textAlignFor(block.align))
                }
                // A second-level heading is ruled off, as on GTK: a hairline .36em below.
                if (block.level == 2) HorizontalDivider(Modifier.padding(top = (context.size * scale * 0.36f).dp), color = palette.outlineVariant)
            }
        }
        // Paragraphs breathe (about 0.9 em apart); list items sit closer but
        // still clear of each other. As on GTK, a list marker hangs in its own
        // column, so wrapped lines line up with the item's text, and only
        // nested lists step in.
        else -> {
            val depth = block.listDepth.coerceAtMost(6)
            val step = context.size * 1.5f
            val bottom = 0.dp
            val split = remember(block) { listMarker(block) }
            if (depth > 0 && split != null) {
                val (marker, rest) = split
                if (marker == "☐" || marker == "☑") {
                    // A task: a drawn box (the same on every platform), centred on the
                    // first line's x-height; a done item's text reads muted.
                    val checked = marker == "☑"
                    val muted = palette.onSurfaceVariant
                    val text = if (checked) context.copy(ink = muted) else context
                    val boxBaseline = with(LocalDensity.current) { TaskBoxGeometry.baselineFromTop(context.size).dp.roundToPx() }
                    Row(Modifier.padding(start = ((depth - 1) * step).dp, bottom = bottom)) {
                        // A tap on the box ticks it in the note, as on the desktops.
                        val tick = context.toggleTask?.takeIf { block.source >= 0 }
                        TaskBox(checked, marker, context.size, context.accent, context.accent, palette.onPrimary,
                            Modifier.alignBy { boxBaseline }.then(if (tick == null) Modifier else Modifier.clickable(
                                role = androidx.compose.ui.semantics.Role.Checkbox, onClickLabel = block.plainText) { tick(block.source) }))
                        androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides if (checked) muted else androidx.compose.material3.LocalContentColor.current) {
                            Segments(rest, text, Modifier.weight(1f).alignBy(androidx.compose.ui.layout.FirstBaseline))
                        }
                    }
                    return
                }
                // An ordered task (`1. [ ] …`): its number, then a drawn box, as GTK.
                val head = rest.runs.firstOrNull()?.text.orEmpty()
                if (marker.length > 1 && (head.startsWith("☐ ") || head.startsWith("☑ "))) {
                    val checked = head.startsWith("☑")
                    val muted = palette.onSurfaceVariant
                    val text = if (checked) context.copy(ink = muted) else context
                    val body = rest.copy(runs = listOf(rest.runs.first().copy(text = head.substring(2))) + rest.runs.drop(1))
                    val boxBaseline = with(LocalDensity.current) { TaskBoxGeometry.baselineFromTop(context.size).dp.roundToPx() }
                    val tick = context.toggleTask?.takeIf { block.source >= 0 }
                    Row(Modifier.padding(start = ((depth - 1) * step).dp, bottom = bottom)) {
                        Text(marker, Modifier.widthIn(min = step.dp).padding(end = (context.size * 0.3f).dp).alignBy(androidx.compose.ui.layout.FirstBaseline),
                            fontSize = context.size.sp, lineHeight = (context.size * context.lineHeight).sp, color = context.ink,
                            style = LocalTextStyle.current.copy(lineHeightStyle = GROWING_LINES, fontFeatureSettings = "tnum"))
                        TaskBox(checked, if (checked) "☑" else "☐", context.size, context.accent, context.accent, palette.onPrimary,
                            Modifier.alignBy { boxBaseline }.then(if (tick == null) Modifier else Modifier.clickable(
                                role = androidx.compose.ui.semantics.Role.Checkbox, onClickLabel = block.plainText) { tick(block.source) }))
                        androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides if (checked) muted else androidx.compose.material3.LocalContentColor.current) {
                            Segments(body, text, Modifier.weight(1f).alignBy(androidx.compose.ui.layout.FirstBaseline))
                        }
                    }
                    return
                }
                Row(Modifier.padding(start = ((depth - 1) * step).dp, bottom = bottom)) {
                    val bullet = marker.length == 1
                    Text(
                        buildAnnotatedString { if (bullet) withStyle(SpanStyle(fontSize = 1.4.em)) { append(marker) } else append(marker) },
                        Modifier.widthIn(min = step.dp).padding(end = (context.size * 0.3f).dp),
                        fontSize = context.size.sp, lineHeight = (context.size * context.lineHeight).sp,
                        color = context.ink,
                        style = LocalTextStyle.current.copy(lineHeightStyle = GROWING_LINES, fontFeatureSettings = "tnum"),
                    )
                    Segments(rest, context, Modifier.weight(1f))
                }
            } else Segments(block, context, Modifier.padding(start = (depth * step).dp, bottom = bottom))
        }
    }
}

/** A `<details>` summary: a ▸/▾ in the accent and its text; a tap shows or hides the section. */
@Composable
private fun DetailsSummary(block: NativeReadBlock, context: ReadContext) {
    val heading = block.kind == "heading"
    val size = if (heading) context.size * headingScale[(block.level - 1).coerceIn(0, 5)] else context.size
    val state = stringResource(if (block.summaryOpen) R.string.callout_expanded else R.string.callout_collapsed)
    Row(
        Modifier.fillMaxWidth().padding(bottom = (context.size * 0.6f).dp)
            .clickable(role = androidx.compose.ui.semantics.Role.Button, onClickLabel = block.plainText) { context.toggleDetails(block.summary) }
            .semantics { stateDescription = state },
        verticalAlignment = Alignment.Top,
    ) {
        Text(if (block.summaryOpen) "▾" else "▸", Modifier.widthIn(min = (context.size * 1.3f).dp), color = context.accent,
            fontSize = size.sp, lineHeight = (size * context.lineHeight).sp)
        Paragraph(block.runs, context, size, Modifier.weight(1f), weight = if (heading) FontWeight.Bold else FontWeight.SemiBold,
            align = textAlignFor(block.align))
    }
}

/** A list item's marker (a bullet by depth, as on GTK, or its number) and the block without it. */
internal fun listMarker(block: NativeReadBlock): Pair<String, NativeReadBlock>? {
    val first = block.runs.firstOrNull() ?: return null
    val number = Regex("^(\\d+[.)])\\s+").find(first.text)
    val marker = when {
        first.text.startsWith("• ") -> when (block.listDepth) { 0, 1 -> "•"; 2 -> "◦"; else -> "▪" }
        // A task's box stands where its bullet would.
        first.text.startsWith("☐ ") || first.text.startsWith("☑ ") -> first.text.substring(0, 1)
        number != null -> number.groupValues[1]
        else -> return null
    }
    val cut = if (number != null && !first.text.startsWith("• ") && !first.text.startsWith("☐ ") && !first.text.startsWith("☑ ")) number.value.length else 2
    val rest = listOf(first.copy(text = first.text.substring(cut))) + block.runs.drop(1)
    return marker to block.copy(runs = rest)
}

/** Splits a paragraph at display maths and pictures, which stand on their own lines. */
@Composable
private fun Segments(block: NativeReadBlock, context: ReadContext, modifier: Modifier) {
    val pieces = remember(block) {
        val out = ArrayList<List<NativeReadRun>>()
        var text = ArrayList<NativeReadRun>()
        block.runs.forEach { run ->
            if (run.kind == "displayMath" || run.kind == "image") {
                if (text.any { it.text.isNotBlank() }) out += text
                out += listOf(run)
                text = ArrayList()
            } else text += run
        }
        if (text.any { it.text.isNotBlank() }) out += text
        // Text after display maths starts on its own line: drop the space
        // (or newline) the source had there, and any trailing one.
        out.map { piece ->
            if (piece.size == 1 && piece[0].kind in setOf("displayMath", "image")) piece
            else piece.toMutableList().also { list ->
                list[0] = list[0].copy(text = list[0].text.trimStart())
                list[list.lastIndex] = list[list.lastIndex].copy(text = list[list.lastIndex].text.trimEnd())
            }
        }
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy((context.size * 0.6f).dp)) {
        pieces.forEach { piece ->
            val only = piece.singleOrNull()
            when (only?.kind) {
                "displayMath" -> DisplayMath(only.text, context, only.tag)
                "image" -> ReadPicture(only.target.orEmpty(), only.text, context, link = only.link,
                    htmlSize = block.imageSizes[block.runs.indexOfFirst { it === only }], align = block.align)
                else -> Paragraph(piece, context, context.size, Modifier, align = textAlignFor(block.align))
            }
        }
    }
}

/** Text with inline maths drawn by the shared typesetter, baseline-aligned. */
@Composable
private fun Paragraph(
    sourceRuns: List<NativeReadRun>, context: ReadContext, size: Float, modifier: Modifier,
    weight: FontWeight = FontWeight.Normal, leading: Float = context.lineHeight, keepFormulasWhole: Boolean = false,
    align: TextAlign = TextAlign.Unspecified,
) {
    // A long formula may break after a relation (=, ≈, ⟹ …) like text, as a
    // browser cannot, so it wraps instead of shrinking or running off the edge.
    val runs = remember(sourceRuns, keepFormulasWhole) { if (keepFormulasWhole) sourceRuns else breakableFormulas(sourceRuns) }
    val density = LocalDensity.current
    val pxPerPt = Pictures.mathScale(with(density) { size.sp.toPx() })
    val maths = remember(runs) { runs.filter { it.kind == "math" }.map { it.text to false } }
    val drawn = readFormulas(maths, pxPerPt, context.ink.toArgb())
    // The widest a formula may be: the window less page margins and a list indent.
    val columnPx = with(density) { (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp.dp - 88.dp).toPx() }
    // Built once per paragraph and look, not on every recomposition (scrolling,
    // formulas arriving and zoom recompose items that did not change).
    val inks = themeInk()
    val dark = MaterialTheme.colorScheme.surface.luminance() < .5f
    val built = remember(runs, drawn, context, size, keepFormulasWhole, density, columnPx, inks, dark) {
    val inline = HashMap<String, InlineTextContent>()
    // Compose sizes a paragraph's minimum line height from its first line only,
    // so a tall formula on a later line would paint over the line above. The
    // tallest formula's slot sets every line of its paragraph instead.
    var tallestSlot = 0f
    val starts = IntArray(runs.size); val ends = IntArray(runs.size)
    var shown = FoundText(emptyList())
    val text = buildAnnotatedString {
        var math = 0
        runs.forEachIndexed { runIndex, run ->
            starts[runIndex] = length
            // In a table's cell long code may break after its punctuation.
            val words = if (keepFormulasWhole && run.kind == "code") breakableCode(run.text) else run.text
            val style = SpanStyle(
                fontWeight = FontWeight.Bold.takeIf { run.marks and 1 != 0 },
                fontStyle = FontStyle.Italic.takeIf { run.marks and 2 != 0 },
                textDecoration = TextDecoration.LineThrough.takeIf { run.marks and 4 != 0 },
                fontFamily = FontFamily.Monospace.takeIf { run.kind == "code" },
                // A table's code is monospaced words only, as on the desktop.
                background = if (run.kind == "code" && !keepFormulasWhole) inks.codeBg
                    else if (run.marks and 64 != 0) Color(highlightWash(dark)) else Color.Unspecified,
                color = if (run.kind == "code" && !keepFormulasWhole && run.target == null) inks.codeText else Color.Unspecified,
                // `<sub>`/`<sup>` from raw HTML, at GTK's 0.75 scale.
                baselineShift = when {
                    run.marks and 8 != 0 -> BaselineShift.Subscript
                    run.marks and 16 != 0 -> BaselineShift.Superscript
                    else -> null
                },
                fontSize = if (run.marks and 24 != 0) 0.75.em else androidx.compose.ui.unit.TextUnit.Unspecified,
            )
            val mathIndex = if (run.kind == "math") math++ else -1
            val picture = drawn?.getOrNull(mathIndex)
            when {
                picture != null -> {
                    val id = "m$mathIndex"
                    val emPx = with(density) { size.sp.toPx() }
                    val limit = if (keepFormulasWhole) Float.MAX_VALUE else columnPx
                    inline[id] = mathContent(picture, density, emPx, limit)
                    tallestSlot = maxOf(tallestSlot, mathSlot(picture, emPx, limit))
                    // Copying a selection gives the formula's Markdown source, dollars included.
                    appendInlineContent(id, run.link ?: ("$" + run.text + "$"))
                }
                mathIndex >= 0 && drawn == null -> {
                    val id = "m$mathIndex"
                    val width = size * (run.text.length * .36f).coerceIn(1f, 8f)
                    inline[id] = InlineTextContent(Placeholder(width.sp, size.sp, PlaceholderVerticalAlign.TextCenter)) {}
                    appendInlineContent(id, run.link ?: ("$" + run.text + "$"))
                }
                run.target != null && run.kind != "math" -> {
                    pushLink(LinkAnnotation.Clickable(run.target, TextLinkStyles(SpanStyle(color = inks.link, textDecoration = TextDecoration.Underline))) { context.openLink(run.target) })
                    withStyle(style) { append(words) }
                    pop()
                }
                else -> withStyle(if (run.kind == "math") style.copy(fontFamily = FontFamily.Serif, fontStyle = FontStyle.Italic) else style) { append(words) }
            }
            ends[runIndex] = length
        }
        // Find in note: every match, found in the note's own words and TeX. The
        // marks are drawn behind the text, so a background of its own gives way.
        val matches = runMatches(sourceRuns, context.pattern)
        if (matches.isNotEmpty()) {
            // A formula cut into pieces is one again.
            val places = ArrayList<IntRange>()
            var index = 0
            while (index < runs.size) {
                val start = starts[index]
                while (runs.getOrNull(index + 2)?.let { it.kind == "math" && it.link == "\u200B" } == true) index += 2
                places += start until ends[index++]
            }
            shown = FoundText(shownMatches(matches, sourceRuns, places, toAnnotatedString().text))
            shown.ranges.forEach { addStyle(SpanStyle(background = Color.Transparent), it.first, it.last + 1) }
        }
    }
    Triple(text, inline, tallestSlot) to shown
    }
    val (text, inline, tallestSlot) = built.first
    val shown = built.second
    val marks = rememberFindUnit(shown.ranges.size, shown) { index, _ -> shown.area(index) }
    // A long press on a link shows its preview card instead of selecting text.
    var laidOut by remember { mutableStateOf<androidx.compose.ui.text.TextLayoutResult?>(null) }
    val peek = context.peekLink?.takeIf { runs.any { it.target != null } }?.let { show ->
        Modifier.pointerInput(text) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                val offset = laidOut?.getOffsetForPosition(down.position) ?: return@awaitEachGesture
                val target = text.getLinkAnnotations(offset, offset).firstNotNullOfOrNull { (it.item as? LinkAnnotation.Clickable)?.tag }
                    ?: return@awaitEachGesture
                val released = withTimeoutOrNull((viewConfiguration.longPressTimeoutMillis * 0.8f).toLong()) {
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed || (change.position - down.position).getDistance() > viewConfiguration.touchSlop) break
                    }
                    true
                }
                if (released != null) return@awaitEachGesture
                show(target)
                // The rest of this press belongs to the card, not to selection or the link.
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    event.changes.forEach { it.consume() }
                    if (event.changes.none { it.pressed }) break
                }
            }
        }
    } ?: Modifier
    // Minimum, not fixed, line height: a line holding a tall formula grows.
    // In a table cell the widest formula sets the cell's least width: a formula
    // never breaks, and its placeholder's text would otherwise let the cell be
    // measured narrower than the formula, clipping it.
    val formulaWidth = if (keepFormulasWhole) with(density) { (drawn?.maxOfOrNull { it?.width ?: 0f } ?: 0f).toDp() } else 0.dp
    Text(text, modifier.widthIn(min = formulaWidth).fillMaxWidth().then(peek).findMarks(marks, context), onTextLayout = { laidOut = it; shown.layout = it }, inlineContent = inline, fontSize = size.sp,
        lineHeight = maxOf((size * leading).sp.value, with(density) { (tallestSlot + 0.12f * size.sp.toPx()).toSp().value }).sp, fontWeight = weight, textAlign = align,
        style = LocalTextStyle.current.copy(lineHeightStyle = GROWING_LINES, textDirection = TextDirection.Content, lineBreak = NOTE_LINE_BREAK, hyphens = Hyphens.None))
}

/**
 * A formula placeholder centred on the text's middle (about 0.34 em above
 * the baseline) and padded to be symmetric, so it reserves room for the
 * formula's depth below the baseline as well as its height above, and the
 * line grows instead of overlapping its neighbours.
 */
/** The height [mathContent] reserves for [picture], in pixels. */
private fun mathSlot(picture: Drawn, emPx: Float, maxWidthPx: Float): Float {
    val k = if (maxWidthPx > 0f && picture.width > maxWidthPx) maxWidthPx / picture.width else 1f
    val middle = 0.34f * emPx
    return 2 * (maxOf(picture.base * k - middle, (picture.height - picture.base) * k + middle) + 0.08f * emPx)
}

private fun mathContent(picture: Drawn, density: androidx.compose.ui.unit.Density, emPx: Float, maxWidthPx: Float = Float.MAX_VALUE): InlineTextContent = with(density) {
    // Last resort only: a single unbreakable piece wider than the whole column.
    val k = if (maxWidthPx > 0f && picture.width > maxWidthPx) maxWidthPx / picture.width else 1f
    val middle = 0.34f * emPx
    val above = picture.base * k - middle
    val below = (picture.height - picture.base) * k + middle
    val half = maxOf(above, below) + 0.08f * emPx
    InlineTextContent(Placeholder((picture.width * k).toSp(), (2 * half).toSp(), PlaceholderVerticalAlign.TextCenter)) {
        Image(picture.bitmap.asImageBitmap(), null,
            Modifier.wrapContentSize(Alignment.TopStart, unbounded = true)
                .offset { androidx.compose.ui.unit.IntOffset(0, (half - above).roundToInt()) }
                .requiredSize((picture.width * k).toDp(), (picture.height * k).toDp()))
    }
}

@Composable
private fun DisplayMath(tex: String, context: ReadContext, tag: String? = null) {
    val density = LocalDensity.current
    val pxPerPt = Pictures.mathScale(with(density) { context.size.sp.toPx() })
    // Found by its TeX, the whole formula is.
    val matched = remember(tex, context.pattern) { findMatches(tex, context.pattern).isNotEmpty() }
    val marks = rememberFindUnit(if (matched) 1 else 0, tex) { _, size -> wholeArea(size) }
    val formulas = remember(tex) { listOf(tex to true) }
    val result = readFormulas(formulas, pxPerPt, context.ink.toArgb())
    // Wider than the page: break it after its relations, each piece on as
    // few lines as fit, centred (scrolling sideways stays for the rare
    // formula with nothing to break at).
    val parts = remember(tex) { relationParts(tex) }
    val columnPx = with(density) { (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp.dp - 56.dp).toPx() }
    val wide = (result?.firstOrNull()?.width ?: 0f) > columnPx
    if (context.breakEquations && wide && parts.size > 1) {
        val pieces = readFormulas(remember(parts) { parts.map { it to true } }, pxPerPt, context.ink.toArgb())
        if (pieces != null && pieces.none { it == null }) {
            val emPx = with(density) { context.size.sp.toPx() }
            val inline = HashMap<String, InlineTextContent>()
            val text = buildAnnotatedString {
                pieces.forEachIndexed { index, piece ->
                    inline["p$index"] = mathContent(piece!!, density, emPx, columnPx)
                    if (index > 0) append(" ")
                    appendInlineContent("p$index", if (index == 0) "$$" + tex.trim().replace('\n', ' ') + "$$" else "\u200B")
                }
                if (tag != null) append("\u2003$tag")
            }
            Text(text, Modifier.fillMaxWidth().padding(vertical = 10.dp).findMarks(marks, context), inlineContent = inline, textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                lineHeight = (context.size * 1.2f).sp, style = LocalTextStyle.current.copy(lineHeightStyle = GROWING_LINES))
            return
        }
    }
    val sideways = rememberScrollState()
    val title = stringResource(R.string.formula)
    val ink = context.ink.toArgb(); val paper = context.paper.toArgb()
    val view = context.openViewer?.let { show -> {
        show(ViewerRequest(title, tex) { _ -> formulaPicture(tex, pxPerPt * 4, ink, paper)?.let { ViewerContent.Still(it) } })
    } }
    val tap = if (view != null) Modifier.pointerInput(tex, ink, paper) { detectTapGestures(onTap = { view() }) } else Modifier
    // A wide equation scrolls sideways; a fade at the edge shows there is
    // more. No buttons over it: they hid the formula's end.
    Box(Modifier.fillMaxWidth()) {
    // `\tag{…}`: the number at the right margin, as MathJax sets it.
    if (tag != null) Text(tag, Modifier.align(Alignment.CenterEnd), color = context.ink)
    Box(Modifier.fillMaxWidth().padding(end = if (tag != null) (context.size * 2.5f).dp else 0.dp).sidewaysFade(sideways).horizontalScroll(sideways).padding(vertical = 10.dp), contentAlignment = Alignment.Center) {
        val picture = result?.firstOrNull()
        when {
            picture != null -> with(density) {
                // A text holding the picture, so a selection takes the whole
                // formula with the text around it and copies its $$ source.
                val description = stringResource(R.string.formula_description, tex)
                val content = remember(picture) { mapOf("f" to InlineTextContent(Placeholder(picture.width.toSp(), picture.height.toSp(), PlaceholderVerticalAlign.TextCenter)) {
                    Image(picture.bitmap.asImageBitmap(), description, Modifier.size(picture.width.toDp(), picture.height.toDp()))
                }) }
                Text(buildAnnotatedString { appendInlineContent("f", "$$" + tex.trim().replace('\n', ' ') + "$$") }, tap.findMarks(marks, context), inlineContent = content,
                    lineHeight = picture.height.toSp(), style = LocalTextStyle.current.copy(lineHeightStyle = GROWING_LINES))
            }
            result == null -> Box(Modifier.size(context.size.dp).semantics { contentDescription = tex })
            else -> Text(tex, Modifier.findMarks(marks, context), fontFamily = FontFamily.Monospace, color = context.ink.copy(alpha = 0.6f),
                style = LocalTextStyle.current.copy(textDirection = TextDirection.Ltr))
        }
    }
    }
}

/** A display formula on the page's paper, with a margin, for the viewer to zoom, copy and share. */
private suspend fun formulaPicture(tex: String, pxPerPt: Float, ink: Int, paper: Int): android.graphics.Bitmap? {
    val drawn = Pictures.formulas(listOf(tex to true), pxPerPt, ink).firstOrNull()?.bitmap ?: return null
    val margin = (pxPerPt * 8).toInt()
    val bitmap = android.graphics.Bitmap.createBitmap(drawn.width + 2 * margin, drawn.height + 2 * margin, android.graphics.Bitmap.Config.ARGB_8888)
    android.graphics.Canvas(bitmap).apply { drawColor(paper); drawBitmap(drawn, margin.toFloat(), margin.toFloat(), null) }
    return bitmap
}

/**
 * Pending formulas reserve their place. Keep raw source available only if
 * the typesetter still fails, and reload when size or theme ink changes.
 */
@Composable
private fun readFormulas(formulas: List<Pair<String, Boolean>>, scale: Float, ink: Int): List<Drawn?>? =
    key(formulas, scale) {
        // Typeset finer once a pinch zoom settles, as GTK re-renders at the
        // new scale; the old pictures stay up meanwhile, so nothing jumps.
        val sharp = LocalFormulaSharpness.current
        fun cached(formula: Pair<String, Boolean>, at: Float) = Pictures.cached(Pictures.mathKey(formula.first, formula.second, scale * at, ink))
        fun cachedAt(sharp: Float) = formulas.map {
            val plain = cached(it, 1f)
            if (sharp == 1f) plain else cached(it, sharp)?.let { d -> plain?.let { one -> Drawn(d.bitmap, d.baseline, sharp, one) } }
        }.takeIf { it.none { draw -> draw == null } }
        // A theme change redraws them in the new ink over the old ones, so no row collapses.
        val state = remember { mutableStateOf(cachedAt(sharp) ?: cachedAt(1f)) }
        val drawnInk = remember { intArrayOf(ink) }
        LaunchedEffect(sharp, ink) {
            if (drawnInk[0] == ink && state.value?.firstOrNull { it != null }?.sharp == sharp) return@LaunchedEffect
            drawnInk[0] = ink
            state.value = cachedAt(sharp) ?: Pictures.formulas(formulas, scale, ink).let { plain ->
                if (sharp == 1f) plain else Pictures.formulas(formulas, scale * sharp, ink).mapIndexed { index, d ->
                    val one = plain[index]
                    if (d == null || one == null) one else Drawn(d.bitmap, d.baseline, sharp, one)
                }
            }
        }
        state.value
    }

/** How much finer than the page formulas are typeset: the settled zoom, in half steps. */
internal val LocalFormulaSharpness = androidx.compose.runtime.compositionLocalOf { 1f }

internal fun formulaSharpness(zoom: Float): Float = if (zoom <= 1.05f) 1f else (kotlin.math.ceil(zoom * 2f) / 2f).coerceAtMost(3f)

/** The last few pictures drawn (at most 6 MB), by what they show rather than at what width. */
internal val LastDrawn = object : android.util.LruCache<String, Drawn>(6 shl 20) {
    override fun sizeOf(key: String, value: Drawn) = value.bitmap.allocationByteCount
}

/** Sizes of pictures drawn before, so a row coming back reserves its height (no jump when it lands). */
internal object PictureSizes {
    private val sizes = object : android.util.LruCache<String, Pair<Int, Int>>(2048) {}
    private val rasters = java.util.concurrent.ConcurrentHashMap<String, Boolean>()
    fun remember(key: String, width: Int, height: Int) { sizes.put(key, width to height) }
    fun known(key: String): Pair<Int, Int>? = sizes.get(key)
    fun markRaster(source: String, raster: Boolean) { rasters[source] = raster }
    fun raster(source: String): Boolean = rasters[source] ?: false
}

/** Whether a picture's address is a drawing's (an SVG file), as the desktop's `is_drawing`. */
internal fun isDrawing(source: String): Boolean = if (source.startsWith("data:", ignoreCase = true)) source.startsWith("data:image/svg", ignoreCase = true)
    else source.substringBefore('?').substringBefore('#').lowercase(Locale.ROOT)
    .let { it.endsWith(".svg") || it.startsWith("data:image/svg") }

/** The size an SVG's opening tag asks for, in CSS px: its width and height, else its viewBox. */
internal fun svgSize(head: String): Pair<Float, Float>? {
    val tag = Regex("<svg\\b[^>]*").find(head)?.value ?: return null
    fun length(name: String) = Regex("\\s$name\\s*=\\s*[\"']\\s*([0-9.]+)\\s*(px|pt)?\\s*[\"']").find(tag)
        ?.let { it.groupValues[1].toFloatOrNull()?.times(if (it.groupValues[2] == "pt") 4f / 3f else 1f) }
    val box = Regex("\\sviewBox\\s*=\\s*[\"']([^\"']*)").find(tag)?.groupValues?.get(1)?.trim()?.split(Regex("[\\s,]+"))?.mapNotNull { it.toFloatOrNull() }
    return (length("width") ?: box?.getOrNull(2) ?: return null) to (length("height") ?: box?.getOrNull(3) ?: return null)
}

/** The size an SVG file asks for, read from its start. */
internal fun drawingSize(asset: ReaderAssetSource): Pair<Float, Float>? = asset.open().use { stream ->
    svgSize(ByteArray(4096).let { head -> String(head, 0, stream.read(head).coerceAtLeast(0), Charsets.UTF_8) })
}

/** Drawings already measured as icons, so they start without a box. */
internal object DrawingSizes {
    private val small = java.util.concurrent.ConcurrentHashMap<String, Boolean>()
    fun remember(source: String, isSmall: Boolean) { small[source] = isSmall }
    fun isSmall(source: String): Boolean = small[source] ?: false
}

/** The room between a photo and its box, which is as wide as the picture. */
internal const val PHOTO_ROOM = 8f

/** Whether a photo, screenshot or GIF shown at [width] by [height] dp gets a box: not an icon, as the desktop. */
internal fun photoBoxed(width: Float, height: Float): Boolean = width > 24f && height > 24f

/** A note picture (local, portable or SVG) or a Mermaid diagram, fitted to the column. */
@Composable
private fun ReadPicture(source: String, alt: String, context: ReadContext, mermaid: String? = null, link: String? = null, svg: String? = null,
    htmlSize: NativeImageSize? = null, align: String = "start", webChecked: Boolean = false, boxed: Boolean = true, photo: Boolean = false,
    drawnSource: String? = null) {
    // A drawing sits in a box like the step cards' and tables', as on the desktop; an icon or a badge, a
    // linked picture and the presenter's stand bare.
    if (boxed && link == null && context.sizeByLabels && (mermaid != null || svg != null || isDrawing(source))) {
        val density = LocalDensity.current.density
        val small = if (htmlSize != null) (htmlSize.widthFor(1f) ?: 120f) < 120f
            else remember(source) { mutableStateOf(DrawingSizes.isSmall(source)) }.let { state ->
                if (mermaid == null && svg == null) LaunchedEffect(source, density) {
                    val size = withContext(Dispatchers.IO) { runCatching { context.openAsset(source)?.let(::drawingSize) }.getOrNull() }
                    if (size != null) { DrawingSizes.remember(source, size.first < 120f || size.second < 60f); state.value = DrawingSizes.isSmall(source) }
                }
                state.value
            }
        if (!small) {
            val colors = MaterialTheme.colorScheme
            val fill = if (context.onCard) colors.surface else colors.surfaceContainerLow
            val inside = remember(context, fill) { context.copy(paper = fill) }
            return Surface(Modifier.fillMaxWidth().padding(vertical = 4.dp), shape = RoundedCornerShape(16.dp), color = fill,
                border = androidx.compose.foundation.BorderStroke(1.dp, colors.outlineVariant)) {
                Box(Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) {
                    ReadPicture(source, alt, inside, mermaid, svg = svg, htmlSize = htmlSize, align = align, webChecked = webChecked, boxed = false, drawnSource = drawnSource)
                }
            }
        }
    }
    // A photo's box hugs it; one sized small by its `<img>` is a logo, and stands bare.
    if (boxed && link == null && context.sizeByLabels && mermaid == null && svg == null && !isDrawing(source) &&
        (webChecked || !WebImages.maybeWeb(source)) && (htmlSize?.widthFor(1f) ?: 200f) >= 200f) {
        val colors = MaterialTheme.colorScheme
        val fill = if (context.onCard) colors.surface else colors.surfaceContainerLow
        return ReadPicture(source, alt, remember(context, fill) { context.copy(paper = fill) }, htmlSize = htmlSize, align = align,
            webChecked = webChecked, boxed = false, photo = true)
    }
    // A YouTube thumbnail inside a link is a video card (when the setting is on).
    val vector = mermaid ?: svg
    val video = remember(source, link) { link?.let { MarkdownEditing.youtubeThumbnailId(source) } }
    if (video != null && link != null) return YouTubeCard(video, alt, link, context)
    if (vector == null && !webChecked && WebImages.maybeWeb(source)) return ReadWebPicture(source, alt, context, link, htmlSize, align)
    var visible by remember(source, vector) { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxWidth().padding(vertical = 4.dp).onGloballyPositioned {
        val bounds = it.boundsInWindow()
        visible = bounds.width > 0f && bounds.height > 0f
    }) {
        val density = LocalDensity.current
        val width = (constraints.maxWidth - if (photo) with(density) { (2 * PHOTO_ROOM).dp.roundToPx() } else 0).coerceAtLeast(1)
        val edge = MaterialTheme.colorScheme.outlineVariant
        /** The box round a photo shown at this size, in px. */
        fun casing(w: Float, h: Float): Modifier = if (!photo || !photoBoxed(w / density.density, h / density.density)) Modifier else
            RoundedCornerShape(16.dp).let { Modifier.clip(it).background(context.paper).border(1.dp, edge, it).padding(PHOTO_ROOM.dp) }
        // The text size a diagram's labels are matched to, in CSS px; a picture given its own size keeps it.
        val body = if (context.sizeByLabels && htmlSize == null) with(LocalDensity.current) { context.size.sp.toDp().value } else 0f
        // Raster pictures are sized like CSS pixels (one per dp, as on Linux), up to the column.
        var raster by remember(source, vector) { mutableStateOf(PictureSizes.raster(source)) }
        // The adapted picture is cached too, so a row that scrolls (or zooms)
        // back into view shows its picture in the first frame, not a
        // placeholder that grows a frame later and shifts the page.
        val shown = remember(source, vector, width, context.dark, mermaid != null, context.imageMode, context.svgMode, context.paper, context.ink, context.accent, body) {
            "a|$body|$width|${context.dark}|${mermaid != null}|${context.imageMode}|${context.svgMode}|${context.paper.toArgb()}|${context.ink.toArgb()}|${context.accent.toArgb()}|${vector?.hashCode() ?: 0}|${vector?.length ?: 0}|$source"
        }
        suspend fun load(at: Int): Drawn? {
            // A zoomed page asks for `at` wider than the column: vectors are drawn that much finer too.
            val sharp = (at.toFloat() / width.coerceAtLeast(1)).coerceAtLeast(1f)
            // Mermaid is drawn in the theme's colours and shown as drawn, as on GTK.
            if (mermaid != null) return runCatching { Pictures.mermaid(mermaid, context.paper.toArgb(), context.accent.toArgb(), at, sharp, body) }.getOrNull()
            var isSvg = vector != null
            // SVGs are recoloured paint by paint for the theme, as on GTK.
            val themeSvg = Pictures.themesSvg(context.svgMode)
            val paper = context.paper.toArgb(); val ink = context.ink.toArgb()
            val plain = runCatching {
                if (vector != null) {
                    if (themeSvg) Pictures.themedVector(vector, paper, ink, context.svgMode, at, sharp, body)
                    else Pictures.vector(vector, mermaid != null, vectorDark(mermaid != null, context.dark, context.svgMode), at, sharp, body)
                } else context.openAsset(source)?.let { asset ->
                    raster = !asset.mime.contains("svg")
                    PictureSizes.markRaster(source, raster)
                    isSvg = asset.mime.contains("svg")
                    if (isSvg && themeSvg) Pictures.themedImage(paper, ink, context.svgMode, at, asset.open, sharp, body)
                    else Pictures.image(asset.fingerprint, at, asset.mime.contains("svg"), body, asset.open)
                }
            }.getOrNull() ?: return null
            // The appearance setting (Settings › Reading › Images & diagrams).
            val mode = if (isSvg) context.svgMode else context.imageMode
            if (mode == "original" || (isSvg && themeSvg)) return plain
            return withContext(Dispatchers.Default) {
                runCatching { Drawn(adaptPicture(plain.bitmap, mode, context.dark, context.paper.toArgb(), context.ink.toArgb()), plain.baseline) }.getOrDefault(plain)
            }
        }
        // Drawn again whenever the column or the look changes (a step page
        // that first laid out narrower, the presenter's bars going away, a
        // theme switch); the old picture stays up until the new one lands.
        // Before, a picture first drawn at a passing width kept that size
        // until its page was rebuilt (in the presenter, until Next and Back).
        // A new place for a picture already on screen (the presenter, a step
        // page) starts from the last drawing, not from a placeholder.
        val same = "$body|${context.dark}|${context.paper.toArgb()}|${context.imageMode}|${context.svgMode}|${vector?.hashCode() ?: 0}|${sourceKey(source)}"
        var drawn by remember(source, vector) { mutableStateOf(Pictures.cached(shown) ?: LastDrawn.get(same)) }
        LaunchedEffect(shown) {
            Pictures.cached(shown)?.let { drawn = it; return@LaunchedEffect }
            load(width)?.also { Pictures.store(shown, it); PictureSizes.remember(shown, it.bitmap.width, it.bitmap.height); LastDrawn.put(same, it); drawn = it }
        }
        // A diagram taller than the room it has (the presenter) is drawn
        // again at the size it shows, so it is not a big bitmap scaled down.
        val room = context.pictureMaxHeight
        val fitWidth = drawn?.takeIf { vector != null && room.isFinite() && it.bitmap.height > room * 1.02f }
            ?.let { (room * it.bitmap.width / it.bitmap.height).toInt().coerceAtLeast(1) }
        val fitted by produceState<Drawn?>(null, shown, fitWidth) {
            value = fitWidth?.let { at -> "$shown|h$at".let { key -> Pictures.cached(key) ?: load(at)?.also { Pictures.store(key, it) } } }
        }
        // After a pinch settles above 100%, the rows on screen are drawn again
        // at that scale (as formulas are) and painted into the same frame, so
        // they turn sharp without changing the layout.
        val sharp = LocalFormulaSharpness.current
        val sharper by produceState<Drawn?>(null, shown, sharp, visible) {
            if (sharp <= 1f || !visible) { value = null; return@produceState }
            val key = "$shown|x$sharp"
            // The old picture stays up, scaled, until the zoom has settled a moment
            // (as GTK); scrolling it out of view first cancels the work.
            Pictures.cached(key)?.let { value = it; return@produceState }
            kotlinx.coroutines.delay(150)
            load((width * sharp).toInt())?.also { Pictures.store(key, it); value = it }
        }
        // Decode animated frames only when this row intersects the viewport.
        val moving by produceState<ViewerContent.Moving?>(null, source, width, visible, context.motion) {
            if (!visible || !context.motion || vector != null || android.os.Build.VERSION.SDK_INT < 28) {
                value = null
                return@produceState
            }
            value = withContext(Dispatchers.IO) {
                runCatching {
                    context.openAsset(source)?.takeIf { it.mime == "image/gif" || it.mime == "image/webp" }
                        ?.let { decodeViewerContent(it.open, it.mime, width) as? ViewerContent.Moving }
                }.getOrNull()
            }
        }
        // Find in note: the matching words of a drawing are tinted where they show.
        val needle = context.highlight
        val found by produceState(emptyList<FloatArray>(), source, vector, needle, FindOptions.matchCase, FindOptions.wholeWord, FindOptions.regex) {
            value = if (needle.isBlank() || link != null) emptyList() else withContext(Dispatchers.Default) {
                drawingSvg(source, mermaid, svg, context.openAsset)?.let { wordsInDrawing(it, needle) }.orEmpty()
            }
        }
        // Found by its description alone, the whole picture is.
        val named = remember(alt, found, context.pattern) { found.isEmpty() && findMatches(alt, context.pattern).isNotEmpty() }
        val marks = rememberFindUnit(if (named) 1 else found.size, found) { index, size ->
            if (named) wholeArea(size) else androidx.compose.ui.graphics.Path().apply {
                val (x, y, w, h) = found[index]
                addRoundRect(androidx.compose.ui.geometry.RoundRect(x * size.width, y * size.height, (x + w) * size.width, (y + h) * size.height, 6f, 6f))
            }
        }
        val title = alt.ifBlank { if (source.startsWith("data:", ignoreCase = true)) "" else source.substringAfterLast('/') }
        val viewerTitle = if (mermaid != null || svg != null && alt.isEmpty()) stringResource(R.string.viewer_diagram) else title
        (fitted ?: drawn)?.let { picture ->
            // `<img width height>`: that size (CSS px at the reading size), never wider than the column.
            val asked = htmlSize?.widthFor(picture.bitmap.width.toFloat() / picture.bitmap.height.coerceAtLeast(1))
                ?.let { (it * context.size / 18f).coerceAtLeast(8f) * density.density }
            val scale = minOf(width.toFloat() / picture.bitmap.width, if (raster) density.density else 1f)
                .let { fitted -> if (asked != null) minOf(width.toFloat(), asked) / picture.bitmap.width else fitted }
                .let { fitted -> if (room.isFinite()) minOf(fitted, room / picture.bitmap.height.coerceAtLeast(1)) else fitted }
            // A tap opens the picture or diagram in the immersive viewer, drawn
            // again at screen resolution so zooming stays sharp.
            val open = if (link != null) ({ context.openLink(link) }) else context.openViewer?.let { show -> {
                show(ViewerRequest(viewerTitle, drawnSource) { maxSide ->
                    // The viewer shows the picture as Read does, theme appearance included.
                    val themeSvg = Pictures.themesSvg(context.svgMode)
                    val paper = context.paper.toArgb(); val ink = context.ink.toArgb()
                    /** The pixel recolouring the appearance setting asks for, if any. */
                    fun recolour(mode: String): ((android.graphics.Bitmap) -> android.graphics.Bitmap)? =
                        if (mode == "original") null else ({ bitmap -> adaptPicture(bitmap, mode, context.dark, paper, ink) })
                    fun adapt(content: ViewerContent?): ViewerContent? {
                        val still = content as? ViewerContent.Still ?: return content
                        val apply = recolour(context.imageMode) ?: return content
                        return runCatching { ViewerContent.Still(apply(still.bitmap)) }.getOrDefault(content)
                    }
                    // Vector pictures keep their SVG, so the viewer draws them sharp again when zoomed.
                    withContext(Dispatchers.Default) {
                        if (mermaid != null) Pictures.viewerDiagram(mermaid, paper, context.accent.toArgb(), maxSide)
                        else if (vector != null && themeSvg) Pictures.viewerThemedSvg(vector, paper, ink, context.svgMode, maxSide)
                        else if (vector != null) Pictures.viewerSvg(vector, maxSide, recolour(context.svgMode))
                        else context.openAsset(source)?.let { asset ->
                            if (asset.mime.contains("svg")) {
                                val text = asset.open().use { it.readBytes().toString(Charsets.UTF_8) }
                                if (themeSvg) Pictures.viewerThemedSvg(text, paper, ink, context.svgMode, maxSide)
                                else Pictures.viewerSvg(text, maxSide, recolour(context.svgMode))
                            } else adapt(decodeViewerContent(asset.open, asset.mime, maxSide))
                        }
                    }
                })
            } }
            with(density) {
                // Pictures centre in the column unless their block is aligned to its end.
                val frame = Modifier.align(if (align == "end") Alignment.CenterEnd else Alignment.Center)
                    .then(casing(picture.bitmap.width * scale, picture.bitmap.height * scale))
                    .clip(RoundedCornerShape(if (asked != null && asked < 200f * density.density) 0.dp else if (photo) 8.dp else 12.dp))
                    .then(if (open != null) Modifier.clickable(onClickLabel = stringResource(R.string.viewer_open), onClick = open) else Modifier)
                    .width((picture.bitmap.width * scale).toDp()).height((picture.bitmap.height * scale).toDp())
                    .findMarks(marks, context, over = true)
                val animation = moving
                if (animation != null) {
                    val ticks = rememberFrameTicks(animation.drawable, visible && context.motion)
                    androidx.compose.foundation.Canvas(frame.semantics { contentDescription = title }) {
                        @Suppress("UNUSED_EXPRESSION") ticks
                        drawIntoCanvas { canvas ->
                            animation.drawable.setBounds(0, 0, size.width.toInt(), size.height.toInt())
                            animation.drawable.draw(canvas.nativeCanvas)
                        }
                    }
                } else Image((sharper ?: picture).bitmap.asImageBitmap(), title, frame, contentScale = androidx.compose.ui.layout.ContentScale.FillBounds)
            }
        } ?: PictureSizes.known(shown)?.let { (w, h) ->
            // Drawn before (then evicted): hold its exact height until it is back.
            val scale = minOf(width.toFloat() / w, if (raster) LocalDensity.current.density else 1f, context.pictureMaxHeight / h)
            with(LocalDensity.current) { Box(Modifier.align(Alignment.Center).then(casing(w * scale, h * scale)).width((w * scale).toDp()).height((h * scale).toDp())) }
        } ?: Text(alt.ifBlank { if (source.startsWith("data:", ignoreCase = true)) "" else source }, color = context.ink.copy(alpha = 0.6f), fontSize = (context.size * 0.9f).sp)
    }
}

/**
 * A picture linked from the web: shown from the cache once downloaded (as
 * any picture), until then, or when it fails or Settings › Show web images is
 * off, the desktop's card with its description and site.
 */
@Composable
private fun ReadWebPicture(source: String, alt: String, context: ReadContext, link: String?, htmlSize: NativeImageSize?, align: String) {
    val app = androidx.compose.ui.platform.LocalContext.current.applicationContext
    val generation = WebImages.generation.intValue
    val enabled = WebImages.enabled(app)
    // null until looked up; then the state, or Unit for a link that is no web picture.
    val state by produceState<Any?>(null, source, generation, enabled) {
        value = withContext(Dispatchers.IO) { WebImages.state(app, source) } ?: Unit
    }
    val loadingHeight = 180f * maxOf(context.size, 17f) / 17f
    when (val now = state) {
        null -> Box(Modifier.fillMaxWidth().padding(vertical = 4.dp).height(loadingHeight.dp))
        is WebImages.State.Card -> BoxWithConstraints(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
            val width = constraints.maxWidth
            val density = LocalDensity.current
            val em = with(density) { context.size.sp.toPx() }
            val colors = MaterialTheme.colorScheme
            val failedText = stringResource(R.string.web_image_failed)
            val card = remember(now, alt, width, em, colors.surfaceContainerHigh, colors.onSurface, colors.onSurfaceVariant) {
                WebImages.card(now.url, alt, now.failed, failedText, width, em, density.density,
                    colors.surfaceContainerHigh.toArgb(), colors.onSurface.toArgb(), colors.onSurfaceVariant.toArgb())
            }
            if (card != null) with(density) {
                Image(card.asImageBitmap(), alt.ifBlank { now.url },
                    Modifier.width(card.width.toDp()).height(card.height.toDp())
                        .then(if (link != null) Modifier.clickable(onClick = { context.openLink(link) }) else Modifier))
            }
        }
        else -> ReadPicture(source, alt, context, link = link, htmlSize = htmlSize, align = align, webChecked = true)
    }
}

@Composable
private fun ReadCode(block: NativeReadBlock, context: ReadContext) {
    // reze-* is the current fence family; smd-* stays readable for older notes.
    val language = fenceLanguage(block.language)
    if (language == "reze-steps") {
        ReadStepFence(block.plainText, context) { CodeContents(block, context, language) }
        return
    }
    // As desktop: a selection across a drawing takes its Markdown with it, and the viewer copies its source.
    val drawn = block.plainText.trimEnd('\n')
    if (language == "mermaid") return SelectableSource("```mermaid\n$drawn\n```") {
        ReadPicture("", stringResource(R.string.diagram_description, block.plainText.trim()), context, mermaid = block.plainText, drawnSource = drawn)
    }
    if (language == "svg" || language == "reze-tree" || language == "reze-diagram") {
        val svg = produceState<String?>(null, language, block.plainText) {
            value = withContext(Dispatchers.Default) {
                val request = JSONObject().put("op", "diagramSvg").put("kind", language).put("text", block.plainText)
                org.json.JSONTokener(NativeRender.edit(request.toString())).nextValue() as? String
            }
        }.value
        if (svg != null) return SelectableSource("```${block.language}\n$drawn\n```") {
            ReadPicture("", stringResource(R.string.viewer_diagram), context, svg = svg, drawnSource = drawn)
        }
    }
    if (language == "reze-chart" && remember(block.plainText) { isChart(block.plainText) }) {
        return SelectableSource("```${block.language}\n$drawn\n```") { ReadChart(block.plainText, context.size) }
    }
    CodeContents(block, context, language)
}

/**
 * [content] with its Markdown beside it as unseen text, so a selection that
 * runs across a drawing takes its source along, as on the desktop.
 */
@Composable
private fun SelectableSource(source: String, content: @Composable () -> Unit) {
    Column {
        val unseen = androidx.compose.foundation.text.selection.TextSelectionColors(Color.Transparent, Color.Transparent)
        androidx.compose.runtime.CompositionLocalProvider(androidx.compose.foundation.text.selection.LocalTextSelectionColors provides unseen) {
            Text(source, Modifier.height(1.dp).clearAndSetSemantics {}, color = Color.Transparent, fontSize = 1.sp, lineHeight = 1.sp)
        }
        content()
    }
}

@Composable
private fun CodeContents(block: NativeReadBlock, context: ReadContext, language: String) {
    val palette = MaterialTheme.colorScheme
    val code = block.plainText.trimEnd('\n')
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    val toast = androidx.compose.ui.platform.LocalContext.current
    val fold = remember(block, context.repeats) { foldKey(block, context.repeats) }
    // Closed to its header until it is opened, but whole on a step card.
    val folded = (context.folds[fold] ?: if (context.onCard || !context.sizeByLabels) 0 else 1) == 1
    fun turn() { context.folds[fold] = if (folded) 0 else 1 }
    // Find opens the one its match is in.
    val wanted = LocalFindStep.current?.takeIf { it.deck == "code:${block.source}" }
    LaunchedEffect(wanted) { if (wanted != null) context.folds[fold] = 0 }
    val (found, marks) = rememberFoundText(code, context)
    val cell = remember(block.plainText) { CellRun() }
    val host = androidx.activity.compose.LocalActivity.current as? MainActivity
    androidx.compose.runtime.DisposableEffect(host, cell) {
        if (host != null) host.relayCells.cells[cell] = host.relayActiveId() to block.plainText
        onDispose { host?.relayCells?.cells?.remove(cell) }
    }
    val cellScope = rememberCoroutineScope()
    val failed = stringResource(R.string.python_failed)
    val lines = code.count { it == '\n' } + 1
    val inks = themeInk()
    // A step card is painted in the tables' body colour too, so code on one takes the page's.
    val onCard = context.onCard && inks.codeBody == palette.surfaceContainerLow
    val syntax = if (onCard) inks.pageSyntax else inks.syntax
    val highlighted = remember(code, language, syntax) { highlightCode(code, language, syntax) }
    val runner = context.runPython?.takeIf { language == "python" }
    // GTK's code card: rounded 16 dp with an outline hairline (it shows the card on a dark page).
    val joined = runner != null && (cell.running || cell.output != null)
    val shape = if (joined) RoundedCornerShape(16.dp, 16.dp, JOINED_CORNER, JOINED_CORNER) else RoundedCornerShape(16.dp)
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
    Column(Modifier.fillMaxWidth().clip(shape).background(if (onCard) palette.surface else inks.codeBody)
        .border(1.dp, inks.codeRing ?: inks.codeLine, shape)) {
        // The header GTK and Windows draw: language, line count, copy, fold. A tap anywhere on it folds.
        Row(Modifier.fillMaxWidth().background(inks.codeHead).clickable(
            onClickLabel = stringResource(if (folded) R.string.expand_code else R.string.collapse_code)) { turn() }.padding(start = 2.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            // Collapse on the left, as on the desktop apps.
            IconButton({ turn() }) {
                Icon(if (folded) Icons.Outlined.ExpandMore else Icons.Outlined.ExpandLess,
                    stringResource(if (folded) R.string.expand_code else R.string.collapse_code), Modifier.size(20.dp), tint = inks.codeLabel)
            }
            Text(language.ifEmpty { "text" },
                color = inks.codeHeadText, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            Text(pluralStringResource(R.plurals.code_lines, lines, lines), Modifier.padding(start = 10.dp).weight(1f),
                color = inks.codeLabel, fontSize = 12.sp)
            // Run is a triangle beside Copy.
            // While it runs, the same button stops it (the worker is killed).
            val stopped = stringResource(R.string.python_stopped)
            if (runner != null) IconButton({ if (cell.running) cell.stop(stopped) else cell.start(cellScope, block.plainText, failed, runner) }) {
                if (cell.running) Box(contentAlignment = Alignment.Center) {
                    androidx.compose.material3.CircularProgressIndicator(Modifier.size(26.dp), strokeWidth = 2.dp)
                    Icon(Icons.Rounded.Stop, stringResource(R.string.python_stop), Modifier.size(14.dp), tint = inks.codeHeadText)
                }
                else Icon(Icons.Rounded.PlayArrow, stringResource(R.string.run), Modifier.size(22.dp), tint = inks.codeHeadText)
            }
            IconButton({ clipboard.setText(androidx.compose.ui.text.AnnotatedString(code))
                android.widget.Toast.makeText(toast, R.string.code_copied, android.widget.Toast.LENGTH_SHORT).show() }) {
                Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy_code), Modifier.size(18.dp), tint = inks.codeHeadText)
            }
        }
        if (!folded) Column(Modifier.padding(14.dp, 10.dp, 14.dp, 14.dp)) {
        val sideways = rememberScrollState()
        Text(highlighted, Modifier.sidewaysFade(sideways).horizontalScroll(sideways).findMarks(marks, context), onTextLayout = { found.layout = it }, color = inks.codeText,
            fontFamily = FontFamily.Monospace, fontSize = (context.size * 0.88f).sp, lineHeight = (context.size * 1.4f).sp, softWrap = false,
            style = LocalTextStyle.current.copy(textDirection = TextDirection.Content))
        }
    }
    if (runner != null && joined) PythonCell(block.plainText, context, cell, runner)
    }
}

/** Where a cell's output card meets its code card. */
private val JOINED_CORNER = 4.5.dp


/** Token kinds, as the shared lexer's `syntax::KINDS`. */
internal const val TOKEN_KEYWORD = 0
internal const val TOKEN_STRING = 1
internal const val TOKEN_NUMBER = 2
internal const val TOKEN_FUNCTION = 3
internal const val TOKEN_BUILTIN = 4
internal const val TOKEN_TYPE = 5
internal const val TOKEN_COMMENT = 6

/**
 * Code tokens (kind, start, end) from the shared highlight.js lexer GTK,
 * Windows and macOS colour code with, so every platform's code looks alike.
 */
internal fun codeTokens(code: CharSequence, language: String): List<Triple<Int, Int, Int>> {
    if (code.isEmpty() || code.length > 60_000) return emptyList()
    val flat = runCatching { NativeRender.codeSpans(language.lowercase(Locale.ROOT), code.toString()) }.getOrNull() ?: return emptyList()
    return (0 until flat.size / 3).map { Triple(flat[3 * it + 2], flat[3 * it], flat[3 * it + 1]) }
}

/** The highlight.js palette (`--syn-*`), as the desktops; comments take the muted ink. */
internal fun syntaxColor(kind: Int, dark: Boolean): Int? = when (kind) {
    TOKEN_KEYWORD -> if (dark) 0xFFD3B6FF else 0xFF6E35AD
    TOKEN_STRING -> if (dark) 0xFFA6DBA8 else 0xFF24703A
    TOKEN_NUMBER -> if (dark) 0xFFF3C886 else 0xFF855400
    TOKEN_FUNCTION -> if (dark) 0xFF9CCBFF else 0xFF1B5AA3
    TOKEN_BUILTIN -> if (dark) 0xFF82DBD3 else 0xFF006B66
    TOKEN_TYPE -> if (dark) 0xFFFFBE96 else 0xFF9A4510
    else -> null
}?.toInt()

/** Read's code, coloured by the shared lexer in [colours], one for each token kind. */
internal fun highlightCode(code: String, language: String, colours: List<Color>): androidx.compose.ui.text.AnnotatedString = buildAnnotatedString {
    append(code)
    codeTokens(code, language).forEach { (kind, start, end) ->
        addStyle(SpanStyle(color = colours[kind], fontStyle = FontStyle.Italic.takeIf { kind == TOKEN_COMMENT }), start, end)
    }
}

/** Display maths by itself (Live lays a wide equation over its source). */
@Composable
internal fun ReadMath(tex: String, context: ReadContext) = DisplayMath(tex, context)

/** `<details>` sections by themselves (Live lays this over their source): they fold as in Read. */
@Composable
internal fun ReadDetails(markdown: String, context: ReadContext) {
    val blocks by produceState<List<NativeReadBlock>>(emptyList(), markdown) {
        value = withContext(Dispatchers.Default) { decodeNativeDocument(NativeRender.document(markdown)) }
    }
    val sections = remember(blocks) { detailsKeys(blocks) }
    val toggled = flippedDetails(sections, context.folds)
    val items = remember(blocks, toggled) { readItems(foldDetails(blocks, toggled)) }
    val own = context.copy(toggleDetails = { number -> sections.getOrNull(number)?.let { context.folds[it] = 1 - (context.folds[it] ?: 0) } })
    items.forEachIndexed { index, item -> ReadGap(items.getOrNull(index - 1), item, own.size); ReadItemView(item, own) }
}

@Composable
internal fun ReadStepMarkdown(markdown: String, context: ReadContext, part: Boolean? = null) {
    // A step seen before (a page swiped back to, a deck scrolled or zoomed
    // back into view) shows in its first frame, not empty and then grown.
    val items by key(markdown) { produceState(StepItems.cached(markdown) ?: emptyList()) {
        if (StepItems.cached(markdown) == null) value = withContext(Dispatchers.Default) { StepItems.parse(markdown) }
    } }
    // The presenter's landscape slide: pictures (part = true) beside the text (false).
    val shown = items.filter { part == null || isPictureItem(it) == part }
    shown.forEachIndexed { index, item -> ReadGap(shown.getOrNull(index - 1), item, context.size); ReadItemView(item, context) }
}

/** `.code-disclosure`'s 16 px outside margin, as GTK. */
private val CODE_OUTSIDE = 16.dp

/** Heading margins in em of the heading's own size (GTK `reader_layout::HEADINGS`). */
private val headingAbove = floatArrayOf(0.25f, 1.75f, 1.75f, 1.33f, 1.67f, 2.33f)
private val headingBelow = floatArrayOf(0.67f, 0.83f, 1.0f, 1.33f, 1.67f, 2.33f)

/**
 * A block's outside margins in dp, (top, bottom), as GTK's Read lays them out
 * from the shared reader CSS: a paragraph .95em, a table 1.4em, a step deck
 * 1.45em, display maths 1.5em, a callout 1.55em, code 16 px. Neighbours'
 * margins collapse to the larger, so every platform spaces a note alike.
 */
internal fun readMargins(item: ReadItem, size: Float): Pair<Float, Float> {
    fun both(em: Float) = size * em to size * em
    return when (item) {
        is ReadItem.Quote -> both(if (item.callout != null) 1.55f else 1f)
        is ReadItem.Table -> both(1.4f)
        is ReadItem.Single -> {
            val block = item.block
            val language = fenceLanguage(block.language).removePrefix("reze-")
            when {
                block.kind == "heading" -> {
                    val level = (block.level - 1).coerceIn(0, 5)
                    val own = size * headingScale[level]
                    own * headingAbove[level] to own * headingBelow[level]
                }
                block.kind == "rule" -> both(0.5f)
                block.kind == "code" && language == "steps" -> both(1.45f)
                block.kind == "code" && isPictureItem(item) -> both(0.95f)
                block.kind == "code" -> CODE_OUTSIDE.value to CODE_OUTSIDE.value
                // DisplayMath pads itself 10 dp above and below.
                block.runs.size == 1 && block.runs[0].kind == "displayMath" -> (size * 1.5f - 10f).coerceAtLeast(0f).let { it to it }
                block.listDepth > 0 -> both(1f)
                else -> both(0.95f)
            }
        }
    }
}

/** List items carry no margin between them (`li`); the list as a whole keeps 1em. */
private fun isListItem(item: ReadItem?) = (item as? ReadItem.Single)?.block?.let { it.listDepth > 0 && it.kind != "heading" } == true

/** The collapsed gap above [item]: the larger of the two neighbours' margins. */
internal fun readGap(previous: ReadItem?, item: ReadItem, size: Float): Float {
    if (previous == null) return 0f
    if (isListItem(previous) && isListItem(item)) return 0f
    return maxOf(readMargins(previous, size).second, readMargins(item, size).first)
}

@Composable
private fun ReadGap(previous: ReadItem?, item: ReadItem, size: Float) {
    val gap = readGap(previous, item, size)
    if (gap > 0f) androidx.compose.foundation.layout.Spacer(Modifier.height(gap.dp))
}

@Composable
internal fun ReadItemView(item: ReadItem, context: ReadContext) = when (item) {
    is ReadItem.Single -> ReadBlock(item.block, context)
    is ReadItem.Table -> ReadTable(item.rows, context)
    is ReadItem.Quote -> ReadQuote(item, context)
}

/** A block that is a picture or diagram: a lone image, or a fence drawn as a picture. */
internal fun isPictureItem(item: ReadItem): Boolean {
    val block = (item as? ReadItem.Single)?.block ?: return false
    if (block.kind == "code") {
        val language = fenceLanguage(block.language)
        return language == "mermaid" || language == "svg" ||
            language.startsWith("reze-") && !language.endsWith("-steps") && !language.endsWith("python")
    }
    return block.runs.size == 1 && block.runs[0].kind == "image"
}

/** The markdown's own pictures, without parsing it twice per frame. */
@Composable
internal fun hasPictures(markdown: String): Boolean {
    val found by key(markdown) { produceState(StepItems.cached(markdown)?.any(::isPictureItem) ?: false) {
        if (StepItems.cached(markdown) == null) value = withContext(Dispatchers.Default) {
            runCatching { StepItems.parse(markdown).any(::isPictureItem) }.getOrDefault(false)
        }
    } }
    return found
}

/** The shape (width over height) of [markdown]'s pictures one under the other; null when none tells. */
internal fun pictureShape(markdown: String, openAsset: (String) -> ReaderAssetSource?): Float? {
    var tall = 0f
    StepItems.parse(markdown).filter(::isPictureItem).forEach { item ->
        val block = (item as ReadItem.Single).block
        val size = runCatching {
            if (block.kind == "code") fenceSvg(fenceLanguage(block.language), block.plainText)?.let(::svgSize)
            else block.runs[0].target?.let(openAsset)?.let { asset ->
                if (asset.mime.contains("svg")) drawingSize(asset)
                else android.graphics.BitmapFactory.Options().let { bounds ->
                    bounds.inJustDecodeBounds = true
                    asset.open().use { android.graphics.BitmapFactory.decodeStream(it, null, bounds) }
                    bounds.outWidth.toFloat() to bounds.outHeight.toFloat()
                }
            }
        }.getOrNull()
        if (size != null && size.first > 0f && size.second > 0f) tall += size.second / size.first
    }
    return if (tall > 0f) 1f / tall else null
}

/** Step bodies as Read items, parsed once and kept for the steps around the one shown. */
internal object StepItems {
    private val items = object : android.util.LruCache<String, List<ReadItem>>(96) {}
    fun cached(markdown: String): List<ReadItem>? = items.get(markdown)
    fun parse(markdown: String): List<ReadItem> = items.get(markdown)
        ?: readItems(foldDetails(decodeNativeDocument(NativeRender.document(markdown)), emptySet())).also { items.put(markdown, it) }
}

@Composable
private fun ReadQuote(item: ReadItem.Quote, context: ReadContext) {
    val palette = MaterialTheme.colorScheme
    val kind = item.callout?.lowercase(Locale.ROOT)
    // As on Linux: the page surface with an 8% accent wash, a 36% hairline,
    // a 4 px accent bar inset 12 px, and the kind's icon before the title.
    val accent = if (kind == null) palette.onSurfaceVariant else calloutColor(kind, context.dark, palette.primary)
    val shape = RoundedCornerShape(14.dp)
    Box(Modifier.fillMaxWidth().clip(shape).background(palette.surface).background(accent.copy(alpha = if (kind == null) 0.05f else 0.08f))
        .border(1.dp, accent.copy(alpha = if (kind == null) 0.3f else 0.36f), shape)) {
        Box(Modifier.matchParentSize().padding(vertical = 12.dp).wrapContentWidth(Alignment.Start).width(4.dp)
            .clip(RoundedCornerShape(topEnd = 4.dp, bottomEnd = 4.dp)).background(accent.copy(alpha = if (kind == null) 0.5f else 1f)))
        // `[!kind]-` starts folded and `[!kind]+` open, as Obsidian; the title folds it.
        val fold = item.blocks.firstOrNull()?.calloutFold?.takeIf { kind != null }
        val foldKey = remember(item, context.repeats) { item.blocks.firstOrNull()?.let { foldKey(it, context.repeats) }.orEmpty() }
        val open = context.folds[foldKey]?.let { it == 1 } ?: (fold != "folded")
        val wanted = LocalFindStep.current?.takeIf { it.deck == item.blocks.firstOrNull()?.source.toString() }
        LaunchedEffect(wanted) { if (wanted != null && !open) context.folds[foldKey] = 1 }
        // The whole header row folds it, out to the card's edges (all of a folded card), as a code block's header does.
        val sides = Modifier.padding(start = 20.dp, end = 16.dp)
        Column(Modifier.fillMaxWidth().padding(bottom = if (open) (14f + context.size * 0.3f).dp else 0.dp).animateContentSize()) {
            item.blocks.forEachIndexed { index, block ->
                if (index == 0 && kind != null) {
                    val title = block.plainText.substringBefore('\n')
                    val name = title.ifBlank { kind.replaceFirstChar { it.titlecase(Locale.ROOT) } }
                    val stateText = stringResource(if (open) R.string.callout_expanded else R.string.callout_collapsed)
                    Row(Modifier.fillMaxWidth()
                        .then(if (fold != null) Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button,
                            onClickLabel = name) { context.folds[foldKey] = if (open) 0 else 1 }.semantics { stateDescription = stateText } else Modifier)
                        .then(sides).padding(top = 12.dp, bottom = if (open) (context.size * 0.49f).dp else 10.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Icon(calloutIcon(kind), null, Modifier.size((context.size * 1.15f).dp), tint = accent)
                        // The title's own runs, so inline maths is typeset as in the body.
                        val titleRuns = if (title.isBlank()) emptyList() else block.runs.takeTitle(title.length)
                        val (found, marks) = rememberFoundText(if (titleRuns.none { it.kind == "math" }) title.trimEnd() else "", context)
                        if (titleRuns.any { it.kind == "math" }) androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides accent) {
                            Paragraph(titleRuns, context.copy(ink = accent), context.size, Modifier.padding(start = 8.dp).weight(1f), weight = FontWeight.SemiBold)
                        }
                        else Text(name, Modifier.padding(start = 8.dp).weight(1f).findMarks(marks, context), onTextLayout = { found.layout = it },
                            fontWeight = FontWeight.SemiBold, color = accent, fontSize = context.size.sp,
                            style = LocalTextStyle.current.copy(textDirection = TextDirection.Content))
                        if (fold != null) Icon(Icons.Outlined.ExpandMore, null,
                            Modifier.size((context.size * 1.3f).dp).graphicsLayer { rotationZ = if (open) 180f else 0f }, tint = accent)
                    }
                    val rest = block.runs.dropTitle(title.length)
                    if (open && rest.isNotEmpty()) Column(sides) { ReadBlock(block.copy(runs = rest), context) }
                } else if (open) {
                    if (index > 0) ReadGap(ReadItem.Single(item.blocks[index - 1]), ReadItem.Single(block), context.size)
                    // Each deeper level of a nested quote steps in again (20 dp, as the desktops).
                    val nested = block.quoteDepth - 1
                    Column(sides.padding(start = (20 * nested.coerceIn(0, 8)).dp, top = if (index == 0) 12.dp else 0.dp)) { ReadBlock(block, context) }
                }
            }
        }
    }
}

/** Callout accents, by the desktop's families (light pages get the deeper shade). */
internal fun calloutColor(kind: String, dark: Boolean, primary: Color): Color = when (kind) {
    "tip", "hint", "success", "check", "done" -> if (dark) Color(0xff39aa7a) else Color(0xff1b6948)
    "warning", "caution", "attention" -> if (dark) Color(0xffd49a3d) else Color(0xff7d520d)
    "error", "danger", "failure", "fail", "missing", "bug" -> if (dark) Color(0xffdf6f72) else Color(0xffa52b30)
    "example", "abstract", "summary", "tldr" -> if (dark) Color(0xffad8be3) else Color(0xff6b3998)
    "answer", "solution", "quote", "cite" -> primary
    // Info, a question, a note and any kind of the writer's own.
    else -> if (dark) Color(0xff65a7e6) else Color(0xff245d92)
}

internal fun calloutIcon(kind: String): androidx.compose.ui.graphics.vector.ImageVector = when (kind) {
    "tip", "hint" -> Icons.Outlined.Lightbulb
    "warning", "caution", "attention" -> Icons.Outlined.WarningAmber
    "error", "danger", "failure", "fail", "missing", "bug" -> Icons.Outlined.ErrorOutline
    "success", "check", "done" -> Icons.Outlined.CheckCircle
    "question", "faq", "help" -> Icons.AutoMirrored.Outlined.HelpOutline
    "answer", "solution" -> Icons.Outlined.TaskAlt
    "example" -> Icons.AutoMirrored.Outlined.ListAlt
    "quote", "cite" -> Icons.Outlined.FormatQuote
    "abstract", "summary", "tldr" -> Icons.Outlined.Summarize
    else -> Icons.Outlined.Info
}

private val calloutIconPaths = HashMap<androidx.compose.ui.graphics.vector.ImageVector, android.graphics.Path>()

/** [calloutIcon] as one Android path in its 24-unit viewport, for Live's canvas drawing. */
internal fun calloutIconPath(kind: String): android.graphics.Path = calloutIcon(kind).let { icon ->
    synchronized(calloutIconPaths) {
        calloutIconPaths.getOrPut(icon) {
            val out = android.graphics.Path()
            fun walk(group: androidx.compose.ui.graphics.vector.VectorGroup) {
                for (node in group) when (node) {
                    is androidx.compose.ui.graphics.vector.VectorPath ->
                        out.addPath(androidx.compose.ui.graphics.vector.PathParser().addPathNodes(node.pathData).toPath().asAndroidPath())
                    is androidx.compose.ui.graphics.vector.VectorGroup -> walk(node)
                }
            }
            walk(icon.root)
            out
        }
    }
}

private fun List<NativeReadRun>.takeTitle(length: Int): List<NativeReadRun> {
    var left = length
    return mapNotNull { run ->
        if (left <= 0) return@mapNotNull null
        val cut = minOf(left, run.text.length)
        left -= cut
        run.copy(text = run.text.substring(0, cut)).takeIf { it.text.isNotEmpty() }
    }
}

private fun List<NativeReadRun>.dropTitle(length: Int): List<NativeReadRun> {
    var skip = length + 1
    return mapNotNull { run ->
        if (skip <= 0) return@mapNotNull run
        val cut = minOf(skip, run.text.length)
        skip -= cut
        run.copy(text = run.text.substring(cut)).takeIf { it.text.isNotEmpty() }
    }
}

/** Columns sized to their widest cell (capped), scrolling sideways when wide. */
@Composable
private fun ReadTable(rows: List<NativeReadBlock>, context: ReadContext) {
    val palette = MaterialTheme.colorScheme
    val cells = remember(rows) { rows.map(::tableCells) }
    val columns = cells.maxOf { it.size }
    val density = LocalDensity.current
    val mathColumns = remember(cells) { BooleanArray(columns) { c -> cells.any { row -> row.getOrElse(c) { emptyList() }.any { it.kind == "math" } } } }
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth()) {
    val viewport = constraints.maxWidth
    // Row bottoms from the last layout: the header band and the row rules are
    // drawn full row height and width, never per cell (cells differ in height).
    val bands = remember(rows) { mutableListOf<Int>() }
    val headerRows = remember(rows) { rows.takeWhile { it.tableHeader }.size }
    val rule = themeInk().rowLine
    val band = palette.surfaceContainerHighest
    val edges = remember(rows) { mutableListOf<Int>() }
    val finds = LocalFindPlace.current?.page
    val table = remember(rows) { Any() }
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    val toast = androidx.compose.ui.platform.LocalContext.current
    // Double-tap copies the table as Markdown (long-press stays text selection).
    val markdown = remember(cells) {
        cells.mapIndexed { index, line ->
            val row = "| " + List(columns) { c -> line.getOrElse(c) { emptyList() }.joinToString("") { runMarkdown(it) }.replace("|", "\\|").trim() }.joinToString(" | ") + " |"
            if (index == 0 && rows[0].tableHeader) row + "\n|" + " --- |".repeat(columns) else row
        }.joinToString("\n")
    }
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.surfaceContainer)
        .then(if (palette.surface == Color.Black) Modifier.border(1.dp, palette.outlineVariant, RoundedCornerShape(16.dp)) else Modifier)
        .pointerInput(markdown) { detectTapGestures(onDoubleTap = {
            clipboard.setText(androidx.compose.ui.text.AnnotatedString(markdown))
            android.widget.Toast.makeText(toast, R.string.table_copied, android.widget.Toast.LENGTH_SHORT).show()
        }) }
        .let { box -> val sideways = rememberScrollState(); box.sidewaysFade(sideways).horizontalScroll(sideways) }) {
        Layout(modifier = Modifier.drawBehind {
            if (headerRows > 0 && bands.size >= headerRows) drawRect(band, size = androidx.compose.ui.geometry.Size(size.width, bands[headerRows - 1].toFloat()))
            val stroke = 1.dp.toPx()
            for (index in 0 until bands.size - 1) {
                val y = bands[index].toFloat()
                drawLine(rule, androidx.compose.ui.geometry.Offset(0f, y), androidx.compose.ui.geometry.Offset(size.width, y), stroke)
            }
            // The cell of the match stood on, ringed as on the desktop.
            finds?.current?.first?.cell?.takeIf { it.table === table }?.let { cell ->
                val row = cell.index / columns; val column = cell.index % columns
                if (row >= bands.size || column >= edges.size) return@let
                val top = if (row == 0) 0f else bands[row - 1].toFloat()
                val start = if (column == 0) 0f else edges[column - 1].toFloat()
                val wide = edges[column] - start
                val corner = androidx.compose.ui.geometry.Offset(if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl) size.width - start - wide else start, top)
                val whole = androidx.compose.ui.geometry.Size(wide, bands[row] - top)
                val ring = 2.dp.toPx()
                drawRect(context.accent.copy(alpha = 0.1f), corner, whole)
                drawRect(context.accent, corner + androidx.compose.ui.geometry.Offset(ring / 2, ring / 2),
                    androidx.compose.ui.geometry.Size(whole.width - ring, whole.height - ring), style = androidx.compose.ui.graphics.drawscope.Stroke(ring))
            }
        }, content = {
            cells.forEachIndexed { row, line ->
                repeat(columns) { column ->
                    val header = rows[row].tableHeader
                    // A cell paints only inside itself: no fragments in its neighbours.
                    androidx.compose.runtime.CompositionLocalProvider(LocalFindCell provides remember(table) { FindCell(table, row * columns + column) }) { Box(Modifier.clipToBounds().padding(12.dp, 8.dp)) {
                        Paragraph(line.getOrElse(column) { emptyList() }, context, context.size * 0.94f, Modifier,
                            weight = if (header) FontWeight.Bold else FontWeight.Normal, leading = 1.4f, keepFormulasWhole = true)
                    } }
                }
            }
        }) { measurables, constraints ->
            // The shared rule (reze-core table_layout): words stay whole up to
            // 14 em, prose wraps to about four lines before anything squeezes,
            // spare room is shared, and only a table too wide even then scrolls.
            val em = with(density) { (context.size * 0.94f).sp.toPx() }
            val pad = with(density) { 24.dp.toPx() }
            val measures = List(columns) { column ->
                val cellsOf = (column until measurables.size step columns)
                val word = cellsOf.maxOf { measurables[it].minIntrinsicWidth(Constraints.Infinity) }.toFloat()
                val line = cellsOf.maxOf { measurables[it].maxIntrinsicWidth(Constraints.Infinity) }.toFloat()
                // Formulas never break: a column holding one keeps its whole width.
                if (mathColumns[column]) ColumnMeasure(word, word, line) else ColumnMeasure(word, 0f, line)
            }
            val widths = tableColumnWidths(measures, viewport.toFloat(), em).first.let { w ->
                IntArray(columns) { w[it].roundToInt().coerceAtLeast(pad.roundToInt()) }
            }
            val placeables = measurables.mapIndexed { index, m -> m.measure(Constraints.fixedWidth(widths[index % columns])) }
            val heights = placeables.chunked(columns).map { row -> row.maxOf { it.height } }
            bands.clear(); heights.runningReduce(Int::plus).let(bands::addAll)
            edges.clear(); widths.toList().runningReduce(Int::plus).let(edges::addAll)
            layout(widths.sum(), heights.sum()) {
                var y = 0
                placeables.chunked(columns).forEachIndexed { row, line ->
                    var x = 0
                    // placeRelative mirrors the columns in a right-to-left layout.
                    line.forEachIndexed { column, placeable -> placeable.placeRelative(x, y); x += widths[column] }
                    y += heights[row]
                }
            }
        }
    }
    }
}


/** A Python cell's run state, shared by the header's Run triangle and the output below. */
internal class CellRun {
    var output by mutableStateOf<JSONObject?>(null)
    var running by mutableStateOf(false)
    var job: kotlinx.coroutines.Job? = null
}

private fun CellRun.start(scope: kotlinx.coroutines.CoroutineScope, code: String, failed: String, run: suspend (String) -> JSONObject) {
    if (running) return
    running = true
    job = scope.launch {
        try {
            output = runCatching { run(code) }.getOrElse {
                if (it is kotlinx.coroutines.CancellationException) throw it
                JSONObject().put("stderr", it.message ?: failed)
            }
        } finally {
            running = false
            job = null
        }
    }
}

/** Cancels the run; the runner kills its Python worker on cancellation. */
private fun CellRun.stop(message: String) {
    job?.cancel()
    output = JSONObject().put("stderr", message)
}

/** What a Python cell printed and plotted: its own card, joined under the code's as on the desktop. */
@Composable
private fun PythonCell(code: String, context: ReadContext, cell: CellRun, run: suspend (String) -> JSONObject) {
    val scope = rememberCoroutineScope()
    val failed = stringResource(R.string.python_failed)
    val inks = themeInk()
    val result = cell.output.takeIf { !cell.running }
    val wrong = result != null && !result.optBoolean("ok", false)
    val fill = if (wrong) inks.errorFill else inks.outputFill
    val shape = RoundedCornerShape(JOINED_CORNER, JOINED_CORNER, 16.dp, 16.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(fill).border(1.dp, inks.codeRing ?: inks.codeLine, shape)
        .padding(14.dp, 10.dp, 14.dp, 14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (result == null) {
            Text(stringResource(R.string.python_running), color = inks.outputLabel, fontSize = 14.sp, fontStyle = FontStyle.Italic)
            return@Column
        }
        @Composable fun label(error: Boolean) = Text(stringResource(if (error) R.string.python_error else R.string.python_output),
            color = if (error) inks.errorText else if (wrong) inks.codeText else inks.outputLabel, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        @Composable fun printed(text: String, error: Boolean) {
            val sideways = rememberScrollState()
            Text(text, Modifier.sidewaysFade(sideways).horizontalScroll(sideways),
                color = if (error) inks.errorText else if (wrong) inks.codeText else inks.outputText,
                fontFamily = FontFamily.Monospace, fontSize = (context.size * 0.84f).sp, lineHeight = (context.size * 1.3f).sp, softWrap = false)
        }
        val stdout = result.optString("stdout").trimEnd()
        val stderr = result.optString("stderr").trimEnd()
        val figures = remember(result) {
            result.optJSONArray("images")?.let { images -> (0 until images.length()).mapNotNull { index ->
                runCatching { String(android.util.Base64.decode(images.getString(index).substringAfter(','), 0)) }.getOrNull()
            } }.orEmpty()
        }
        val missing = result.optString("missing").takeIf { it.isNotEmpty() && it != "null" }
        // Warnings of a run that worked are part of its output.
        if (stdout.isNotEmpty() || figures.isNotEmpty() || !wrong) label(false)
        if (stdout.isNotEmpty()) printed(stdout, false)
        if (stderr.isNotEmpty()) { if (wrong) label(true); printed(stderr, wrong) }
        if (stdout.isEmpty() && stderr.isEmpty() && figures.isEmpty() && missing == null && !wrong)
            Text(stringResource(R.string.python_no_output), color = inks.outputLabel, fontSize = 14.sp)
        // A missing package installs right here, then the cell runs again.
        if (missing != null) {
            val app = androidx.compose.ui.platform.LocalContext.current.applicationContext as android.app.Application
            val packages by PythonPackages.state.collectAsState()
            val installing = packages.busy?.second == missing
            Text(stringResource(R.string.python_missing_module, missing), color = if (wrong) inks.codeText else inks.outputText)
            androidx.compose.material3.FilledTonalButton(enabled = packages.busy == null && !cell.running, onClick = {
                PythonPackages.run(app, PythonPackages.Job.Install, missing) { ok -> if (ok) cell.start(scope, code, failed, run) }
            }) { Text(stringResource(if (installing) R.string.python_installing else R.string.python_install_module, missing)) }
            // A failed install says so here (offline, no Android build, a bad download), as Settings › Python does.
            packages.outcome?.takeIf { !it.ok && it.job == PythonPackages.Job.Install && it.name.equals(missing, ignoreCase = true) }?.let { outcome ->
                Text(stringResource(R.string.python_install_failed, missing), color = inks.errorText)
                if (outcome.details.isNotBlank()) Text(outcome.details, fontFamily = FontFamily.Monospace, fontSize = 13.sp, color = inks.errorText)
            }
        }
        // Plots lie on this card in its colours, up to its width; a tap opens the viewer.
        val primary = MaterialTheme.colorScheme.primary
        val line = inks.codeLine.compositeOver(fill)
        val plots by produceState(emptyList<String>(), figures, context.plotsThemed, inks, primary) {
            value = withContext(Dispatchers.Default) { figures.map { svg ->
                val request = JSONObject().put("op", "plotSvg").put("text", svg)
                fun rgb(color: Color) = color.toArgb().let { JSONArray(listOf(it shr 16 and 255, it shr 8 and 255, it and 255)) }
                if (context.plotsThemed) request.put("theme", JSONObject().put("paper", rgb(fill)).put("text", rgb(inks.outputText))
                    .put("axis", rgb(inks.outputLabel)).put("line", rgb(line)).put("primary", rgb(primary))
                    .put("others", JSONArray(inks.syntax.filterIndexed { kind, _ -> kind != TOKEN_COMMENT }.map(::rgb))))
                org.json.JSONTokener(NativeRender.edit(request.toString())).nextValue() as? String ?: svg
            } }
        }
        val plot = remember(context, fill) { context.copy(paper = fill, dark = false, svgMode = "original") }
        plots.forEach { ReadPicture("", stringResource(R.string.python_plot), plot, svg = it, boxed = false) }
    }
}

@Composable
internal fun NativeReadFindBar(query: String, onQuery: (String) -> Unit, current: Int, total: Int, onStep: (Int) -> Unit, onDismiss: () -> Unit,
    onReplace: ((String) -> Unit)? = null, onReplaceAll: ((String) -> Unit)? = null, replaceShown: Boolean = false,
    onOpenReplace: (() -> Unit)? = null) {
    // As the desktop search card: a chevron opens the replace line under the
    // search line, each a filled field; the options live inside the search field.
    var replacing by rememberSaveable { mutableStateOf(replaceShown && onReplace != null) }
    var replacement by rememberSaveable { mutableStateOf("") }
    // A find bar above the keyboard: it searches as you type, tints every
    // match, counts them and steps with the arrows or Enter.
    val focus = remember { androidx.compose.ui.focus.FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    androidx.activity.compose.BackHandler(onBack = onDismiss)
    Box(Modifier.fillMaxSize().imePadding().navigationBarsPadding(), contentAlignment = Alignment.BottomCenter) {
        Surface(Modifier.padding(8.dp).widthIn(max = 560.dp).fillMaxWidth(), shape = RoundedCornerShape(24.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh, border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            tonalElevation = 6.dp, shadowElevation = 6.dp) { androidx.compose.foundation.layout.BoxWithConstraints { val narrow = maxWidth < FIND_BAR_NARROW_WIDTH
            val canReplace = onReplace != null || onOpenReplace != null
            // Room the chevron takes, so the replace field lines up under the search field.
            val lead = if (canReplace) 40.dp else 4.dp
            Column(Modifier.padding(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                @Composable fun steps() {
                    IconButton({ onStep(-1) }, Modifier.size(40.dp), enabled = total > 0) { Icon(Icons.Outlined.KeyboardArrowUp, stringResource(R.string.find_previous)) }
                    IconButton({ onStep(1) }, Modifier.size(40.dp), enabled = total > 0) { Icon(Icons.Outlined.KeyboardArrowDown, stringResource(R.string.find_next)) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    // Read cannot edit in place: its chevron opens Source with the replace line.
                    if (canReplace) IconButton({ if (onReplace != null) replacing = !replacing else onOpenReplace?.invoke() }, Modifier.size(40.dp)) {
                        Icon(if (replacing) Icons.Outlined.KeyboardArrowDown else Icons.AutoMirrored.Outlined.KeyboardArrowRight,
                            stringResource(R.string.find_and_replace), tint = if (replacing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                    } else androidx.compose.foundation.layout.Spacer(Modifier.width(lead))
                    FindField(query, onQuery, stringResource(R.string.find_in_note), Modifier.weight(1f).focusRequester(focus),
                        androidx.compose.ui.text.input.ImeAction.Search, { onStep(1) }) {
                        if (query.isNotBlank()) Text(if (total == 0) stringResource(R.string.find_none) else stringResource(R.string.find_count, current, total),
                            color = if (total == 0) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 13.sp, maxLines = 1)
                        FindOptionsButton()
                    }
                    if (!narrow) steps()
                    IconButton(onDismiss, Modifier.size(40.dp)) { Icon(Icons.Outlined.Close, stringResource(R.string.close)) }
                }
                if (replacing && onReplace != null) {
                    // Opening replace with something to find puts the caret in the
                    // replacement, so typing never extends the search (as on GTK).
                    val replaceFocus = remember { androidx.compose.ui.focus.FocusRequester() }
                    LaunchedEffect(Unit) { if (query.isNotEmpty()) runCatching { replaceFocus.requestFocus() } }
                    FindField(replacement, { replacement = it }, stringResource(R.string.replace_with),
                        Modifier.fillMaxWidth().padding(start = lead, end = 4.dp).focusRequester(replaceFocus),
                        androidx.compose.ui.text.input.ImeAction.Done, { if (total > 0) onReplace(replacement) })
                    Row(Modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (narrow) steps()
                        androidx.compose.foundation.layout.Spacer(Modifier.weight(1f))
                        TextButton({ onReplaceAll?.invoke(replacement) }, enabled = total > 0 && onReplaceAll != null) { Text(stringResource(R.string.replace_all), maxLines = 1) }
                        androidx.compose.material3.FilledTonalButton({ onReplace(replacement) }, enabled = total > 0) { Text(stringResource(R.string.replace), maxLines = 1) }
                    }
                } else if (narrow) Row(Modifier.padding(start = lead)) { steps() }
            }
        } }
    }
}

/** A filled, rounded field of the find card, with [trailing] inside its end. */
@Composable
private fun FindField(value: String, onValue: (String) -> Unit, hint: String, modifier: Modifier, action: androidx.compose.ui.text.input.ImeAction,
    onAction: () -> Unit, trailing: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {}) {
    androidx.compose.foundation.text.BasicTextField(value, onValue, modifier,
        singleLine = true, textStyle = LocalTextStyle.current.copy(color = MaterialTheme.colorScheme.onSurface, fontSize = 16.sp),
        cursorBrush = androidx.compose.ui.graphics.SolidColor(MaterialTheme.colorScheme.primary),
        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = action),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { onAction() }, onDone = { onAction() }),
        decorationBox = { field ->
            Row(Modifier.background(MaterialTheme.colorScheme.surfaceContainerLowest, RoundedCornerShape(14.dp)).height(44.dp).padding(start = 12.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f).padding(end = 8.dp)) {
                    if (value.isEmpty()) Text(hint, color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 16.sp, maxLines = 1)
                    field()
                }
                trailing()
            }
        })
}

/** Below this width (a third of a split, a pop-up window) the step arrows take their own row. */
internal val FIND_BAR_NARROW_WIDTH = 300.dp

/** Match case, whole word and regular expression, as on the desktop find bars. */
@Composable
internal fun FindOptionsButton() {
    var open by remember { mutableStateOf(false) }
    val on = FindOptions.matchCase || FindOptions.wholeWord || FindOptions.regex
    Box {
        IconButton({ open = true }, Modifier.size(40.dp)) {
            Icon(Icons.Outlined.Tune, stringResource(R.string.find_options),
                tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        androidx.compose.material3.DropdownMenu(open, { open = false }, containerColor = themeInk().menu, shape = RoundedCornerShape(16.dp)) {
            listOf(
                Triple(R.string.match_case, FindOptions.matchCase) { v: Boolean -> FindOptions.matchCase = v },
                Triple(R.string.whole_word, FindOptions.wholeWord) { v: Boolean -> FindOptions.wholeWord = v },
                Triple(R.string.use_regex, FindOptions.regex) { v: Boolean -> FindOptions.regex = v },
            ).forEach { (label, checked, set) ->
                androidx.compose.material3.DropdownMenuItem(
                    text = { Text(stringResource(label)) },
                    onClick = { set(!checked) },
                    trailingIcon = { androidx.compose.material3.Checkbox(checked, { set(it) }) },
                )
            }
        }
    }
}

/** Strict breaking keeps CJK closing punctuation and small kana off line starts; simple keeps it cheap. */
private val NOTE_LINE_BREAK = LineBreak(LineBreak.Strategy.Simple, LineBreak.Strictness.Strict, LineBreak.WordBreak.Default)

private val GROWING_LINES = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None, LineHeightStyle.Mode.Minimum)

/** The row holding the `^id` block: the last row that starts at or before the block's offset. */
/** The row holding the equation labelled `\\label{x}` (anchor `eq-x`), for `\\ref` links. */
internal fun equationItem(anchor: String, items: List<ReadItem>): Int? = items.indexOfFirst { item ->
    val blocks = when (item) {
        is ReadItem.Single -> listOf(item.block)
        is ReadItem.Table -> item.rows
        is ReadItem.Quote -> item.blocks
    }
    blocks.any { block -> block.runs.any { anchor in it.anchors } }
}.takeIf { it >= 0 }

internal fun blockAnchorItem(content: String, id: String, items: List<ReadItem>): Int? {
    val offset = MarkdownEditing.blockOffset(content, id) ?: return null
    var found: Int? = null
    items.forEachIndexed { index, item ->
        val start = when (item) {
            is ReadItem.Single -> item.block.source
            is ReadItem.Table -> item.rows.firstOrNull()?.source ?: -1
            is ReadItem.Quote -> item.blocks.firstOrNull()?.source ?: -1
        }
        if (start in 0..offset) found = index
    }
    return found
}

/** A YouTube link as a thumbnail card with a play badge; a tap opens the video. */
@Composable
private fun YouTubeCard(id: String, title: String, link: String, context: ReadContext) {
    val app = androidx.compose.ui.platform.LocalContext.current.applicationContext
    val palette = MaterialTheme.colorScheme
    // 16:9, as wide as the column up to the shared cap (760 dp at the
    // default reading size, growing with the text size and zoom), centred.
    val cap = (YouTubeThumbnails.maxWidth * context.size / 16f).dp
    Box(Modifier.fillMaxWidth().padding(vertical = 6.dp), contentAlignment = Alignment.Center) { BoxWithConstraints(Modifier.widthIn(max = cap).fillMaxWidth()) {
        val width = constraints.maxWidth
        val previews = YouTubeThumbnails.enabled(app)
        val thumbnail by produceState<Drawn?>(null, id, width, previews) { value = if (previews) YouTubeThumbnails.load(app, id, width) else null }
        val density = LocalDensity.current
        val label = title.ifBlank { "YouTube" }
        val height = with(density) { (width * 9f / 16f).toDp() }
        Box(Modifier.fillMaxWidth().height(height).clip(RoundedCornerShape(16.dp)).background(palette.surfaceContainerHighest)
            .clickable(onClickLabel = stringResource(R.string.youtube_open), onClick = { context.openLink(link) })
            .semantics { contentDescription = label }) {
            // Crop fills the 16:9 card from the middle: a 4:3 thumbnail loses its letterbox bars.
            thumbnail?.let { Image(it.bitmap.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = androidx.compose.ui.layout.ContentScale.Crop) }
            Box(Modifier.align(Alignment.Center).size(64.dp, 44.dp).clip(RoundedCornerShape(14.dp)).background(Color(0xE6FF0033)), contentAlignment = Alignment.Center) {
                androidx.compose.material3.Icon(androidx.compose.material.icons.Icons.Rounded.PlayArrow, null, tint = Color.White, modifier = Modifier.size(30.dp))
            }
            // Web previews off: a placeholder, and no request was made.
            if (!previews) Text(stringResource(R.string.web_previews_off) + " · youtu.be/$id", Modifier.align(Alignment.TopStart).padding(12.dp),
                color = palette.onSurfaceVariant, fontSize = (context.size * 0.8f).sp, maxLines = 1)
            if (title.isNotBlank() && title != "YouTube video") Text(title, Modifier.align(Alignment.BottomStart).fillMaxWidth()
                .background(Color(0x99000000)).padding(horizontal = 12.dp, vertical = 8.dp), color = Color.White, maxLines = 2,
                fontSize = (context.size * 0.85f).sp)
        }
    } }
}

/**
 * Fades the edge a sideways-scrolling equation, table or code block can
 * still scroll toward, so wide content reads as swipeable, not clipped.
 */
internal fun Modifier.sidewaysFade(state: androidx.compose.foundation.ScrollState): Modifier =
    // An offscreen layer only where something overflows: one per code block,
    // formula and table that fitted was costly to draw on every scrolled frame.
    // A pixel or two over is rounding, not more to see.
    graphicsLayer { compositingStrategy = if (state.maxValue > 2.dp.toPx()) androidx.compose.ui.graphics.CompositingStrategy.Offscreen else androidx.compose.ui.graphics.CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            if (state.maxValue <= 2.dp.toPx()) return@drawWithContent
            val edge = minOf(28.dp.toPx(), size.width / 4)
            val rtl = layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
            val back = state.value > 0
            val forward = state.value < state.maxValue
            if (if (rtl) forward else back) drawRect(Brush.horizontalGradient(listOf(Color.Transparent, Color.Black), 0f, edge),
                size = androidx.compose.ui.geometry.Size(edge, size.height), blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
            if (if (rtl) back else forward) drawRect(Brush.horizontalGradient(listOf(Color.Black, Color.Transparent), size.width - edge, size.width),
                topLeft = androidx.compose.ui.geometry.Offset(size.width - edge, 0f), size = androidx.compose.ui.geometry.Size(edge, size.height),
                blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
            // Only the fade marks more to see: the user asked for no buttons over wide content (2026-12-10).
        }

/**
 * Fades the bottom edge of a scrolling sheet body while more lies below,
 * so the last rows read as scrollable rather than hidden under a pinned bar.
 */
internal fun Modifier.bottomFade(state: androidx.compose.foundation.ScrollState): Modifier =
    graphicsLayer { compositingStrategy = if (state.value < state.maxValue) androidx.compose.ui.graphics.CompositingStrategy.Offscreen else androidx.compose.ui.graphics.CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            if (state.value >= state.maxValue) return@drawWithContent
            val edge = minOf(32.dp.toPx(), size.height / 4)
            drawRect(Brush.verticalGradient(listOf(Color.Black, Color.Transparent), size.height - edge, size.height),
                topLeft = androidx.compose.ui.geometry.Offset(0f, size.height - edge), size = androidx.compose.ui.geometry.Size(size.width, edge),
                blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
        }

/**
 * A picture recoloured for the theme, as on the desktop apps:
 * - auto: neutral ink and paper (greys, white, black) take the theme's ink and
 *   paper; coloured parts keep their hue, so charts stay readable.
 * - monochrome: the whole picture in the theme's ink on its paper.
 * - invert-dark: inverted in dark themes only.
 * - contrast: unchanged (the frame adds the backing).
 */
/**
 * Whether a diagram is drawn in its dark palette. A Mermaid diagram that the
 * theme appearance will recolour is drawn light first, as an SVG picture is:
 * recolouring a dark drawing turned its labels into the paper colour.
 */
internal fun vectorDark(mermaid: Boolean, dark: Boolean, svgMode: String): Boolean =
    dark && (!mermaid || svgMode == "original" || svgMode == "contrast")

internal fun adaptPicture(source: android.graphics.Bitmap, mode: String, dark: Boolean, paper: Int, ink: Int): android.graphics.Bitmap {
    if (mode == "contrast" || mode == "original" || (mode == "invert-dark" && !dark)) return source
    val w = source.width; val h = source.height
    val pixels = IntArray(w * h)
    source.getPixels(pixels, 0, w, 0, 0, w, h)
    // Auto leaves photos and screenshots as they are (GTK's diagram check).
    if (mode == "auto" && !diagramLike(pixels, w, h)) return source
    val pr = paper shr 16 and 255; val pg = paper shr 8 and 255; val pb = paper and 255
    val ir = ink shr 16 and 255; val ig = ink shr 8 and 255; val ib = ink and 255
    for (i in pixels.indices) {
        val c = pixels[i]; val a = c ushr 24
        if (a == 0) continue
        val r = c shr 16 and 255; val g = c shr 8 and 255; val b = c and 255
        if (mode == "invert-dark") { pixels[i] = (a shl 24) or ((255 - r) shl 16) or ((255 - g) shl 8) or (255 - b); continue }
        val max = maxOf(r, g, b); val min = minOf(r, g, b)
        val light = (0.299f * r + 0.587f * g + 0.114f * b) / 255f
        // How neutral the pixel is: 1 for greys, 0 for clearly coloured.
        val neutral = if (mode == "monochrome") 1f else (1f - (max - min) / 64f).coerceIn(0f, 1f)
        if (neutral <= 0f) continue
        val tr = ir + (pr - ir) * light; val tg = ig + (pg - ig) * light; val tb = ib + (pb - ib) * light
        val nr = (r + (tr - r) * neutral).toInt().coerceIn(0, 255)
        val ng = (g + (tg - g) * neutral).toInt().coerceIn(0, 255)
        val nb = (b + (tb - b) * neutral).toInt().coerceIn(0, 255)
        pixels[i] = (a shl 24) or (nr shl 16) or (ng shl 8) or nb
    }
    return android.graphics.Bitmap.createBitmap(pixels, w, h, android.graphics.Bitmap.Config.ARGB_8888)
}

private val RELATIONS = listOf("\\Longleftrightarrow", "\\Longrightarrow", "\\Leftrightarrow", "\\Rightarrow", "\\implies", "\\iff",
    "\\approx", "\\equiv", "\\simeq", "\\cong", "\\propto", "\\neq", "\\leq", "\\geq", "\\le", "\\ge", "\\ne", "=", "<", ">")

/**
 * A formula cut before each top-level relation after the first, as a
 * multi-line equation breaks: `a = b = c` gives `a = b` and `= c`. Braces,
 * \left…\right and environments keep their insides whole.
 */
internal fun relationParts(tex: String, after: Boolean = false): List<String> {
    if (tex.contains("\\begin") || tex.contains("&")) return listOf(tex)
    val cuts = ArrayList<Int>()
    var depth = 0
    var relations = 0
    var i = 0
    while (i < tex.length) {
        val c = tex[i]
        when {
            c == '\\' && tex.startsWith("\\left", i) && !tex.startsWith("\\leftarrow", i) -> { depth++; i += 5; continue }
            c == '\\' && tex.startsWith("\\right", i) && !tex.startsWith("\\rightarrow", i) -> { depth--; i += 6; continue }
            c == '\\' && i + 1 < tex.length && tex[i + 1] in "{}" -> { i += 2; continue }
            c == '{' -> depth++
            c == '}' -> depth--
            depth == 0 -> {
                val relation = RELATIONS.firstOrNull { name ->
                    tex.startsWith(name, i) && (name.length == 1 || i + name.length >= tex.length || !tex[i + name.length].isLetter())
                }
                if (relation != null) {
                    // Inline breaks after each relation, as KaTeX and GTK do;
                    // display lines start with the relation, as equations are set.
                    if (after) { if (i + relation.length < tex.length) cuts += i + relation.length }
                    else if (relations > 0) cuts += i
                    relations++
                    i += relation.length
                    continue
                }
            }
        }
        i++
    }
    if (cuts.isEmpty()) return listOf(tex)
    val parts = ArrayList<String>()
    var from = 0
    cuts.forEach { parts += tex.substring(from, it).trim(); from = it }
    parts += tex.substring(from).trim()
    return parts.filter { it.isNotEmpty() }
}

/**
 * Inline formulas with several relations become pieces the line may wrap
 * between; the first piece copies as the whole formula's source.
 */
private fun breakableFormulas(runs: List<NativeReadRun>): List<NativeReadRun> {
    if (runs.none { it.kind == "math" && it.text.length > 24 }) return runs
    val out = ArrayList<NativeReadRun>()
    runs.forEach { run ->
        val parts = if (run.kind == "math" && run.text.length > 24) relationParts(run.text, after = true) else listOf(run.text)
        if (parts.size < 2) out += run
        else parts.forEachIndexed { index, part ->
            if (index > 0) out += NativeReadRun(" ", "text", run.marks, null)
            out += run.copy(text = part, link = if (index == 0) "$" + run.text + "$" else "\u200B")
        }
    }
    return out
}
