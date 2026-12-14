package dev.supermd.studio

import android.graphics.Paint
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** B15: Live callout cards get Read's padding above the title and below the last line. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LiveCardPaddingTest {
    private fun metrics() = Paint.FontMetricsInt().apply { top = -40; ascent = -36; descent = 10; bottom = 12 }

    @Test fun firstLineGetsTopPaddingOnly() {
        val fm = metrics()
        CardPadding.apply(lineStart = 100, lineEnd = 130, spanStart = 100, spanEnd = 200, top = 31, bottom = 40, fm = fm)
        assertEquals(-67, fm.ascent); assertEquals(-71, fm.top)
        assertEquals(10, fm.descent); assertEquals(12, fm.bottom)
    }

    @Test fun lastLineGetsBottomPaddingOnly() {
        val fm = metrics()
        CardPadding.apply(lineStart = 170, lineEnd = 201, spanStart = 100, spanEnd = 200, top = 31, bottom = 40, fm = fm)
        assertEquals(-36, fm.ascent); assertEquals(50, fm.descent); assertEquals(52, fm.bottom)
    }

    @Test fun aWrappedLineUndoesTheTopPaddingItInherits() {
        // The layout passes the next wrapped line the metrics the first line left.
        val natural = IntArray(2)
        val fm = metrics()
        CardPadding.apply(lineStart = 100, lineEnd = 130, spanStart = 100, spanEnd = 200, top = 31, bottom = 40, fm = fm, natural = natural)
        CardPadding.apply(lineStart = 130, lineEnd = 160, spanStart = 100, spanEnd = 200, top = 31, bottom = 40, fm = fm, natural = natural)
        assertEquals(-36, fm.ascent); assertEquals(-40, fm.top)
    }

    @Test fun middleLineIsUntouched() {
        val fm = metrics()
        CardPadding.apply(lineStart = 130, lineEnd = 170, spanStart = 100, spanEnd = 200, top = 31, bottom = 40, fm = fm)
        assertEquals(-36, fm.ascent); assertEquals(10, fm.descent)
    }

    @Test fun oneLineCardGetsBoth() {
        val fm = metrics()
        CardPadding.apply(lineStart = 100, lineEnd = 120, spanStart = 100, spanEnd = 119, top = 31, bottom = 40, fm = fm)
        assertEquals(-67, fm.ascent); assertEquals(50, fm.descent)
    }

    @Test fun paddingMatchesRead() {
        // 12 dp above; 14 dp plus 0.3 em below, at 2.625x density and 18 sp text.
        assertEquals(31, NativeLiveEditor.cardPadTop(2.625f))
        assertEquals((14 * 2.625f + 0.3f * 47.25f).toInt(), NativeLiveEditor.cardPadBottom(2.625f, 47.25f))
    }
}
