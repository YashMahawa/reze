package dev.supermd.studio

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.toArgb
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File
import kotlin.math.abs

/**
 * Every built-in theme paints on Android as on the desktop, whose resolved
 * colours are in test-fixtures/theme-colours.json (written and checked by
 * `android_is_checked_against_these_colours` in desktop/gpui/src/palette.rs).
 */
@RunWith(RobolectricTestRunner::class)
class ThemeColoursTest {
    private val repo = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "public/palettes").isDirectory }
    private val desktop = JSONObject(File(repo, "test-fixtures/theme-colours.json").readText())

    /** `#rrggbbaa`, each channel within a rounding step. */
    private fun differs(wanted: String, found: Color): Boolean {
        val argb = found.toArgb()
        val channels = listOf(argb shr 16 and 255, argb shr 8 and 255, argb and 255, argb ushr 24)
        return channels.withIndex().any { (at, value) -> abs(value - wanted.substring(1 + 2 * at, 3 + 2 * at).toInt(16)) > 1 }
    }

    @Test fun everyBuiltInThemeHasTheDesktopsColours() {
        val ids = SWATCHES.filter { hasPaletteDocument(it.id) }.map { it.id }
        assertEquals(ids.toSet(), desktop.keys().asSequence().toSet())
        val wrong = mutableListOf<String>()
        for (id in ids) for (mode in listOf("light", "dark", "black")) {
            val dark = mode != "light"
            val path = if (id == "lazy-sunday") "public/themes/lazy-sunday-cats.supermd-theme.json" else "public/palettes/$id.json"
            val doc = JSONObject(File(repo, path).readText())
            // As MainActivity's Studio builds it.
            var base = keepSeedReadable(accentColors(manualAccent("blue", dark), themeAccent(doc, id), dark), dark)
            if (mode == "black") base = pureBlack(base, imported = false)
            val scheme = builtInScheme(customThemeColors(base, doc, mode, dark), id, doc, dark)
            val ink = themeInk(scheme, doc, mode, dark, imported = false)
            val found = mutableMapOf(
                "surface" to scheme.surface, "surface-low" to scheme.surfaceContainerLow, "surface-high" to scheme.surfaceContainerHigh,
                "text" to scheme.onSurface, "muted" to scheme.onSurfaceVariant, "outline" to scheme.outlineVariant,
                "primary" to scheme.primary, "on-primary" to scheme.onPrimary,
                "primary-container" to scheme.primaryContainer, "on-primary-container" to scheme.onPrimaryContainer,
                "secondary-container" to scheme.secondaryContainer, "on-secondary-container" to scheme.onSecondaryContainer,
                "tertiary" to scheme.tertiary, "tertiary-container" to scheme.tertiaryContainer, "on-tertiary-container" to scheme.onTertiaryContainer,
                "heading" to ink.heading!!, "link" to ink.link,
                "inline-code" to ink.codeBg, "code-text" to ink.codeText, "code-body" to ink.codeBody, "code-head" to ink.codeHead,
                "code-line" to ink.codeLine, "code-head-text" to ink.codeHeadText, "code-label" to ink.codeLabel,
                "output" to ink.outputFill, "output-text" to ink.outputText, "output-label" to ink.outputLabel,
                "error" to ink.errorFill, "error-text" to ink.errorText,
                "table-line" to ink.rowLine, "selection" to ink.selection, "find" to ink.find, "find-current" to ink.findCurrent,
                "settings-card" to ink.panel, "menu" to ink.menu,
            )
            ink.syntax.forEachIndexed { at, color -> found["syntax-$at"] = color }
            ink.pageSyntax.forEachIndexed { at, color -> found["page-syntax-$at"] = color }
            for (kind in listOf("note", "tip", "warning", "danger", "question", "answer", "example")) {
                val accent = calloutColor(kind, dark, scheme.primary)
                found["callout-$kind"] = accent
                found["callout-$kind-fill"] = accent.copy(alpha = .08f).compositeOver(scheme.surface)
            }
            val wanted = desktop.getJSONObject(id).getJSONObject(mode)
            val pattern = patternOf(themeStyle(doc, mode, dark, resolveAssets = false).optJSONObject("background"))
            assertEquals("$id $mode", wanted.keys().asSequence().toSet() - "pattern", found.keys as Set<String>)
            found.forEach { (role, color) -> if (differs(wanted.getString(role), color)) wrong += "$id $mode $role: ${wanted.getString(role)} here #%08x".format(color.toArgb()) }
            val expected = wanted.optJSONArray("pattern")
            if ((expected == null) != (pattern == null)) wrong += "$id $mode pattern"
            else if (expected != null && pattern != null) {
                if (expected.getString(0) != pattern.kind || differs(expected.getString(1), pattern.color.copy(alpha = pattern.opacity))) wrong += "$id $mode pattern: $expected here $pattern"
                assertEquals("$id $mode", numbers(expected), listOf(pattern.spacing, pattern.angle, pattern.size))
            }
        }
        assertTrue(wrong.joinToString("\n", "\n"), wrong.isEmpty())
    }

    private fun numbers(pattern: JSONArray) = (2..4).map { pattern.getDouble(it).toFloat() }
}
