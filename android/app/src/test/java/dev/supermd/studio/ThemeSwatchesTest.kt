package dev.supermd.studio

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@RunWith(RobolectricTestRunner::class)
class ThemeSwatchesTest {
    private val repo = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "public/palettes").isDirectory }

    @Test fun everyPaletteSwatchHasADocumentWithASeedAndBothVariants() {
        val palettes = SWATCHES.filter { hasPaletteDocument(it.id) && it.kind != SwatchKind.Cat }
        assertEquals(8, palettes.size)
        for (swatch in palettes) {
            val doc = JSONObject(File(repo, "public/palettes/${swatch.id}.json").readText())
            assertNotNull(swatch.id, seedOf(doc.getString("seed")))
            for (mode in listOf("light", "dark", "black")) {
                val colors = doc.getJSONObject("variants").getJSONObject(mode).getJSONObject("colors")
                listOf("primary", "heading", "surface-high").forEach { assertTrue("${swatch.id} $mode $it", colors.has(it)) }
            }
            assertEquals(seedOf(doc.getString("seed")), namedSeed(themeAccent(doc, "system")))
        }
        assertTrue(isPalette("lazy-sunday")); assertTrue(!isPalette("blue")); assertTrue(!isPalette("#386aaf"))
    }

    @Test fun everySwatchReadsWellInEveryMode() {
        for (swatch in SWATCHES.filter { hasPaletteDocument(it.id) }) {
            val path = if (swatch.kind == SwatchKind.Cat) "public/themes/lazy-sunday-cats.supermd-theme.json" else "public/palettes/${swatch.id}.json"
            val doc = JSONObject(File(repo, path).readText())
            for (mode in listOf("light", "dark", "black")) {
                val dark = mode != "light"
                var base = keepSeedReadable(accentColors(manualAccent("blue", dark), themeAccent(doc, swatch.id), dark), dark)
                if (mode == "black") base = pureBlack(base, imported = false)
                val scheme = customThemeColors(base, doc, mode, dark)
                val colors = doc.getJSONObject("variants").getJSONObject(mode).getJSONObject("colors")
                // The palette's own colours, none replaced for contrast.
                assertEquals("${swatch.id} $mode", colors.getString("text"), "#%06x".format(scheme.onSurface.toArgb() and 0xffffff))
                assertEquals("${swatch.id} $mode", colors.getString("primary"), "#%06x".format(scheme.primary.toArgb() and 0xffffff))
                val ink = themeInk(scheme, doc, mode, dark, imported = false)
                assertEquals(colors.getString("heading"), "#%06x".format(ink.heading!!.toArgb() and 0xffffff))
                assertEquals(colors.getString("link"), "#%06x".format(ink.link.toArgb() and 0xffffff))
                val built = builtInScheme(scheme, swatch.id, doc, dark)
                assertTrue("${swatch.id} $mode", contrast(built.onSecondaryContainer, built.secondaryContainer) >= 4.5f)
                for (ground in listOf(scheme.surface, scheme.surfaceContainer, scheme.surfaceContainerHighest))
                    for (ink in listOf(scheme.onSurface, scheme.onSurfaceVariant, scheme.primary)) assertTrue("${swatch.id} $mode", contrast(ink, ground) >= 4.5f)
            }
        }
        val grey = pureBlack(manualAccent("blue", true), imported = true)
        assertEquals(Color(0xffd4d4d4), grey.primary); assertEquals(Color.Black, grey.surface)
    }

    @Test fun patternsFollowTheWebEditionsBounds() {
        val dots = patternOf(JSONObject("""{"pattern":"dots","color":"#7255a5","opacity":0.9,"spacing":4}"""))!!
        assertEquals("dots", dots.kind); assertEquals(0.25f, dots.opacity); assertEquals(12f, dots.spacing)
        assertEquals(Color(0xff7255a5), dots.color)
        val paws = patternOf(JSONObject("""{"pattern":"paws","color":"#123456","spacing":20,"size":64}"""))!!
        assertEquals(16f, paws.size)
        assertNull(patternOf(JSONObject("""{"pattern":"none","color":"#123456"}""")))
        assertNull(patternOf(JSONObject("""{"pattern":"grid","color":"url(x)"}""")))
        assertNull(patternOf(null))
    }

    @Test fun aThemeDocumentsAccentWinsOverTheSetting() {
        assertEquals("violet", themeAccent(JSONObject("""{"accent":"violet"}"""), "blue"))
        assertEquals("#1d5f94", themeAccent(JSONObject("""{"seed":"#1d5f94"}"""), "blue"))
        assertEquals("blue", themeAccent(JSONObject("{}"), "blue"))
        assertEquals("blue", themeAccent(null, "blue"))
    }
}
