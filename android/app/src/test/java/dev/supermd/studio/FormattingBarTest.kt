package dev.supermd.studio

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FormattingBarTest {
    @Test fun mapsAllDefaultHardwareFormattingShortcuts() {
        assertEquals("bold", markdownFormatActionForKey(KeyEvent.KEYCODE_B, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertEquals("italic", markdownFormatActionForKey(KeyEvent.KEYCODE_I, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertEquals("inline_code", markdownFormatActionForKey(KeyEvent.KEYCODE_E, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertEquals("inline_code", markdownFormatActionForKey(KeyEvent.KEYCODE_GRAVE, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertEquals("link", markdownFormatActionForKey(KeyEvent.KEYCODE_K, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertEquals("heading", markdownFormatActionForKey(KeyEvent.KEYCODE_H, isCtrlPressed = true, isShiftPressed = true, isAltPressed = false))
        assertEquals("list", markdownFormatActionForKey(KeyEvent.KEYCODE_L, isCtrlPressed = true, isShiftPressed = true, isAltPressed = false))
        assertEquals("quote", markdownFormatActionForKey(KeyEvent.KEYCODE_Q, isCtrlPressed = true, isShiftPressed = true, isAltPressed = false))
        assertEquals("quote", markdownFormatActionForKey(KeyEvent.KEYCODE_Q, isCtrlPressed = true, isShiftPressed = false, isAltPressed = true))
        assertEquals("inline_math", markdownFormatActionForKey(KeyEvent.KEYCODE_M, isCtrlPressed = true, isShiftPressed = true, isAltPressed = false))
    }

    @Test fun ignoresUnmodifiedOrConflictingKeyChords() {
        assertNull(markdownFormatActionForKey(KeyEvent.KEYCODE_B, isCtrlPressed = false, isShiftPressed = false, isAltPressed = false))
        assertNull(markdownFormatActionForKey(KeyEvent.KEYCODE_B, isCtrlPressed = true, isShiftPressed = true, isAltPressed = false))
        assertNull(markdownFormatActionForKey(KeyEvent.KEYCODE_H, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false))
        assertNull(markdownFormatActionForKey(KeyEvent.KEYCODE_B, isCtrlPressed = true, isShiftPressed = false, isAltPressed = true))
        assertNull(markdownFormatActionForKey(KeyEvent.KEYCODE_B, isCtrlPressed = true, isShiftPressed = false, isAltPressed = false, isMetaPressed = true))
    }

    @Test fun showsThePillWhereverANoteIsWritten() {
        for (mode in listOf("editor", "split", "live")) assertTrue(shouldShowFormattingPill(mode, editorReady = true, readerOverlay = false, fullscreen = false))
        assertFalse(shouldShowFormattingPill("reader", editorReady = true, readerOverlay = false, fullscreen = false))
        assertFalse(shouldShowFormattingPill("live", editorReady = false, readerOverlay = false, fullscreen = false))
        assertFalse(shouldShowFormattingPill("live", editorReady = true, readerOverlay = true, fullscreen = false))
        assertFalse(shouldShowFormattingPill("live", editorReady = true, readerOverlay = false, fullscreen = true))
    }

    @Test fun narrowPanesKeepTheMostUsedAndLoseNothing() {
        for (width in listOf(280f, 360f, 393f, 411f, 600f, 1000f)) {
            val (shown, rest) = fitPill(width)
            assertEquals(PILL_BUTTONS.toSet(), (shown + rest).toSet())
            assertTrue("bold" in shown && "italic" in shown)
            // Buttons, "more" and hide fit the width.
            if (width >= 320f) assertTrue((shown.size + (if (rest.isEmpty()) 1 else 2)) * PILL_SLOT_DP <= width - 24)
        }
        assertEquals(listOf("heading", "bold", "italic", "list", "task"), fitPill(360f).first)
        assertTrue(fitPill(800f).second.isEmpty())
    }

    @Test fun knowsTheInsideOfCodeAndMaths() {
        assertTrue(inFence("a\n```\n"))
        assertTrue(inFence("> ```kotlin\n> x\n"))
        assertTrue(inFence("$$\n"))
        assertFalse(inFence("```\n$$\n```\n"))
        assertFalse(inFence("plain\n"))
    }

    @Test fun hardwareShortcutsWorkWithoutSoftKeyboardWhenEditorIsFocused() {
        assertTrue(
            canTriggerHardwareFormatShortcut(
                mode = "live",
                editorFocused = true,
                readerReady = true,
                readerOverlay = false,
                modalOpen = false,
            )
        )
        assertFalse(
            canTriggerHardwareFormatShortcut(
                mode = "reader",
                editorFocused = true,
                readerReady = true,
                readerOverlay = false,
                modalOpen = false,
            )
        )
        assertFalse(
            canTriggerHardwareFormatShortcut(
                mode = "live",
                editorFocused = false,
                readerReady = true,
                readerOverlay = false,
                modalOpen = false,
            )
        )
    }
}
