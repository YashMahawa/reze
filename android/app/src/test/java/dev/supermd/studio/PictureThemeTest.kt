package dev.supermd.studio

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PictureThemeTest {
    private val paper = 0xff1a1110.toInt()
    private val ink = 0xfff1dedc.toInt()
    private val white = 0xffffffff.toInt()
    private val black = 0xff000000.toInt()

    private fun luma(c: Int) = ((c shr 16 and 255) * 54 + (c shr 8 and 255) * 183 + (c and 255) * 19) / 256

    /** A white page with a few lines of [line] ink: a drawing. */
    private fun drawing(line: Int) = IntArray(200 * 200) { if (it / 200 % 40 < 2) line else white }

    @Test fun drawingTakesTheThemesPaperAndInk() {
        val pixels = drawing(black)
        assertTrue(adaptPixels(pixels, 200, 200, "auto", true, paper, ink, false))
        assertTrue(luma(pixels[0]) > 200)
        assertTrue(luma(pixels[200 * 10]) < 40)
    }

    @Test fun photosAreLeftAlone() {
        val photo = IntArray(200 * 200) { val x = it % 200; val y = it / 200; (0xff shl 24) or (x shl 16) or (y shl 8) or (x + y) / 2 }
        val before = photo.copyOf()
        assertFalse(diagramLike(photo, 200, 200))
        assertFalse(adaptPixels(photo, 200, 200, "auto", true, paper, ink, false))
        assertArrayEquals(before, photo)
    }

    @Test fun darkColouredLinesAreLiftedOnADarkPage() {
        val navy = 0xff00008b.toInt()
        val pixels = drawing(navy)
        assertTrue(adaptPixels(pixels, 200, 200, "auto", true, paper, ink, true))
        val line = androidx.compose.ui.graphics.Color(pixels[0])
        val page = androidx.compose.ui.graphics.Color(pixels[200 * 10])
        assertTrue("${contrast(line, page)}", contrast(line, page) >= 4f)
    }

    @Test fun aDarkDrawingStaysDarkOnADarkPage() {
        val pixels = IntArray(200 * 200) { if (it / 200 % 40 < 2) white else black }
        assertTrue(adaptPixels(pixels, 200, 200, "auto", true, paper, ink, true))
        assertTrue(luma(pixels[0]) > 200)
        assertTrue(luma(pixels[200 * 10]) < 40)
    }

    @Test fun contrastModeBacksTransparentDrawings() {
        val pixels = intArrayOf(0, black)
        assertTrue(adaptPixels(pixels, 2, 1, "contrast", true, paper, ink, true))
        assertArrayEquals(intArrayOf(0xffebebeb.toInt(), black), pixels)
    }
}
