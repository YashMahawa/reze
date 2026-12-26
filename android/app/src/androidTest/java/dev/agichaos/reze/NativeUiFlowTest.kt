package dev.agichaos.reze

import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * The native (Compose + EditText) replacements for the WebView-era StudioUiTest
 * flows: open a note, switch Live/Source/Read, edit with undo/redo, contents in
 * every mode, Settings over a raised keyboard, the export sheet and the folder
 * drawer. Every test works on its own scratch note and closes it afterwards.
 */
class NativeUiFlowTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private lateinit var model: StudioViewModel
    private var scratchId: String? = null
    private var previousMode = "live"
    private var imeSetting: Int? = null

    @Before fun openScratchNote() {
        repeat(2) { if (compose.onAllNodesWithText("Continue").fetchSemanticsNodes().isNotEmpty()) compose.onNodeWithText("Continue").performClick() }
        compose.onAllNodesWithText("Explore the sample").fetchSemanticsNodes().firstOrNull()?.let { compose.onNodeWithText("Explore the sample").performClick() }
        model = ViewModelProvider(compose.activity)[StudioViewModel::class.java]
        previousMode = model.state.value.mode
        compose.runOnIdle { model.mode("live"); model.newNote("Flow scratch", NOTE) }
        compose.waitUntil(10_000) { model.state.value.active.content == NOTE }
        scratchId = model.state.value.active.id
        compose.waitUntil(15_000) { compose.onAllNodes(hasContentDescription("More actions") and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
    }

    @After fun closeScratchNote() {
        imeSetting?.let { shell("settings put secure show_ime_with_hard_keyboard $it") }
        compose.runOnIdle {
            scratchId?.let { model.close(it, discardChanges = true) }
            model.mode(previousMode)
        }
    }

    @Test fun switchesLiveSourceReadAndKeepsTheNote() {
        compose.onNodeWithText("Source").performClick()
        compose.waitUntil(5_000) { editor<NativeSourceEditor>()?.text?.toString() == NOTE }
        compose.runOnIdle { assertEquals("editor", model.state.value.mode) }
        compose.onNodeWithText("Read").performClick()
        compose.waitUntil(5_000) { compose.onAllNodes(hasText("Second section")).fetchSemanticsNodes().isNotEmpty() }
        compose.runOnIdle { assertEquals("reader", model.state.value.mode) }
        compose.onNodeWithText("Live").performClick()
        compose.waitUntil(5_000) { editor<NativeLiveEditor>()?.text?.toString() == NOTE }
        compose.runOnIdle { assertEquals(NOTE, model.state.value.active.content) }
    }

    @Test fun contentsListsHeadingsInLiveAndSource() {
        for (mode in listOf("Live", "Source")) {
            // Jumping in Live hides the reading chrome, so switch through the model.
            compose.runOnIdle { model.mode(if (mode == "Live") "live" else "editor") }
            compose.waitForIdle()
            // The editors publish their outline after a short debounce.
            compose.waitUntil(5_000) { model.headings.value.map { it.title } == listOf("Flow scratch", "Second section") }
            compose.onNodeWithContentDescription("Open files").performClick()
            compose.onNodeWithText("Contents").performClick()
            compose.waitUntil(5_000) { compose.onNodeWithText("Second section").isDisplayed() }
            // Jumping slides the drawer offscreen and moves the caret to the heading.
            compose.onNodeWithText("Second section").performClick()
            compose.waitUntil(5_000) { !compose.onNodeWithText("Second section").isDisplayed() }
            val expected = NOTE.indexOf("## Second section")
            if (mode == "Source") compose.waitUntil(5_000) { editor<NativeSourceEditor>()?.selectionStart == expected }
        }
    }

    @Test fun editsUndoAndRedoInSource() {
        compose.onNodeWithText("Source").performClick()
        compose.waitUntil(5_000) { editor<NativeSourceEditor>() != null }
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val source = editor<NativeSourceEditor>()!!
            source.text!!.insert(source.text!!.length, "Typed line\n")
        }
        compose.waitUntil(5_000) { model.state.value.active.content == NOTE + "Typed line\n" }
        compose.onNodeWithContentDescription("Undo (Ctrl+Z)").performClick()
        compose.waitUntil(5_000) { model.state.value.active.content == NOTE }
        compose.onNodeWithContentDescription("Redo (Ctrl+Y)").performClick()
        compose.waitUntil(5_000) { model.state.value.active.content == NOTE + "Typed line\n" }
    }

    @Test fun settingsHidesTheKeyboardAndBackReturns() {
        imeSetting = android.provider.Settings.Secure.getInt(compose.activity.contentResolver, "show_ime_with_hard_keyboard", 0)
        shell("settings put secure show_ime_with_hard_keyboard 1")
        compose.onNodeWithText("Source").performClick()
        compose.waitUntil(5_000) { editor<NativeSourceEditor>() != null }
        // A real tap, as a person would focus the editor and raise the keyboard.
        val (x, y) = onMain {
            val source = editor<NativeSourceEditor>()!!
            val at = IntArray(2).also(source::getLocationOnScreen)
            // Tap real text. The blank padding below a short note is for reading.
            val offset = NOTE.indexOf("paragraph") + 3
            val line = source.layout.getLineForOffset(offset)
            val x = source.layout.getPrimaryHorizontal(offset).toInt()
            val y = (source.layout.getLineTop(line) + source.layout.getLineBaseline(line)) / 2
            (at[0] + source.totalPaddingLeft + x) to (at[1] + source.totalPaddingTop - source.scrollY + y)
        }
        shell("input tap $x $y")
        compose.runOnIdle {
            val source = editor<NativeSourceEditor>()!!
            source.arm()
            source.requestFocus()
            source.context.getSystemService(android.view.inputmethod.InputMethodManager::class.java).showSoftInput(source, 0)
        }
        awaitIme(shown = true)
        compose.onNodeWithContentDescription("More actions").performClick()
        compose.onNodeWithText("Settings").performClick()
        awaitIme(shown = false)
        compose.onNodeWithText("Language").assertExists()
        compose.onNodeWithText("Language").performClick()
        compose.onNodeWithText("System default").assertExists()
        compose.onNodeWithText("हिन्दी").assertExists()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitUntil(5_000) { editor<NativeSourceEditor>() != null }
        Thread.sleep(500)
        assertTrue("Keyboard must not return over the note by itself", !imeShown())
    }

    @Test fun exportSheetOffersEveryFormat() {
        val portable = compose.activity.getString(R.string.format_reze)
        compose.onNodeWithContentDescription("More actions").performClick()
        compose.waitUntil(5_000) { compose.onAllNodes(hasText("Export") and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Export").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText(portable).fetchSemanticsNodes().isNotEmpty() }
        for (format in listOf("PDF", "Markdown", "ZIP")) compose.onAllNodesWithText(format).onFirst().assertExists()
        compose.onNodeWithText("Markdown").performClick()
        compose.onNodeWithText("Export Markdown").assertExists()
        compose.onNodeWithText(portable).performClick()
        compose.onNodeWithText("Your Markdown and images in one editable file.").assertExists()
    }

    @Test fun folderDrawerOpensWithFileActions() {
        compose.onNodeWithContentDescription("Open files").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Open folder").fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithText("Open note").onFirst().assertExists()
    }

    /** Runs [block] on the main thread; waitUntil conditions already run there. */
    private fun <T> onMain(block: () -> T): T {
        if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) return block()
        var result: Result<T>? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync { result = runCatching(block) }
        return result!!.getOrThrow()
    }

    private inline fun <reified T : View> editor(): T? = onMain {
        var found: T? = null
        fun walk(view: View) {
            if (found != null) return
            if (view is T && view.isShown) { found = view; return }
            if (view is ViewGroup) for (index in 0 until view.childCount) walk(view.getChildAt(index))
        }
        walk(compose.activity.window.decorView)
        found
    }


    private fun shell(command: String): String {
        val descriptor = InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { String(it.readBytes()) }
    }

    /** Observe the actual IME inset instead of the OS-specific dumpsys format. */
    private fun imeShown(): Boolean = onMain {
        WindowInsetsCompat.toWindowInsetsCompat(compose.activity.window.decorView.rootWindowInsets).isVisible(WindowInsetsCompat.Type.ime())
    }

    private fun awaitIme(shown: Boolean, timeoutMs: Long = 10_000) {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (imeShown() != shown && System.currentTimeMillis() < deadline) { compose.waitForIdle(); Thread.sleep(200) }
        assertEquals("keyboard shown", shown, imeShown())
    }

    private companion object {
        const val NOTE = "# Flow scratch\n\nFirst paragraph.\n\n## Second section\n\nMore text.\n"
    }
}
