package dev.agichaos.reze

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TablePictureTest {
    @Test
    fun aPhonesTableIsCopiedAtItsOwnSizeAndACoarseScreensAtTwice() {
        assertEquals(1f, tablePictureScale(1000f, 600f, 3f), 0f)
        assertEquals(2f, tablePictureScale(1000f, 600f, 1f), 0f)
    }

    @Test
    fun aHugeTableIsScaledDownNotCut() {
        for ((width, height) in listOf(1000f to 90_000f, 9_000f to 9_000f, 40_000f to 300f)) {
            val scale = tablePictureScale(width, height, 3f)
            assertTrue(scale > 0f && scale < 1f)
            assertTrue(width * scale <= 16_001f && height * scale <= 16_001f)
            assertTrue(width * scale * height * scale <= 24_100_000f)
        }
        assertEquals(0f, tablePictureScale(0f, 10f, 3f), 0f)
    }
}
