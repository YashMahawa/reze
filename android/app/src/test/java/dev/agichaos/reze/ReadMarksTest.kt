package dev.agichaos.reze

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What Find marks on Read's page, and the folds it keeps. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w360dp-h800dp-xxhdpi")
class ReadMarksTest {
    @get:Rule val composeRule = createComposeRule()

    private fun run(text: String, kind: String = "text") = NativeReadRun(text, kind, 0, null)
    private fun block(kind: String, vararg runs: NativeReadRun, source: Int = 0, language: String = "") =
        NativeReadBlock(kind, 0, 0, 0, runs.toList(), language, source = source)
    private fun context(query: String, folds: MutableMap<String, Int> = mutableStateMapOf()) =
        ReadContext(16f, 1.5f, false, Color.Black, Color.Red, {}, { null }, null, highlight = query, highlightColor = Color.Yellow,
            currentColor = Color.Green, pattern = findPattern(query, false, false, false), folds = folds, plotsThemed = true)

    @Test fun aMatchInAFormulaIsAllOfIt() {
        val runs = listOf(run("so "), run("x^2 = y", "math"), run(" and x"))
        assertEquals(listOf(3..9, 15..15), runMatches(runs, findPattern("x", false, false, false)))
        // Two in one formula are one match; a copy runs over its edges.
        assertEquals(listOf(0..9), runMatches(runs, findPattern("so \$x^2", false, false, false)))
        assertEquals(1, runMatches(listOf(run("x + x", "math")), findPattern("x", false, false, false)).size)
    }

    @Test fun matchesAreShownAtTheFormulasPlaceAndAroundBreakMarks() {
        val runs = listOf(run("a "), run("x", "math"), run("b_c", "code"))
        // The formula stands as its Markdown; the code may break after "_".
        val shown = "a \$x\$b_\u200Bc"
        val places = listOf(0..1, 2..4, 5..8)
        assertEquals(listOf(2..4), shownMatches(listOf(2..2), runs, places, shown))
        assertEquals(listOf(5..8), shownMatches(listOf(3..5), runs, places, shown))
        assertEquals(listOf(8..8), shownMatches(listOf(5..5), runs, places, shown))
    }

    @Test fun theNthMatchIsFoundAmongTheTexts() {
        assertEquals(0 to 1, nthMatch(listOf(2, 0, 1), 1))
        assertEquals(2 to 0, nthMatch(listOf(2, 0, 1), 2))
        assertEquals(2 to 0, nthMatch(listOf(2, 0, 1), 9))
        assertEquals(null, nthMatch(emptyList(), 0))
    }

    @Test fun theCellHoldingTheMatchIsKnown() {
        val page = FindPage()
        val rows = listOf(block("tableRow", run("one\ttwo")), block("tableRow", run("three\ttwo two")))
        composeRule.setContent {
            CompositionLocalProvider(LocalFindPlace provides FindPlace(page, 4)) { Column { ReadItemView(ReadItem.Table(rows), context("two")) } }
        }
        composeRule.waitForIdle()
        composeRule.runOnIdle {
            assertEquals(1, page.resolve(FindStop(4, null, 0))!!.first.cell!!.index)
            val (unit, index) = page.resolve(FindStop(4, null, 2))!!
            assertEquals(3, unit.cell!!.index)
            assertEquals(1, index)
            val first = unit.area(0, Size.Zero).getBounds(); val second = unit.area(1, Size.Zero).getBounds()
            assertTrue(first.width > 0f)
            assertTrue("$first $second", second.left > first.right)
        }
    }

    @Test fun aCodeBlockStartsClosedAndComesBackAsItWasLeft() {
        val folds = mutableStateMapOf<String, Int>()
        var shown by mutableStateOf(true)
        val code = ReadItem.Single(block("code", run("val a = 1"), source = 12, language = "kotlin"))
        composeRule.setContent { if (shown) Column { ReadItemView(code, context("", folds)) } }
        fun open(count: Int) = composeRule.onAllNodesWithText("val a = 1").assertCountEquals(count)
        fun again() { shown = false; composeRule.waitForIdle(); shown = true; composeRule.waitForIdle() }
        // Closed at first; each state is there when the row comes back.
        open(0)
        composeRule.onNodeWithText("kotlin").performClick()
        open(1); again(); open(1)
        composeRule.onNodeWithText("kotlin").performClick()
        open(0); again(); open(0)
    }

    @Test fun onlyAWholeSvgPastesAsAPicture() {
        assertTrue(isSvgText("<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>\n"))
        assertFalse(isSvgText("<svg> starts an SVG"))
    }

    @Test fun blocksSayingTheSameFoldApart() {
        val first = block("code", run("a"), source = 0); val second = block("code", run("a"), source = 9)
        val repeats = repeatedBlocks(listOf(first, second))
        assertEquals(mapOf(9 to 1), repeats)
        assertFalse(foldKey(first, repeats) == foldKey(second, repeats))
    }
}
