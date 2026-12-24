package dev.agichaos.reze

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which pictures sit in a box, and which are drawings, whose box is as wide as the page. */
class DrawingBoxTest {
    @Test fun drawingsAreSvgFiles() {
        assertTrue(isDrawing("assets/Tree.SVG"))
        assertTrue(isDrawing("plots/a.svg?v=2"))
        assertTrue(isDrawing("data:image/svg+xml;base64,AAAA"))
        assertFalse(isDrawing("photo.jpg"))
        assertFalse(isDrawing(""))
    }

    @Test fun photosAreBoxedButIconsAreNot() {
        assertTrue(photoBoxed(320f, 180f))
        assertTrue(photoBoxed(25f, 25f))
        assertFalse(photoBoxed(24f, 24f))
        assertFalse(photoBoxed(90f, 20f))
    }

    @Test fun anSvgsSizeComesFromItsOpeningTag() {
        assertEquals(640f to 320f, svgSize("<?xml version=\"1.0\"?><svg xmlns=\"x\" viewBox=\"0 0 640 320\"><rect width=\"3\"/>"))
        assertEquals(24f to 24f, svgSize("<svg width='24px' height='24' viewBox='0 0 960 960'>"))
        assertEquals(120f to 60f, svgSize("<svg\n width=\"90pt\" height=\"45pt\">"))
        assertEquals(200f to 100f, svgSize("<svg width=\"100%\" viewBox=\"0,0,200,100\">"))
        assertNull(svgSize("not a drawing"))
    }
}
