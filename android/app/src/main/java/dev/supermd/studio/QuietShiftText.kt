package dev.supermd.studio

import android.text.Editable
import android.text.SpanWatcher
import android.text.Spannable
import android.text.SpannableStringBuilder

/**
 * An editor text that spares the layout from re-measuring paragraphs an edit
 * did not touch.
 *
 * Typing one character moves every span after the caret by one, and
 * SpannableStringBuilder reports each move to DynamicLayout, which then
 * re-measures the paragraph of every bold, sized or replaced span below the
 * caret: in a styled 60 KB note that was four fifths of each keystroke.
 * Those paragraphs are unchanged (the edited one is re-measured by the text
 * change itself), so during an edit a span that only shifted by the edit's
 * length is not reported to the layout's watcher. Every other watcher
 * (selection, the input method, spell check) still hears every change.
 */
internal class QuietShiftText(source: CharSequence) : SpannableStringBuilder(source) {
    private var delta = 0
    private var depth = 0
    private val quiet = java.util.IdentityHashMap<SpanWatcher, SpanWatcher>(2)

    // The layout re-measures from inside these (see [Reflowing]).
    override fun setSpan(what: Any?, start: Int, end: Int, flags: Int) = Reflowing.during { super.setSpan(what, start, end, flags) }
    override fun removeSpan(what: Any?) = Reflowing.during { super.removeSpan(what) }

    override fun replace(start: Int, end: Int, tb: CharSequence, tbstart: Int, tbend: Int): SpannableStringBuilder {
        val outer = depth == 0
        val saved = delta
        delta = (tbend - tbstart) - (end - start)
        depth++
        try {
            return Reflowing.during { super.replace(start, end, tb, tbstart, tbend) }
        } finally {
            depth--
            delta = if (outer) 0 else saved
        }
    }

    @Suppress("UNCHECKED_CAST")
    override fun <T : Any?> getSpans(queryStart: Int, queryEnd: Int, kind: Class<T>?): Array<T> {
        val spans = super.getSpans(queryStart, queryEnd, kind)
        if (depth == 0 || delta == 0 || kind != SpanWatcher::class.java) return spans
        for (i in spans.indices) {
            val watcher = spans[i] as SpanWatcher
            if (watcher.javaClass.name != LAYOUT_WATCHER) continue
            spans[i] = quiet.getOrPut(watcher) { Quiet(watcher) } as T
        }
        return spans
    }

    private inner class Quiet(val inner: SpanWatcher) : SpanWatcher {
        override fun onSpanAdded(text: Spannable, what: Any, start: Int, end: Int) =
            inner.onSpanAdded(text, what, start, end)
        override fun onSpanRemoved(text: Spannable, what: Any, start: Int, end: Int) =
            inner.onSpanRemoved(text, what, start, end)
        override fun onSpanChanged(text: Spannable, what: Any, ostart: Int, oend: Int, nstart: Int, nend: Int) {
            if (depth > 0 && delta != 0 && nstart - ostart == delta && nend - oend == delta) return
            inner.onSpanChanged(text, what, ostart, oend, nstart, nend)
        }
    }

    object Factory : Editable.Factory() {
        override fun newEditable(source: CharSequence): Editable = QuietShiftText(source)
    }

    private companion object {
        const val LAYOUT_WATCHER = "android.text.DynamicLayout\$ChangeWatcher"
    }
}

/**
 * Whether the editor's layout is breaking lines now (main thread only). A
 * paragraph can only be indented at its start; a margin that is larger while
 * lines break than while they are drawn also keeps them off the far edge.
 */
internal object Reflowing {
    var depth = 0
        private set
    inline fun <T> during(block: () -> T): T { enter(); try { return block() } finally { leave() } }
    @PublishedApi internal fun enter() { depth++ }
    @PublishedApi internal fun leave() { depth-- }
}
