package dev.supermd.studio

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Full screen's toolbar comes back on a tap on Read's page, as Read lays it out. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w360dp-h800dp-xxhdpi")
class ReadPageTapTest {
    @get:Rule val composeRule = createComposeRule()

    private var taps = 0

    private fun page() = composeRule.setContent {
        // Read's own nesting: selectable text inside the zoomable page.
        SelectionContainer {
            ZoomablePage(1f, {}, rememberLazyListState(), onTap = { taps++ }) {
                LazyColumn(Modifier.fillMaxSize().testTag("page")) {
                    items(40) { Text("A line of the note to read, number $it", Modifier.fillMaxWidth().height(48.dp)) }
                }
            }
        }
    }

    @Test fun aTapOnTheTextIsReported() {
        page()
        composeRule.onNodeWithTag("page").performTouchInput { click(center) }
        composeRule.waitForIdle()
        assertEquals(1, taps)
    }

    @Test fun scrollingIsNotATap() {
        page()
        composeRule.onNodeWithTag("page").performTouchInput { swipeUp() }
        composeRule.waitForIdle()
        assertEquals(0, taps)
    }

    @Test fun aLongPressIsNotATap() {
        // No selectable text here: a long press on text starts a selection,
        // whose handles and toolbar Robolectric cannot show.
        composeRule.setContent {
            ZoomablePage(1f, {}, rememberLazyListState(), onTap = { taps++ }) {
                Box(Modifier.fillMaxSize().testTag("page"))
            }
        }
        composeRule.onNodeWithTag("page").performTouchInput { longClick(center) }
        composeRule.waitForIdle()
        assertEquals(0, taps)
        composeRule.onNodeWithTag("page").performTouchInput { click(center) }
        composeRule.waitForIdle()
        assertEquals(1, taps)
    }
}
