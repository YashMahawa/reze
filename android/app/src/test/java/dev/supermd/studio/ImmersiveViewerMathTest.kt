package dev.supermd.studio

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ImmersiveViewerMathTest {
    @Test fun fitsTheLongerSideInsideTheBox() {
        assertEquals(0.5f, ViewerMath.fit(IntSize(2000, 1000), IntSize(1000, 2000)), 1e-4f)
        assertEquals(2f, ViewerMath.fit(IntSize(500, 400), IntSize(1000, 2000)), 1e-4f)
        assertEquals(1f, ViewerMath.fit(IntSize.Zero, IntSize(10, 10)), 0f)
    }

    @Test fun aFittedPictureCannotPanButAZoomedOneCanToItsEdges() {
        val image = IntSize(1000, 1000); val box = IntSize(1000, 2000)
        assertEquals(Offset.Zero, ViewerMath.bounds(image, box, 1f))
        val limit = ViewerMath.bounds(image, box, 4f)
        assertEquals(1500f, limit.x, 1e-3f)
        assertEquals(1000f, limit.y, 1e-3f)
        assertEquals(Offset(1500f, -1000f), ViewerMath.clamp(Offset(9000f, -9000f), limit))
    }

    @Test fun zoomingKeepsTheFocusPointStill() {
        val focus = Offset(200f, -100f)
        val (zoom, offset) = ViewerMath.zoomAround(Offset.Zero, 1f, 2f, focus)
        assertEquals(2f, zoom, 1e-4f)
        // The point under the finger: (focus - offset) / zoom maps back to the same picture point.
        assertEquals(focus.x, (focus.x - offset.x) / zoom * zoom + offset.x, 1e-3f)
        assertEquals(Offset(-200f, 100f), offset)
    }

    @Test fun animatedFramesStayInsideTheirBudget() {
        val (w, h) = gifDecodeSize(4000, 3000, 4096)
        assertTrue(w.toLong() * h * 4 <= 8L shl 20)
        assertEquals(4000f / 3000f, w.toFloat() / h, 0.01f)
        assertEquals(320 to 240, gifDecodeSize(320, 240, 4096))
        assertEquals(1 to 1, gifDecodeSize(0, 10, 100))
    }

    @Test fun aFittedPictureNeedsNoSharpRedraw() {
        // 4000 px drawn into a 1000 px box: more than a pixel per screen pixel.
        assertEquals(null, ViewerMath.sharpRegion(IntSize(4000, 2000), IntSize(1000, 2000), 1f, Offset.Zero))
        assertEquals(null, ViewerMath.sharpRegion(IntSize(4000, 2000), IntSize(1000, 2000), 4f, Offset.Zero))
    }

    @Test fun aZoomedPictureRedrawsOnlyThePartOnScreen() {
        val image = IntSize(4000, 2000); val box = IntSize(1000, 2000)
        // fit 0.25, zoom 8: the picture is 8000 x 4000 on screen, centred.
        val centre = ViewerMath.sharpRegion(image, box, 8f, Offset.Zero)!!
        assertEquals(8000f, centre.fullWidth, 1e-3f)
        assertEquals(3500f, centre.x, 1e-3f)
        assertEquals(1000f, centre.y, 1e-3f)
        assertEquals(1000, centre.width); assertEquals(2000, centre.height)
        assertEquals(0, centre.screenX); assertEquals(0, centre.screenY)
        // Panned to the picture's right edge: the region ends where the picture does.
        val limit = ViewerMath.bounds(image, box, 8f)
        val right = ViewerMath.sharpRegion(image, box, 8f, Offset(-limit.x, 0f))!!
        assertEquals(8000, (right.x + right.width).toInt())
        assertEquals(1000, right.width)
    }

    @Test fun aSmallZoomedPictureRedrawsWhereItSitsInTheBox() {
        // 500 x 400 at fit 2 (1000 x 800), zoomed 1.5x: 1500 x 1200, centred in 1000 x 2000.
        val region = ViewerMath.sharpRegion(IntSize(500, 400), IntSize(1000, 2000), 1.5f, Offset.Zero)!!
        assertEquals(250f, region.x, 1e-3f)
        assertEquals(0f, region.y, 1e-3f)
        assertEquals(1000, region.width); assertEquals(1200, region.height)
        assertEquals(0, region.screenX); assertEquals(400, region.screenY)
        assertTrue(region.fullWidth > 1499f)
    }
}
