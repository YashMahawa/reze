package dev.supermd.studio

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PictureKindTest {
    private val white = 0xffffffff.toInt()
    private val black = 0xff000000.toInt()

    @Test fun aDrawingIsRecolouredAndAPhotoIsNot() {
        val drawing = IntArray(200 * 200) { if (it / 200 % 40 < 2) black else white }
        assertTrue(diagramLike(drawing, 200, 200))
        val photo = IntArray(200 * 200) { val x = it % 200; val y = it / 200; (0xff shl 24) or (x shl 16) or (y shl 8) or (x + y) / 2 }
        assertFalse(diagramLike(photo, 200, 200))
    }
}
