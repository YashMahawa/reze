package dev.agichaos.reze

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

    @Test fun everyToolIsInThePillOrThePanelOnce() {
        val all = PILL_BUTTONS + PANEL_TILES
        assertEquals(all.size, all.toSet().size)
        assertTrue(all.containsAll(MARKDOWN_FORMAT_SPECS.map { it.id }))
        assertEquals(12, PANEL_TILES.size)
    }

    @Test fun thePanelStaysOnlyForTogglesOnASelection() {
        assertTrue(panelStaysOpen("highlight", hasSelection = true))
        assertFalse(panelStaysOpen("highlight", hasSelection = false))
        for (block in listOf("table", "callout", "codeblock", "mathblock", "divider")) assertFalse(panelStaysOpen(block, hasSelection = true))
    }

    @Test fun thePageHoldsStillWhileKeyboardAndPanelSwap() {
        for (ime in listOf(800, 400, 0)) assertEquals(800, toolsReserve(ToolsPanel.Open, ime, 800))
        for (ime in listOf(0, 400, 800)) assertEquals(800, toolsReserve(ToolsPanel.Returning, ime, 800))
        assertEquals(0, toolsReserve(ToolsPanel.Closed, 0, 800))
        assertEquals(800, toolsReserve(ToolsPanel.Closed, 800, 800))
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

    @Test fun thePanelLetsGoOnlyOnceTheKeyboardIsThere() {
        for (ime in listOf(0, 400, 720, 799)) assertFalse(keyboardBack(ime, 800, 800))
        assertTrue(keyboardBack(800, 800, 800))
        // One a little shorter than the panel, once it stops.
        assertFalse(keyboardBack(700, 750, 800))
        assertTrue(keyboardBack(750, 750, 800))
        assertFalse(keyboardBack(0, 0, 800))
    }
}
