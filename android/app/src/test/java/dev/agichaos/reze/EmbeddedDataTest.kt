package dev.agichaos.reze

import android.os.Looper
import android.view.View
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.concurrent.TimeUnit

/** A note with a picture's data written into it opens and edits like any other. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class EmbeddedDataTest {
    private val data = "data:image/svg+xml;base64," + "PHN2ZyB4bWxucz0iaHR0cDovL3d3+/".repeat(50_000)
    private val note = "# Title\n\nSome words\n\n![Image]($data)\n\nAfter **bold** words\n"

    @Test fun onlyLongDataIsFound() {
        val range = embeddedData(note).single()
        assertEquals(data, note.substring(range.first, range.last + 1))
        assertTrue(embeddedData("![a](data:image/png;base64,AAAA) " + "word ".repeat(1_000)).isEmpty())
    }

    @Test fun aMegabyteOfItOpensPastesAndEditsQuickly() {
        listOf<(android.content.Context) -> NativeSourceEditor>({ NativeSourceEditor(it) {} },
            // Live's own mode waits for the native parser, which tests do not have; it loads by the same code.
            { NativeLiveEditor(it, {}, { null }, sourceMode = true) }).forEachIndexed { index, make ->
            val activity = Robolectric.buildActivity(android.app.Activity::class.java).setup().get()
            val editor = make(activity)
            activity.setContentView(editor)
            fun frame() {
                editor.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(2000, View.MeasureSpec.EXACTLY))
                editor.layout(0, 0, 1080, 2000)
                shadowOf(Looper.getMainLooper()).idleFor(16, TimeUnit.MILLISECONDS)
            }
            val begun = System.nanoTime()
            editor.bind(note, android.graphics.Color.BLACK, 48f, 1.5f, 0, 40)
            var frames = 0
            while (editor.text!!.length < note.length && frames < 400 && System.nanoTime() - begun < 20_000_000_000) { frame(); frames++ }
            assertEquals("editor $index after $frames frames", note, editor.text.toString())
            frame()
            assertTrue("lines ${editor.layout.lineCount}", editor.layout.lineCount < 20)
            // Pasted again on the same line, then typed beside it.
            val at = note.indexOf("After")
            editor.text!!.insert(at, "![b]($data)\n")
            editor.text!!.insert(note.indexOf("![Image]"), "x")
            frame()
            val took = (System.nanoTime() - begun) / 1_000_000
            println("EMBEDDED editor $index: $frames frames, $took ms")
            assertTrue("editor $index took $took ms", took < 15_000)
            assertEquals(note.length + data.length + 8, editor.text!!.length)
        }
    }
}
