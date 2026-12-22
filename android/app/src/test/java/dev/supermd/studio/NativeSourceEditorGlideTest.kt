package dev.supermd.studio

import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.time.Duration

/** Source and Live keep gliding after a quick drag, as Read's list does. */
@RunWith(RobolectricTestRunner::class)
class NativeSourceEditorGlideTest {
    private fun editor(): NativeSourceEditor {
        val editor = NativeSourceEditor(RuntimeEnvironment.getApplication()) { }
        editor.setText((1..400).joinToString("\n") { "Line $it of a long note" })
        editor.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(800, View.MeasureSpec.EXACTLY))
        editor.layout(0, 0, 1080, 800)
        return editor
    }

    /** A quick upward drag of [distance] pixels over a few frames. */
    private fun drag(editor: NativeSourceEditor, distance: Float, frames: Int = 6) {
        val start = SystemClock.uptimeMillis()
        fun send(action: Int, y: Float, at: Long) {
            val event = MotionEvent.obtain(start, at, action, 540f, y, 0)
            editor.onTouchEvent(event)
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN, 700f, start)
        for (frame in 1..frames) send(MotionEvent.ACTION_MOVE, 700f - distance * frame / frames, start + 8L * frame)
        send(MotionEvent.ACTION_UP, 700f - distance, start + 8L * frames + 4)
    }

    private fun settle(editor: NativeSourceEditor, millis: Long) {
        var left = millis
        while (left > 0) {
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(16))
            editor.computeScroll()
            left -= 16
        }
    }

    @Test
    fun aQuickDragKeepsGlidingAfterTheFingerLifts() {
        val editor = editor()
        drag(editor, 300f)
        val lifted = editor.scrollY
        assertTrue("the drag moved the page ($lifted)", lifted > 0)
        settle(editor, 600)
        assertTrue("the page glided on from $lifted to ${editor.scrollY}", editor.scrollY > lifted + 50)
    }

    @Test
    fun aTouchStopsTheGlide() {
        val editor = editor()
        drag(editor, 300f)
        settle(editor, 48)
        val now = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, 540f, 400f, 0)
        editor.onTouchEvent(down)
        down.recycle()
        val caught = editor.scrollY
        settle(editor, 400)
        assertEquals(caught, editor.scrollY)
    }
}
