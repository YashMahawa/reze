package dev.agichaos.reze


import androidx.compose.ui.graphics.toArgb
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.text.Editable
import android.text.Layout
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LeadingMarginSpan
import android.text.style.LineBackgroundSpan
import android.text.style.LineHeightSpan
import android.text.style.MetricAffectingSpan
import android.text.style.ReplacementSpan
import androidx.core.view.doOnLayout
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Colours and sizes Live draws with. */
/** `[ ] ` / `[x] ` / `[X] ` right after a list marker. */
private val TASK_BRACKETS = listOf("[ ] ", "[x] ", "[X] ")

/** Where a task's `[` follows the list marker of the line at [start], or -1. */
private fun taskAfterMarker(text: CharSequence, start: Int): Int {
    var i = start
    while (i < text.length && (text[i] == ' ' || text[i] == '\t' || text[i] == '>')) i++
    if (i < text.length && text[i] in "-*+") i++
    else { while (i < text.length && text[i].isDigit()) i++; if (i < text.length && (text[i] == '.' || text[i] == ')')) i++ else return -1 }
    if (i >= text.length || text[i] != ' ') return -1
    i++
    return if (TASK_BRACKETS.any { text.startsWith(it, i) }) i else -1
}

internal data class LiveLook(val ink: Int, val faint: Int, val accent: Int, val surface: Int, val tint: Int, val dark: Boolean,
    val paper: Int = 0xffffffff.toInt(), val imageMode: String = "auto", val svgMode: String = "auto",
    val theme: LiveInk = LiveInk(null, accent, ink, surface, surface, faint, faint, (TOKEN_KEYWORD..TOKEN_COMMENT).map { syntaxColor(it, dark) ?: faint }),
    /** The box a drawing sits in, and its edge, as Read's. */
    val box: Int = surface, val boxEdge: Int = faint) {
    /** A picture as Settings › Images & diagrams asks, as Read shows it. */
    fun adapt(bitmap: android.graphics.Bitmap, svg: Boolean): android.graphics.Bitmap =
        runCatching { adaptPicture(bitmap, if (svg) svgMode else imageMode, dark, paper, ink) }.getOrDefault(bitmap)
}

/** The theme's [ThemeInk] as the editors paint it; [line] is the hairline under a heading,
 * [mark] the Markdown the caret's line shows, [syntax] by token kind. */
internal data class LiveInk(val heading: Int?, val link: Int, val codeText: Int, val codeBg: Int, val codeBody: Int, val line: Int,
    val mark: Int, val syntax: List<Int>) {
    // Every span's key asks for it.
    private val hash = listOf(heading, link, codeText, codeBg, codeBody, line, mark, syntax).hashCode()
    override fun hashCode() = hash

    companion object {
        fun of(ink: ThemeInk, scheme: androidx.compose.material3.ColorScheme) = LiveInk(ink.heading?.toArgb(), ink.link.toArgb(), ink.codeText.toArgb(),
            ink.codeBg.toArgb(), ink.codeBody.toArgb(), scheme.outlineVariant.toArgb(), scheme.onSurfaceVariant.copy(alpha = .8f).toArgb(), ink.syntax.map { it.toArgb() })
    }
}

/**
 * Source's Markdown colours, as GTK, Windows and macOS draw them
 * (reze_document::syntax::source_ink): headings (null: the accent), markers,
 * links, inline code, maths and its commands.
 */
internal class SourceInk(val heading: Int?, val marker: Int, val link: Int, val code: Int, val math: Int, val command: Int)

private val DARK_SOURCE_INK = SourceInk(0xffe06c75.toInt(), 0xff98c379.toInt(), 0xff7d8799.toInt(), 0xff98c379.toInt(), 0xffc678dd.toInt(), 0xff56b6c2.toInt())
private val LIGHT_SOURCE_INK = SourceInk(null, 0xff4f7a28.toInt(), 0xff6a737d.toInt(), 0xff2f6f5e.toInt(), 0xff7a3e9d.toInt(), 0xff1f6f8b.toInt())

internal fun sourceInk(dark: Boolean): SourceInk = if (dark) DARK_SOURCE_INK else LIGHT_SOURCE_INK

/** Every span Live adds, so a relayout can find and diff its own. */
private interface LiveMark { val key: String }

/**
 * Live mode, as GTK's: Android's EditText edits the Markdown itself (IME,
 * selection, undo), the shared Rust layout styles it, hides syntax away
 * from the caret and draws maths, pictures and diagrams over their source.
 * Spans are diffed by position on every relayout, so typing only touches
 * what changed.
 */
internal class NativeLiveEditor(
    context: Context,
    private val onEdit: (String) -> Unit,
    private val openAsset: (String) -> ReaderAssetSource?,
    private val assetScope: String = "",
    /**
     * Source mode, as GTK's: the same styling (headings, bold, italic, code,
     * links, maths) with every Markdown mark left visible in a faint colour,
     * and no pictures, rules or indents drawn over the text.
     */
    private val sourceMode: Boolean = false,
) : NativeSourceEditor(context, onEdit) {
    var look = LiveLook(0xff202020.toInt(), 0x80202020.toInt(), 0xff3366cc.toInt(), 0x10202020, 0x203366cc, false)
        set(value) { if (field != value) { field = value; schedule(0) } }
    private var layoutJob: Job? = null
    private var picturesJob: Job? = null
    private var parsed: Parsed? = null
    /** Live callouts' source ranges, drawn as cards in [onDraw]. */
    private var calloutCards: List<IntRange> = emptyList()
    /** A typed callout's colour (tip, warning…) by its card's start; the accent otherwise. */
    private var cardAccents: Map<Int, Int> = emptyMap()

    /** [look] with the accent of the callout card holding [at]. */
    private fun calloutLook(at: Int): LiveLook {
        val card = calloutCards.firstOrNull { at in it } ?: return look
        val colour = cardAccents[card.first] ?: return look
        return look.copy(accent = colour, tint = (colour and 0x00ffffff) or (0x14 shl 24))
    }
    /** Foldable callouts by their card's start: whether each is open. */
    private var foldable: Map<Int, Boolean> = emptyMap()
    private val toggled = HashSet<Int>()
    /** Code blocks the reader opened or closed, shared with Read; by their card's start, what each is kept under. */
    private val folds = ReadFolds.of(assetScope)
    private var foldKeys: Map<Int, String> = emptyMap()
    private var foldWatch: androidx.compose.runtime.snapshots.ObserverHandle? = null
    /** Offsets of the headings Read draws a rule under. */
    private var ruleLines: List<Int> = emptyList()
    /** Which of [calloutCards] are plain quotes: Read's quiet card, in the muted ink. */
    private var plainCards: Set<Int> = emptySet()
    /** Which of [calloutCards] are fenced code: the surface, no edge or bar. */
    private var codeCards: Set<Int> = emptySet()
    /** [fencedBlocks] of the text [parsed] came from: scanned once per parse, not per restyle. */
    private var fenceCache: Triple<Parsed, Int, List<IntRange>>? = null
    // By length too: while a long note is still arriving the text is shorter
    // than what was parsed, and ranges from the whole note reach past its end.
    private fun fencesFor(layout: Parsed, source: String): List<IntRange> =
        fenceCache?.takeIf { it.first === layout && it.second == source.length }?.third
            ?: fencedBlocks(source).also { fenceCache = Triple(layout, source.length, it) }
    /** The text range currently styled: the screen and a margin either side. */
    private var window = 0 until 0

    private class Item(val start: Int, val end: Int, val kind: String, val a: Int, val b: Int)
    private class Element(val start: Int, val end: Int, val kind: String, val data: JSONArray) {
        val steps = data.optJSONObject(3)?.takeIf { kind == "steps" }?.let(::decodeStepDeck)
    }
    private class Parsed(val styles: List<Item>, val markers: List<Item>, val elements: List<Element>)

    // EditText reports a selection from its own constructor, before ours runs.
    private var ready = false

    init {
        if (!sourceMode) typeface = base
        // View.layout() calls layout listeners before it sets isLaidOut, so
        // schedule() (which waits for the first layout) runs on the next frame.
        doOnLayout { post { schedule(0) } }
        ready = true
    }

    /** Text just came from the model: style it in one pass, laid out once. */
    private var fresh = true

    /** A note from the model is laid out once, already styled; until then the old text stays. */
    private var pending: String? = null
    /** Model text the next fresh pass installs, styled, in place of the old. */
    private var incoming: String? = null

    override fun bindText(content: String) {
        // Source shows the text at once and colours it a moment later; Live
        // waits so a long note never flashes its raw Markdown.
        indexDirty = true
        // A small change (an edit made in another mode, a ticked task) is taken
        // over in place; the rest keeps its layout and styles.
        if (!fresh && pending == null && parsed != null && patchText(content, if (parked) PATCH_LIMIT else 400)) {
            textMoved = true; editPending = true; applyGeneration++
            schedule(0)
            return
        }
        // Source too waits when its colours are already worked out.
        val ready = LiveLayouts.get(content) != null
        if (if (sourceMode) !ready else content.length < 4_000) super.bindText(content) else pending = content
        fresh = !sourceMode || ready
        // A frame later: making the editor was enough for this one.
        schedule(if (pending != null) 12 else 0)
    }

    override fun shed() {
        if (!parked) return
        layoutJob?.cancel(); picturesJob?.cancel(); redraw?.cancel()
        (parent as? android.view.ViewGroup)?.let { host -> decks.values.forEach { host.removeView(it.view) } }
        decks.clear(); deckSpans.clear(); cards_ = emptyList(); cardCache = null
        parsed = null; fenceCache = null; pending = null; incoming = null; fresh = true
        super.shed()
    }

    /** Styled, with every card on screen in its place: ready to be seen. */
    override val presentable: Boolean get() {
        if (!super.presentable || pending != null || incoming != null || parsed == null || editPending) return false
        if (sourceMode) return true
        if (picturesJob?.isActive == true && !picturesShown) return false
        val visible = visibleRange() ?: return false
        val content = text ?: return false
        return cards_.none { card ->
            val at = deckSpans[card.key]?.let(content::getSpanStart) ?: -1
            at >= 0 && at <= visible.last && at + (card.end - card.start) >= visible.first && (deckHeights[card.key] == null || card.key !in decks)
        }
    }
    /** The pictures on screen are drawn (the rest of the window may still be). */
    private var picturesShown = false

    /** The text changed since the page was last recorded whole (see [recordAgain]). */
    private var textMoved = false

    /**
     * Android records the text a block of lines at a time and moves the blocks
     * an edit pushed. After an edit took or moved a picture, a block could keep
     * the old recording and paint the picture over the text now there. Setting
     * the shadow, unchanged, is the public way to have every block recorded again.
     */
    private fun recordAgain() {
        textMoved = false
        if (!sourceMode) setShadowLayer(shadowRadius, shadowDx, shadowDy, shadowColor)
    }

    override fun onTextEdited() { textMoved = true; indexDirty = true; editPending = true; applyGeneration++; schedule(90) }

    /** An edit has not been parsed yet (see [onSelectionChanged]). */
    private var editPending = false

    // The rest of a long note has arrived: style what is now on screen.
    override fun onLoaded() { if (ready && parsed != null) restyle(force = true) }

    /** Lays the note out off the main thread, then styles what is near the screen. */
    private fun schedule(wait: Long) {
        // Before the first layout there is no screen window to style; the
        // doOnLayout hook in init schedules the one pass that counts.
        if (!isLaidOut) return
        val owner = findViewTreeLifecycleOwner() ?: return
        layoutJob?.cancel()
        layoutJob = owner.lifecycleScope.launch {
            delay(wait)
            val source = pending ?: fullText()
            // Read and Source prepare this ahead (see [prefetch]), so switching
            // to Live on a long note does not wait for the whole-note pass.
            val layout = (LiveLayouts.get(source) as? Parsed)
                ?: withContext(Dispatchers.Default) { runCatching { parse(JSONObject(NativeRender.live(source))) }.getOrNull() }
                    ?.also { LiveLayouts.put(source, it) }
                ?: return@launch
            if ((pending ?: fullText()) != source) return@launch
            incoming = pending?.takeIf { it != fullText() }
            pending = null
            parsed = layout
            editPending = false
            restyle(force = true)
            if (textMoved) recordAgain()
            if (!sourceMode) startPictures()
        }
    }

    private fun startPictures() {
        val owner = findViewTreeLifecycleOwner() ?: return
        picturesJob?.cancel()
        picturesShown = false
        picturesJob = owner.lifecycleScope.launch { loadPictures() }
    }

    private fun parse(layout: JSONObject): Parsed = parseStatic(layout)

    /** A web picture finished downloading (or Settings changed): draw it. */
    private val webImagesChanged: () -> Unit = {
        if (!sourceMode && !parked && parsed != null) startPictures()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        // Opened or closed in Read meanwhile.
        foldWatch = androidx.compose.runtime.snapshots.Snapshot.registerApplyObserver { changed, _ -> if (folds in changed) post { restyle(force = true) } }
        WebImages.addListener(webImagesChanged)
    }

    override fun onDetachedFromWindow() {
        foldWatch?.dispose(); foldWatch = null
        WebImages.removeListener(webImagesChanged)
        layoutJob?.cancel()
        picturesJob?.cancel()
        super.onDetachedFromWindow()
    }

    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        if (ready && sourceMode) unfoldAround(selStart, selEnd)
        // Source colours never depend on the caret. While an edit waits for its
        // parse, the old spans' offsets are stale: the parse restyles anyway, so
        // a caret moved by typing must not churn spans (a third of each keystroke).
        if (ready && !sourceMode && !editPending) restyle()
    }

    private var found: IntRange? = null
    override fun onFound(match: IntRange?) {
        if (sourceMode || match == found) return
        found = match
        if (ready) restyle(force = true)
    }

    override fun onArmedChanged() { if (ready && !sourceMode && !editPending) restyle() }

    override val anchorReady: Boolean get() = super.anchorReady && pending == null && incoming == null && parsed != null

    /** The source lines a picture or deck stands for, and the line it is drawn on. */
    private fun drawnElement(at: Int): Element? = if (sourceMode) null else parsed?.elements?.lastOrNull {
        it.start <= at && at < it.end && it.kind != "formula" && text?.getSpans(it.start, it.start, Hidden::class.java)?.isEmpty() != false &&
            text?.getSpans(it.start, it.start + 1, Tall::class.java)?.isNotEmpty() == true
    }

    // Inside a picture or deck the source lines take no room, so a place among
    // them is a fraction of the way down what is drawn (as Read reports it).
    override fun yOf(layout: Layout, offset: Int): Int {
        val element = drawnElement(offset) ?: return super.yOf(layout, offset)
        val line = layout.getLineForOffset(element.start)
        val height = layout.getLineBottom(line) - layout.getLineTop(line)
        return layout.getLineTop(line) + (height.toLong() * (offset - element.start) / (element.end - element.start)).toInt()
    }

    override fun offsetAtY(layout: Layout, y: Int): Int {
        val line = layout.getLineForVertical(y)
        val start = layout.getLineStart(line)
        val element = drawnElement(start) ?: return start
        val height = (layout.getLineBottom(line) - layout.getLineTop(line)).coerceAtLeast(1)
        return element.start + ((element.end - element.start).toLong() * (y - layout.getLineTop(line)).coerceIn(0, height - 1) / height).toInt()
    }

    override fun onScrollChanged(horizontal: Int, vertical: Int, oldHorizontal: Int, oldVertical: Int) {
        super.onScrollChanged(horizontal, vertical, oldHorizontal, oldVertical)
        placeDecks()
        if (decks.isNotEmpty() || cards_.isNotEmpty()) scheduleDecks()
        val visible = visibleRange() ?: return
        // Restyle before the screen reaches the edge of the styled range.
        if (visible.first - window.first < MARGIN / 3 && window.first > 0 ||
            window.last - visible.last < MARGIN / 3 && window.last < (text?.length ?: 0) - 1) {
            restyle(force = true, scrolling = true)
            if (sourceMode) return
            startPictures()
        }
    }

    /**
     * A drawn picture's size, not its bitmap: the bitmaps live only in the
     * bounded [Pictures] cache, so a long note does not keep every diagram.
     */
    private class Sized(val key: String, val width: Int, val height: Int, val baseline: Float)
    private val sizes = HashMap<String, Sized>()
    /** The picture last drawn for each element's content. */
    private val shown = HashMap<String, Sized>()
    private fun sized(key: String): Sized? = sizes[key] ?: Pictures.cached(key)?.let { remember(key, it) }
    private fun remember(key: String, drawn: Drawn) =
        Sized(key, drawn.bitmap.width, drawn.bitmap.height, drawn.baseline).also { sizes[key] = it; if (it.width > column) wideDrawn++ }
    /** Counts pictures drawn wider than the column: a wide formula gets a card (see [cardsFor]). */
    private var wideDrawn = 0
    private fun drawnFor(element: Element): Sized? {
        val content = "${element.kind}|${element.data.optString(3)}"
        return sized(pictureKey(element))?.also { shown[content] = it } ?: shown[content]
    }
    /** Pictures that could not be drawn: shown as Read shows them, never retried. */
    private val failed = HashSet<String>()
    private var redraw: Job? = null
    private val redrawMissing = Runnable {
        val owner = findViewTreeLifecycleOwner() ?: return@Runnable
        if (redraw?.isActive == true) return@Runnable
        redraw = owner.lifecycleScope.launch {
            loadPictures()
            // Setting a span again makes the text record its drawing anew.
            val content = text ?: return@launch
            val shownNow = visibleRange() ?: return@launch
            content.getSpans(shownNow.first, shownNow.last, Picture::class.java).forEach {
                content.setSpan(it, content.getSpanStart(it), content.getSpanEnd(it), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        }
    }
    /** A picture on screen left the cache (seen while drawing): draw it again after this frame. */
    private val pictureMissing: () -> Unit = { removeCallbacks(redrawMissing); post(redrawMissing) }
    /** The line and selection the last pass revealed Markdown for. */
    private var caretLine = listOf(-1)

    /**
     * One diffed pass for everything Live draws in the window: styles, hidden
     * syntax and pictures. The caret's line shows its Markdown, so moving the
     * caret or scrolling changes only the few spans that differ.
     */
    /** Bumped by every restyle and edit: spreading chunks of an older pass stop. */
    private var applyGeneration = 0

    private fun restyle(force: Boolean = false, scrolling: Boolean = false) {
        applyGeneration++
        val layout = parsed ?: return
        val editable: CharSequence = incoming ?: text ?: return
        // Searches below read a String: indexOf and startsWith on the Editable
        // go a character at a time through its gap buffer (most of a pass).
        val source = editable.toString()
        val caret = selectionStart.coerceIn(0, source.length)
        val caretEnd = selectionEnd.coerceIn(caret, source.length)
        val line = source.lastIndexOf('\n', caret - 1) + 1 to source.indexOf('\n', caret).let { if (it < 0) source.length else it }
        val at = if (armed) listOf(caret, caretEnd) else emptyList()
        if (!force && at == caretLine) return
        caretLine = at
        val visible = visibleRange() ?: (0 until minOf(source.length, MARGIN))
        window = maxOf(0, visible.first - MARGIN) until minOf(source.length, visible.last + MARGIN)
        // Later passes only diff the window, so caret moves and edits touch a
        // few hundred spans at most.
        // A fresh note is styled only around the screen too: styling a long
        // note whole took a third of a second on the main thread; the rest is
        // styled as scrolling nears it.
        val region = if (fresh) 0..source.length.coerceAtMost(window.last) else window
        val near = { start: Int, end: Int -> end > window.first && start < window.last && end <= source.length }
        val valid = { start: Int, end: Int -> end > region.first && start < region.last && end <= source.length }
        // Without a caret nothing is revealed: the page reads as Read does.
        // A find match opens what hides it, as the caret does.
        val match = found
        val onCaretLine = { start: Int, end: Int -> sourceMode || (armed && end >= line.first && start <= line.second) ||
            (match != null && end > match.first && start <= match.last) }
        val wanted = HashMap<String, Triple<Any, Int, Int>>()
        fun want(span: LiveMark, start: Int, end: Int) { wanted[span.key + "@$start:$end"] = Triple(span, start, end) }
        val density = resources.displayMetrics.density
        val leading = kotlin.math.round(lineSpacingExtra).toInt()
        val decked = !sourceMode && deckViews != null && parent is android.view.ViewGroup
        val made = if (decked) cardsFor(layout, source) else null
        val codeViews = made?.blocks?.filterNot { onCaretLine(it.start, it.end) }.orEmpty()
        fun viewed(at: Int) = codeViews.any { at >= it.start && at < it.end }
        // Under a table or step card nothing else is styled or drawn: a tint
        // would show around the card, and a formula's picture would give its
        // folded line height again.
        val tabled = made?.of?.values?.filterNot { onCaretLine(it.start, it.end) }.orEmpty()
        fun covered(at: Int) = tabled.any { at >= it.start && at < it.end }
        // Replacement spans (pictures, rules) win over markers inside them.
        val drawnRanges = ArrayList<IntRange>()
        // A callout's lines are one card, as GTK draws it: rounded and outlined.
        // Drawn in onDraw, a little wider than the text column, so its text
        // has room on both sides (a span can only indent the leading side).
        val cards = ArrayList<IntRange>()
        val rules = if (sourceMode) emptyList() else layout.styles.filter { it.kind == "headingRule" && !viewed(it.start) }
        val plain = HashSet<Int>()
        if (!sourceMode) {
            val bands = layout.styles.filter { (it.kind == "callout" || it.kind == "quoteCard") && !viewed(it.start) }.sortedBy { it.start }
            var first = -1; var last = -1; var quiet = false
            fun card() { if (first >= 0 && valid(first, last)) { if (quiet) plain += first; cards += first until last } }
            bands.forEach { band ->
                if (first >= 0 && band.start <= last + 1 && (band.kind == "quoteCard") == quiet) last = maxOf(last, band.end)
                else { card(); first = band.start; last = band.end; quiet = band.kind == "quoteCard" }
            }
            card()
        }
        // Fenced code is one card too, as GTK's Live and Read draw it.
        val codes = HashSet<Int>()
        // A step deck's card is drawn here with the other cards; its span
        // draws what is inside it.
        // A diagram fence (Mermaid, SVG, tree, diagram) shown as its picture
        // sits on the page with no code card, as Read draws it; its card comes
        // back with its source. Charts keep theirs, as Read's chart card.
        val pictured = if (sourceMode) emptyList() else layout.elements.filter { element ->
            element.kind == "diagram" && near(element.start, element.end) && !onCaretLine(element.start, element.end) &&
                sized(pictureKey(element)) != null
        }
        val fences = if (sourceMode) emptyList() else fencesFor(layout, source).filterNot { fence ->
            if (decked && layout.elements.any { it.steps != null && it.start <= fence.last && fence.first < it.end && !onCaretLine(it.start, it.end) })
                return@filterNot true
            if (viewed(fence.first)) return@filterNot true
            val opening = source.indexOf('\n', fence.first).let { if (it < 0 || it > fence.last) fence.last + 1 else it }
            val language = fenceLanguage(source.substring(fence.first, opening))
            language in CARDLESS_FENCES && pictured.any { it.start <= fence.last && fence.first < it.end }
        }
        // `[!kind]-` starts folded and `[!kind]+` open; the title folds it, as in Read.
        val folds = HashMap<Int, Boolean>()
        for (index in cards.indices) {
            val card = cards[index]
            if (card.first in plain) continue
            val lineEnd = source.indexOf('\n', card.first).let { if (it < 0) source.length else it }
            val marker = source.indexOf("[!", card.first).takeIf { it in card.first until lineEnd } ?: continue
            val close = source.indexOf(']', marker).takeIf { it in marker until lineEnd - 1 } ?: continue
            val sign = source[close + 1]
            if (sign != '-' && sign != '+') continue
            val open = (sign == '+') != (card.first in toggled)
            folds[card.first] = open
            if (!open && lineEnd < card.last && !onCaretLine(card.first, card.last)) {
                drawnRanges += lineEnd + 1 until card.last + 1
                var cursor = lineEnd + 1
                while (cursor <= card.last) {
                    val next = source.indexOf('\n', cursor).let { if (it < 0 || it > card.last) card.last + 1 else it }
                    if (next > cursor) want(Hidden(fold = true, extra = leading), cursor, next)
                    cursor = next + 1
                }
            }
        }
        // A code block is closed to its first line until it is opened, as in
        // Read; the caret or a match in it opens it.
        val shut = HashSet<Int>()
        val keys = HashMap<Int, String>()
        val seen = HashMap<String, Int>()
        fences.forEach { fence ->
            val opening = source.indexOf('\n', fence.first).let { if (it < 0 || it > fence.last) return@forEach else it }
            val language = fenceLanguage(source.substring(fence.first, opening))
            if (!foldsAsCode(language)) return@forEach
            val closing = source.lastIndexOf('\n', fence.last).coerceAtLeast(opening)
            val text = codeKey(language, source.substring(minOf(opening + 1, closing), closing))
            val key = "${seen.merge(text, 1, Int::plus)!! - 1}/$text"
            if (!valid(fence.first, fence.last + 1)) return@forEach
            keys[fence.first] = key
            val open = this.folds[key] == 0
            folds[fence.first] = open || onCaretLine(fence.first, fence.last)
            if (folds[fence.first] == true) return@forEach
            shut += fence.first
            drawnRanges += opening + 1 until fence.last + 1
            var cursor = opening + 1
            while (cursor <= fence.last) {
                val next = source.indexOf('\n', cursor).let { if (it < 0 || it > fence.last) fence.last + 1 else it }
                if (next > cursor) want(Hidden(fold = true, extra = leading), cursor, next)
                else want(Fold(leading), cursor, next + 1)
                cursor = next + 1
            }
        }
        foldKeys = keys
        if (folds != foldable) { foldable = folds; invalidate() }
        fences.forEach { fence -> if (valid(fence.first, fence.last + 1)) { codes += fence.first; cards += fence } }
        // Each callout in its type's colour, as Read and the desktops draw it.
        val accents = HashMap<Int, Int>()
        cards.forEach { card ->
            if (card.first in plain || card.first in codes) return@forEach
            val lineEnd = source.indexOf('\n', card.first).let { if (it < 0) source.length else it }
            val marker = source.indexOf("[!", card.first).takeIf { it in card.first until lineEnd } ?: return@forEach
            val close = source.indexOf(']', marker).takeIf { it in marker until lineEnd } ?: return@forEach
            val kind = source.substring(marker + 2, close).lowercase()
            val colour = calloutColor(kind, look.dark, androidx.compose.ui.graphics.Color(look.accent)).toArgb()
            if (colour != look.accent) accents[card.first] = colour
        }
        val underlined = rules.map { it.start }
        if (underlined != ruleLines) { ruleLines = underlined; invalidate() }
        if (accents != cardAccents) { cardAccents = accents; invalidate() }
        if (cards != calloutCards || plain != plainCards || codes != codeCards) { calloutCards = cards; plainCards = plain; codeCards = codes; invalidate() }
        // Read's padding inside a callout or quote card: room above its title
        // and below its last line, so the text does not sit on the card's edge.
        val room = (CARD_ROOM * density).toInt()
        cards.forEach { card ->
            if (card.first in codes) { want(CardPad((8 * density).toInt(), (4 * density).toInt()), card.first, card.last + 1); return@forEach }
            want(CardPad(cardPadTop(density), cardPadBottom(density, textSize)), card.first, card.last + 1)
        }
        val inCard = { start: Int -> cards.any { start in it } }
        val inFence = { start: Int -> fences.any { start in it } }
        fences.forEach { fence ->
            if (!valid(fence.first, fence.last + 1)) return@forEach
            want(Indent(0, (CARD_INSET * density).toInt(), look, end = room), fence.first, fence.last + 1)
            // Read's colours for the code inside (keywords, strings, numbers, comments).
            if (!near(fence.first, fence.last + 1)) return@forEach
            val opening = source.indexOf('\n', fence.first).let { if (it < 0 || it > fence.last) return@forEach else it }
            val closing = source.lastIndexOf('\n', fence.last).coerceAtLeast(opening)
            val language = source.subSequence(fence.first, opening).toString().trim().trimStart('`', '~').trim().substringBefore(' ').substringBefore('{')
            // Away from the caret the backticks go, as in Read; the language
            // stays as the card's head.
            if (!onCaretLine(fence.first, fence.last)) {
                var mark = fence.first
                while (mark < opening && source[mark].isWhitespace()) mark++
                var end = mark
                while (end < opening && (source[end] == '`' || source[end] == '~')) end++
                if (end > mark) { want(Hidden(), mark, end); want(Faint(look.theme.mark), end, opening) }
                val last = closing + 1
                if (fence.first !in shut && closing > opening && last < fence.last + 1 && source.substring(last, fence.last + 1).trimStart().let { it.startsWith("```") || it.startsWith("~~~") })
                    want(Hidden(), last, fence.last + 1)
            }
            if (fence.first !in shut && closing > opening) codeTokens(source.subSequence(opening + 1, closing), language).forEach { (kind, start, end) ->
                want(CodeToken(kind, look), opening + 1 + start, opening + 1 + end)
            }
        }
        // The blank line beside a heading is already part of Read's margin.
        val blank = textSize * 0.8f
        var headingEnd = -1
        var headingGap = 0
        layout.styles.forEach { item ->
            if (!valid(item.start, item.end) || viewed(item.start) || covered(item.start)) return@forEach
            if (!sourceMode && item.kind == "heading") {
                val level = (item.a - 1).coerceIn(0, 5)
                val own = textSize * floatArrayOf(2f, 1.5f, 1.17f, 1f, 0.83f, 0.67f)[level]
                val above = if (item.start <= 1) 0 else (own * floatArrayOf(0.25f, 1.75f, 1.75f, 1.33f, 1.67f, 2.33f)[level] - blank).toInt().coerceAtLeast(0)
                val ruled = rules.any { it.start <= item.end && it.end >= item.start }
                val below = ((own * floatArrayOf(0.67f, 0.83f, 1f, 1.33f, 1.67f, 2.33f)[level] - blank).coerceAtLeast(0f) + if (ruled) own * 0.36f else 0f).toInt()
                val lineStart = source.lastIndexOf('\n', item.start) + 1
                val lineEnd = source.indexOf('\n', item.start).let { if (it < 0) source.length else it }
                // Under a heading the two margins collapse to the larger, as in Read.
                val follows = headingEnd in 0..lineStart && source.substring(headingEnd, lineStart).isBlank()
                if (lineEnd > lineStart) want(CardPad(if (follows) (above - headingGap).coerceAtLeast(0) else above, below, leading), lineStart, lineEnd)
                headingEnd = lineEnd; headingGap = below
            }
            if (sourceMode) {
                if (item.kind in SOURCE_STYLES) want(SourceStyle(item.kind, item.a, look), item.start, item.end)
                return@forEach
            }
            when (item.kind) {
                // As Read: the marker hangs in a column 1.5 em wide, one per level.
                "list" -> {
                    val task = taskAfterMarker(source, item.start)
                    val step = (textSize * 1.5f).toInt()
                    val outer = (item.a - 1).coerceAtLeast(0) * step
                    val numbered = item.b != 0
                    val boxed = !numbered && task >= 0 && !onCaretLine(item.start, item.start)
                    val bullet = !numbered && task < 0
                    val first = if (boxed || numbered) outer else outer + step
                    want(Indent(item.a, first, look, bullet = bullet, rest = outer + step, column = step), item.start, item.end)
                    want(CardPad((4 * density).toInt(), 0), item.start, item.end)
                    // `1. ` takes the column, so the item's text lines up.
                    if (numbered && !onCaretLine(item.start, item.start)) {
                        var mark = item.start
                        while (mark < item.end && source[mark].isWhitespace()) mark++
                        var end = mark
                        while (end < item.end && source[end].isDigit()) end++
                        if (end < item.end && (source[end] == '.' || source[end] == ')')) {
                            val after = if (end + 1 < source.length && source[end + 1] == ' ') end + 2 else end + 1
                            want(Number(source.substring(mark, end + 1), step), mark, after)
                        }
                    }
                    // A numbered task keeps its number; its brackets become the box.
                    if (task >= 0 && numbered && !onCaretLine(item.start, item.start)) {
                        val checked = source[task + 1] != ' '
                        want(TaskMark(checked, look), task, task + 4)
                        val lineEnd = source.indexOf('\n', task + 4).let { if (it < 0) source.length else it }
                        if (checked && lineEnd > task + 4) want(Faint(look.faint), task + 4, lineEnd)
                    }
                }
                "quote" -> if (inCard(item.start)) want(Indent(0, (CALLOUT_INSET * density).toInt(), look, end = room), item.start, item.end)
                    else want(Indent(0, (18 * density).toInt(), look, bar = true), item.start, item.end)
                "calloutEdge" -> Unit
                "headingRule" -> Unit
                // Read puts no gap between list items, nor extra under the front matter card.
                "blank" -> if (!onCaretLine(item.start, item.start) && (betweenItems(source, item.start) || afterProperties(layout, source, item.start)))
                    want(Hidden(fold = true, extra = leading), item.start, item.end) else want(Blank(), item.start, item.end)
                "rule" -> if (!onCaretLine(item.start, item.end)) { want(Rule(look), item.start, item.end); drawnRanges += item.start until item.end }
                "callout", "quoteCard" -> Unit
                "properties" -> {
                    if (onCaretLine(item.start, item.end)) want(Style("code", 1, look), item.start, item.end)
                    else {
                        val headerEnd = source.indexOf('\n', item.start).coerceIn(item.start, item.end)
                        val footerStart = source.lastIndexOf('\n', item.end - 1) + 1
                        if (headerEnd > item.start && footerStart > headerEnd) {
                            want(PropertiesTitle(context.getString(R.string.note_properties), look), item.start, headerEnd)
                            want(Style("properties", 0, look), headerEnd, footerStart)
                            want(Hidden(fold = true, extra = leading), footerStart, item.end)
                            want(Tint(look.surface, 0, item.start, item.end, density), item.start, item.end)
                            drawnRanges += item.start until item.end
                        }
                    }
                }
                // Inside a code card the card is the background, not each line.
                "code" -> want(Style("code", if (inFence(item.start)) 1 else item.a, look), item.start, item.end)
                else -> want(Style(item.kind, item.a, if (item.kind == "calloutTitle") calloutLook(item.start) else look), item.start, item.end)
            }
        }
        // The source under a picture or card: its first line holds the drawing,
        // later lines fold away.
        fun foldAfter(firstBreak: Int, end: Int) {
            var cursor = firstBreak + 1
            while (cursor < end) {
                val next = source.indexOf('\n', cursor).let { if (it < 0 || it > end) end else it }
                if (next > cursor) want(Hidden(fold = true, extra = leading), cursor, next)
                else if (next < end) want(Fold(leading), cursor, next + 1)
                cursor = next + 1
            }
        }
        codeViews.forEach { card ->
            if (!near(card.start, card.end)) return@forEach
            val firstBreak = source.indexOf('\n', card.start)
            val height = deckHeights[card.key] ?: card.deck.let {
                if (it is String) (68 * density + (it.count { c -> c == '\n' } - 1) * textSize * 1.3f).toInt() else (textSize * 6).toInt()
            }
            val space = DeckSpace(card.key, height, column)
            want(space, card.start, firstBreak)
            deckSpans[card.key] = space
            drawnRanges += card.start until card.end
            foldAfter(firstBreak, card.end)
        }
        layout.elements.forEach { element ->
            if (viewed(element.start) || (made?.of?.get(element) == null && covered(element.start))) return@forEach
            // Tables stay source source, set in monospace so columns line up.
            if (element.kind == "table" && !covered(element.start) && valid(element.start, element.end)) want(Style("code", 1, look), element.start, element.end)
            if (!near(element.start, element.end) || onCaretLine(element.start, element.end)) return@forEach
            val firstBreak = source.indexOf('\n', element.start).let { if (it < 0 || it > element.end) element.end else it }
            val stepDeck = element.steps
            val table = if (element.kind == "table" && (element.start == 0 || source[element.start - 1] == '\n'))
                source.substring(element.start, element.end.coerceAtMost(source.length)) else null
            val card = made?.of?.get(element)
            // Read's margins around display maths, less what a blank line there leaves.
            var above = 0; var below = 0
            if (element.kind == "formula" && display(element) && standsAlone(source, element)) {
                val padding = 10 * density
                val apart = maxOf(0.95f * textSize, 1.5f * textSize - padding) + padding - blank
                val joined = 0.6f * textSize + padding
                val before = element.start >= 2
                val after = element.end + 1 < source.length
                // Less the leading the editor's own lines already bring.
                if (before) above = ((if (source[element.start - 2] == '\n') apart else joined) - 0.25f * textSize).toInt().coerceAtLeast(0)
                if (after) below = ((if (source[element.end + 1] == '\n') apart else joined) - 0.45f * textSize).toInt().coerceAtLeast(0)
                // The card (Read's own view) has the padding inside it.
                if (card != null) { above = (above - padding.toInt()).coerceAtLeast(0); below = (below - padding.toInt()).coerceAtLeast(0) }
                else if (above + below > 0) want(CardPad(above, below), element.start, firstBreak)
            }
            if (card != null) {
                val height = deckHeights[card.key] ?: (card.deck as? MathDeck)?.let { drawnFor(element)?.height?.plus((20 * density).toInt()) }
                    ?: (textSize * if (stepDeck != null) 22 else 9).toInt()
                val space = DeckSpace(card.key, height, column, above, below)
                want(space, element.start, firstBreak)
                deckSpans[card.key] = space
            } else if (stepDeck != null) {
                val title = stepDeck.title.ifBlank { context.getString(R.string.steps_title) }
                val first = stepDeck.steps.first()
                want(StepPreview(title, context.getString(R.string.step_counter, 1, stepDeck.steps.size),
                    context.getString(R.string.step_label, 1).uppercase(), first.label, typeface, column, look), element.start, firstBreak)
            } else {
                if (element.kind == "steps") return@forEach
                // While a theme or width change draws it again, the last one stays,
                // so the page neither shows source nor changes height.
                val drawn = drawnFor(element)
                if (drawn == null) {
                    // A picture that will not load shows its description, as Read.
                    if (element.kind != "image" || pictureKey(element) !in failed) return@forEach
                    want(AltText(element.data.optString(4).ifBlank { element.data.getString(3).takeUnless { it.startsWith("data:", ignoreCase = true) }.orEmpty() }, look), element.start, firstBreak)
                    drawnRanges += element.start until element.end
                    return@forEach
                }
                // Inside a list, quote or card the line starts further in: the
                // picture fits what is left, as in Read, never past the edge.
                val inset = wanted.values.sumOf { (span, start, end) ->
                    if (span is Indent && element.start in start until maxOf(end, start + 1)) span.margin else 0
                }
                // Whole on screen, as in Read: no taller than the page under the bars.
                val room = ((rootView.height - paddingTop) * PICTURE_SHARE).toInt().takeIf { it > 0 } ?: Int.MAX_VALUE
                want(Picture(drawn, display(element), (column - inset).coerceAtLeast(1), room, pictureMissing,
                    if (boxed(element)) boxOf(element) else null), element.start, firstBreak)
            }
            drawnRanges += element.start until element.end
            foldAfter(firstBreak, element.end)
        }
        // Cards of decks now shown as source, edited or gone have no view.
        cards_ = (made?.of?.values.orEmpty().filterNot { onCaretLine(it.start, it.end) } + codeViews).sortedBy { it.start }
        // Overlapping replacement spans would split a picture into pieces.
        // Inline marks (bold, code, links…) and list markers show only with the
        // caret on them, so the rest of its line still reads as Read; block
        // marks (headings, fences, callouts) show for the caret's line.
        val inline = layout.styles.filter { it.kind in INLINE_STYLES && near(it.start, it.end) }
        fun revealed(item: Item): Boolean {
            if (!armed) return false
            var from = item.start; var to = item.end; var owned = false
            inline.forEach { style ->
                if (style.start <= item.end && style.end >= item.start) { owned = true; from = minOf(from, style.start); to = maxOf(to, style.end) }
            }
            if (owned) return caret <= to && caretEnd >= from
            val mark = source[item.start]
            val listOrQuote = (mark == '-' || mark == '+' || mark == '*' || mark == '>' || mark.isDigit()) &&
                !source.startsWith("---", item.start) && !source.startsWith("***", item.start)
            return if (listOrQuote) caret < item.end && caretEnd >= item.start else onCaretLine(item.start, item.end)
        }
        // A callout's title stands off its body, as in Read.
        layout.styles.forEach { item ->
            if (sourceMode || item.kind != "calloutTitle" || !valid(item.start, item.end)) return@forEach
            val lineStart = source.lastIndexOf('\n', item.start) + 1
            val lineEnd = source.indexOf('\n', item.start).let { if (it < 0) source.length else it }
            want(CardPad(0, (textSize * 0.49f).toInt()), lineStart, lineEnd)
            // As Read, a long title hangs beside the icon, clear of the fold chevron.
            val card = cards.firstOrNull { item.start in it }
            if (card != null && card.first !in plain) want(Indent(0, 0, look, rest = calloutHang(),
                end = if (card.first in foldable) (textSize * 1.3f).toInt() else 0), lineStart, lineEnd)
        }
        // `[^1]` reads as `[1]`, a reference in the link colour.
        if (!sourceMode) FOOTNOTE.findAll(source.substring(region.first, region.last.coerceIn(region.first, source.length))).forEach { match ->
            val start = region.first + match.range.first
            val end = region.first + match.range.last + 1
            if (onCaretLine(start, end) || viewed(start) || inFence(start)) return@forEach
            want(Hidden(), start + 1, start + 2)
            if (end < source.length && source[end] == ':' && (start == 0 || source[start - 1] == '\n')) want(Hidden(), end, end + 1)
            else want(Faint(look.theme.link, underline = true), start, end)
        }
        var iconEnd = 0
        layout.markers.forEach { item ->
            if (item.start < iconEnd) return@forEach
            if (sourceMode) { if (valid(item.start, item.end)) want(Faint(sourceInk(look.dark).marker), item.start, item.end) }
            else if (valid(item.start, item.end) && revealed(item)) want(Faint(look.theme.mark), item.start, item.end)
            else if (valid(item.start, item.end) && drawnRanges.none { item.start in it }) {
                // A callout's `[!NOTE]` shows as its icon, as in Read and on GTK.
                val close = if (source.startsWith("[!", item.start)) source.indexOf(']', item.start) else -1
                // With no title the brackets are marked on their own and the kind
                // is left as text: the whole marker is the icon then too.
                val bare = close >= item.end && source.indexOf('\n', item.start).let { it < 0 || close < it } &&
                    source.substring(close + 1, source.indexOf('\n', close).let { if (it < 0) source.length else it }).trim(' ', '+', '-').isEmpty()
                if (close >= item.start && (close < item.end || bare))
                {
                    val kind = source.substring(item.start + 2, close).lowercase()
                    var after = close + 1
                    if (after < source.length && (source[after] == '-' || source[after] == '+')) after++
                    val lineEnd = source.indexOf('\n', after).let { if (it < 0) source.length else it }
                    // With no title of its own, the kind names the card, as in Read.
                    val name = if (source.substring(after, lineEnd).isBlank()) kind.replaceFirstChar { it.titlecase(java.util.Locale.ROOT) } else null
                    var end = maxOf(item.end, after)
                    if (end < source.length && source[end] == ' ') end++
                    iconEnd = end
                    want(CalloutIcon(calloutLook(item.start).accent, kind, name, calloutHang(), ::wrapDrop), item.start, end)
                }
                else {
                    want(Hidden(), item.start, item.end)
                    // `- [ ] `: the box is drawn over its brackets, as GTK and Read show it;
                    // a done item's text reads muted.
                    if (TASK_BRACKETS.any { source.startsWith(it, item.end) }) {
                        val checked = source[item.end + 1] != ' '
                        val end = minOf(item.end + 4, source.length)
                        want(TaskMark(checked, look), item.end, end)
                        if (checked) {
                            val lineEnd = source.indexOf('\n', end).let { if (it < 0) source.length else it }
                            if (lineEnd > end) want(Faint(look.faint), end, lineEnd)
                        }
                    }
                }
            }
        }
        // Each span change re-lays its paragraph out, so a fresh note is styled
        // on a copy and laid out once; later passes change only what differs.
        // Plain text only: copying the Editable would bring the editor's own
        // layout watchers along and re-lay it out for every span again.
        val target = if (fresh) android.text.SpannableStringBuilder(source) else text ?: return
        // Never restyle the word the keyboard is still composing: changing
        // spans across it makes some IMEs restart or commit the composition.
        val composeStart = if (fresh) -1 else android.view.inputmethod.BaseInputConnection.getComposingSpanStart(target)
        val composeEnd = if (composeStart < 0) -1 else android.view.inputmethod.BaseInputConnection.getComposingSpanEnd(target)
        val composing = { start: Int, end: Int -> composeStart >= 0 && end >= composeStart && start <= composeEnd }
        val stale = ArrayList<Any>()
        target.getSpans(region.first, region.last, LiveMark::class.java).forEach { span ->
            val start = target.getSpanStart(span); val end = target.getSpanEnd(span)
            if (composing(start, end)) { wanted.remove(span.key + "@$start:$end"); return@forEach }
            val same = wanted.remove(span.key + "@$start:$end")
            if (same == null) stale += span
            else if (span is DeckSpace) deckSpans[span.id] = span
        }
        wanted.values.removeAll { (_, start, end) -> composing(start, end) }
        if (stale.isEmpty() && wanted.isEmpty()) { if (fresh) { fresh = false; incoming = null; setQuietly(target) }; scheduleDecks(); return }
        // In start order: SpannableStringBuilder sorts on insert, so unsorted
        // spans cost quadratic time (1.4 s for 8000 of them).
        val adding = wanted.values.sortedBy { it.second }
        val apply = {
            stale.forEach(target::removeSpan)
            adding.forEach { (span, start, end) -> target.setSpan(span, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        }
        if (fresh || target !is android.text.Spannable) apply()
        else {
            // Changes as (span, start, end, adding): stale ones at where they are now.
            val changes = ArrayList<Change>(stale.size + adding.size)
            stale.forEach { changes += Change(it, target.getSpanStart(it), target.getSpanEnd(it), false) }
            adding.forEach { (span, start, end) -> changes += Change(span, start, end, true) }
            if (!scrolling || changes.size <= SCROLL_CHUNK) applyChanges(target, changes)
            else {
                // Scrolling neared the styled edge: the new stretch is still off
                // screen, so it is styled over a few frames, nearest first,
                // instead of one long frame mid-fling.
                val shown = visibleRange() ?: 0..0
                val middle = (shown.first + shown.last) / 2
                // Card spaces all go in the first chunk: [resizeDeck] may replace one next frame.
                val chunks = changes.sortedBy { if (it.span is DeckSpace) -1 else kotlin.math.abs(it.start - middle) }.chunked(SCROLL_CHUNK)
                applyChanges(target, chunks[0])
                val generation = applyGeneration
                var next = 1
                postOnAnimation(object : Runnable {
                    override fun run() {
                        val now = text as? android.text.Spannable ?: return
                        if (generation != applyGeneration || now !== target || next >= chunks.size) return
                        applyChanges(now, chunks[next++])
                        if (next < chunks.size) postOnAnimation(this)
                    }
                })
            }
        }
        if (fresh) { fresh = false; incoming = null; setQuietly(target) }
        scheduleDecks()
    }

    // ---- Source's gutter: line numbers and fold arrows (as Obsidian and Typora) ----
    // Approach after sora-editor: line starts and fold regions are indexed once
    // per edit, and only the visible lines are drawn; folding hides whole
    // lines with one zero-height span, so IME, selection and undo stay Android's.

    /** Settings › Writing; read again on every bind (see [lineGutter]), not per frame. */
    private var showLineNumbers = sourceMode && context.getSharedPreferences("studio", 0).getBoolean("sourceLineNumbers", true)
    private val gutterPaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.MONOSPACE; textAlign = Paint.Align.RIGHT }
    private val foldPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
    /** Offsets where each logical line starts, rebuilt lazily after an edit. */
    private var lineStarts = IntArray(1)
    /** Fold regions as (first line, last line), keyed by first line. */
    private var foldRegions = HashMap<Int, Int>()
    private var indexedText: CharSequence? = null
    private var indexedLength = -1
    private var indexDirty = true

    /** A folded block: its lines take no height; removing the span unfolds it. */
    private class Folded(val extra: Int) : ReplacementSpan(), LineHeightSpan {
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?) = 0
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) = Unit
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            // The layout still adds the line spacing extra below each line; take it back.
            fm.ascent = 0; fm.descent = -extra; fm.top = 0; fm.bottom = -extra
        }
    }

    override fun lineGutter(): Int {
        val shown = sourceMode && context.getSharedPreferences("studio", 0).getBoolean("sourceLineNumbers", true)
        if (shown != showLineNumbers) {
            showLineNumbers = shown
            // Off: unfold everything, as nothing is left to unfold it with.
            if (!shown) text?.let { t -> t.getSpans(0, t.length, Folded::class.java).forEach(t::removeSpan) }
            invalidate()
        }
        if (!showLineNumbers) return 0
        gutterPaint.textSize = textSize * 0.78f
        val digits = maxOf(3, (lineStarts.size).toString().length)
        // The page's own 20 dp margin sits left of the numbers, trimmed a little.
        return (gutterPaint.measureText("0".repeat(digits)) + 12 * resources.displayMetrics.density).toInt()
    }

    private fun reindex() {
        // The whole note, while it is still arriving: indexed once, not per piece.
        val editable = whole ?: return
        if (!indexDirty && (indexedText === editable || indexedText !== text) && indexedLength == editable.length) { indexedText = editable; return }
        indexDirty = false; indexedText = editable; indexedLength = editable.length
        // A plain String: subSequence of the Editable copies its spans per line.
        val content = editable.toString()
        val starts = ArrayList<Int>(content.length / 40 + 1).apply { add(0) }
        for (i in 0 until content.length) if (content[i] == '\n') starts += i + 1
        lineStarts = starts.toIntArray()
        // Fences fold from opener to closer; a heading folds to the line before
        // the next heading of its level or higher, without trailing blank lines.
        val regions = HashMap<Int, Int>()
        val headings = ArrayList<Pair<Int, Int>>() // (line, level)
        var fence: Pair<Int, String>? = null
        fun line(i: Int): CharSequence = content.subSequence(lineStarts[i], if (i + 1 < lineStarts.size) lineStarts[i + 1] - 1 else content.length)
        fun blank(i: Int) = line(i).isBlank()
        for (i in lineStarts.indices) {
            val l = line(i)
            val trimmed = l.trimStart()
            val open = fence
            if (open != null) {
                if (trimmed.startsWith(open.second) && trimmed.trim().all { it == open.second[0] }) { if (i > open.first) regions[open.first] = i; fence = null }
                continue
            }
            if (trimmed.startsWith("```") || trimmed.startsWith("~~~")) {
                val mark = trimmed.takeWhile { it == trimmed[0] }.toString()
                fence = i to mark
                continue
            }
            if (l.isNotEmpty() && l[0] == '#') {
                val level = l.takeWhile { it == '#' }.length
                if (level in 1..6 && (l.length == level || l[level] == ' ')) {
                    while (headings.isNotEmpty() && headings.last().second >= level) {
                        val (at, _) = headings.removeAt(headings.lastIndex)
                        var end = i - 1
                        while (end > at && blank(end)) end--
                        if (end > at) regions[at] = end
                    }
                    headings += i to level
                }
            }
        }
        for ((at, _) in headings) {
            var end = lineStarts.lastIndex
            while (end > at && blank(end)) end--
            if (end > at) regions[at] = end
        }
        foldRegions = regions
    }

    private fun lineOf(offset: Int): Int {
        val index = java.util.Arrays.binarySearch(lineStarts, offset)
        return if (index >= 0) index else -index - 2
    }

    private fun lineEnd(line: Int, length: Int) = if (line + 1 < lineStarts.size) lineStarts[line + 1] - 1 else length

    /** The fold hiding the lines after [firstLine]: found by position, as edits above shift line numbers. */
    private fun foldAt(firstLine: Int): Folded? = text?.let { t ->
        val start = lineStarts.getOrNull(firstLine + 1) ?: return null
        t.getSpans(start, start, Folded::class.java).firstOrNull { t.getSpanStart(it) == start }
    }

    /** Folds or unfolds the region starting at [firstLine]. */
    private fun toggleFold(firstLine: Int) {
        val content = text ?: return
        reindex()
        foldAt(firstLine)?.let { content.removeSpan(it); redrawText(); return }
        val last = foldRegions[firstLine] ?: return
        val from = lineStarts.getOrNull(firstLine + 1) ?: return
        val to = lineEnd(last, content.length).coerceAtMost(content.length)
        if (to <= from) return
        content.setSpan(Folded(kotlin.math.round(lineSpacingExtra).toInt()), from, to, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        // A caret inside the folded lines moves to the fold's first line.
        if (selectionStart in from..to) setSelection(lineEnd(firstLine, content.length))
        redrawText()
    }

    /** Marks the whole text's look as changed and nothing else. */
    private class Redraw : android.text.style.CharacterStyle(), android.text.style.UpdateAppearance {
        override fun updateDrawState(paint: TextPaint) = Unit
    }

    /**
     * After a fold opens or closes, lines move by whole screens. The text view
     * keeps each block of lines drawn and only moves it, so have every block
     * drawn again: a stale one shows as text over text (reported on a phone).
     */
    private fun redrawText() {
        val content = text ?: return
        val mark = Redraw()
        content.setSpan(mark, 0, content.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
        content.removeSpan(mark)
        invalidate()
    }

    private val cardPaint = Paint(Paint.ANTI_ALIAS_FLAG)

    /**
     * Each callout as one card behind its lines: rounded on the right, its
     * left side the accent bar, outlined faintly, as on GTK and in Read. It
     * reaches [CARD_OUT] past the text column on each side, so the text sits
     * inside it with room at both ends.
     */
    private fun drawCalloutCards(canvas: Canvas) {
        val layout = layout ?: return
        if (calloutCards.isEmpty()) return
        val length = text?.length ?: return
        val density = resources.displayMetrics.density
        // The card's edges stay CARD_OUT from the text column's.
        val outLeft = minOf(CARD_OUT * density, (totalPaddingLeft - 4 * density).coerceAtLeast(0f))
        val outRight = minOf(CARD_OUT * density, (totalPaddingRight - 4 * density).coerceAtLeast(0f))
        val radius = 14 * density
        val left = scrollX + totalPaddingLeft - outLeft
        val right = scrollX + width - totalPaddingRight + outRight
        val viewTop = scrollY; val viewBottom = scrollY + height
        val previous = cardPaint.color
        calloutCards.forEach { card ->
            if (card.first >= length) return@forEach
            val first = layout.getLineForOffset(card.first)
            val last = layout.getLineForOffset(minOf(card.last, length - 1))
            val top = totalPaddingTop + layout.getLineTop(first) + density
            val bottom = totalPaddingTop + layout.getLineBottom(last) - density
            if (bottom < viewTop || top > viewBottom) return@forEach
            val rect = android.graphics.RectF(left, top, right, bottom)
            // Read's card: rounded all round, a hairline, the bar inset 12 dp.
            val path = android.graphics.Path().apply { addRoundRect(rect, radius, radius, android.graphics.Path.Direction.CW) }
            if (card.first in codeCards) {
                cardPaint.style = Paint.Style.FILL; cardPaint.color = look.theme.codeBody
                canvas.drawPath(path, cardPaint)
                // GTK's outline hairline, which shows the card on a dark page.
                cardPaint.style = Paint.Style.STROKE; cardPaint.strokeWidth = density
                cardPaint.color = (look.theme.line and 0x00ffffff) or (0xcc shl 24)
                canvas.drawPath(path, cardPaint)
                foldable[card.first]?.let { chevron(canvas, layout, card.first, right, it, look.faint) }
                return@forEach
            }
            val quiet = card.first in plainCards
            val typed = cardAccents[card.first]
            val ink = if (quiet) look.faint else typed ?: look.accent
            cardPaint.style = Paint.Style.FILL
            if (quiet) { cardPaint.color = (ink and 0x00ffffff) or (0x0d shl 24) }
            else cardPaint.color = (ink and 0x00ffffff) or (0x14 shl 24) // Read's 8% wash, in light and dark
            canvas.drawPath(path, cardPaint)
            cardPaint.style = Paint.Style.STROKE; cardPaint.strokeWidth = density
            cardPaint.color = (ink and 0x00ffffff) or ((if (quiet) 0x4d else 0x5c) shl 24)
            canvas.drawPath(path, cardPaint)
            cardPaint.style = Paint.Style.FILL
            cardPaint.color = if (quiet) (ink and 0x00ffffff) or (0x80 shl 24) else ink
            foldable[card.first]?.let { open ->
                chevron(canvas, layout, card.first, right, open, ink)
            }
            val inset = 12 * density
            if (bottom - top > 2 * inset) canvas.drawRoundRect(left, top + inset, left + 4 * density, bottom - inset, 2 * density, 2 * density, cardPaint)
        }
        cardPaint.color = previous
    }

    /** Read's chevron at the right of the card starting at [at], turned over when open. */
    private fun chevron(canvas: Canvas, layout: Layout, at: Int, right: Float, open: Boolean, ink: Int) {
        val density = resources.displayMetrics.density
        val cy = totalPaddingTop + layout.getLineBaseline(layout.getLineForOffset(at)) - textSize * 0.35f + wrapDrop(at)
        val cx = right - 24 * density
        val size = 5 * density
        val turn = if (open) -1 else 1
        val path = android.graphics.Path().apply {
            moveTo(cx - size, cy - turn * size / 2); lineTo(cx, cy + turn * size / 2); lineTo(cx + size, cy - turn * size / 2)
        }
        cardPaint.style = Paint.Style.STROKE; cardPaint.strokeWidth = 2 * density
        cardPaint.color = ink
        canvas.drawPath(path, cardPaint)
        cardPaint.style = Paint.Style.FILL
    }

    /** Where a callout title's text starts past its card's inset: the icon and 8 dp, as Read. */
    private fun calloutHang(): Int = (textSize * 1.15f + 8 * resources.displayMetrics.density).toInt()

    /** How far the middle of the paragraph at [at] lies under its first line's. */
    private fun wrapDrop(at: Int): Float {
        val layout = layout ?: return 0f
        val content = text ?: return 0f
        if (at < 0 || at >= content.length) return 0f
        val end = content.indexOf('\n', at).let { if (it < 0) content.length else it }
        return (layout.getLineBaseline(layout.getLineForOffset(end)) - layout.getLineBaseline(layout.getLineForOffset(at))) / 2f
    }

    private val codeMetrics = Paint.FontMetrics()
    private fun drawInlineCode(canvas: Canvas) {
        val layout = layout ?: return
        val content = text ?: return
        if (sourceMode) return
        val visible = visibleRange() ?: return
        val spans = content.getSpans(visible.first, visible.last, Style::class.java)
        if (spans.isEmpty()) return
        paint.getFontMetrics(codeMetrics)
        cardPaint.style = Paint.Style.FILL
        cardPaint.color = look.theme.codeBg
        spans.forEach { span ->
            if (span.kind != "code" || span.level != 0) return@forEach
            val start = content.getSpanStart(span); val end = content.getSpanEnd(span)
            val first = layout.getLineForOffset(start); val last = layout.getLineForOffset(end)
            for (line in first..last) {
                // Folded away under a card or picture: nothing to tint.
                if (layout.getLineBottom(line) - layout.getLineTop(line) < textSize / 2) continue
                // A diagram stands in for its fence: no code band across its foot.
                if (content.getSpans(layout.getLineStart(line), layout.getLineEnd(line), Picture::class.java).any { it.display }) continue
                val from = if (line == first) layout.getPrimaryHorizontal(start) else layout.getLineLeft(line)
                val to = if (line == last) layout.getPrimaryHorizontal(end) else layout.getLineRight(line)
                val baseline = totalPaddingTop + layout.getLineBaseline(line)
                canvas.drawRect(totalPaddingLeft + minOf(from, to), baseline + codeMetrics.ascent,
                    totalPaddingLeft + maxOf(from, to), baseline + codeMetrics.descent, cardPaint)
            }
        }
    }

    private fun drawHeadingRules(canvas: Canvas) {
        val layout = layout ?: return
        val length = text?.length ?: return
        cardPaint.style = Paint.Style.FILL
        cardPaint.color = look.theme.line
        ruleLines.forEach { at ->
            if (at >= length) return@forEach
            // Under the heading's last line, when it wraps.
            val end = text!!.indexOf('\n', at).let { if (it < 0) length else it }
            val y = totalPaddingTop + layout.getLineBottom(layout.getLineForOffset(end)) - lineSpacingExtra
            if (y < scrollY || y > scrollY + height) return@forEach
            canvas.drawRect((scrollX + totalPaddingLeft).toFloat(), y - resources.displayMetrics.density, (scrollX + width - totalPaddingRight).toFloat(), y, cardPaint)
        }
    }

    /** A caret or selection that reaches folded text (find, arrows) unfolds it. */
    private fun unfoldAround(start: Int, end: Int) {
        val content = text ?: return
        val hit = content.getSpans(start, end, Folded::class.java)
        if (hit.isEmpty()) return
        hit.forEach { span -> if (start > content.getSpanStart(span) && start <= content.getSpanEnd(span) || end > content.getSpanStart(span) && end <= content.getSpanEnd(span)) content.removeSpan(span) }
        redrawText()
    }

    override fun onDraw(canvas: Canvas) {
        drawCalloutCards(canvas)
        drawHeadingRules(canvas)
        drawInlineCode(canvas)
        super.onDraw(canvas)
        if (!showLineNumbers) return
        val layout = layout ?: return
        val content = text ?: return
        reindex()
        val density = resources.displayMetrics.density
        gutterPaint.textSize = textSize * 0.78f
        gutterPaint.color = look.faint
        foldPaint.color = look.faint
        foldPaint.strokeWidth = 1.6f * density
        val top = totalPaddingTop
        val first = layout.getLineForVertical((scrollY - top).coerceAtLeast(0))
        val last = layout.getLineForVertical(scrollY + height - top)
        val right = scrollX + totalPaddingLeft - 18 * density
        val arrowX = scrollX + totalPaddingLeft - 9 * density
        for (row in first..last) {
            val start = layout.getLineStart(row)
            if (start > 0 && content[start - 1] != '\n') continue // a wrapped continuation
            if (layout.getLineBottom(row) - layout.getLineTop(row) <= 0) continue // folded away
            val line = lineOf(start)
            val baseline = (top + layout.getLineBaseline(row)).toFloat()
            canvas.drawText((line + 1).toString(), right, baseline, gutterPaint)
            if (foldRegions.containsKey(line)) {
                val folded = foldAt(line) != null
                val size = 3.2f * density
                val cy = baseline - gutterPaint.textSize * 0.35f
                val path = android.graphics.Path()
                if (folded) { path.moveTo(arrowX - size / 2, cy - size); path.lineTo(arrowX + size / 2, cy); path.lineTo(arrowX - size / 2, cy + size) }
                else { path.moveTo(arrowX - size, cy - size / 2); path.lineTo(arrowX, cy + size / 2); path.lineTo(arrowX + size, cy - size / 2) }
                canvas.drawPath(path, foldPaint)
                if (folded) {
                    // "⋯" after the folded line, as the desktop editors show.
                    val end = layout.getLineRight(row) + totalPaddingLeft + 10 * density
                    val pill = RectF(end, cy - 7 * density, end + 26 * density, cy + 7 * density)
                    canvas.drawRoundRect(pill, 7 * density, 7 * density, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = look.surface })
                    canvas.drawText("\u22ef", pill.centerX(), cy + gutterPaint.textSize * 0.35f, gutterPaint.apply { textAlign = Paint.Align.CENTER })
                    gutterPaint.textAlign = Paint.Align.RIGHT
                }
            }
        }
    }

    private var gutterDown = false

    /** Taps in the gutter fold and unfold; they never move the caret. */
    private fun gutterTouch(event: android.view.MotionEvent): Boolean {
        if (!showLineNumbers) return false
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> { gutterDown = event.x < totalPaddingLeft - 2 * resources.displayMetrics.density; if (!gutterDown) return false; return true }
            android.view.MotionEvent.ACTION_MOVE -> return gutterDown
            android.view.MotionEvent.ACTION_CANCEL -> { val was = gutterDown; gutterDown = false; return was }
            android.view.MotionEvent.ACTION_UP -> {
                if (!gutterDown) return false
                gutterDown = false
                val layout = layout ?: return true
                val row = layout.getLineForVertical((event.y - totalPaddingTop + scrollY).toInt())
                reindex()
                toggleFold(lineOf(layout.getLineStart(row)))
                return true
            }
        }
        return gutterDown
    }

    /** A no-op metric span: removing it makes the layout reflow its range once. */
    private class Reflow : MetricAffectingSpan() {
        override fun updateMeasureState(paint: TextPaint) = Unit
        override fun updateDrawState(paint: TextPaint) = Unit
    }

    /**
     * Applies many span changes with one relayout. Android's layout and the
     * view each watch every span change, and a metric span change re-lays out
     * its whole paragraph, once per span: a paragraph with ten styles was laid
     * out ten times. Here the watchers step aside while spans change, then one
     * marker removal reflows [low]..[high] once (sora-editor's lesson: never
     * redo the same line's layout per style).
     */
    private class Change(val span: Any, val start: Int, val end: Int, val adding: Boolean)

    /**
     * Applies span changes with their stretches merged where close: each
     * re-lays out on its own, so a dozen spans spread over the window no
     * longer re-lay out all the text between the first and the last.
     */
    private fun applyChanges(target: android.text.Spannable, changes: List<Change>) {
        if (changes.isEmpty()) return
        val length = target.length
        val ranges = changes.map { it.start..it.end }.sortedBy { it.first }
        val clusters = ArrayList<IntRange>()
        for (range in ranges) {
            val last = clusters.lastOrNull()
            if (last != null && range.first <= last.last + CLUSTER_GAP) clusters[clusters.size - 1] = last.first..maxOf(last.last, range.last)
            else clusters += range
        }
        // Removals first, then additions in start order (SpannableStringBuilder
        // sorts on insert; unsorted adds cost quadratic time).
        val adds = changes.filter { it.adding && it.start >= 0 && it.end <= length && it.start <= it.end }.sortedBy { it.start }
        batchedSpans(target, clusters) {
            changes.forEach { if (!it.adding) target.removeSpan(it.span) }
            adds.forEach { target.setSpan(it.span, it.start, it.end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        }
        if (changes.any { it.span is Tall }) recordAgain()
    }

    private fun batchedSpans(target: android.text.Spannable, ranges: List<IntRange>, apply: () -> Unit) {
        val watchers = target.getSpans(0, target.length, android.text.SpanWatcher::class.java).filter {
            val name = it.javaClass.name
            name.startsWith("android.text.DynamicLayout") || name.startsWith("android.widget.TextView")
        }
        val spans = ranges.filter { it.last > it.first }
        if (watchers.isEmpty() || spans.isEmpty()) return apply()
        val saved = watchers.map { arrayOf(it, target.getSpanStart(it), target.getSpanEnd(it), target.getSpanFlags(it)) }
        val heightBefore = layout?.height ?: 0
        watchers.forEach(target::removeSpan)
        val markers = spans.map { Reflow() to it }
        try {
            apply()
            markers.forEach { (marker, range) ->
                target.setSpan(marker, range.first.coerceIn(0, target.length), range.last.coerceIn(0, target.length), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        } finally {
            for (entry in saved) target.setSpan(entry[0], entry[1] as Int, entry[2] as Int, entry[3] as Int)
        }
        // Each removal re-lays out just its stretch.
        markers.forEach { (marker, _) -> target.removeSpan(marker) }
        invalidate()
        if ((layout?.height ?: 0) != heightBefore) requestLayout()
    }

    /** A tapped picture or diagram (not on the caret's line), for the immersive viewer. */
    var onOpenSteps: ((StepDeck) -> Unit)? = null
    var onOpenPicture: ((ViewerRequest) -> Unit)? = null
    /** A linked picture's tap follows its link, as Read's does. */
    var onOpenLink: ((String) -> Unit)? = null

    // Live mode reads first: a single tap only opens pictures and decks, and
    // a double tap starts editing where it lands, so scrolling and reading
    // never move the caret or raise the keyboard by accident. Once editing,
    // taps place the caret as usual; Back, or a tap outside the note, ends it.
    // A long press selects the word under it, without the keyboard.
    override fun performLongClick(): Boolean {
        if (armed && isFocused) return super.performLongClick()
        if (sourceMode || !opensOnTap(downX, downY)) {
            // The rest of this touch would put the caret where it is lifted.
            swallowing = true
            startEditing(downX, downY, select = true, keyboard = false)
        }
        return true
    }
    private var swallowing = false

    private var downX = 0f
    private var downY = 0f
    private var downTime = 0L
    private var moved = false
    private var lastTap = 0L
    private var lastTapX = 0f
    private var lastTapY = 0f

    override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
        if (sourceMode && gutterTouch(event)) return true
        if (event.actionMasked == android.view.MotionEvent.ACTION_DOWN) swallowing = false
        if (swallowing) {
            if (event.actionMasked == android.view.MotionEvent.ACTION_UP) {
                val cancel = android.view.MotionEvent.obtain(event).apply { action = android.view.MotionEvent.ACTION_CANCEL }
                super.onTouchEvent(cancel)
                cancel.recycle()
            }
            return true
        }
        if (armed && isFocused) return if (secondTap(event)) true else super.onTouchEvent(event)
        val slop = android.view.ViewConfiguration.get(context).scaledTouchSlop
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> { downX = event.x; downY = event.y; downTime = event.downTime; moved = false }
            android.view.MotionEvent.ACTION_MOVE -> if (kotlin.math.hypot(event.x - downX, event.y - downY) > slop) moved = true
            android.view.MotionEvent.ACTION_POINTER_DOWN -> moved = true
            android.view.MotionEvent.ACTION_UP -> {
                val tap = !moved && event.eventTime - downTime < android.view.ViewConfiguration.getLongPressTimeout()
                if (tap) {
                    val cancel = android.view.MotionEvent.obtain(event).apply { action = android.view.MotionEvent.ACTION_CANCEL }
                    super.onTouchEvent(cancel)
                    cancel.recycle()
                    // A tap that caught the gliding page only stops it, as in Read.
                    if (stoppedGlide) return true
                    // Live edits only on a double tap (reading stays a tap away);
                    // Source is plain Markdown, so one tap places the caret.
                    val second = sourceMode || event.eventTime - lastTap < android.view.ViewConfiguration.getDoubleTapTimeout() &&
                        kotlin.math.hypot(event.x - lastTapX, event.y - lastTapY) < slop * 4
                    if (second) {
                        // A double tap on a card or picture edits it: its source is
                        // selected, never the viewer opened by the first tap.
                        removeCallbacks(pendingOpen)
                        lastTap = if (sourceMode) event.eventTime else 0L
                        lastTapX = event.x; lastTapY = event.y
                        startEditing(event.x, event.y, select = !sourceMode)
                        return true
                    }
                    // A tap on a foldable callout's title opens or closes it.
                    if (foldAtTap(event.x, event.y)) { lastTap = 0L; return true }
                    // A tap on a task's box ticks it, as in Read.
                    if (tickTaskAt(event.x, event.y)) { lastTap = 0L; return true }
                    lastTap = event.eventTime; lastTapX = event.x; lastTapY = event.y
                    // One tap opens a picture or deck, once no second tap follows;
                    // a tap on plain text tells the page (full screen shows its toolbar).
                    if (!opensOnTap(event.x, event.y) && linkUnder(event.x, event.y) == null) onPlainTap?.invoke()
                    if (opensOnTap(event.x, event.y)) {
                        val x = event.x; val y = event.y
                        removeCallbacks(pendingOpen)
                        pendingOpen = Runnable { tappedAt(x, y) }
                        postDelayed(pendingOpen, android.view.ViewConfiguration.getDoubleTapTimeout().toLong())
                    }
                    return true
                }
            }
        }
        return super.onTouchEvent(event)
    }

    /**
     * The second tap of a double tap whose first one began editing in Source.
     * TextView never saw the first, so it would only move the caret again.
     */
    private fun secondTap(event: android.view.MotionEvent): Boolean {
        val slop = android.view.ViewConfiguration.get(context).scaledTouchSlop
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                downX = event.x; downY = event.y
                if (lastTap != 0L && (event.eventTime - lastTap >= android.view.ViewConfiguration.getDoubleTapTimeout() ||
                        kotlin.math.hypot(event.x - lastTapX, event.y - lastTapY) >= slop * 4)) lastTap = 0L
            }
            android.view.MotionEvent.ACTION_MOVE -> if (kotlin.math.hypot(event.x - downX, event.y - downY) > slop) lastTap = 0L
            android.view.MotionEvent.ACTION_UP -> if (lastTap != 0L) {
                lastTap = 0L
                if (event.eventTime - event.downTime >= android.view.ViewConfiguration.getLongPressTimeout()) return false
                val cancel = android.view.MotionEvent.obtain(event).apply { action = android.view.MotionEvent.ACTION_CANCEL }
                super.onTouchEvent(cancel)
                cancel.recycle()
                startEditing(event.x, event.y, select = true)
                return true
            }
        }
        return false
    }

    private var pendingOpen = Runnable {}

    /**
     * Makes Read's own view of a step deck (a [StepDeck]) or a table (its
     * Markdown); without it Live draws its own still picture of them.
     */
    var deckViews: ((Any) -> android.view.View)? = null
    /** A step deck or table that Live lays one of [deckViews] over, keyed by what it shows. */
    private class Card(val key: String, val deck: Any, val start: Int, val end: Int)
    private class DeckSlot(val view: android.view.View)
    /** Views only for cards near the screen: each is a composition with its own diagrams. */
    private val decks = HashMap<String, DeckSlot>()
    /** Each card's measured height, kept while it has no view, so the page does not move. */
    private val deckHeights = HashMap<String, Int>()
    private val deckSpans = HashMap<String, DeckSpace>()
    private var cards_: List<Card> = emptyList()
    /** [blocks]: cards standing for whole source blocks (code, `<details>`, front matter). */
    private class Cards(val of: Map<Element, Card>, val blocks: List<Card>)
    private var cardCache: Triple<Parsed, String, Cards>? = null
    private var cardFailures = 0
    private val nextDeck = Runnable { syncDecks() }
    /**
     * Views are added and removed on the next frame only: a glide scrolls
     * from inside drawing, where removing a child crashes the parent's draw.
     */
    private fun scheduleDecks() {
        removeCallbacks(nextDeck)
        postOnAnimation(nextDeck)
    }

    /** Display maths with its source lines to itself. */
    private fun standsAlone(source: String, element: Element) =
        (element.start == 0 || source[element.start - 1] == '\n') && (element.end >= source.length || source[element.end] == '\n')

    /** Keys count equal cards in document order, so a card keeps its key wherever the styled window is. */
    private fun cardsFor(layout: Parsed, source: String): Cards {
        cardCache?.let { if (it.first === layout && it.second == source && cardFailures == failed.size + wideDrawn) return it.third }
        cardFailures = failed.size + wideDrawn
        val seen = HashMap<String, Int>()
        val out = java.util.IdentityHashMap<Element, Card>()
        layout.elements.forEach { element ->
            if (element.end > source.length) return@forEach
            val table = if (element.kind == "table" && (element.start == 0 || source[element.start - 1] == '\n'))
                source.substring(element.start, element.end) else null
            // Maths wider than the page keeps its size and scrolls sideways, as in Read.
            val maths = if (element.kind == "formula" && display(element) && standsAlone(source, element) && (drawnFor(element)?.width ?: 0) > column)
                MathDeck(element.data.getString(3)) else null
            val deck: Any = element.steps ?: table ?: maths ?: return@forEach
            val hash = (table ?: "${element.data.opt(3)}").hashCode().toString()
            val index = seen.merge(hash, 1, Int::plus)!!
            out[element] = Card("$hash:$index", deck, element.start, element.end)
        }
        val blocks = ArrayList<Card>()
        fun block(deck: (String) -> Any?, start: Int, end: Int) {
            if (blocks.any { start < it.end && it.start < end } || out.values.any { it.start < end && start < it.end }) return
            val text = source.substring(start, end)
            val made = deck(text) ?: return
            val hash = text.hashCode().toString()
            val index = seen.merge(hash, 1, Int::plus)!!
            blocks += Card("$hash:$index", made, start, end)
        }
        // Front matter is Read's properties card, `<details>` its folding section.
        layout.styles.firstOrNull { it.kind == "properties" && it.end <= source.length }?.let { item ->
            block({ noteProperties(source)?.let(::PropertiesDeck) }, item.start, item.end)
        }
        detailsBlocks(source).forEach { range -> block({ DetailsDeck(it) }, range.first, range.last + 1) }
        // Code blocks, charts and diagrams that could not be drawn are Read's
        // card, with its header (fold, run, copy). Only fences at the margin:
        // a card spans the column.
        fencesFor(layout, source).forEach fences@{ fence ->
            if (!source.startsWith("```", fence.first) && !source.startsWith("~~~", fence.first)) return@fences
            val end = fence.last + 1
            val opening = source.indexOf('\n', fence.first).let { if (it < 0 || it >= end) end else it }
            if (opening >= end) return@fences
            if (fenceLanguage(source.substring(fence.first, opening)) in CARDLESS_FENCES && layout.elements.any {
                    it.kind == "diagram" && it.start <= fence.last && fence.first < it.end && pictureKey(it) !in failed }) return@fences
            block({ it }, fence.first, end)
        }
        return Cards(out, blocks).also { cardCache = Triple(layout, source, it) }
    }

    /**
     * Makes views for the cards on and around the screen, at most one a frame
     * (composing one takes tens of milliseconds), and drops those far away.
     */
    private fun syncDecks() {
        val host = parent as? android.view.ViewGroup ?: return
        val make = deckViews ?: return
        val content = text ?: return
        if (cards_.isEmpty() && decks.isEmpty()) return
        val visible = visibleRange() ?: return
        val near = visible.first - DECK_AHEAD..visible.last + DECK_AHEAD
        val kept = visible.first - DECK_AHEAD * 2..visible.last + DECK_AHEAD * 2
        val wanted = HashSet<String>()
        var next: Card? = null
        var nextDistance = Int.MAX_VALUE
        var missing = 0
        cards_.forEach { card ->
            val span = deckSpans[card.key] ?: return@forEach
            val at = content.getSpanStart(span)
            if (at < 0 || at > kept.last) return@forEach
            val end = at + (card.end - card.start)
            if (end < kept.first) return@forEach
            if (card.key in decks) { wanted += card.key; return@forEach }
            if (at > near.last || end < near.first) return@forEach
            missing++
            val distance = if (at > visible.last) at - visible.last else if (end < visible.first) visible.first - end else 0
            if (distance < nextDistance) { next = card; nextDistance = distance }
        }
        decks.keys.filter { it !in wanted }.forEach { key -> decks.remove(key)?.let { host.removeView(it.view) } }
        val card = next ?: return placeDecks()
        run {
            val slot = DeckSlot(make(card.deck))
            val key = card.key
            slot.view.addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ ->
                if (view.height > 0 && view.height != deckHeights[key]) { deckHeights[key] = view.height; post { resizeDeck(key) } }
            }
            slot.view.visibility = INVISIBLE
            decks[key] = slot
            host.addView(slot.view, android.widget.FrameLayout.LayoutParams(column, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
            missing--
        }
        if (missing > 0) scheduleDecks()
        placeDecks()
    }

    /** A card measured its real height: only its own space changes, and what is on screen stays put. */
    private fun resizeDeck(key: String) {
        val content = text ?: return
        val height = deckHeights[key] ?: return
        val old = deckSpans[key] ?: return
        val start = content.getSpanStart(old)
        val end = content.getSpanEnd(old)
        if (start < 0 || old.height == height) return
        val above = layout?.let { totalPaddingTop + it.getLineTop(it.getLineForOffset(start)) < scrollY } == true
        val space = DeckSpace(key, height, old.width, old.above, old.below)
        deckSpans[key] = space
        applyChanges(content, listOf(Change(old, start, end, false), Change(space, start, end, true)))
        if (above) shiftScroll(height - old.height)
        placeDecks()
    }

    /** Keeps each card over the room its source lines left for it. */
    private fun placeDecks() {
        if (decks.isEmpty()) return
        val layout = layout ?: return
        val content = text ?: return
        decks.forEach { (key, slot) ->
            val space = deckSpans[key]
            val start = space?.let(content::getSpanStart) ?: -1
            if (space == null || start < 0) { slot.view.visibility = INVISIBLE; return@forEach }
            val y = totalPaddingTop + layout.getLineTop(layout.getLineForOffset(start)) + space.above - scrollY
            slot.view.translationX = (totalPaddingLeft - scrollX).toFloat()
            slot.view.translationY = y.toFloat()
            val tall = deckHeights[key] ?: 0
            val seen = tall > 0 && y + tall > 0 && y < height
            val visibility = if (seen) VISIBLE else INVISIBLE
            if (slot.view.visibility != visibility) slot.view.visibility = visibility
        }
    }

    override fun beforeFrame() { super.beforeFrame(); placeDecks() }

    /** A double tap on a step card (which covers its source) edits the source. */
    fun editAt(x: Float, y: Float) = startEditing(x, y, select = true)

    /** Settings › Reading width, so Live's column is Read's. */
    var widthPercent = 90f
    override fun pageSide(gutter: Int): Int {
        if (sourceMode || width == 0) return gutter
        val density = resources.displayMetrics.density
        val available = width / density
        return (((available - readingColumn(available, widthPercent)) / 2f).coerceAtLeast(12f) * density).toInt()
    }

    /** Whether a tap at a point lands on a picture, card or deck that opens. */
    /** Swaps the `[ ]`/`[x]` of the task box under (x, y); false when there is none. */
    private fun tickTaskAt(x: Float, y: Float): Boolean {
        val content = text as? android.text.Editable ?: return false
        val offset = offsetAt(x, y).takeIf { it >= 0 } ?: return false
        val box = content.getSpans(maxOf(0, offset - 4), minOf(content.length, offset + 4), TaskMark::class.java).firstOrNull() ?: return false
        val start = content.getSpanStart(box)
        val layout = layout ?: return false
        val left = layout.getPrimaryHorizontal(start) + totalPaddingLeft - scrollX
        val right = left + TaskBoxGeometry.column(paint.textSize)
        if (x < left - 8 * resources.displayMetrics.density || x > right) return false
        if (start + 1 >= content.length || content[start] != '[') return false
        content.replace(start + 1, start + 2, if (box.checked) " " else "x")
        return true
    }

    /** Whether the blank line at [at] parts two list items. */
    private fun betweenItems(source: String, at: Int): Boolean {
        var before = at - 1
        while (before >= 0 && source[before].isWhitespace()) before--
        var after = at
        while (after < source.length && source[after].isWhitespace()) after++
        if (before < 0 || after >= source.length) return false
        return listItemAt(source, source.lastIndexOf('\n', before) + 1) && listItemAt(source, source.lastIndexOf('\n', after) + 1)
    }

    /**
     * Whether the line at [start] opens a list item (`- `, `1. `). By hand:
     * a regex is handed the whole note on every call, 9 ms of a scrolled frame.
     */
    private fun listItemAt(source: String, start: Int): Boolean {
        fun space(at: Int) = at < source.length && (source[at] == ' ' || source[at] == '\t')
        var at = start
        while (space(at)) at++
        if (at >= source.length) return false
        if (source[at] in "-+*") return space(at + 1)
        val digits = at
        while (at < source.length && source[at].isDigit()) at++
        return at > digits && at < source.length && (source[at] == '.' || source[at] == ')') && space(at + 1)
    }

    private fun afterProperties(layout: Parsed, source: String, at: Int): Boolean {
        val end = layout.styles.firstOrNull { it.kind == "properties" }?.end ?: return false
        return at >= end && end <= source.length && source.substring(end, at.coerceAtMost(source.length)).isBlank()
    }

    private fun foldAtTap(x: Float, y: Float): Boolean {
        val layout = layout ?: return false
        if (foldable.isEmpty()) return false
        val line = layout.getLineForVertical((y - totalPaddingTop + scrollY).toInt())
        val from = layout.getLineStart(line); val to = layout.getLineEnd(line)
        val card = foldable.keys.firstOrNull { it in from until to } ?: return false
        val code = foldKeys[card]
        if (code != null) folds[code] = if (folds[code] == 0) 1 else 0
        else if (!toggled.remove(card)) toggled += card
        restyle(force = true)
        return true
    }

    private fun opensOnTap(x: Float, y: Float): Boolean {
        val content = text ?: return false
        val offset = offsetAt(x, y).takeIf { it >= 0 } ?: return false
        return content.getSpans(offset, offset, StepPreview::class.java).isNotEmpty() ||
            content.getSpans(offset, offset, Picture::class.java).isNotEmpty() ||
            linkedPictureAt(content, offset) != null
    }

    /**
     * Starts editing where a double tap landed, as a native editor does: the
     * word under the finger is selected, or a picture's or card's whole source.
     */
    private fun startEditing(x: Float, y: Float, select: Boolean = false, keyboard: Boolean = true) {
        val content = text ?: return
        val offset = getOffsetForPosition(x, y).coerceIn(0, content.length)
        arm()
        requestFocus()
        val element = if (select && opensOnTap(x, y)) parsed?.elements?.firstOrNull { offset >= it.start && offset <= it.end } else null
        if (element != null) selectWithMenu(element.start.coerceAtMost(content.length), element.end.coerceAtMost(content.length))
        else if (select) {
            var start = offset; var end = offset
            while (start > 0 && Character.isLetterOrDigit(content[start - 1])) start--
            while (end < content.length && Character.isLetterOrDigit(content[end])) end++
            selectWithMenu(if (end > start) start else offset, if (end > start) end else offset)
        } else setSelection(offset)
        if (keyboard) (context.getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager)
            .showSoftInput(this, 0)
    }

    override fun onKeyPreIme(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (keyCode == android.view.KeyEvent.KEYCODE_BACK && event.action == android.view.KeyEvent.ACTION_UP && isFocused) {
            // Back hides the keyboard and ends editing, back to reading.
            post { endEditing() }
        }
        return super.onKeyPreIme(keyCode, event)
    }

    override val maxLeading: Float get() = Float.MAX_VALUE
    /** Read's text is the theme's body style, spaced 0.5 sp. */
    override fun tracking(size: Float): Float = if (sourceMode || size <= 0f) 0f else
        android.util.TypedValue.applyDimension(android.util.TypedValue.COMPLEX_UNIT_SP, 0.5f, resources.displayMetrics) / size
    override val hangingIndents: Boolean get() = sourceMode

    override fun tappedAt(x: Float, y: Float): Boolean {
        val content = text ?: return false
        val offset = offsetAt(x, y).takeIf { it >= 0 } ?: return false
        if (content.getSpans(offset, offset, StepPreview::class.java).isNotEmpty()) {
            val deck = parsed?.elements?.firstOrNull { offset in it.start..it.end && it.steps != null }?.steps
            if (deck != null && onOpenSteps != null) {
                onOpenSteps?.invoke(deck)
                return true
            }
        }
        // `[![alt](picture)](target)`: the picture is a link card, followed
        // as Read follows it (the tap may land on its hidden `](target)`).
        linkedPictureAt(content, offset)?.let { target ->
            onOpenLink?.let { follow -> follow(target); return true }
        }
        val open = onOpenPicture ?: return false
        if (content.getSpans(offset, offset, Picture::class.java).isEmpty()) return false
        val element = parsed?.elements?.firstOrNull { offset >= it.start && offset <= it.end && (it.kind == "image" || it.kind == "diagram") } ?: return false
        val source = element.data.getString(3)
        val look = look
        open(if (element.kind == "diagram") ViewerRequest(context.getString(R.string.viewer_diagram), source) { maxSide ->
            val mermaid = element.data.getBoolean(4)
            if (mermaid) Pictures.viewerDiagram(source, look.paper, look.accent, maxSide)
            else if (Pictures.themesSvg(look.svgMode)) Pictures.viewerThemedSvg(source, look.paper, look.ink, look.svgMode, maxSide)
            else Pictures.viewerSvg(source, maxSide) { look.adapt(it, true) }
        } else ViewerRequest(source.substringAfterLast('/')) { maxSide ->
            openAsset(source)?.let { asset ->
                if (asset.mime.contains("svg")) {
                    val text = withContext(Dispatchers.IO) { asset.open().use { it.readBytes().toString(Charsets.UTF_8) } }
                    return@let if (Pictures.themesSvg(look.svgMode)) Pictures.viewerThemedSvg(text, look.paper, look.ink, look.svgMode, maxSide)
                    else Pictures.viewerSvg(text, maxSide) { look.adapt(it, true) }
                }
                when (val content = decodeViewerContent(asset.open, asset.mime, maxSide)) {
                    is ViewerContent.Still -> ViewerContent.Still(withContext(Dispatchers.Default) { look.adapt(content.bitmap, asset.mime.contains("svg")) })
                    else -> content
                }
            }
        })
        return true
    }

    /** The link of a linked picture whose source (link included) holds `offset`. */
    private fun linkedPictureAt(content: CharSequence, offset: Int): String? =
        parsed?.elements?.asSequence()?.filter { it.kind == "image" && offset >= it.start - 1 && offset <= it.end + 2050 }
            ?.firstNotNullOfOrNull { element -> linkAround(content, element.start, element.end)?.takeIf { offset <= it.second + 1 }?.first }

    /** The target of a `[…](target)` wrapping exactly `start..end`, and its `)`. */
    private fun linkAround(content: CharSequence, start: Int, end: Int): Pair<String, Int>? {
        if (start < 1 || content[start - 1] != '[' || end + 2 > content.length) return null
        if (content[end] != ']' || content[end + 1] != '(') return null
        val close = (end + 2 until minOf(content.length, end + 2050)).firstOrNull { content[it] == ')' || content[it] == '\n' } ?: return null
        if (content[close] != ')') return null
        return content.subSequence(end + 2, close).toString().trim().substringBefore(' ').trim('<', '>').takeIf { it.isNotEmpty() }?.let { it to close }
    }

    private val pxPerPt get() = Pictures.mathScale(textSize)
    private val column get() = (width - paddingLeft - paddingRight).coerceAtLeast(1)
    private fun display(element: Element) = element.kind != "formula" || element.data.optBoolean(4)

    /** Whether a picture stands in a box, as Read's: an icon, a web picture's card, a video and a linked picture stand bare. */
    private fun boxed(element: Element): Boolean = when (element.kind) {
        "diagram" -> true
        "image" -> element.data.getString(3).let { !DrawingSizes.isSmall(it) && YouTubeThumbnails.thumbnailId(it) == null } && text?.let { linkAround(it, element.start, element.end) } == null
        else -> false
    }

    /** The box of a [boxed] picture: a photo's hugs it, a drawing's is as wide as the page. */
    private fun boxOf(element: Element) = PictureBox(look.box, look.boxEdge, resources.displayMetrics.density,
        photo = element.kind == "image" && !isDrawing(element.data.getString(3)))

    private fun pictureKey(element: Element): String = when (element.kind) {
        "formula" -> Pictures.mathKey(element.data.getString(3), element.data.getBoolean(4), pxPerPt, look.ink)
        "diagram" -> "live|d|$textSize|${look.dark}|${look.svgMode}|${look.paper}|${look.box}|$column|${element.data.getString(3).hashCode()}"
        "table" -> "live|t|${look.hashCode()}|$column|$textSize|${tableSource(element).hashCode()}"
        else -> "live|i|$assetScope|$textSize|${look.imageMode}|${look.svgMode}|${look.dark}|${look.paper}|${look.box}|$column|${sourceKey(element.data.getString(3))}" +
            // A web picture looks again when a download ends or the setting changes.
            if (WebImages.maybeWeb(element.data.getString(3))) "|w${WebImages.generation.intValue}|$textSize|${look.hashCode()}" else ""
    }

    private fun tableSource(element: Element) = text?.let { it.subSequence(element.start.coerceAtMost(it.length), element.end.coerceAtMost(it.length)).toString() }.orEmpty()

    /** Draws the window's pictures that are not cached yet, formulas in batches. */
    private suspend fun loadPictures() {
        val layout = parsed ?: return
        val visible = visibleRange() ?: window
        // Never drawn anywhere in the window, or dropped from the cache and on screen.
        val pending = layout.elements.filter {
            if (it.kind == "steps" || it.end <= window.first || it.start >= window.last) return@filter false
            val key = pictureKey(it)
            key !in failed && Pictures.cached(key) == null && (key !in sizes || it.end > visible.first && it.start < visible.last)
        }
        if (pending.isEmpty()) { picturesShown = true; return }
        // Each restyle re-lays out every paragraph whose spans change, so
        // pictures are drawn first and restyled in few passes: once for what is
        // on screen, once for the rest of the window.
        val (onScreen, offScreen) = pending.partition { it.end > visible.first && it.start < visible.last }
        for (group in listOf(onScreen, offScreen)) {
            val formulas = group.filter { it.kind == "formula" }
            if (formulas.isNotEmpty()) Pictures.formulas(formulas.map { it.data.getString(3) to it.data.getBoolean(4) }, pxPerPt, look.ink)
                .forEachIndexed { index, drawn -> if (drawn != null) remember(pictureKey(formulas[index]), drawn) }
            group.filter { it.kind != "formula" && it.kind != "steps" }.forEach { element -> drawElement(element) }
            if (group.isNotEmpty()) restyle(force = true)
            picturesShown = true
        }
    }

    /** Draws one picture, table or diagram off the main thread and caches it. */
    private suspend fun drawElement(element: Element) {
        if (element.kind == "image") element.data.getString(3).takeIf(::isDrawing)?.let { source ->
            val size = withContext(Dispatchers.IO) { runCatching { openAsset(source)?.let { drawingSize(it) } }.getOrNull() }
            if (size != null) DrawingSizes.remember(source, size.first < 120f || size.second < 60f)
        }
        // A web picture not downloaded yet is a card of its own.
        if (element.kind == "image") element.data.getString(3).takeIf { !isDrawing(it) && WebImages.maybeWeb(it) }?.let { source ->
            DrawingSizes.remember(source, withContext(Dispatchers.IO) { runCatching { WebImages.state(context, source) }.getOrNull() } is WebImages.State.Card)
        }
        // A boxed drawing is drawn at the size it shows, on the box's colour.
        val boxed = boxed(element)
        val look = if (boxed) look.copy(paper = look.box) else look
        val column = if (boxed) (column - 2 * boxOf(element).side).toInt().coerceAtLeast(1) else column
        val textSize = textSize; val density = resources.displayMetrics.density; val pxPerPt = pxPerPt
        // The editor's text is read here, on the main thread; only drawing moves off it.
        val table = if (element.kind == "table") tableSource(element) else null
        val face = typeface ?: Typeface.DEFAULT
        // Labelled diagrams are matched to this text size (CSS px), as in Read and the PDF.
        val body = textSize / density
        val failedText = context.getString(R.string.web_image_failed)
        val drawn = withContext(Dispatchers.Default) { runCatching {
                val web = if (element.kind == "image") WebImages.state(context, element.data.getString(3)) else null
                if (web is WebImages.State.Card) {
                    WebImages.card(web.url, element.data.optString(4), web.failed, failedText, column, textSize, density,
                        look.surface, look.ink, look.faint, face)?.let { Drawn(it, 0f) }
                }
                else if (table != null) {
                    val source = table
                    val tex = tableFormulas(source)
                    val maths = tex.zip(Pictures.formulas(tex.map { it to false }, pxPerPt, look.ink)).mapNotNull { (t, d) -> d?.let { t to it } }.toMap()
                    drawTable(source, column, textSize, look, density, maths)
                }
                // Mermaid in the theme's colours, shown as drawn (as Read and GTK).
                else if (element.kind == "diagram" && element.data.getBoolean(4)) Pictures.mermaid(element.data.getString(3), look.paper, look.accent, column, body = body)
                else if (element.kind == "diagram" && Pictures.themesSvg(look.svgMode))
                    Pictures.themedVector(element.data.getString(3), look.paper, look.ink, look.svgMode, column, body = body)
                else if (element.kind == "diagram") Pictures.vector(element.data.getString(3), false, vectorDark(false, look.dark, look.svgMode), column, body = body)
                    ?.let { Drawn(look.adapt(it.bitmap, true), it.baseline) }
                else if (element.kind == "image" && YouTubeThumbnails.thumbnailId(element.data.getString(3)) != null) {
                    // A YouTube card, as Read draws it: 16:9 up to the shared cap, the best thumbnail, a play badge.
                    val id = YouTubeThumbnails.thumbnailId(element.data.getString(3))!!
                    val width = minOf(column, (YouTubeThumbnails.maxWidth * textSize / 16f).toInt())
                    val thumb = YouTubeThumbnails.load(context, id, width)
                    Drawn(YouTubeThumbnails.card(thumb?.bitmap, width, density, look.surface), 0f)
                }
                else openAsset(element.data.getString(3))?.let { asset ->
                    val svg = asset.mime.contains("svg")
                    if (svg && Pictures.themesSvg(look.svgMode)) Pictures.themedImage(look.paper, look.ink, look.svgMode, column, asset.open, body = body)
                        ?.let { Drawn(cssPixels(it.bitmap, true, column, density), it.baseline) }
                    else Pictures.image(asset.fingerprint, column, svg, body, asset.open)
                        ?.let { Drawn(cssPixels(look.adapt(it.bitmap, svg), svg, column, density), it.baseline) }
                }
            }.getOrNull() }
        if (drawn == null) { failed += pictureKey(element); return }
        if (boxed && boxOf(element).photo && !photoBoxed(drawn.bitmap.width / density, drawn.bitmap.height / density))
            DrawingSizes.remember(element.data.getString(3), true)
        Pictures.store(pictureKey(element), drawn)
        remember(pictureKey(element), drawn)
    }

    /**
     * A raster picture's pixels are CSS pixels, as Read lays them out: a
     * small one grows by the density, never past the column. A copy, so the
     * shared decode stays as it is.
     */
    private fun cssPixels(bitmap: android.graphics.Bitmap, svg: Boolean, column: Int, density: Float): android.graphics.Bitmap {
        if (svg || bitmap.width <= 0) return bitmap
        val target = minOf(column, (bitmap.width * density).toInt())
        if (target <= bitmap.width) return bitmap
        return android.graphics.Bitmap.createScaledBitmap(bitmap, target, (bitmap.height.toLong() * target / bitmap.width).toInt().coerceAtLeast(1), true)
    }

    private class PropertiesTitle(val label: String, val look: LiveLook) : ReplacementSpan(), LiveMark {
        override val key = "properties:$label:$look"

        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
            TextPaint(paint).apply { typeface = Typeface.DEFAULT_BOLD }.measureText(label).toInt() + 1

        override fun draw(canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float,
            top: Int, y: Int, bottom: Int, paint: Paint) {
            canvas.drawText(label, x, y.toFloat(), TextPaint(paint).apply {
                typeface = Typeface.DEFAULT_BOLD
                color = look.ink
            })
        }
    }

    /** A picture's description where it could not be drawn. */
    private class AltText(val alt: String, val look: LiveLook) : ReplacementSpan(), LiveMark, Tall {
        override val key = "alt$alt${look.faint}"
        private fun faint(paint: Paint) = TextPaint(paint).apply { textSize *= 0.9f; color = look.faint; isUnderlineText = false }
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
            if (startsAt(text, start)) kotlin.math.ceil(faint(paint).measureText(alt)).toInt() else 0
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
            if (startsAt(text, start)) c.drawText(alt, x, y.toFloat(), faint(paint))
        }
    }

    /** Room for a step card laid over the editor. */
    private class DeckSpace(val id: String, val height: Int, val width: Int, val above: Int = 0, val below: Int = 0) : ReplacementSpan(), LiveMark, Tall {
        override val key = "dk$id:$height:$width:$above:$below"
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
            fm?.apply { ascent = -height - above; top = ascent; descent = below; bottom = below }
            return width
        }
        override fun draw(canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) = Unit
    }

    /**
     * A step deck while the caret is elsewhere: Read's card in the body
     * face (the fence's monospace paint is not used): the deck's title and
     * its counter pill, the first step's kicker and its title.
     */
    private class StepPreview(val title: String, val counter: String, val kicker: String, val step: String,
        val face: Typeface?, val width: Int, val look: LiveLook) : ReplacementSpan(), LiveMark, Tall {
        override val key = "step:$title:$counter:$kicker:$step:$width:${look.hashCode()}"

        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
            val height = (paint.textSize * 4.6f).toInt()
            fm?.apply { ascent = -height; top = ascent; descent = 0; bottom = 0 }
            return width
        }

        override fun draw(canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float,
            top: Int, y: Int, bottom: Int, paint: Paint) {
            val em = paint.textSize
            val drawing = TextPaint(paint).apply { typeface = face ?: Typeface.DEFAULT; isAntiAlias = true; letterSpacing = 0f }
            // The card itself is drawn with the other cards (the code card's
            // place); this is its contents, in the text column.
            val pad = 0f
            // x is past the fence's inset; the column ends at [width].
            val card = android.graphics.RectF(x, top.toFloat() + em * 0.1f, width.toFloat(), bottom.toFloat())
            drawing.style = Paint.Style.FILL
            // Heading row: the deck's title, the counter pill at the right.
            drawing.textSize = em * 0.82f
            drawing.typeface = Faces.styled(face ?: Typeface.DEFAULT, Typeface.BOLD)
            val pillText = counter
            val pillWidth = drawing.measureText(pillText) + em * 1.1f
            val pillHeight = em * 1.5f
            val rowMiddle = card.top + pad + pillHeight / 2
            val pill = android.graphics.RectF(card.right - pad - pillWidth, rowMiddle - pillHeight / 2, card.right - pad, rowMiddle + pillHeight / 2)
            drawing.color = (look.accent and 0x00ffffff) or (0x24 shl 24)
            canvas.drawRoundRect(pill, pillHeight / 2, pillHeight / 2, drawing)
            drawing.color = look.accent
            val baseline = rowMiddle - (drawing.descent() + drawing.ascent()) / 2
            canvas.drawText(pillText, pill.left + em * 0.55f, baseline, drawing)
            drawing.color = look.faint
            val room = (pill.left - card.left - 2 * pad).coerceAtLeast(0f)
            canvas.drawText(android.text.TextUtils.ellipsize(title, drawing, room, android.text.TextUtils.TruncateAt.END).toString(),
                card.left + pad, baseline, drawing)
            // The first step: its kicker in the accent, then its title.
            drawing.color = look.accent
            drawing.textSize = em * 0.78f
            drawing.letterSpacing = 0.14f
            val kickerLine = rowMiddle + pillHeight / 2 + em * 1.25f
            canvas.drawText(kicker, card.left + pad, kickerLine, drawing)
            drawing.letterSpacing = 0f
            drawing.color = look.ink
            drawing.textSize = em * 1.2f
            val inner = (card.width() - 2 * pad).coerceAtLeast(0f)
            canvas.drawText(android.text.TextUtils.ellipsize(step, drawing, inner, android.text.TextUtils.TruncateAt.END).toString(),
                card.left + pad, kickerLine + em * 1.55f, drawing)
        }
    }

    /** One class for character styles keeps the span count low. */
    /** Markdown marks in Source: shown, in the theme's faint ink. */
    /** A task's `[ ] ` drawn as the shared box (TaskBoxGeometry): hollow, or filled with a check. */
    private class TaskMark(val checked: Boolean, val look: LiveLook) : ReplacementSpan(), LiveMark {
        override val key = "tk$checked${look.hashCode()}"
        override fun getSize(paint: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
            kotlin.math.ceil(TaskBoxGeometry.column(paint.textSize)).toInt()
        override fun draw(c: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
            val em = paint.textSize
            val g = TaskBoxGeometry
            val size = g.size(em); val radius = g.radius(em)
            val middle = y - g.CENTRE * em
            val box = android.graphics.RectF(x, middle - size / 2, x + size, middle + size / 2)
            val color = paint.color; val style = paint.style; val stroke = paint.strokeWidth; val cap = paint.strokeCap; val join = paint.strokeJoin
            val aa = paint.isAntiAlias
            paint.isAntiAlias = true
            if (checked) {
                paint.style = Paint.Style.FILL; paint.color = look.accent
                c.drawRoundRect(box, radius, radius, paint)
                paint.style = Paint.Style.STROKE; paint.color = look.paper; paint.strokeWidth = g.checkStroke(em)
                paint.strokeCap = Paint.Cap.ROUND; paint.strokeJoin = Paint.Join.ROUND
                val k = g.CHECK
                val path = android.graphics.Path().apply {
                    moveTo(box.left + k[0] * size, box.top + k[1] * size)
                    lineTo(box.left + k[2] * size, box.top + k[3] * size)
                    lineTo(box.left + k[4] * size, box.top + k[5] * size)
                }
                c.drawPath(path, paint)
            } else {
                val border = g.border(em)
                paint.style = Paint.Style.STROKE; paint.color = look.accent; paint.strokeWidth = border
                box.inset(border / 2, border / 2)
                c.drawRoundRect(box, radius, radius, paint)
            }
            paint.color = color; paint.style = style; paint.strokeWidth = stroke; paint.strokeCap = cap; paint.strokeJoin = join; paint.isAntiAlias = aa
        }
    }

    private class Faint(val color: Int, val underline: Boolean = false) : android.text.style.CharacterStyle(), LiveMark {
        override val key = "f$color$underline"
        override fun updateDrawState(paint: TextPaint) { paint.color = color; if (underline) paint.isUnderlineText = true }
    }

    /**
     * Source's styles change only how text is drawn, never its measure: in a
     * monospaced face bold and italic keep every advance, and Source keeps
     * one size. Not being metric-affecting, adding or removing one only
     * redraws; a metric span made Android re-lay out its paragraph for every
     * span changed, which was most of the main thread while scrolling.
     */
    private class SourceStyle(val kind: String, val level: Int, val look: LiveLook) : android.text.style.CharacterStyle(), LiveMark {
        override val key = "c$kind$level${look.hashCode()}"
        override fun updateDrawState(paint: TextPaint) {
            val face = paint.typeface ?: Typeface.MONOSPACE
            val ink = sourceInk(look.dark)
            when (kind) {
                "heading" -> { paint.typeface = Faces.styled(face, Typeface.BOLD); paint.color = ink.heading ?: look.accent }
                "bold", "calloutTitle" -> paint.typeface = Faces.styled(face, if (face.isItalic) Typeface.BOLD_ITALIC else Typeface.BOLD)
                "italic" -> paint.typeface = Faces.styled(face, if (face.isBold) Typeface.BOLD_ITALIC else Typeface.ITALIC)
                "strike" -> paint.isStrikeThruText = true
                "highlight" -> paint.bgColor = highlightWash(look.dark)
                "link" -> { paint.color = ink.link; paint.isUnderlineText = true }
                "math" -> paint.color = if (level == 1) ink.command else ink.math
                "code" -> paint.color = ink.code
                "properties" -> paint.color = ink.marker
            }
            if (kind == "calloutTitle") paint.color = look.accent
        }
    }

    /** Read's code colours on Live's fenced code. Colour only, so it never re-lays out. */
    private class CodeToken(val kind: Int, val look: LiveLook) : android.text.style.CharacterStyle(), LiveMark {
        override val key = "k$kind${look.hashCode()}"
        override fun updateDrawState(paint: TextPaint) {
            paint.color = look.theme.syntax[kind]
            if (kind == TOKEN_COMMENT) paint.textSkewX = -0.2f
        }
    }

    private class Style(val kind: String, val level: Int, val look: LiveLook, val source: Boolean = false) : MetricAffectingSpan(), LiveMark {
        override val key = "s$kind$level$source${look.hashCode()}"
        override fun updateMeasureState(paint: TextPaint) = style(paint)
        override fun updateDrawState(paint: TextPaint) {
            style(paint)
            when (kind) {
                "heading" -> if (source) paint.color = look.accent else look.theme.heading?.let { paint.color = it }
                "code" -> if (!source && level == 0) paint.color = look.theme.codeText
                "link" -> { paint.color = look.theme.link; paint.isUnderlineText = true }
                "highlight" -> paint.bgColor = highlightWash(look.dark)
                "math", "calloutTitle" -> paint.color = look.accent
                // Inline code's tint is drawn in onDraw, as tall as the text
                // only (a background colour fills the line and card padding).
                "properties" -> paint.color = look.faint
            }
        }
        private fun style(paint: TextPaint) {
            // Faces come from caches: measuring calls this for every styled run,
            // and creating a face per run is what made the Mac editor crawl.
            when (kind) {
                "heading" -> {
                    // Source keeps one size, so the text stays aligned to type in.
                    if (!source) {
                        val scale = floatArrayOf(2f, 1.5f, 1.17f, 1f, 0.83f, 0.67f)[(level - 1).coerceIn(0, 5)]
                        paint.textSize *= scale
                        // Read's letter spacing is one size, not one share of the text's.
                        paint.letterSpacing /= scale
                    }
                    // Read's weights: ExtraBold for a title, Bold below it.
                    paint.typeface = if (source) Faces.styled(paint.typeface ?: Typeface.MONOSPACE, Typeface.BOLD) else if (level == 1) EXTRA_BOLD else BOLD
                }
                "bold", "calloutTitle" -> paint.typeface = if (source) Faces.styled(paint.typeface ?: Typeface.MONOSPACE, if (paint.typeface?.isItalic == true) Typeface.BOLD_ITALIC else Typeface.BOLD)
                    else if (paint.typeface?.isItalic == true) BOLD_ITALIC else BOLD
                "italic" -> paint.typeface = if (source) Faces.styled(paint.typeface ?: Typeface.MONOSPACE, if (paint.typeface?.isBold == true) Typeface.BOLD_ITALIC else Typeface.ITALIC)
                    else if (paint.typeface?.isBold == true) BOLD_ITALIC else ITALIC
                "strike" -> paint.isStrikeThruText = true
                "properties" -> paint.textSize *= 0.88f
                "code", "math" -> paint.typeface = Typeface.MONOSPACE
            }
        }
    }

    /** A list number, in the marker column (wider numbers push the text along). */
    private class Number(val label: String, val column: Int) : ReplacementSpan(), LiveMark {
        override val key = "n$label:$column"
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
            maxOf(column.toFloat(), paint.measureText(label) + paint.textSize * 0.3f).toInt()
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) =
            c.drawText(label, x, y.toFloat(), paint)
    }

    /** List nesting and quote bars; bullets come from the Markdown marker itself. */
    private class Indent(val depth: Int, val margin: Int, val look: LiveLook, val bar: Boolean = false, val bullet: Boolean = false,
                         val rest: Int = margin, val column: Int = 0,
                         /** Room kept free at the far side: Read's padding inside a card. */
                         val end: Int = 0) : LeadingMarginSpan, LiveMark {
        override val key = "i$depth$margin:$rest$bar$bullet$end${look.hashCode()}"
        // Only the start can be indented: the far side's room shortens the
        // lines while they are broken, and is not there when they are drawn.
        override fun getLeadingMargin(first: Boolean) = (if (first) margin else rest) + if (Reflowing.depth > 0) end else 0
        override fun drawLeadingMargin(c: Canvas, p: Paint, x: Int, dir: Int, top: Int, baseline: Int, bottom: Int,
                                       text: CharSequence, start: Int, end: Int, first: Boolean, layout: Layout?) {
            val color = p.color
            // [x] is the paragraph's leading edge: the right edge when [dir] is -1 (RTL).
            if (bar) {
                p.color = look.accent
                val edge = x + dir * margin * 0.22f
                c.drawRect(minOf(x.toFloat(), edge), top.toFloat(), maxOf(x.toFloat(), edge), bottom.toFloat(), p)
            } else if (bullet && first && text is Spanned && text.getSpans(start, minOf(end, start + depth * 4 + 2), Hidden::class.java).isNotEmpty()) {
                // The "- " marker is hidden here, so Read's bullet for this
                // depth (dot, ring, square) is drawn in its column.
                val style = p.style; val width = p.strokeWidth; val aa = p.isAntiAlias
                p.isAntiAlias = true
                p.color = look.ink
                val cx = x + dir * (margin - column + p.textSize * 0.22f)
                val cy = baseline - p.textSize * 0.3f
                val r = p.textSize * 0.15f
                when (depth) {
                    1 -> { p.style = Paint.Style.FILL; c.drawCircle(cx, cy, r, p) }
                    2 -> { p.style = Paint.Style.STROKE; p.strokeWidth = p.textSize * 0.07f; c.drawCircle(cx, cy, r, p) }
                    else -> { p.style = Paint.Style.FILL; c.drawRect(cx - r, cy - r, cx + r, cy + r, p) }
                }
                p.style = style; p.strokeWidth = width; p.isAntiAlias = aa
            }
            p.color = color
        }
    }

    /**
     * Callout and properties boxes: one tinted card behind their lines,
     * rounded at its first and last line and outlined in a faint `edge`.
     */
    private class Tint(val color: Int, val edge: Int, val from: Int, val to: Int, val density: Float) : LineBackgroundSpan, LiveMark {
        override val key = "t$color:$edge"
        override fun drawBackground(c: Canvas, p: Paint, left: Int, right: Int, top: Int, baseline: Int, bottom: Int,
                                    text: CharSequence, start: Int, end: Int, line: Int) {
            val previous = p.color; val style = p.style; val stroke = p.strokeWidth
            val radius = 12 * density
            // The card runs past this line where it continues, clipped to the
            // line, so only its true first and last lines are rounded.
            val rect = android.graphics.RectF(left.toFloat() + density, if (start <= from) top + density else top - 3 * radius,
                right.toFloat() - density, if (end >= to) bottom - density else bottom + 3 * radius)
            // A callout's left side is its accent bar, straight as on GTK.
            val side = if (edge != 0) 0f else radius
            val card = android.graphics.Path().apply {
                addRoundRect(rect, floatArrayOf(side, side, radius, radius, radius, radius, side, side), android.graphics.Path.Direction.CW)
            }
            c.save()
            c.clipRect(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat())
            p.style = Paint.Style.FILL; p.color = color
            c.drawPath(card, p)
            if (edge != 0) {
                p.style = Paint.Style.STROKE; p.strokeWidth = density
                p.color = (edge and 0x00ffffff) or (0x59 shl 24)
                c.drawPath(card, p)
            }
            c.restore()
            p.color = previous; p.style = style; p.strokeWidth = stroke
        }
    }

    /** A callout's kind marker, drawn as Read's icon for its type (bulb, triangle…). */
    private class CalloutIcon(val color: Int, val kind: String, val name: String?, val width: Int,
                              val drop: (Int) -> Float) : ReplacementSpan(), LiveMark {
        override val key = "ci$color$kind$name$width"
        // Style spans inside the marker split Android's text run; only its first
        // piece measures and draws.
        private fun first(text: CharSequence?, start: Int) = text !is Spanned || text.getSpanStart(this) == start
        override fun getSize(p: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
            if (!first(text, start)) 0 else width + (name?.let { p.measureText(it).toInt() + 2 } ?: 0)
        override fun draw(c: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
            if (!first(text, start)) return
            val previous = p.color; val style = p.style; val bold = p.isFakeBoldText
            val side = p.textSize * 1.15f
            // Centred on the title, however many lines it takes.
            val cy = y - p.textSize * 0.36f + drop((text as? Spanned)?.getSpanStart(this) ?: start)
            p.color = color; p.style = Paint.Style.FILL
            name?.let { p.isFakeBoldText = true; c.drawText(it, x + width, y.toFloat(), p) }
            c.save()
            c.translate(x, cy - side / 2f)
            c.scale(side / 24f, side / 24f)
            c.drawPath(calloutIconPath(kind), p)
            c.restore()
            p.color = previous; p.style = style; p.isFakeBoldText = bold
        }
    }

    /** A callout or quote card's padding: extra height on its first and last lines. */
    private class CardPad(val top: Int, val bottom: Int, val tight: Int = 0) : LineHeightSpan, LiveMark {
        override val key = "cp$top:$bottom:$tight"
        private val natural = IntArray(4)
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            val spanned = text as? android.text.Spanned ?: return
            CardPadding.apply(start, end, spanned.getSpanStart(this), spanned.getSpanEnd(this), top, bottom, fm, natural, tight)
        }
    }

    /** Empty lines between blocks are half height, as the reader's margins. */
    private class Blank : LineHeightSpan, LiveMark {
        override val key = "b"
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            fm.descent = fm.ascent + (fm.descent - fm.ascent) / 2
            fm.bottom = fm.descent
        }
    }

    /** A thematic break drawn as a hairline when the caret is elsewhere. */
    private class Rule(val look: LiveLook) : ReplacementSpan(), LiveMark {
        override val key = "r${look.hashCode()}"
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?) = 0
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
            val previous = paint.color
            // Read's divider.
            paint.color = (look.ink and 0x00ffffff) or (0xb8 shl 24)
            c.drawRect(x, (top + bottom) / 2f, c.width.toFloat(), (top + bottom) / 2f + 2f, paint)
            paint.color = previous
        }
    }

    /** Markdown syntax away from the caret; [fold] also collapses the line. */
    private class Hidden(val fold: Boolean = false, val extra: Int = 0) : ReplacementSpan(), LineHeightSpan, LiveMark {
        override val key = if (fold) "hf$extra" else "h"
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?) = 0
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) = Unit
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            // The layout still adds the line spacing extra below each line; take it back.
            if (fold) { fm.ascent = 0; fm.descent = -extra; fm.top = 0; fm.bottom = -extra }
        }
    }

    /** A blank line inside folded source: there is no text to replace. */
    private class Fold(val extra: Int) : LineHeightSpan, LiveMark {
        override val key = "fb$extra"
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            fm.ascent = 0; fm.descent = -extra; fm.top = 0; fm.bottom = -extra
        }
    }

    /** Marks a span drawn in place of several source lines. */
    private interface Tall

    /** A formula, picture or diagram over its source: inline maths sits on the
     *  baseline; display pictures are centred and fitted to the column. */
    private class Picture(val drawn: Sized, val display: Boolean, val column: Int, val room: Int, val missing: () -> Unit,
                          val box: PictureBox? = null) : ReplacementSpan(), LiveMark, Tall {
        private val side = box?.side ?: 0f
        private val rim = box?.rim ?: 0f
        private val scale = if (display) minOf(1f, (column - 2 * side).coerceAtLeast(1f) / drawn.width, (room - 2 * rim).coerceAtLeast(1f) / drawn.height) else 1f
        override val key = "p${drawn.key}$display$column $scale $box"
        private val height = (drawn.height * scale + 2 * rim).toInt()
        // Style spans inside the source split Android's text run; only the
        // piece where the picture starts measures and draws it.
        private fun first(text: CharSequence, start: Int) = text !is Spanned || text.getSpanStart(this) == start
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
            if (!first(text, start)) return 0
            if (fm != null) {
                val above = if (display) height else drawn.baseline.toInt()
                fm.ascent = minOf(fm.ascent, -above)
                fm.top = fm.ascent
                fm.descent = maxOf(fm.descent, height - above)
                fm.bottom = fm.descent
            }
            return if (display) column else drawn.width
        }
        override fun draw(c: Canvas, text: CharSequence, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
            if (!first(text, start)) return
            val bitmap = Pictures.cached(drawn.key)?.bitmap ?: return missing()
            if (!display) return c.drawBitmap(bitmap, x, y - drawn.baseline, null)
            val width = drawn.width * scale
            val left = x + (column - width) / 2
            if (box?.photo == true) box.draw(c, left - side, (y - height).toFloat(), left + width + side, y.toFloat())
            else box?.draw(c, x, (y - height).toFloat(), x + column, y.toFloat())
            val place = RectF(left, y - height + rim, left + width, y - rim)
            if (box?.photo == true) {
                // Rounded inside its box, as in Read.
                c.save()
                c.clipPath(android.graphics.Path().apply { addRoundRect(place, 8 * box.density, 8 * box.density, android.graphics.Path.Direction.CW) })
                c.drawBitmap(bitmap, null, place, paint)
                c.restore()
            } else c.drawBitmap(bitmap, null, place, paint)
        }
    }

    /** The box a picture sits in: Read's 16 dp corners, 16 by 14 dp of room (a [photo]'s less) and 4 dp above and below. */
    private data class PictureBox(val fill: Int, val edge: Int, val density: Float, val photo: Boolean) {
        val side get() = (if (photo) PHOTO_ROOM else 16f) * density
        val rim get() = (if (photo) PHOTO_ROOM + 4 else 18f) * density
        fun draw(c: Canvas, left: Float, top: Float, right: Float, bottom: Float) {
            val half = density / 2
            val bounds = RectF(left + half, top + 4 * density + half, right - half, bottom - 4 * density - half)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = fill }
            c.drawRoundRect(bounds, 16 * density, 16 * density, paint)
            paint.style = Paint.Style.STROKE; paint.strokeWidth = density; paint.color = edge
            c.drawRoundRect(bounds, 16 * density, 16 * density, paint)
        }
    }

    /** Live writes in the reading font; Source stays monospaced. */
    fun useReadingFont(face: Typeface) {
        if (sourceMode || typeface === face) return
        setBase(face)
        typeface = face
        restyle(force = true)
    }

    companion object {
        /**
         * Shapes the words of [text] off the main thread. Android keeps shaped
         * words by face and size for the whole app, so an editor laying the
         * same text out finds them ready.
         */
        suspend fun warm(text: String, face: Typeface, size: Float, tracking: Float) = withContext(Dispatchers.Default) {
            val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { typeface = face; textSize = size; letterSpacing = tracking }
            var at = 0
            while (at < text.length) {
                val end = text.indexOf('\n', at).let { if (it < 0) text.length else it }
                if (end > at) paint.measureText(text, at, end)
                at = end + 1
            }
        }

        /** Works out Live's layout for [source] off the main thread, ready for the switch. */
        suspend fun prefetch(source: String) {
            if (source.length < 4_000 || LiveLayouts.get(source) != null) return
            withContext(Dispatchers.Default) {
                runCatching { parseStatic(JSONObject(NativeRender.live(source))) }.getOrNull()?.let { LiveLayouts.put(source, it) }
            }
        }
        private fun parseStatic(layout: JSONObject): Parsed {
            val styles = ArrayList<Item>()
            val markers = ArrayList<Item>()
            fun items(name: String, into: (Item) -> Unit) {
                val list = layout.getJSONArray(name)
                for (index in 0 until list.length()) {
                    val item = list.getJSONArray(index)
                    if (item.getInt(0) < item.getInt(1)) into(Item(item.getInt(0), item.getInt(1), item.getString(2), item.optInt(3), item.optInt(4)))
                }
            }
            items("spans") { if (it.kind == "marker") markers += it else styles += it }
            // Highlight marks come after the parser's; the marker walk reads in text order.
            markers.sortBy { it.start }
            items("decorations") { if (it.kind == "rule" || it.kind == "callout" || it.kind == "quoteCard" || it.kind == "headingRule") styles += it }
            val list = layout.getJSONArray("elements")
            val elements = ArrayList<Element>(list.length())
            for (index in 0 until list.length()) {
                val item = list.getJSONArray(index)
                val whole = Element(item.getInt(0), item.getInt(1), item.getString(2), item)
                val tex = if (whole.kind == "formula" && !item.optBoolean(4)) item.getString(3) else ""
                val mark = (whole.end - whole.start - tex.length) / 2
                val parts = if (tex.isNotEmpty() && (mark == 1 || mark == 2)) formulaPieces(tex) else emptyList()
                if (parts.size < 2) { elements += whole; continue }
                // A long one breaks onto lines where Read's does: each part stands over its own source.
                var from = whole.start
                parts.forEachIndexed { at, (piece, end) ->
                    val to = if (at == parts.lastIndex) whole.end else whole.start + mark + end
                    elements += Element(from, to, "formula", JSONArray(listOf(from, to, "formula", piece, false)))
                    from = to
                }
            }
            return Parsed(styles, markers, elements)
        }
        /** Characters with pictures beyond each edge of the screen. */
        const val MARGIN = 6_000
        /** Changes closer than this re-lay out together (one paragraph or so). */
        const val CLUSTER_GAP = 400
        /** Span changes applied per frame while a scroll styles a new stretch. */
        const val SCROLL_CHUNK = 60
        private val FOOTNOTE = Regex("\\[\\^[^\\]\\s]+\\]")
        /** Characters beyond the screen within which a card gets its view. */
        const val DECK_AHEAD = 1_500
        private val INLINE_STYLES = setOf("bold", "italic", "strike", "highlight", "code", "math", "link")
        /** What Source colours; the rest (indents, rules, pictures) belongs to Live. */
        /** How far a callout card reaches past the text column, and its text's inset (dp). */
        const val CARD_OUT = 0f
        /** Read's padding between a card's text and its right edge (dp). */
        const val CARD_ROOM = 16f
        const val CARD_INSET = 14f
        /** Read's inset for a callout's or quote's text (dp). */
        const val CALLOUT_INSET = 20f
        /** Fences Read draws as a bare picture, with no card around it. */
        private val CARDLESS_FENCES = setOf("mermaid", "svg", "reze-tree", "reze-diagram")
        /** Read's callout padding (12 dp above the title, 14 dp plus 0.3 em below). */
        fun cardPadTop(density: Float): Int = (12 * density).toInt()
        fun cardPadBottom(density: Float, textSize: Float): Int = (14 * density + 0.3f * textSize).toInt()
        val SOURCE_STYLES = setOf("heading", "bold", "italic", "strike", "highlight", "code", "math", "link", "calloutTitle", "properties")
        // Measuring calls style spans constantly; create each face once.
        var BOLD: Typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD); private set
        var EXTRA_BOLD: Typeface = BOLD; private set
        var ITALIC: Typeface = Typeface.create(Typeface.DEFAULT, Typeface.ITALIC); private set
        var BOLD_ITALIC: Typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD_ITALIC); private set
        private var base: Typeface = Typeface.DEFAULT
        private fun setBase(face: Typeface) {
            if (face === base) return
            base = face
            val weights = weighted[face]
            if (weights != null) {
                // A variable face (Manrope): real 700 and 800 instances, as Read asks for.
                BOLD = weights(700); EXTRA_BOLD = weights(800)
                ITALIC = slanted[face]?.invoke(400) ?: Typeface.create(face, Typeface.ITALIC)
                BOLD_ITALIC = slanted[face]?.invoke(700) ?: Typeface.create(BOLD, Typeface.ITALIC)
            } else {
                BOLD = Typeface.create(face, Typeface.BOLD); EXTRA_BOLD = BOLD
                ITALIC = Typeface.create(face, Typeface.ITALIC)
                BOLD_ITALIC = Typeface.create(face, Typeface.BOLD_ITALIC)
            }
        }
        /** Variable reading faces, by their regular instance: a face at any weight. */
        private val weighted = java.util.IdentityHashMap<Typeface, (Int) -> Typeface>()
        /** The drawn italics of those that have them. */
        private val slanted = java.util.IdentityHashMap<Typeface, (Int) -> Typeface>()
        private val faces = HashMap<String, Typeface>()
        /** The Android face for the reading font setting (Manrope by default), as Read uses. */
        fun readingTypeface(context: android.content.Context, font: String, imported: (String) -> FontFiles?): Typeface = faces.getOrPut(font) {
            when (font) {
                // Manrope is one variable file whose default instance is ExtraLight
                // (wght 200); Read sets 400 and 700, so Live must too, or it looks thin.
                "Manrope", "sans", "" -> Faces.variable(context, dev.agichaos.reze.R.font.manrope)?.let { make ->
                    make(400).also { regular -> weighted[regular] = { weight -> Faces.cached("manrope$weight") { make(weight) } } }
                } ?: androidx.core.content.res.ResourcesCompat.getFont(context, dev.agichaos.reze.R.font.manrope)
                "mono" -> androidx.core.content.res.ResourcesCompat.getFont(context, dev.agichaos.reze.R.font.jetbrains_mono)
                "serif" -> Typeface.SERIF
                "roboto", "noto" -> Typeface.SANS_SERIF
                "system" -> Typeface.DEFAULT
                else -> imported(font)?.let { files ->
                    fun variable(file: java.io.File): ((Int) -> Typeface)? = fontWeights(file)?.let { weights ->
                        val make = Faces.variable(Typeface.createFromFile(file));
                        { weight -> Faces.cached("${file.name}$weight") { make(weight.coerceIn(weights)) } }
                    }
                    runCatching {
                        val make = variable(files.upright) ?: return@runCatching Typeface.createFromFile(files.upright)
                        make(400).also { regular ->
                            weighted[regular] = make
                            files.italic?.let(::variable)?.let { slanted[regular] = it }
                        }
                    }.getOrNull()
                }
            } ?: Typeface.DEFAULT
        }
    }
}

/** The last note's Live layout, keyed by its exact text (one entry). */
internal object LiveLayouts {
    @Volatile private var entry: Pair<String, Any>? = null
    fun get(source: String): Any? = entry?.takeIf { it.first == source }?.second
    fun put(source: String, layout: Any) { entry = source to layout }
}

/** Typefaces made once and reused: never one per measured run. */
internal object Faces {
    private val made = java.util.concurrent.ConcurrentHashMap<String, Typeface>()
    private val styledFaces = java.util.IdentityHashMap<Typeface, Array<Typeface?>>()

    fun cached(key: String, make: () -> Typeface): Typeface = made.getOrPut(key, make)

    /** [face] in [style] (Typeface.BOLD, ITALIC or BOLD_ITALIC), from a cache. */
    fun styled(face: Typeface, style: Int): Typeface = synchronized(styledFaces) {
        val slots = styledFaces.getOrPut(face) { arrayOfNulls(4) }
        slots[style and 3] ?: Typeface.create(face, style).also { slots[style and 3] = it }
    }

    /**
     * A bundled variable font at a given weight, derived through Paint as
     * Read's Compose text does. Typeface.Builder's instances draw at the
     * file's default weight (Manrope's ExtraLight) on Android 16.
     */
    fun variable(context: android.content.Context, res: Int): ((Int) -> Typeface)? = runCatching {
        variable(context.resources.getFont(res))
    }.getOrNull()
    fun variable(file: Typeface): (Int) -> Typeface = { weight ->
        Paint().run { typeface = file; fontVariationSettings = "'wght' $weight"; typeface }
    }
}

/** Fenced code blocks (``` or ~~~), each from its opening line to the end of its closing line. */
internal fun fencedBlocks(text: CharSequence): List<IntRange> {
    if (text.indexOf("```") < 0 && text.indexOf("~~~") < 0) return emptyList()
    val out = ArrayList<IntRange>()
    var lineStart = 0; var open = -1; var fence = ""
    while (lineStart <= text.length) {
        val end = text.indexOf('\n', lineStart).let { if (it < 0) text.length else it }
        var at = lineStart
        while (at < end && (text[at] == ' ' || text[at] == '\t')) at++
        val mark = if (text.startsWith("```", at)) "```" else if (text.startsWith("~~~", at)) "~~~" else ""
        if (mark.isNotEmpty()) {
            if (open < 0) { open = lineStart; fence = mark }
            else if (mark == fence) { out += open until maxOf(open + 1, end); open = -1 }
        }
        if (end >= text.length) break
        lineStart = end + 1
    }
    return out
}

/** Front matter, shown as Read's properties card. */
internal class PropertiesDeck(val properties: List<NoteProperty>)
/** Display maths wider than the page, shown as Read's: full size, scrolling sideways. */
internal class MathDeck(val tex: String)
/** A `<details>` section, shown as Read's folding one. */
internal class DetailsDeck(val markdown: String)

/** `<details>` … `</details>` at the margin and outside code, outermost only. */
internal fun detailsBlocks(text: String): List<IntRange> {
    if (!text.contains("<details")) return emptyList()
    val out = ArrayList<IntRange>()
    val fences = fencedBlocks(text)
    var at = 0; var depth = 0; var start = 0
    while (at < text.length) {
        val end = text.indexOf('\n', at).let { if (it < 0) text.length else it }
        if (fences.none { at in it }) {
            if (text.startsWith("<details", at)) { if (depth++ == 0) start = at }
            val closes = text.indexOf("</details>", at)
            if (depth > 0 && closes in at until end && --depth == 0) out += start until end
        }
        at = end + 1
    }
    return out
}

/** A fence's language from its opening line, `reze-` read as `reze-`. */
internal fun fenceLanguage(opening: String): String = opening.trim().trimStart('`', '~').trim()
    .substringBefore(' ').substringBefore('{').lowercase().replace("smd-", "reze-")

/** How a card's padding grows its first and last lines (pure, for tests). */
internal object CardPadding {
    /**
     * [natural] keeps the first line's own ascent and top: the layout hands
     * the next wrapped line of the same paragraph the metrics this one left,
     * so without undoing it every wrapped line of the first paragraph got
     * the top padding too.
     */
    fun apply(lineStart: Int, lineEnd: Int, spanStart: Int, spanEnd: Int, top: Int, bottom: Int, fm: Paint.FontMetricsInt,
              natural: IntArray = IntArray(4), tight: Int = 0) {
        if (spanStart < 0 || spanEnd < spanStart) return
        // [tight] takes the layout's extra leading back off every line (a
        // wrapped heading's lines sit as close as Read's).
        if (tight > 0) {
            if (lineStart <= spanStart || fm.descent != natural[2] - tight) { natural[2] = fm.descent; natural[3] = fm.bottom }
            fm.descent = natural[2] - tight; fm.bottom = natural[3] - tight
        }
        if (lineStart <= spanStart) {
            natural[0] = fm.ascent; natural[1] = fm.top
            fm.ascent -= top; fm.top -= top
        } else {
            if (fm.ascent == natural[0] - top) fm.ascent = natural[0]
            if (fm.top == natural[1] - top) fm.top = natural[1]
        }
        if (lineEnd >= spanEnd) { fm.descent += bottom; fm.bottom += bottom }
    }
}

/**
 * Live's editor with Read's step cards laid over it. A card takes taps and
 * sideways swipes; an up or down drag over it scrolls the note as anywhere
 * else, and a double tap edits its source.
 */
internal class LiveHost(val editor: NativeLiveEditor) : android.widget.FrameLayout(editor.context) {
    private var down: android.view.MotionEvent? = null
    private val slop = android.view.ViewConfiguration.get(context).scaledTouchSlop
    private val taps = android.view.GestureDetector(context, object : android.view.GestureDetector.SimpleOnGestureListener() {
        override fun onDoubleTap(e: android.view.MotionEvent): Boolean { editor.editAt(e.x, e.y); return true }
    })

    init { addView(editor, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)) }

    private fun overCard(x: Float, y: Float) = (1 until childCount).map(::getChildAt).any {
        it.visibility == VISIBLE && x >= it.x && x < it.x + it.width && y >= it.y && y < it.y + it.height
    }

    override fun onInterceptTouchEvent(event: android.view.MotionEvent): Boolean {
        if (event.actionMasked == android.view.MotionEvent.ACTION_DOWN) {
            down?.recycle()
            down = if (overCard(event.x, event.y)) android.view.MotionEvent.obtain(event) else null
        }
        val start = down ?: return false
        taps.onTouchEvent(event)
        if (event.actionMasked != android.view.MotionEvent.ACTION_MOVE) return false
        val dy = kotlin.math.abs(event.y - start.y)
        if (dy <= slop || dy <= kotlin.math.abs(event.x - start.x)) return false
        editor.onTouchEvent(start)
        return true
    }

    override fun onTouchEvent(event: android.view.MotionEvent): Boolean = down != null && editor.onTouchEvent(event)
}
