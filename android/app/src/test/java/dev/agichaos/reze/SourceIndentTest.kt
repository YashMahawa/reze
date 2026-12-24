package dev.agichaos.reze

import android.text.style.LeadingMarginSpan
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** Wrapped lines hang under their own line's prefix, whatever was edited above. */
@RunWith(RobolectricTestRunner::class)
class SourceIndentTest {
    private fun editor(text: String) = NativeSourceEditor(RuntimeEnvironment.getApplication()) {}.apply { setText(text) }
    /** The margin spans the layout adds up for the line holding [word]. */
    private fun NativeSourceEditor.marks(word: String): Int {
        val source = text!!
        val at = source.indexOf(word)
        val start = source.lastIndexOf('\n', at) + 1
        val end = source.indexOf('\n', at).let { if (it < 0) source.length else it }
        return source.getSpans(start, end, LeadingMarginSpan::class.java).count { source.getSpanStart(it) in start until end || source.getSpanEnd(it) > start }
    }

    @Test fun marksOfReplacedLinesDoNotPileUpOnTheNextLine() {
        val before = "{\n      \"a\": 1,\n      \"b\": 2\n}\nFinal `2(1,4(3,x))` has the same height\nlast"
        val editor = editor(before)
        assertEquals(1, editor.marks("\"a\""))
        assertEquals(0, editor.marks("Final"))
        val source = editor.text!!
        val from = source.indexOf("a\": 1")
        source.replace(from, source.indexOf("}") + 1, "c\": 3\n}")
        assertEquals(1, editor.marks("\"c\""))
        assertEquals(0, editor.marks("Final"))
        assertEquals(0, editor.marks("last"))
    }

    @Test fun removedItemsLeaveTheNextLineItsOwnIndent() {
        val editor = editor("intro\n- one\n- two\n- three\nplain\n")
        val source = editor.text!!
        source.delete(source.indexOf("one"), source.indexOf("three"))
        assertEquals(1, editor.marks("three"))
        assertEquals(0, editor.marks("plain"))
        source.delete(source.indexOf("- three"), source.indexOf("plain"))
        assertEquals(0, editor.marks("plain"))
        assertTrue(source.toString() == "intro\nplain\n")
    }

    /** A long note is loaded in pieces: the last indent of each must not grow over the text that follows. */
    @Test fun aLongNoteLoadedInPiecesKeepsEachLinesOwnIndent() {
        val step = "```reze-steps\n{\n  \"steps\": [\n    {\n      \"body\": \"\uD83C\uDF33 the left child keeps its place, and the tree stays balanced\"\n    }\n  ]\n}\n```\n\n" +
            "Final `2(1,4(3,\u2205))` has the same height 2 as the starting tree.\n\n"
        val note = step.repeat(60)
        for (live in listOf(false, true)) {
            val activity = org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).setup().get()
            val editor: NativeSourceEditor = if (live) NativeLiveEditor(activity, {}, { null }, sourceMode = true) else NativeSourceEditor(activity) {}
            activity.setContentView(editor)
            editor.bind(note, 0xff000000.toInt(), 40f, 1.4f, 0, 0)
            val looper = org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
            repeat(400) { looper.idleFor(java.time.Duration.ofMillis(16)) }
            val source = editor.text!!
            assertEquals("loaded, live=$live", note.length, source.length)
            var start = 0
            for (line in note.split('\n')) {
                val prefix = MarkdownEditing.hangingPrefix(line, 0, line.length)
                // What the layout adds up for the line.
                val margin = source.getSpans(start, start + line.length + 1, LeadingMarginSpan::class.java)
                    .filter { source.getSpanStart(it) <= start + line.length && source.getSpanEnd(it) > start }.sumOf { it.getLeadingMargin(false) }
                val wanted = if (prefix == 0) 0 else editor.paint.measureText(line, 0, prefix).toInt()
                assertEquals("live=$live at $start: $line", wanted, margin)
                start += line.length + 1
            }
        }
    }
}
