package dev.supermd.studio

import java.nio.file.Files
import java.util.Base64
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** PDF export stages a note's pictures where the native engine reads them:
 * Reze links pictures as `assets/<file>`, which the staging once refused,
 * so every image-bearing note failed to export. */
class PdfAssetStagingTest {
    private val svg = "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>".toByteArray()

    @Test
    fun assetsPathsAndFlatNamesStageButEscapesDoNot() {
        for (key in listOf("assets/a.png", "assets/my-shot_2.jpg", "picture.svg", "__font_Custom.ttf")) {
            assertTrue(key, isPdfStagingKey(key))
        }
        for (key in listOf("../x.png", "assets/../x.png", "assets/a/b.png", "/etc/hosts", "assets/..", "assets/.", "a b.png", "assets/", "")) {
            assertFalse(key, isPdfStagingKey(key))
        }
    }

    @Test
    fun dataUrlsAndBareBase64AreWrittenUnderAssets() {
        val dir = Files.createTempDirectory("pdf-staging").toFile()
        try {
            val encoded = Base64.getEncoder().encodeToString(svg)
            stagePdfAsset(dir, "assets/p.svg", "data:image/svg+xml;base64,$encoded")
            stagePdfAsset(dir, "flat.svg", encoded)
            assertArrayEquals(svg, dir.resolve("assets/p.svg").readBytes())
            assertArrayEquals(svg, dir.resolve("flat.svg").readBytes())
            val refused = runCatching { stagePdfAsset(dir, "../escape.svg", encoded) }
            assertTrue(refused.isFailure)
            assertFalse(dir.parentFile.resolve("escape.svg").exists())
        } finally {
            dir.deleteRecursively()
        }
    }
}
