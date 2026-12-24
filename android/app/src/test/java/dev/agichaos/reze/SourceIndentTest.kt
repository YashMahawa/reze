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
}
