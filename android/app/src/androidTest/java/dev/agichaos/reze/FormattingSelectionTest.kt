package dev.agichaos.reze

import android.accessibilityservice.AccessibilityServiceInfo
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Selecting text by touch while the formatting pill shows, in Live and Source. */
class FormattingSelectionTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private lateinit var model: StudioViewModel
    private var note: String? = null
    private var mode = "live"
    private var pill = true

    @Before fun open() {
        instrumentation.uiAutomation.serviceInfo = instrumentation.uiAutomation.serviceInfo.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        }
        shell("settings put secure show_ime_with_hard_keyboard 1")
        repeat(2) { if (compose.onAllNodesWithText("Continue").fetchSemanticsNodes().isNotEmpty()) compose.onNodeWithText("Continue").performClick() }
        compose.onAllNodesWithText("Explore the sample").fetchSemanticsNodes().firstOrNull()?.let { compose.onNodeWithText("Explore the sample").performClick() }
        model = ViewModelProvider(compose.activity)[StudioViewModel::class.java]
        mode = model.state.value.mode
        pill = model.state.value.formatButtons
    }

    @After fun close() = compose.runOnIdle {
        note?.let { model.close(it, discardChanges = true) }
        model.mode(mode)
        model.formatButtons(pill)
    }

    @Test fun liveBeforeTheFirstTap() = beforeTheFirstTap("live")
    @Test fun sourceBeforeTheFirstTap() = beforeTheFirstTap("editor")
    @Test fun liveWhileWriting() = whileWriting("live")
    @Test fun sourceWhileWriting() = whileWriting("editor")

    private fun beforeTheFirstTap(mode: String) {
        for (tools in listOf(true, false)) {
            fresh(mode, tools)
            doubleTap("ordinary")
            settled("first double tap, tools $tools", "ordinary")

            fresh(mode, tools)
            longPress("ordinary")
            settled("first long press, tools $tools", "ordinary")
        }
    }

    private fun whileWriting(mode: String) {
        for (tools in listOf(true, false)) {
            // Editing with the keyboard put away by itself: the taps bring it back.
            fresh(mode, tools)
            tap("Final"); if (mode == "live") tap("Final")
            awaitKeyboard(true)
            compose.runOnUiThread { hideKeyboard(editor()) }
            awaitKeyboard(false)
            doubleTap("ordinary")
            settled("double tap raising the keyboard, tools $tools", "ordinary")
            longPress("Final")
            settled("long press while writing, tools $tools", "Final")
            doubleTap("ordinary")
            settled("double tap while writing, tools $tools", "ordinary")

            // The end handle hangs under the end of the selection.
            val end = place("ordinary", atEnd = true)
            val density = compose.activity.resources.displayMetrics.density
            val y = end.second + 22 * density
            drag(end.first + 6 * density, y, end.first + 90 * density, y)
            SystemClock.sleep(500)
            compose.runOnIdle { assertTrue("the end handle drags in $mode", editor().selectionEnd > NOTE.indexOf("ordinary") + 9) }
        }
    }

    @Test fun switchingThePillKeepsTheSelection() {
        for (mode in listOf("live", "editor")) {
            fresh(mode, false)
            doubleTap("ordinary")
            settled("before in $mode", "ordinary")
            repeat(2) {
                compose.onNodeWithTag("formatting_toggle").performTouch()
                settled("switched ${it + 1} times in $mode", "ordinary")
            }
            compose.onNodeWithTag("formatting_toggle").performTouch()
            compose.onNodeWithTag("format_bold").performTouch()
            compose.waitUntil(5_000) { editor().text.toString() == NOTE.replace("ordinary", "**ordinary**") }
            // The caret alone stays too.
            compose.runOnIdle { editor().setSelection(5) }
            compose.onNodeWithTag("formatting_toggle").performTouch()
            SystemClock.sleep(400)
            compose.runOnIdle { assertTrue(editor().isFocused); assertTrue(editor().armed); assertEquals(5, editor().selectionEnd) }
        }
    }

    /** A new note in [mode], not touched yet. */
    private fun fresh(mode: String, tools: Boolean) {
        compose.runOnIdle {
            note?.let { model.close(it, discardChanges = true) }
            model.formatButtons(tools); model.mode(mode); model.newNote("Pick words", NOTE)
        }
        compose.waitUntil(10_000) { model.state.value.active.content == NOTE && runCatching { editor().text.toString() == NOTE }.getOrDefault(false) }
        note = model.state.value.active.id
        compose.waitUntil(5_000) { compose.onAllNodesWithTag("formatting_pill").fetchSemanticsNodes().isNotEmpty() == tools }
        SystemClock.sleep(900)
    }

    /** [word] is still selected, with the system's menu, once everything has come to rest. */
    private fun settled(what: String, word: String) {
        SystemClock.sleep(1_300)
        compose.runOnIdle {
            val editor = editor()
            val start = editor.text.toString().indexOf(word)
            assertEquals("$what: selection", start to start + word.length, editor.selectionStart to editor.selectionEnd)
        }
        assertTrue("$what: menu", instrumentation.uiAutomation.windows.any { it.root?.has("Copy") == true })
    }

    private fun AccessibilityNodeInfo.has(label: String): Boolean =
        text?.toString() == label || contentDescription?.toString() == label || (0 until childCount).any { getChild(it)?.has(label) == true }

    private fun place(word: String, atEnd: Boolean = false): Pair<Float, Float> = onMain {
        val editor = editor()
        val at = editor.text.toString().indexOf(word)
        val line = editor.layout.getLineForOffset(at)
        val x = editor.layout.getPrimaryHorizontal(if (atEnd) at + word.length else at + word.length / 2)
        val y = if (atEnd) editor.layout.getLineBottom(line) else (editor.layout.getLineTop(line) + editor.layout.getLineBaseline(line)) / 2 + 8
        val origin = IntArray(2).also(editor::getLocationOnScreen)
        origin[0] + editor.totalPaddingLeft + x to origin[1] + editor.totalPaddingTop - editor.scrollY + y.toFloat()
    }

    private fun send(action: Int, down: Long, x: Float, y: Float) {
        val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0).apply { source = InputDevice.SOURCE_TOUCHSCREEN }
        // Not waiting for the app: a finger does not either, and a double tap is timed by it.
        instrumentation.uiAutomation.injectInputEvent(event, false)
        event.recycle()
    }
    private fun press(x: Float, y: Float, hold: Long) {
        val down = SystemClock.uptimeMillis()
        send(MotionEvent.ACTION_DOWN, down, x, y); SystemClock.sleep(hold); send(MotionEvent.ACTION_UP, down, x, y)
    }
    private fun tap(word: String) { val (x, y) = place(word); press(x, y, 30); SystemClock.sleep(60) }
    private fun doubleTap(word: String) { val (x, y) = place(word); press(x, y, 30); SystemClock.sleep(60); press(x, y, 30) }
    private fun longPress(word: String) { val (x, y) = place(word); press(x, y, 900) }
    private fun drag(x: Float, y: Float, toX: Float, toY: Float) {
        val down = SystemClock.uptimeMillis()
        send(MotionEvent.ACTION_DOWN, down, x, y)
        for (step in 1..12) { SystemClock.sleep(16); send(MotionEvent.ACTION_MOVE, down, x + (toX - x) * step / 12, y + (toY - y) * step / 12) }
        send(MotionEvent.ACTION_UP, down, toX, toY)
    }
    /** A real touch, through the toolbar's own pointer handling. */
    private fun androidx.compose.ui.test.SemanticsNodeInteraction.performTouch() {
        val node = fetchSemanticsNode()
        val centre = node.positionOnScreen + androidx.compose.ui.geometry.Offset(node.size.width / 2f, node.size.height / 2f)
        press(centre.x, centre.y, 30)
        SystemClock.sleep(200)
    }

    private fun <T> onMain(block: () -> T): T {
        if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) return block()
        var result: Result<T>? = null
        instrumentation.runOnMainSync { result = runCatching(block) }
        return result!!.getOrThrow()
    }
    private fun editor(): NativeLiveEditor = onMain {
        var found: NativeLiveEditor? = null
        fun walk(view: View) {
            if (view is NativeLiveEditor && view.isShown) found = view
            else if (view is ViewGroup) for (index in 0 until view.childCount) walk(view.getChildAt(index))
        }
        walk(compose.activity.window.decorView)
        checkNotNull(found) { "no editor" }
    }
    private fun awaitKeyboard(shown: Boolean) {
        compose.waitUntil(10_000) {
            WindowInsetsCompat.toWindowInsetsCompat(compose.activity.window.decorView.rootWindowInsets).isVisible(WindowInsetsCompat.Type.ime()) == shown
        }
        SystemClock.sleep(700)
    }
    private fun shell(command: String) = instrumentation.uiAutomation.executeShellCommand(command).close()

    private companion object {
        // "Final" is far enough down for its menu not to cover "ordinary".
        const val NOTE = "# Pick words\n\nAn ordinary paragraph here with words after it.\n\nSome.\n\nMore.\n\nFinal paragraph.\n"
    }
}
