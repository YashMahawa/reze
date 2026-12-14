package dev.supermd.studio

import android.graphics.Paint
import android.text.DynamicLayout
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.style.LineHeightSpan
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** B15 follow-up: a wrapped one-paragraph card gets padding on its first and last lines only. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LiveCardPadLayoutTest {
    private class Pad : LineHeightSpan {
        val natural = IntArray(2)
        override fun chooseHeight(text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt) {
            val s = text as Spanned
            CardPadding.apply(start, end, s.getSpanStart(this), s.getSpanEnd(this), 30, 50, fm, natural)
        }
    }

    private val body = "A plain quote that runs long enough to wrap onto a second line in the editor so we can see both edges."

    private fun heights(layout: Layout) = (0 until layout.lineCount).map { layout.getLineBottom(it) - layout.getLineTop(it) }

    private fun check(build: (CharSequence, TextPaint) -> Layout) {
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 40f }
        val plain = heights(build(SpannableStringBuilder("$body\n\nNext"), paint))
        val pad = Pad()
        val text = SpannableStringBuilder("$body\n\nNext").apply { setSpan(pad, 0, body.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        val padded = heights(build(text, paint))
        val extra = padded.zip(plain).map { (a, b) -> a - b }
        val wrapped = plain.size - 2
        val expected = List(plain.size) { i -> when { wrapped == 1 && i == 0 -> 80; i == 0 -> 30; i == wrapped - 1 -> 50; else -> 0 } }
        assertEquals("extra height per line (plain $plain, padded $padded)", expected, extra)
    }

    @Test fun staticLayoutPadsOnlyTheEnds() = check { t, p -> StaticLayout.Builder.obtain(t, 0, t.length, p, 400).build() }

    @Test fun dynamicLayoutPadsOnlyTheEnds() = check { t, p -> DynamicLayout.Builder.obtain(t, p, 400).build() }
}
