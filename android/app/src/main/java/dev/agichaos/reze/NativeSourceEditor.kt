package dev.agichaos.reze

import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.rounded.Check

import android.content.Context
import android.graphics.Typeface
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.widget.EditText
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.res.stringResource
import androidx.core.widget.doAfterTextChanged

/** Characters that open an auto-paired pair or Markdown run (see reze_document::editing::type_pair). */
private const val PAIR_OPENERS = "([{\"`$*_~="

/** Android owns IME composition, selection, scrolling and the undo history. */
internal open class NativeSourceEditor(
    context: Context,
    onEdit: (String) -> Unit,
) : EditText(context) {
    private var updating = false

    /**
     * No caret until the person asks for one: a note opens, and a mode is
     * switched into, as something to read. A tap arms it; leaving the editor
     * disarms it. Unarmed, no caret is drawn, keys do nothing and nothing
     * scrolls back to a remembered position.
     */
    var armed = false
        private set

    fun arm() {
        if (armed) return
        armed = true
        isFocusableInTouchMode = true
        isCursorVisible = true
        context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)?.restartInput(this)
        onArmedChanged()
    }

    /**
     * Arms from the formatting pill, before any tap in the note: the caret
     * goes to a line on screen (kept if it is already there), so typing or a
     * format never lands somewhere out of sight.
     */
    fun armFromTools() {
        if (armed) return
        val shown = android.graphics.Rect()
        val lines = layout
        val content = text
        if (lines != null && content != null && getLocalVisibleRect(shown)) {
            val first = lines.getLineForVertical((shown.top - totalPaddingTop).coerceAtLeast(0))
            val last = lines.getLineForVertical((shown.bottom - totalPaddingTop).coerceAtLeast(0))
            val caret = selectionStart.coerceIn(0, content.length)
            if (lines.getLineForOffset(caret) !in first..last) {
                setSelection(lines.getLineStart((first + 1).coerceAtMost(last)).coerceIn(0, content.length))
            }
        }
        arm()
    }

    private fun disarm() {
        if (!armed) return
        armed = false
        isCursorVisible = false
        onArmedChanged()
        // After the focus change now running, which must not be re-entered.
        post { if (!armed) isFocusableInTouchMode = false }
    }

    protected open fun onArmedChanged() = Unit

    /** Back to reading: no caret, no keyboard (Back, or a tap anywhere outside the note). */
    fun endEditing() {
        if (!armed && !isFocused) return
        flushEdit()
        disarm()
        isFocusableInTouchMode = false
        clearFocus()
        hideKeyboard(this)
    }

    override fun onCheckIsTextEditor(): Boolean = armed
    override fun onCreateInputConnection(outAttrs: android.view.inputmethod.EditorInfo): android.view.inputmethod.InputConnection? =
        if (armed) super.onCreateInputConnection(outAttrs)?.let { connection ->
            if (onPasteImage == null) return@let connection
            // A keyboard offers a copied picture, a GIF or a sticker only to a field that says it takes them.
            androidx.core.view.inputmethod.EditorInfoCompat.setContentMimeTypes(outAttrs, arrayOf("image/*"))
            androidx.core.view.inputmethod.InputConnectionCompat.createWrapper(connection, outAttrs,
                androidx.core.view.inputmethod.InputConnectionCompat.OnCommitContentListener { content, flags, _ ->
                    val mime = pictureType(content.contentUri, content.description) ?: return@OnCommitContentListener false
                    if (flags and androidx.core.view.inputmethod.InputConnectionCompat.INPUT_CONTENT_GRANT_READ_URI_PERMISSION != 0 &&
                        runCatching { content.requestPermission() }.isFailure) return@OnCommitContentListener false
                    // Held, with its permission, while the picture is read.
                    committed = content
                    onPasteImage?.invoke(content.contentUri, mime)
                    true
                })
        } else null

    private var committed: androidx.core.view.inputmethod.InputContentInfoCompat? = null

    /** The picture type [uri] is offered as, by its clip, its provider or its name. */
    private fun pictureType(uri: android.net.Uri, description: android.content.ClipDescription?): String? =
        (0 until (description?.mimeTypeCount ?: 0)).map { description!!.getMimeType(it) }.firstOrNull { it.startsWith("image/") }
            ?: MediaStorage.resolveDroppedImageMime(uri.lastPathSegment, runCatching { context.contentResolver.getType(uri) }.getOrNull())

    /** Pastes a picture on the clipboard, if that is what it holds. */
    private fun pastePicture(): Boolean {
        val paste = onPasteImage ?: return false
        val clip = context.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip ?: return false
        for (index in 0 until clip.itemCount) {
            val uri = clip.getItemAt(index).uri ?: continue
            paste(uri, pictureType(uri, clip.description) ?: continue)
            return true
        }
        return false
    }

    override fun performLongClick(): Boolean { arm(); return super.performLongClick() }

    /** Selects [start]..[end] as a double tap does, with its handles and menu; plain setSelection shows neither. */
    protected fun selectWithMenu(start: Int, end: Int) {
        setSelection(start)
        if (end <= start) return
        val range = android.os.Bundle().apply {
            putInt(android.view.accessibility.AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, start)
            putInt(android.view.accessibility.AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, end)
        }
        performAccessibilityAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_SET_SELECTION, range)
        if (selectionStart != start || selectionEnd != end) setSelection(start, end)
    }

    init {
        isFocusableInTouchMode = false
        isCursorVisible = false
        background = null
        gravity = Gravity.TOP or Gravity.START
        setHorizontallyScrolling(false)
        setEditableFactory(QuietShiftText.Factory)
        // High-quality breaking and hyphenation made a 200 KB note take over a
        // second to lay out; simple breaking reads the same for prose.
        // Same value (0) as LineBreaker.BREAK_STRATEGY_SIMPLE, which needs API 29.
        //noinspection WrongConstant
        breakStrategy = android.text.Layout.BREAK_STRATEGY_SIMPLE
        hyphenationFrequency = android.text.Layout.HYPHENATION_FREQUENCY_NONE
        typeface = Typeface.MONOSPACE
        isVerticalScrollBarEnabled = false
        // Each paragraph takes the direction of its first strong character, so
        // Arabic or Hebrew lines run right to left beside English ones; lines
        // of only Markdown syntax or numbers stay left to right.
        textDirection = TEXT_DIRECTION_FIRST_STRONG_LTR
        textAlignment = TEXT_ALIGNMENT_GRAVITY
        // Kinsoku (strict CJK line breaks) is switched on by strictBreaksFor
        // only for notes with CJK text: the strict style makes Android build
        // a new ICU line breaker for every reflow, a fifth of each keystroke.
        // While a long note is still arriving, typing waits (a few frames):
        // an edit then would save the note without its unloaded end.
        filters = filters + android.text.InputFilter { source, start, end, dest, dstart, dend ->
            // Loaded, pasted or put back by undo, a picture's data never reaches the layout as text.
            if (loading != null && !updating) dest.subSequence(dstart, dend) else withEmbeddedData(source, start, end)
        }
    }

    private val settings = context.getSharedPreferences("studio", 0)
    private var spellCheck = false
    private var grammarCheck = false
    /** Settings › Writing › Typewriter scrolling: the caret's line stays mid-screen. */
    private var typewriter = false

    /**
     * Settings › Writing, read again on every bind so a change applies to
     * open notes at once. Spell check turns the keyboard's suggestions and
     * the system spell checker on; off, the keyboard stays literal.
     */
    private fun readWritingSettings(force: Boolean = false) {
        val spell = settings.getBoolean("spellCheck", false)
        if (force || spell != spellCheck) {
            spellCheck = spell
            val start = selectionStart; val end = selectionEnd
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                if (spell) InputType.TYPE_TEXT_FLAG_AUTO_CORRECT else InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            if (!force && start >= 0) setSelection(start.coerceAtMost(length()), end.coerceAtMost(length()))
        }
        val grammar = settings.getBoolean("grammarCheck", false)
        if (force || grammar != grammarCheck) { grammarCheck = grammar; scheduleGrammar() }
        typewriter = settings.getBoolean("typewriterScroll", false)
    }

    private fun centreCaret(offset: Int): Boolean {
        if (!typewriter || !hasFocus() || loading != null || height == 0) return false
        val layout = layout ?: return false
        val line = layout.getLineForOffset(offset.coerceIn(0, length()))
        val middle = totalPaddingTop + (layout.getLineTop(line) + layout.getLineBottom(line)) / 2
        // The band the person sees: below the toolbar's inset (the top
        // padding) and above the keyboard, which covers this view's foot.
        val window = IntArray(2).also { getLocationInWindow(it) }
        val keyboard = rootWindowInsets?.let {
            androidx.core.view.WindowInsetsCompat.toWindowInsetsCompat(it, this)
                .getInsets(androidx.core.view.WindowInsetsCompat.Type.ime() or androidx.core.view.WindowInsetsCompat.Type.navigationBars()).bottom
        } ?: 0
        val shown = minOf(height, rootView.height - keyboard - window[1])
        val centre = (paddingTop + shown) / 2
        // Past the end too, so the last lines also reach the middle: TextView
        // clips its text to the padding, so no bottom inset can make that room.
        val target = (middle - centre).coerceAtLeast(0)
        if (target != scrollY) scrollTo(scrollX, target)
        return true
    }

    override fun bringPointIntoView(offset: Int): Boolean =
        armed && !lifting && (centreCaret(offset) || super.bringPointIntoView(offset))
    override fun bringPointIntoView(offset: Int, requestRectWithoutFocus: Boolean): Boolean =
        armed && !lifting && (centreCaret(offset) || super.bringPointIntoView(offset, requestRectWithoutFocus))

    /**
     * Set while the toolbar hiding or returning resizes this view. A resized
     * TextView scrolls its caret into view before drawing, which threw a
     * reader who had scrolled away from the caret back to it.
     */
    private var lifting = false
    // Without a layout it makes one here, breaking lines.
    override fun onPreDraw(): Boolean = (if (layout == null) Reflowing.during { super.onPreDraw() } else super.onPreDraw()).also { lifting = false }

    // TextView only hears pre-draws while it has a layout pending; these need every frame.
    private val everyFrame = android.view.ViewTreeObserver.OnPreDrawListener { if (!parked) beforeFrame(); true }
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnPreDrawListener(everyFrame)
    }
    protected open fun beforeFrame() = holdAnchor()

    /**
     * Kept behind another mode (see ModePanes): not drawn, not updated, and
     * brought up to date when it is shown again.
     */
    var parked = false
        private set
    fun park() {
        if (parked) return
        endEditing()
        stopGlide()
        parked = true
    }
    /** Shown again: [offset] is the place the other mode was left at. */
    fun unpark(offset: Int?) {
        if (!parked) return
        parked = false
        val layout = layout
        if (offset == null || offset == topOffset()) return
        if (layout != null && loading == null && offset > 0 && offset <= length() && scrollY > 0 &&
            layout.getLineForOffset(offset) == layout.getLineForVertical(scrollY)) return
        initialReadingOffset = offset
        anchorUntil = 0L
    }
    /** Memory is short while [parked]: let go of everything that can be made again. */
    open fun shed() {
        if (!parked || unpublished) return
        inSync = null
        scrollTo(0, 0)
        setQuietly("")
    }

    /** What is on screen can be shown: the text reaches it and it is at its place. */
    open val presentable: Boolean get() = (loading == null || loadedTo >= (initialReadingOffset ?: 0) + AHEAD) &&
        (initialReadingOffset == null || anchorUntil != 0L)

    /** Settings › Writing › Grammar check: the desktop's offline hints, as the system's grammar underline. */
    private val grammarMarks = ArrayList<Pair<android.text.style.SuggestionSpan, GrammarCheck.Issue>>()
    private val grammarPass = Runnable { markGrammar() }
    private fun scheduleGrammar() {
        removeCallbacks(grammarPass)
        postDelayed(grammarPass, 700)
    }
    private fun markGrammar() {
        val editable = text ?: return
        if (loading != null) { scheduleGrammar(); return }
        val wanted = if (grammarCheck && editable.length < 400_000 && GrammarCheck.english(editable)) GrammarCheck.issues(editable) else emptyList()
        // Only the difference: re-marking every hint re-lays out its lines.
        val kept = HashSet<GrammarCheck.Issue>()
        grammarMarks.removeAll { (span, issue) ->
            val start = editable.getSpanStart(span)
            val current = issue.copy(start = start, end = editable.getSpanEnd(span))
            val keep = start >= 0 && current in wanted
            if (keep) kept += current else editable.removeSpan(span)
            !keep
        }
        val flag = if (android.os.Build.VERSION.SDK_INT >= 31) android.text.style.SuggestionSpan.FLAG_GRAMMAR_ERROR
            else android.text.style.SuggestionSpan.FLAG_EASY_CORRECT
        for (issue in wanted) {
            if (issue in kept) continue
            val span = android.text.style.SuggestionSpan(context, arrayOf(issue.fix), flag)
            editable.setSpan(span, issue.start, issue.end, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            grammarMarks += span to issue
        }
    }

    // After the settings' fields above exist (an earlier init block runs first).
    init { readWritingSettings(force = true) }

    /** Lists continue, brackets pair and pastes convert, as in the desktop editor. */
    var smartEditing = true
    /** Pasted YouTube links become thumbnail cards. */
    var youtubeCards = true
    /** LaTeX repairs on pasted text (the reading font's autofix setting). */
    var repairPastes = true
    /** A pasted or shared picture to store with the note and insert at the caret. */
    var onPasteImage: ((android.net.Uri, String) -> Unit)? = null
    /** Typed `/` at a line start or `[[`: the caret offset, for the command and link menus. */
    var onTrigger: ((kind: String, at: Int) -> Unit)? = null
    /** A long-pressed link's target (wikilink, relative note or URL), for the preview card. */
    var onPeekLink: ((String) -> Unit)? = null
    /** A tap on plain reading text in Live (not a link, picture or card). */
    var onPlainTap: (() -> Unit)? = null

    private var touchX = 0f
    private var touchY = 0f
    private var touchTime = 0L
    private var touchMoved = false
    private var peekTarget: String? = null
    private var peeked = false
    private val peek = Runnable {
        val target = peekTarget ?: return@Runnable
        peeked = true
        // Stop the editor's own long press (word selection) under the card.
        val cancel = android.view.MotionEvent.obtain(touchTime, android.os.SystemClock.uptimeMillis(), android.view.MotionEvent.ACTION_CANCEL, touchX, touchY, 0)
        super.onTouchEvent(cancel)
        cancel.recycle()
        cancelLongPress()
        performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS)
        onPeekLink?.invoke(target)
    }

    /** The text offset under a touch, or -1 off the text (past a line's end, below the last line). */
    protected fun offsetAt(x: Float, y: Float): Int {
        val layout = layout ?: return -1
        val localY = y - totalPaddingTop + scrollY
        if (localY < 0 || localY > layout.height) return -1
        val line = layout.getLineForVertical(localY.toInt())
        val localX = x - totalPaddingLeft + scrollX
        if (localX < layout.getLineLeft(line) - 8 || localX > layout.getLineRight(line) + 8) return -1
        return layout.getOffsetForHorizontal(line, localX)
    }

    internal fun linkUnder(x: Float, y: Float): String? {
        val content = text ?: return null
        val offset = offsetAt(x, y).takeIf { it >= 0 } ?: return null
        val start = content.lastIndexOf('\n', (offset - 1).coerceAtLeast(0)).let { if (offset == 0 || it < 0) 0 else it + 1 }
        val end = content.indexOf('\n', offset).let { if (it < 0) content.length else it }
        if (end - start > 4000) return null
        return linkTargetAt(content.subSequence(start, end).toString(), offset - start)
    }

    /** A tap (not a drag or long press) at a point: true when handled, so the caret stays put. */
    protected open fun tappedAt(x: Float, y: Float): Boolean = false

    /**
     * A drag that ends moving keeps the page gliding, as Read's list and every
     * Android list does (an EditText on its own stops dead when the finger
     * lifts). A touch during the glide stops it without tapping.
     */
    private val flinger = android.widget.OverScroller(context)
    private var velocity: android.view.VelocityTracker? = null
    private var scrollAtDown = 0
    private var selectionAtDown = 0 to 0
    /** This touch caught a glide: it only stops the page, so it is no tap. */
    protected var stoppedGlide = false
        private set

    private fun maxScroll(): Int {
        val layout = layout ?: return 0
        return (layout.height + totalPaddingTop + totalPaddingBottom - height).coerceAtLeast(0)
    }

    /** How far the page moved under a glide because something above it changed height. */
    private var flingShift = 0

    /** Something above the screen grew by [delta]: keep what is on screen in place. */
    protected fun shiftScroll(delta: Int) {
        flingShift += delta
        scrollTo(scrollX, (scrollY + delta).coerceAtLeast(0))
    }

    /** Stops a glide in progress (a new touch, or the page moving elsewhere). */
    fun stopGlide() { if (!flinger.isFinished) flinger.abortAnimation() }

    private fun glide() {
        val tracker = velocity ?: return
        if (!touchMoved || peeked || scrollY == scrollAtDown) return
        // Dragging a selection moves its handle, not the page.
        if (selectionStart != selectionEnd && (selectionStart to selectionEnd) != selectionAtDown) return
        val config = android.view.ViewConfiguration.get(context)
        tracker.computeCurrentVelocity(1000, config.scaledMaximumFlingVelocity.toFloat())
        val speed = -tracker.yVelocity
        if (kotlin.math.abs(speed) < config.scaledMinimumFlingVelocity) return
        flingShift = 0
        flinger.fling(scrollX, scrollY, 0, speed.toInt(), scrollX, scrollX, 0, maxScroll())
        postInvalidateOnAnimation()
    }

    override fun computeScroll() {
        super.computeScroll()
        if (flinger.computeScrollOffset()) {
            val target = (flinger.currY + flingShift).coerceIn(0, maxScroll())
            if (target != scrollY) scrollTo(scrollX, target)
            if (!flinger.isFinished) postInvalidateOnAnimation()
        }
    }

    /** Where the view's top was on screen when this touch began. */
    private var touchTop = 0f

    /**
     * The toolbar hides or returns in the middle of a drag, moving this view
     * under the finger (`liftedUnder`). Measured against the view, that read
     * as the finger jumping and the page leapt back; measure against the
     * screen instead.
     */
    override fun onTouchEvent(raw: android.view.MotionEvent): Boolean {
        if (raw.actionMasked == android.view.MotionEvent.ACTION_DOWN) touchTop = raw.rawY - raw.y
        val shift = raw.rawY - touchTop - raw.y
        if (kotlin.math.abs(shift) < 0.5f) return dragged(raw)
        val event = android.view.MotionEvent.obtain(raw)
        event.offsetLocation(0f, shift)
        return dragged(event).also { event.recycle() }
    }

    private fun dragged(event: android.view.MotionEvent): Boolean {
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                stoppedGlide = !flinger.isFinished
                stopGlide()
                releaseAnchor()
                velocity?.recycle()
                velocity = android.view.VelocityTracker.obtain()
                scrollAtDown = scrollY
                selectionAtDown = selectionStart to selectionEnd
            }
        }
        velocity?.addMovement(event)
        val handled = track(event)
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_UP -> { glide(); velocity?.recycle(); velocity = null }
            android.view.MotionEvent.ACTION_CANCEL -> { velocity?.recycle(); velocity = null }
        }
        return handled
    }

    private fun track(event: android.view.MotionEvent): Boolean {
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                touchX = event.x; touchY = event.y; touchTime = event.downTime; touchMoved = false; peeked = false
                removeCallbacks(peek)
                peekTarget = if (onPeekLink != null) linkUnder(event.x, event.y) else null
                if (peekTarget != null) postDelayed(peek, (android.view.ViewConfiguration.getLongPressTimeout() * 0.8f).toLong())
            }
            android.view.MotionEvent.ACTION_MOVE -> {
                val slop = android.view.ViewConfiguration.get(context).scaledTouchSlop
                if (!touchMoved && kotlin.math.hypot(event.x - touchX, event.y - touchY) > slop) { touchMoved = true; removeCallbacks(peek) }
            }
            android.view.MotionEvent.ACTION_POINTER_DOWN -> { touchMoved = true; removeCallbacks(peek) }
            android.view.MotionEvent.ACTION_UP -> {
                removeCallbacks(peek)
                if (peeked) { peeked = false; return true }
                val tap = !touchMoved && event.eventTime - touchTime < android.view.ViewConfiguration.getLongPressTimeout()
                if (tap && stoppedGlide) {
                    // The touch only caught the gliding page: no caret, no link.
                    val cancel = android.view.MotionEvent.obtain(event).apply { action = android.view.MotionEvent.ACTION_CANCEL }
                    super.onTouchEvent(cancel)
                    cancel.recycle()
                    return true
                }
                if (tap && tappedAt(event.x, event.y)) {
                    val cancel = android.view.MotionEvent.obtain(event).apply { action = android.view.MotionEvent.ACTION_CANCEL }
                    super.onTouchEvent(cancel)
                    cancel.recycle()
                    return true
                }
                // Before TextView handles the tap, so it places the caret and opens the keyboard.
                if (tap) arm()
            }
            android.view.MotionEvent.ACTION_CANCEL -> { removeCallbacks(peek); peeked = false }
        }
        if (peeked) return true
        return super.onTouchEvent(event)
    }

    private var smartBusy = false
    private val smartTyping = object : android.text.TextWatcher {
        private var start = -1
        private var removed = 0
        private var added = 0
        private var markerLine: Pair<Int, String>? = null
        private var emptyPair: Pair<Int, Int>? = null
        override fun beforeTextChanged(text: CharSequence, start: Int, count: Int, after: Int) {
            markerLine = null
            emptyPair = null
            // A single Backspace right after a list marker takes the whole marker.
            if (!updating && !smartBusy && !replaying && smartEditing && count == 1 && after == 0) {
                val lineStart = text.lastIndexOf('\n', start - 1) + 1
                val lineEnd = text.indexOf('\n', start).let { if (it < 0) text.length else it }
                if (start + 1 <= lineEnd) markerLine = lineStart to text.subSequence(lineStart, lineEnd).toString()
                // Backspace (caret just after the character) in an empty pair takes both halves.
                if (selectionStart == start + 1 && selectionEnd == start + 1 && text[start] in PAIR_OPENERS)
                    emptyPair = MarkdownEditing.backspacePair(text.substring(0, start + 1), afterContext(text, start + 1))
            }
        }
        override fun onTextChanged(text: CharSequence, start: Int, before: Int, count: Int) {
            this.start = start; removed = before; added = count
        }
        override fun afterTextChanged(editable: android.text.Editable) {
            if (updating || smartBusy || replaying || !smartEditing) return
            smartBusy = true
            smartChanging = true
            try {
                val deleted = markerLine
                val pair = emptyPair
                if (removed == 1 && added == 0 && deleted != null && backspaceMarker(editable, deleted.first, deleted.second, start)) Unit
                else if (removed == 1 && added == 0 && pair != null) {
                    val from = (start - (pair.first - 1)).coerceAtLeast(0)
                    val to = (start + pair.second).coerceAtMost(editable.length)
                    if (from < to) editable.delete(from, to)
                    setSelection(from)
                } else if (removed == 0 && added == 1 && start in editable.indices) typed(editable, start, editable[start])
            } finally {
                smartBusy = false
                smartChanging = false
            }
        }
    }

    init { addTextChangedListener(smartTyping) }

    /**
     * Smart typing's own changes (a closer, a list marker) happen inside the
     * keystroke's change; reporting only once it is done, after smart
     * typing, makes keystroke and smart edit one undo step.
     */
    private var smartChanging = false
    private var strictBreaks = false
    /** Turns on kinsoku once [text] between [from] and [to] holds CJK text. */
    private fun strictBreaksFor(text: CharSequence, from: Int, to: Int) {
        if (strictBreaks || android.os.Build.VERSION.SDK_INT < 33) return
        for (i in from until to) if (isCjk(text[i])) {
            strictBreaks = true
            lineBreakStyle = android.graphics.text.LineBreakConfig.LINE_BREAK_STYLE_STRICT
            return
        }
    }
    init { addTextChangedListener(object : android.text.TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
            if (s != null && !updating) strictBreaksFor(s, start, start + count)
        }
        override fun afterTextChanged(s: android.text.Editable?) {}
    }) }
    init { doAfterTextChanged { if (!updating && !smartChanging && it != null) { schedulePublish(); onTextEdited() } } }

    // An edit reaches the note (and recomposes the whole screen) a moment after
    // the keystroke's own frame, so typing shows at once; a fast burst publishes
    // once. Until then [bind] must not put the older note text back.
    private var unpublished = false
    private val publish = Runnable { flushEdit() }
    private fun schedulePublish() {
        unpublished = true
        inSync = null
        removeCallbacks(publish)
        postDelayed(publish, PUBLISH_DELAY_MS)
    }

    /** Reports a pending edit now: before saving, shortcuts, switching away. */
    fun flushEdit() {
        removeCallbacks(publish)
        if (!unpublished) return
        unpublished = false
        text?.let { edited -> edited.toString().let { inSync = it; onEditNow(it) } }
    }
    private val onEditNow = onEdit

    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
        // Shortcuts (save, export, switch mode) act on the note: publish first.
        if (event.isCtrlPressed || event.isMetaPressed || event.isAltPressed) flushEdit()
        // Without a caret there is nowhere to type or move from.
        else if (!armed && (event.unicodeChar != 0 || event.keyCode in CARET_KEYS)) return true
        return super.dispatchKeyEvent(event)
    }

    override fun onFocusChanged(focused: Boolean, direction: Int, previouslyFocusedRect: android.graphics.Rect?) {
        if (!focused) flushEdit()
        super.onFocusChanged(focused, direction, previouslyFocusedRect)
        if (!focused) disarm()
    }

    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(everyFrame)
        flushEdit()
        super.onDetachedFromWindow()
    }

    /** Source wraps list items, quotes and indented lines under their text, not their marker (as Obsidian). */
    protected open val hangingIndents: Boolean get() = true
    private class HangingIndent(rest: Int) : android.text.style.LeadingMarginSpan.Standard(0, rest)
    private var dirtyFrom = -1
    private var dirtyTo = -1
    private val indentWatcher = object : android.text.TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
            dirtyFrom = if (dirtyFrom < 0) start else minOf(dirtyFrom, start)
            dirtyTo = maxOf(dirtyTo, start + count)
        }
        override fun afterTextChanged(s: android.text.Editable?) {
            if (grammarCheck) scheduleGrammar()
            if (s == null || dirtyFrom < 0 || !hangingIndents || indented) { dirtyFrom = -1; dirtyTo = -1; return }
            val from = dirtyFrom; val to = dirtyTo
            dirtyFrom = -1; dirtyTo = -1
            applyHangingIndents(s, from, to)
        }
    }
    init { addTextChangedListener(indentWatcher) }

    /** The text being set already carries its indents. */
    private var indented = false

    /**
     * [content] from [from] to [to] with its hanging indents on: marked before
     * the editor has it, since there each one re-lays out its line.
     */
    private fun withIndents(content: CharSequence, from: Int, to: Int): CharSequence {
        if (!hangingIndents) return content.subSequence(from, to)
        return android.text.SpannableStringBuilder(content, from, to).also { applyHangingIndents(it, 0, it.length) }
    }

    /** Re-marks the lines touching [from]..[to] with their hanging indent. */
    private fun applyHangingIndents(text: android.text.Editable, from: Int, to: Int) {
        val length = text.length
        var start = text.lastIndexOf('\n', (from - 1).coerceIn(-1, length - 1)).let { if (from <= 0) 0 else it + 1 }
        // The line after the edit too, which an edit can join or push a mark into.
        val edited = text.indexOf('\n', to.coerceIn(0, length)).let { if (it < 0) length else it }
        val end = if (edited >= length) length else text.indexOf('\n', edited + 1).let { if (it < 0) length else it }
        for (old in text.getSpans(start, end, HangingIndent::class.java)) if (text.getSpanStart(old) >= start) text.removeSpan(old)
        while (start <= end && start <= length) {
            val lineEnd = text.indexOf('\n', start).let { if (it < 0) length else it }
            val spanEnd = if (lineEnd < length) lineEnd + 1 else lineEnd
            val prefix = MarkdownEditing.hangingPrefix(text, start, lineEnd)
            if (prefix > 0 && spanEnd > start) {
                val width = paint.measureText(text, start, start + prefix).toInt()
                // Not SPAN_PARAGRAPH: such a mark ending at the end of the text
                // grows with whatever is added there, so the last line of each
                // piece of a note being loaded (see [setQuietly]) indented every
                // line after it, and the marks of several pieces added up.
                text.setSpan(HangingIndent(width), start, spanEnd, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            if (lineEnd >= length) break
            start = lineEnd + 1
        }
    }

    /** Whether the Backspace took a whole list marker. */
    private fun backspaceMarker(editable: android.text.Editable, lineStart: Int, line: String, deletedAt: Int): Boolean {
        val caret = deletedAt + 1 - lineStart
        val units = MarkdownEditing.backspace(line, caret) ?: return false
        val from = (lineStart + caret - units).coerceAtLeast(lineStart)
        if (units > 1 && from < deletedAt) {
            editable.delete(from, deletedAt)
            setSelection(from)
            return true
        }
        return false
    }

    /** The text from [at] to the end of the line after [at]'s, as auto-pairing reads it. */
    private fun afterContext(text: CharSequence, at: Int): String {
        val lineEnd = text.indexOf('\n', at).let { if (it < 0) text.length else it }
        val nextEnd = if (lineEnd >= text.length) lineEnd else text.indexOf('\n', lineEnd + 1).let { if (it < 0) text.length else it }
        return text.subSequence(at, nextEnd).toString()
    }

    private fun typed(editable: android.text.Editable, at: Int, character: Char) {
        if (character == '\n') {
            val lineStart = editable.lastIndexOf('\n', at - 1) + 1
            val lineEnd = editable.indexOf('\n', at + 1).let { if (it < 0) editable.length else it }
            val line = editable.substring(lineStart, at) + editable.substring(at + 1, lineEnd)
            when (val enter = MarkdownEditing.enter(line, at - lineStart)) {
                is MarkdownEditing.Enter.Insert -> {
                    editable.replace(at, at + 1, enter.text)
                    setSelection(at + enter.text.length)
                }
                is MarkdownEditing.Enter.Replace -> {
                    // An empty item ends the list (or steps out a level): no new line.
                    editable.delete(at, at + 1)
                    editable.replace(lineStart, (lineStart + enter.length).coerceAtMost(editable.length), enter.with)
                    setSelection((lineStart + enter.with.length).coerceAtMost(editable.length))
                }
                null -> Unit
            }
            return
        }
        val before = editable.getOrNull(at - 1)
        if (character == '/' && (before == null || before == '\n')) onTrigger?.invoke("slash", at + 1)
        if (character == '[' && before == '[') onTrigger?.invoke("wikilink", at + 1)
        if (character.code < 32 || character.isLetterOrDigit() || character == ' ') return
        if (character !in PAIR_OPENERS && character !in ")]}") return
        val pair = MarkdownEditing.typePair(character, editable.substring(0, at), afterContext(editable, at + 1)) ?: return
        val from = (at - pair.deleteBefore).coerceAtLeast(0)
        val to = (at + 1 + pair.deleteAfter).coerceAtMost(editable.length)
        editable.replace(from, to, pair.insert)
        setSelection((from + pair.caret).coerceAtMost(editable.length))
    }

    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent): Boolean {
        // Tab and Shift+Tab indent or outdent the caret's line.
        if (keyCode == android.view.KeyEvent.KEYCODE_TAB && smartEditing && !event.isCtrlPressed && !event.isAltPressed) {
            val editable = text ?: return super.onKeyDown(keyCode, event)
            val caret = selectionStart.coerceAtLeast(0)
            val lineStart = editable.lastIndexOf('\n', caret - 1) + 1
            val lineEnd = editable.indexOf('\n', caret).let { if (it < 0) editable.length else it }
            val line = editable.substring(lineStart, lineEnd)
            if (event.isShiftPressed || MarkdownEditing.listed(line)) {
                val (width, indent) = MarkdownEditing.indent(line, event.isShiftPressed) ?: return true
                smartBusy = true
                try { editable.replace(lineStart, lineStart + width, indent) } finally { smartBusy = false }
                setSelection((caret + indent.length - width).coerceIn(lineStart, editable.length))
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onTextContextMenuItem(id: Int): Boolean {
        if ((id == android.R.id.paste || id == android.R.id.pasteAsPlainText) && pastePicture()) return true
        if (id == android.R.id.paste && smartPaste()) return true
        return super.onTextContextMenuItem(id)
    }

    /**
     * Paste as the desktop does: a picture is stored with the note, a URL
     * over a selection links it, a YouTube URL becomes a card, rich HTML
     * becomes clean Markdown and LaTeX is repaired. "Paste as plain text"
     * stays verbatim.
     */
    private fun smartPaste(): Boolean {
        if (!smartEditing) return false
        val clipboard = context.getSystemService(android.content.ClipboardManager::class.java) ?: return false
        val clip = clipboard.primaryClip?.takeIf { it.itemCount > 0 } ?: return false
        val item = clip.getItemAt(0)
        val editable = text ?: return false
        val start = minOf(selectionStart, selectionEnd).coerceAtLeast(0)
        val end = maxOf(selectionStart, selectionEnd).coerceIn(start, editable.length)
        val plain = item.text?.toString() ?: item.coerceToText(context)?.toString() ?: return false
        val before = editable.substring(maxOf(0, start - 16_384), start)
        // An SVG copied as text goes in as a picture, except in code.
        if (onPasteImage != null && isSvgText(plain) && !MarkdownEditing.inCode(before)) {
            val picture = runCatching {
                val file = java.io.File(context.cacheDir, "share/pictures").apply { mkdirs() }.resolve("picture.svg")
                file.writeText(plain.trimStart('\uFEFF').trim())
                androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.share", file)
            }.getOrNull()
            if (picture != null) { onPasteImage?.invoke(picture, "image/svg+xml"); return true }
        }
        val selected = editable.substring(start, end)
        val insert = MarkdownEditing.paste(plain, selected, before, youtubeCards)
            ?: item.htmlText?.takeIf { !MarkdownEditing.inCode(before) }?.let { MarkdownEditing.htmlToMarkdown(it) }
                ?.takeIf { it.isNotEmpty() && it != plain.trim() }
            ?: if (repairPastes) MarkdownEditing.repairPaste(plain, before) else plain
        editable.replace(start, end, insert)
        setSelection((start + insert.length).coerceAtMost(editable.length))
        return true
    }

    /** The most leading this editor uses: Source caps it; Live follows Read. */
    protected open val maxLeading: Float get() = 1.45f

    fun bind(content: String, ink: Int, size: Float, lineSpacing: Float, top: Int, gutter: Int) {
        readWritingSettings()
        if (currentTextColor != ink) setTextColor(ink)
        if (textSize != size) {
            // Zoom re-lays the note out: the line at the top stays at the top.
            if (scrollY > 0 && initialReadingOffset == null && loading == null) { initialReadingOffset = topOffset(); anchorUntil = 0L }
            setTextSize(android.util.TypedValue.COMPLEX_UNIT_PX, size)
        }
        tracking(size).let { if (letterSpacing != it) letterSpacing = it }
        // A fixed extra, not a multiplier: a multiplier would grow with every
        // larger font, spreading heading lines in Live far apart.
        // The line is the chosen leading times the size, as in Read; the
        // font's own spacing already gives about 1.17 em, so only the rest is
        // added (it was stacked on top: 1.65 became about 1.93 em). Source
        // stays a little tighter so Markdown reads as a block, not a list.
        val extra = (size * minOf(lineSpacing, maxLeading) - paint.fontSpacing).coerceAtLeast(0f)
        if (lineSpacingExtra != extra || lineSpacingMultiplier != 1f) setLineSpacing(extra, 1f)
        this.gutter = gutter
        val side = pageSide(gutter)
        val start = side + lineGutter()
        val end = side
        val bottom = gutter
        if (paddingTop != top || paddingStart != start || paddingEnd != end || paddingBottom != bottom) {
            // TextView clips its text at the top padding once scrolled, so the
            // inset follows the toolbar: when the toolbar hides, the page uses
            // that space. Scrolling by the change keeps the text where it was.
            val moved = top - paddingTop
            setPaddingRelative(start, top, end, bottom)
            // A scrolled TextView clips its text at the padding, which cut lines
            // in half above the edges; a shadow's radius widens that clip, and a
            // clear one draws nothing. Read draws to the edges too.
            setShadowLayer(maxOf(top, bottom + cover, 1).toFloat(), 0f, 0f, android.graphics.Color.TRANSPARENT)
            if (scrollY > 0 && moved != 0) scrollTo(scrollX, (scrollY + moved).coerceAtLeast(0))
        }
        // The text is compared once per note version, not on every update.
        if (unpublished || content === inSync) return
        if (!TextUtils.equals(loading ?: text, content)) bindText(content)
        inSync = content
    }

    /** The note text this editor is known to hold; null once it is edited. */
    private var inSync: String? = null

    /**
     * Brings the text to [content] by its one changed stretch, when that is at
     * most [limit] characters: the rest keeps its layout and styles.
     */
    protected fun patchText(content: String, limit: Int): Boolean {
        val editable = text ?: return false
        if (loading != null || editable.isEmpty()) return false
        val old = CharArray(editable.length).also { TextUtils.getChars(editable, 0, editable.length, it, 0) }
        val most = minOf(old.size, content.length)
        var head = 0
        while (head < most && old[head] == content[head]) head++
        var tail = 0
        while (tail < most - head && old[old.size - 1 - tail] == content[content.length - 1 - tail]) tail++
        if (old.size - tail - head > limit || content.length - tail - head > limit) return false
        updating = true
        try { editable.replace(head, old.size - tail, content, head, content.length - tail) } finally { updating = false }
        return true
    }

    private var gutter = 0
    /** The margin either side of the text. */
    protected open fun pageSide(gutter: Int): Int = gutter

    private var lift = 0

    /**
     * The view moved up by [value] px (the toolbar hid; see `liftedUnder`):
     * scrolling back by the change keeps the text where it was, as a padding
     * change used to.
     */
    fun liftBy(value: Int) {
        if (value == lift) return
        val moved = value - lift
        lift = value
        lifting = true
        if (scrollY > 0) scrollTo(scrollX, (scrollY - moved).coerceAtLeast(0))
    }

    /**
     * Height the formatting pill covers at the foot of the view: scroll room
     * past the end, and the caret is kept above it. Not a padding set on the
     * view: TextView drops its layout for one, which ends a selection, and
     * this changes on every frame the keyboard moves and when the pill is
     * switched on or off.
     */
    var cover = 0
        set(value) {
            if (field == value) return
            val grew = value - field
            field = value
            setShadowLayer(maxOf(paddingTop, paddingBottom + value, 1).toFloat(), 0f, 0f, android.graphics.Color.TRANSPARENT)
            if (grew > 0 && hasFocus()) post { bringPointIntoView(selectionEnd) }
        }

    // Read by TextView's constructor too, when [cover] is still 0.
    override fun getCompoundPaddingBottom(): Int = super.getCompoundPaddingBottom() + cover

    /** The caret or selection moved. */
    var onCaretMoved: (() -> Unit)? = null

    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        // Called while TextView is still being built, before this class's fields.
        @Suppress("UNNECESSARY_SAFE_CALL") onCaretMoved?.invoke()
    }

    /** The formats around the selection, for the pill's lit buttons. */
    fun formatsHere(): Set<String> {
        val source = text ?: return emptySet()
        val start = minOf(selectionStart, selectionEnd)
        val end = maxOf(selectionStart, selectionEnd)
        if (start < 0 || end > source.length) return emptySet()
        val from = source.lastIndexOf('\n', start - 1) + 1
        val to = source.indexOf('\n', end).let { if (it < 0) source.length else it }
        // Long selections stay unlit, and so does the inside of a code or maths block.
        if (to - from > 4000 || from < 200_000 && inFence(source.substring(0, from))) return emptySet()
        return MarkdownEditing.formats(source.substring(from, to), start - from, end - from)
    }

    /** Letter spacing in em: Live's is Read's. */
    protected open fun tracking(size: Float): Float = 0f

    /** Extra start padding for a line-number gutter (Source only). */
    protected open fun lineGutter(): Int = 0

    /** Replaces the selection with [markdown] as the person's own edit. */
    fun insertAtCaret(markdown: String) {
        val editable = text ?: return
        val start = maxOf(0, minOf(selectionStart, selectionEnd))
        val end = maxOf(selectionStart, selectionEnd).coerceIn(start, editable.length)
        val before = if (start > 0 && editable[start - 1] != '\n') "\n\n" else ""
        editable.replace(start, end, before + markdown + "\n")
    }

    /** The characters (UTF-16) laid out on screen, or null before layout. */
    fun visibleRange(): IntRange? {
        val layout = layout ?: return null
        return layout.getLineStart(layout.getLineForVertical(scrollY)) until layout.getLineEnd(layout.getLineForVertical(scrollY + height))
    }

    var onReadingOffsetChanged: ((Int) -> Unit)? = null
    var initialReadingOffset: Int? = null
    private var followingReader = false

    private var laidOutWidth = 0

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        // Only a new width reflows the text and needs the reading place kept.
        // A height change is the keyboard opening or closing: EditText already
        // keeps the caret in view, and re-anchoring as well made the two
        // scrolls fight, so a tap jumped the page.
        val reflowed = changed && right - left != laidOutWidth
        laidOutWidth = right - left
        val kept = if (reflowed && initialReadingOffset == null) topOffset().takeIf { scrollY > 0 } else null
        super.onLayout(changed, left, top, right, bottom)
        if (kept != null && kept <= (text?.length ?: 0)) scrollToSource(kept, paddingTop)
    }

    /**
     * A place to open at ([initialReadingOffset]) is held while the text
     * arrives and is styled, since pictures and headings change the heights
     * above it; the first touch, jump or a moment's quiet lets it go.
     */
    private var anchorUntil = 0L
    protected open val anchorReady: Boolean get() = loading == null || loadedTo >= (initialReadingOffset ?: 0) + AHEAD

    private fun holdAnchor() {
        val anchor = initialReadingOffset ?: return
        if (layout == null || height == 0 || !anchorReady || anchor > (text?.length ?: 0)) return
        val now = android.os.SystemClock.uptimeMillis()
        if (anchorUntil == 0L) {
            anchorUntil = now + ANCHOR_HOLD_MS
            postDelayed({ releaseAnchor() }, ANCHOR_HOLD_MS)
        }
        if (anchor == 0) scrollTo(0, 0) else scrollToSource(anchor, paddingTop)
    }

    private fun releaseAnchor() {
        if (anchorUntil != 0L) initialReadingOffset = null
        anchorUntil = 0L
    }

    /** The y (layout coordinates) where [offset]'s text is drawn. */
    protected open fun yOf(layout: android.text.Layout, offset: Int): Int = layout.getLineTop(layout.getLineForOffset(offset))

    /** The source offset at the top of the page. */
    protected open fun offsetAtY(layout: android.text.Layout, y: Int): Int = layout.getLineStart(layout.getLineForVertical(y))

    fun topOffset(): Int? = layout?.let { if (scrollY <= 0) 0 else offsetAtY(it, scrollY) }

    /** The scrollbar's feed: scroll position, content height and visible height. */
    var onScrollMetrics: ((Int, Int, Int) -> Unit)? = null
    fun reportScroll() = onScrollMetrics?.invoke(scrollY, computeVerticalScrollRange(), computeVerticalScrollExtent())
    /** Scrolls to [fraction] of the note (0 top, 1 end), for the scrollbar's drag. */
    fun scrollToFraction(fraction: Float) {
        stopGlide()
        releaseAnchor()
        val range = (computeVerticalScrollRange() - computeVerticalScrollExtent()).coerceAtLeast(0)
        scrollTo(0, (fraction.coerceIn(0f, 1f) * range).toInt())
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (w != oldw && pageSide(gutter) != gutter) post {
            val side = pageSide(gutter)
            setPaddingRelative(side + lineGutter(), paddingTop, side, paddingBottom)
        }
        post { reportScroll() }
    }

    override fun onScrollChanged(horizontal: Int, vertical: Int, oldHorizontal: Int, oldVertical: Int) {
        super.onScrollChanged(horizontal, vertical, oldHorizontal, oldVertical)
        reportScroll()
        if (initialReadingOffset == null && !followingReader) topOffset()?.let { onReadingOffsetChanged?.invoke(it) }
    }

    fun followReadingOffset(offset: Int) {
        if (layout == null || offset > (text?.length ?: 0)) {
            initialReadingOffset = offset
            return
        }
        followingReader = true
        try {
            scrollToSource(offset.coerceAtLeast(0), paddingTop)
        } finally {
            followingReader = false
        }
    }

    /** Puts the caret at [offset] and scrolls its line to the top, below [top] pixels of chrome. */
    fun jumpTo(offset: Int, top: Int = paddingTop) {
        val editable = text ?: return
        val at = offset.coerceIn(0, editable.length)
        releaseAnchor()
        setSelection(at)
        scrollToSource(at, top)
    }

    private fun scrollToSource(offset: Int, top: Int) {
        stopGlide()
        val layout = layout ?: return
        val bottom = maxOf(0, layout.height + paddingTop + paddingBottom + cover - height)
        scrollTo(0, (yOf(layout, offset) + paddingTop - top).coerceIn(0, bottom))
    }

    /** Called after the person changes the text (not after [bindText]). */
    protected open fun onTextEdited() = Unit

    /** Replaces the text from the model, keeping the selection where it can. */
    protected open fun bindText(content: String) { if (!patchText(content, PATCH_LIMIT)) setQuietly(content) }

    /** True while an undo or redo step is applied: smart typing must not rewrite it. */
    private var replaying = false

    /**
     * Applies an undo or redo step as an edit, caret after it. It is still
     * reported (the note changes) but never auto-paired, list-continued or
     * menu-triggered, so redo survives and the text is exactly the step's.
     */
    fun apply(change: TextChange) {
        val editable = text ?: return
        val start = change.at.coerceIn(0, editable.length)
        replaying = true
        try {
            editable.replace(start, (start + change.length).coerceAtMost(editable.length), change.text)
        } finally {
            replaying = false
        }
        // An undo or redo step is reported at once, as its own history entry.
        flushEdit()
        setSelection((start + change.text.length).coerceAtMost(editable.length))
        if (armed) bringPointIntoView(selectionStart) else scrollToSource(selectionStart, paddingTop)
    }

    /** The text being loaded in pieces, until it is all in the editor. */
    private var loading: CharSequence? = null
    private var loadStep: Runnable? = null
    /** How much of [loading] the editor holds. */
    private var loadedTo = 0
    /** The whole note as it is being loaded, or the text itself. */
    protected val whole: CharSequence? get() = loading ?: text
    /** The whole note, even while a long one is still being loaded in pieces. */
    protected fun fullText(): String = (loading ?: text)?.toString().orEmpty()
    /** Called once a long note has been loaded in full. */
    protected open fun onLoaded() = Unit

    /**
     * Sets text (plain or styled) without reporting it as an edit. A long
     * note is laid out in pieces: the first screenful at once, the rest a
     * slice per frame, because EditText measures all of its text when it is
     * set (half a second for a 200 kB note, frozen).
     */
    protected fun setQuietly(content: CharSequence) {
        if (strictBreaks && android.os.Build.VERSION.SDK_INT >= 33) {
            strictBreaks = false
            lineBreakStyle = android.graphics.text.LineBreakConfig.LINE_BREAK_STYLE_NONE
        }
        strictBreaksFor(content, 0, content.length)
        loadStep?.let { removeCallbacks(it) }
        loadStep = null
        loading = null
        val oldStart = selectionStart.coerceIn(0, content.length)
        val oldEnd = selectionEnd.coerceIn(0, content.length)
        val top = scrollY
        fun quiet(change: () -> Unit) {
            updating = true
            indented = true
            try { change() } finally { updating = false; indented = false }
        }
        if (content.length <= LOAD_FIRST * 2) {
            quiet {
                setText(withIndents(content, 0, content.length))
                setSelection(oldStart, oldEnd)
                scrollTo(0, top)
            }
            return
        }
        val embedded = embeddedData(content)
        fun cut(wanted: Int): Int {
            // Data under one chip comes in one piece.
            val at = embedded.firstOrNull { wanted in it }?.let { it.last + 1 } ?: wanted
            if (at >= content.length) return content.length
            val line = TextUtils.indexOf(content, '\n', at)
            return if (line < 0 || line - at > 4_000) at else line + 1
        }
        // What is on screen, or the first screen of a new editor, comes at once.
        val shown = if (top > 0 && initialReadingOffset == null) (visibleRange()?.last ?: 0) + 1_000 else 0
        var at = cut(maxOf(LOAD_FIRST, oldEnd, shown))
        loading = content
        loadedTo = at
        quiet {
            setText(withIndents(content, 0, at))
            setSelection(minOf(oldStart, at), minOf(oldEnd, at))
            scrollTo(0, top)
        }
        var slice = LOAD_SLICE
        val step = object : Runnable {
            override fun run() {
                val editable = text ?: return
                if (loading !== content) return
                val begun = System.nanoTime()
                val next = cut(at + slice)
                quiet { editable.append(withIndents(content, at, next)) }
                // As much per frame as this phone lays out in a few milliseconds.
                val took = (System.nanoTime() - begun).coerceAtLeast(1)
                slice = (slice * (LOAD_BUDGET_NS.toFloat() / took).coerceIn(0.4f, 2f)).toInt().coerceIn(600, 24_000)
                at = next
                loadedTo = at
                if (at < content.length) { postOnAnimation(this); return }
                loading = null
                loadStep = null
                quiet { if (oldEnd > 0) setSelection(oldStart, oldEnd) }
                onLoaded()
            }
        }
        loadStep = step
        postOnAnimation(step)
    }

    // Lines break inside these (see [Reflowing]).
    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        Reflowing.during { super.onMeasure(widthMeasureSpec, heightMeasureSpec) }
    override fun setText(text: CharSequence?, type: BufferType?) = Reflowing.during { super.setText(text, type) }

    /** The formatting bar and shortcuts, through the shared core's toggles. */
    fun format(action: String) {
        val source = text ?: return
        val start = minOf(selectionStart, selectionEnd).coerceAtLeast(0)
        val end = maxOf(selectionStart, selectionEnd).coerceAtLeast(0)
        val lineStart = source.lastIndexOf('\n', start - 1) + 1
        val lineEnd = source.indexOf('\n', start).let { if (it < 0) source.length else it }
        val line = source.substring(lineStart, lineEnd)
        fun apply(edit: TextEdit?) {
            edit ?: return
            source.replace(edit.start, edit.end, edit.text)
            setSelection(edit.selectStart.coerceIn(0, source.length), edit.selectEnd.coerceIn(0, source.length))
        }
        fun replaceLine(with: String?) {
            with ?: return
            val caret = start - lineStart
            source.replace(lineStart, lineEnd, with)
            setSelection((lineStart + caret + with.length - line.length).coerceIn(lineStart, lineStart + with.length))
        }
        fun whole(edit: TextEdit?) = apply(edit)
        // Every selected line takes the level; the level they all have already comes off.
        fun setHeading(level: Int) {
            val last = if (end > start && source[end - 1] == '\n') end - 1 else end
            val to = source.indexOf('\n', last).let { if (it < 0) source.length else it }
            val lines = source.substring(lineStart, to).split('\n')
            val off = level > 0 && lines.filter { it.isNotBlank() }.let { full -> full.isNotEmpty() && full.all { it.startsWith("#".repeat(level) + " ") } }
            val next = lines.joinToString("\n") { if (it.isBlank() && lines.size > 1) it else MarkdownEditing.heading(it, if (off) 0 else level) ?: it }
            val moved = next.length - (to - lineStart)
            source.replace(lineStart, to, next)
            if (start == end) (start + moved).coerceIn(lineStart, lineStart + next.length).let { setSelection(it) }
            else setSelection(lineStart, lineStart + next.length)
        }
        // The transforms work on a window around the selection: fast in long notes.
        val windowStart = maxOf(0, source.lastIndexOf('\n', maxOf(0, start - 2000)).coerceAtLeast(0))
        val windowEnd = minOf(source.length, end + 2000)
        val window = source.substring(windowStart, windowEnd)
        fun toggle(marker: String) = apply(MarkdownEditing.toggle(window, start - windowStart, end - windowStart, marker)?.let {
            TextEdit(it.start + windowStart, it.end + windowStart, it.text, it.selectStart + windowStart, it.selectEnd + windowStart)
        })
        arm()
        requestFocus()
        when (action) {
            "bold" -> toggle("**")
            "italic" -> toggle("*")
            "strike" -> toggle("~~")
            "highlight" -> toggle("==")
            "inline_code" -> toggle("`")
            "inline_math" -> toggle("$")
            "heading1", "heading2", "heading3", "paragraph" -> setHeading(if (action == "paragraph") 0 else action.last().digitToInt())
            "list" -> whole(MarkdownEditing.block(source.toString(), start, end, "bullet"))
            "numbered", "task", "quote" -> whole(MarkdownEditing.block(source.toString(), start, end, action))
            "codeblock" -> whole(MarkdownEditing.fence(source.toString(), start, end, "code"))
            "mathblock" -> whole(MarkdownEditing.fence(source.toString(), start, end, "maths"))
            "callout" -> whole(MarkdownEditing.fence(source.toString(), start, end, "callout"))
            "table" -> whole(MarkdownEditing.snippet(source.toString(), start, "| Column | Column |\n| --- | --- |\n| ‸ | |"))
            "divider" -> whole(MarkdownEditing.snippet(source.toString(), start, "---\n‸"))
            "link" -> apply(MarkdownEditing.link(window, start - windowStart, end - windowStart)?.let {
                TextEdit(it.start + windowStart, it.end + windowStart, it.text, it.selectStart + windowStart, it.selectEnd + windowStart)
            })
            "heading" -> replaceLine(MarkdownEditing.heading(line, (line.takeWhile { it == '#' }.length % 6) + 1))
            "wikilink" -> {
                val change = MarkdownEditing.wikilink(window, start - windowStart, end - windowStart)
                apply(change?.let { TextEdit(it.start + windowStart, it.end + windowStart, it.text, it.selectStart + windowStart, it.selectEnd + windowStart) })
                // A new empty link: offer the notes to link to.
                if (change?.text == "[[]]") onTrigger?.invoke("wikilink", start + 2)
            }
        }
    }

    fun find(query: String, direction: Int): Boolean {
        val source = text ?: return false
        val all = findMatches(source, findPattern(query))
        if (all.isEmpty()) return false
        val match = if (direction < 0) {
            val before = minOf(selectionStart, selectionEnd)
            all.lastOrNull { it.first < before } ?: all.last()
        } else {
            val after = maxOf(0, selectionStart, selectionEnd)
            all.firstOrNull { it.first >= after } ?: all.first()
        }
        arm()
        requestFocus()
        setSelection(match.first, match.last + 1)
        return true
    }

    /** The find bar's shown match (null: none), for Live to open whatever hides it. */
    protected open fun onFound(match: IntRange?) = Unit

    private var findMark = android.text.style.BackgroundColorSpan(0x6bc42424)
    /** The shown match's wash. */
    var findColor: Int
        get() = findMark.backgroundColor
        set(value) {
            if (value == findColor) return
            val next = android.text.style.BackgroundColorSpan(value)
            text?.let { source ->
                val at = source.getSpanStart(findMark); val end = source.getSpanEnd(findMark)
                source.removeSpan(findMark)
                if (at in 0 until end) source.setSpan(next, at, end, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            findMark = next
        }
    private var findAt = -1
    private var findLength = 0

    /**
     * The find bar's step: marks the next (or previous) match with a
     * highlighter tint and scrolls to it, leaving focus in the find field so
     * typing keeps searching. Returns (match number, total), (0, 0) for none.
     */
    fun findInBar(query: String, direction: Int): Pair<Int, Int> {
        val source = text ?: return 0 to 0
        releaseAnchor()
        source.removeSpan(findMark)
        val ranges = findMatches(source, findPattern(query))
        if (ranges.isEmpty()) { findAt = -1; findLength = 0; onFound(null); return 0 to 0 }
        val all = ranges.map { it.first }
        val from = if (findAt >= 0) findAt else scrollY.let { y -> layout?.let { it.getLineStart(it.getLineForVertical(y)) } ?: 0 }
        val index = when {
            direction == 0 -> all.indexOfFirst { it >= from }.let { if (it < 0) 0 else it }
            direction > 0 -> all.indexOfFirst { it > from }.let { if (it < 0) 0 else it }
            else -> all.indexOfLast { it < from }.let { if (it < 0) all.lastIndex else it }
        }
        findAt = all[index]
        findLength = ranges[index].last + 1 - findAt
        onFound(findAt until findAt + findLength)
        source.setSpan(findMark, findAt, findAt + findLength, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        layout?.let { l ->
            val line = l.getLineForOffset(findAt)
            // Just under the toolbar, clear of the keyboard and the find bar.
            scrollTo(0, (l.getLineTop(line) - (48 * resources.displayMetrics.density).toInt()).coerceAtLeast(0))
        }
        return index + 1 to all.size
    }

    /** Clears the find bar's mark, leaving the caret at the last match. */
    fun endFind(query: String) {
        text?.removeSpan(findMark)
        onFound(null)
        // A caret after the match, not a selected range: a selection left
        // behind showed as a faded accent-tinted box (pink with rose or
        // System accents), most visibly at the top of fullscreen.
        if (findAt >= 0 && query.isNotEmpty()) setSelection((findAt + findLength).coerceAtMost(text?.length ?: 0))
        findAt = -1
    }

    /** A replacement typed as one character must not trigger smart typing (pairing a bracket). */
    private inline fun <T> quietly(block: () -> T): T {
        val was = smartBusy
        smartBusy = true
        try { return block() } finally { smartBusy = was }
    }

    /**
     * The find bar's Replace: replaces the marked match (marking the first one
     * if none is marked yet) and marks the next. Focus stays in the bar.
     */
    fun replaceInBar(query: String, replacement: String): Pair<Int, Int> {
        val source = text ?: return 0 to 0
        val pattern = findPattern(query) ?: return 0 to 0
        val marked = findAt >= 0 && findMatches(source, pattern, limit = Int.MAX_VALUE).any { it.first == findAt && it.last + 1 == findAt + findLength }
        if (!marked) return findInBar(query, 0)
        val start = findAt
        val with = replacementFor(source.substring(start, start + findLength), pattern, replacement)
        source.removeSpan(findMark)
        quietly { source.replace(start, start + findLength, with) }
        findAt = start + with.length
        return findInBar(query, 0)
    }

    fun replaceMatch(query: String, replacement: String): Boolean = quietly { replaceMatchNow(query, replacement) }

    private fun replaceMatchNow(query: String, replacement: String): Boolean {
        val source = text ?: return false
        val pattern = findPattern(query) ?: return false
        val left = minOf(selectionStart, selectionEnd)
        val right = maxOf(selectionStart, selectionEnd)
        val selected = findMatches(source, pattern).any { it.first == left && it.last + 1 == right }
        if (!selected && !find(query, 1)) return false
        val start = minOf(selectionStart, selectionEnd)
        val end = maxOf(selectionStart, selectionEnd)
        val with = replacementFor(source.substring(start, end), pattern, replacement)
        source.replace(start, end, with)
        setSelection(start + with.length)
        return true
    }

    /** Replaces every match as one edit (one undo step); returns how many. */
    fun replaceAll(query: String, replacement: String): Int = quietly { replaceAllNow(query, replacement) }.also {
        if (it > 0) { text?.removeSpan(findMark); findAt = -1; findLength = 0 }
    }

    private fun replaceAllNow(query: String, replacement: String): Int {
        val source = text ?: return 0
        val pattern = findPattern(query) ?: return 0
        val all = findMatches(source, pattern, limit = Int.MAX_VALUE)
        if (all.isEmpty()) return 0
        val result = StringBuilder(source.length)
        var last = 0
        for (range in all) {
            result.append(source, last, range.first)
            result.append(replacementFor(source.substring(range.first, range.last + 1), pattern, replacement))
            last = range.last + 1
        }
        result.append(source, last, source.length)
        source.replace(0, source.length, result)
        setSelection(minOf(all.first().first, source.length))
        return all.size
    }
}

@Composable
internal fun NativeSourceFindDialog(
    query: String,
    onQuery: (String) -> Unit,
    replace: Boolean,
    onFind: () -> Boolean,
    onReplace: (String) -> Boolean,
    onReplaceAll: (String) -> Int = { 0 },
    onDismiss: () -> Unit,
) {
    var replacement by rememberSaveable { mutableStateOf("") }
    var noMatch by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        title = { Text(stringResource(if (replace) R.string.find_and_replace else R.string.find_in_note)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(query, { onQuery(it); noMatch = false }, label = { Text(stringResource(R.string.find)) },
                    supportingText = if (noMatch) ({ Text(stringResource(R.string.no_matches)) }) else null, singleLine = true)
                if (replace) {
                    OutlinedTextField(replacement, { replacement = it }, label = { Text(stringResource(R.string.replace_with)) }, singleLine = true)
                }
                // Match case, whole word and regex, shared with the find bar.
                androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(
                        Triple(R.string.match_case, FindOptions.matchCase) { v: Boolean -> FindOptions.matchCase = v },
                        Triple(R.string.whole_word, FindOptions.wholeWord) { v: Boolean -> FindOptions.wholeWord = v },
                        Triple(R.string.use_regex, FindOptions.regex) { v: Boolean -> FindOptions.regex = v },
                    ).forEach { (label, checked, set) ->
                        androidx.compose.material3.FilterChip(checked, { set(!checked); noMatch = false }, label = { Text(stringResource(label)) },
                            leadingIcon = if (checked) ({ androidx.compose.material3.Icon(androidx.compose.material.icons.Icons.Rounded.Check, null, androidx.compose.ui.Modifier.size(18.dp)) }) else null)
                    }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = query.isNotEmpty(), onClick = {
                val found = if (replace) onReplace(replacement) else onFind()
                if (found) onDismiss() else noMatch = true
            }) { Text(stringResource(if (replace) R.string.replace else R.string.find_next)) }
        },
        dismissButton = {
            androidx.compose.foundation.layout.Row {
                if (replace) TextButton(enabled = query.isNotEmpty(), onClick = {
                    if (onReplaceAll(replacement) > 0) onDismiss() else noMatch = true
                }) { Text(stringResource(R.string.replace_all)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) }
            }
        },
        onDismissRequest = onDismiss,
    )
}

/** How long an edit waits before it reaches the note (see NativeSourceEditor.schedulePublish). */
private const val PUBLISH_DELAY_MS = 48L
/** How long an opened-at place is held while the note settles. */
private const val ANCHOR_HOLD_MS = 1_500L
/** Keys that move or edit at the caret without producing a character. */
private val CARET_KEYS = setOf(android.view.KeyEvent.KEYCODE_DPAD_UP, android.view.KeyEvent.KEYCODE_DPAD_DOWN,
    android.view.KeyEvent.KEYCODE_DPAD_LEFT, android.view.KeyEvent.KEYCODE_DPAD_RIGHT, android.view.KeyEvent.KEYCODE_MOVE_HOME,
    android.view.KeyEvent.KEYCODE_MOVE_END, android.view.KeyEvent.KEYCODE_PAGE_UP, android.view.KeyEvent.KEYCODE_PAGE_DOWN,
    android.view.KeyEvent.KEYCODE_DEL, android.view.KeyEvent.KEYCODE_FORWARD_DEL, android.view.KeyEvent.KEYCODE_ENTER, android.view.KeyEvent.KEYCODE_TAB)
/** Characters laid out at once when a long note is set, then per frame. */
private const val LOAD_FIRST = 2_500
private const val LOAD_SLICE = 1_500
/** Main-thread time a frame spends laying out more of a long note. */
private const val LOAD_BUDGET_NS = 3_000_000L
/** Text past the place shown that must be laid out before it is shown. */
private const val AHEAD = 2_500
/** The largest change taken over in place rather than by setting the text again. */
internal const val PATCH_LIMIT = 4_000

/** Han, kana, Hangul, CJK punctuation and full-width forms. */
internal fun isCjk(c: Char): Boolean = c.code in 0x3000..0x9FFF || c.code in 0xAC00..0xD7AF ||
    c.code in 0xF900..0xFAFF || c.code in 0xFF00..0xFFEF

/** Whether [text] is one whole SVG document (as the desktop's `is_svg`). */
internal fun isSvgText(text: String): Boolean = text.trimStart('\uFEFF').trim().let {
    (it.startsWith("<svg") || it.startsWith("<?xml")) && "<svg" in it && it.endsWith("</svg>")
}
