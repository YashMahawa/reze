package dev.supermd.studio

import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import dev.agichaos.reze.R

/** Manrope at the weights Read uses, from the one variable font (as GTK and Windows bundle it). */
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
private val MANROPE = FontFamily(listOf(400, 500, 600, 650, 700, 800).map { w ->
    Font(R.font.manrope, FontWeight(w), variationSettings = FontVariation.Settings(FontVariation.weight(w)))
})

@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
internal val JETBRAINS_MONO = FontFamily(listOf(400, 700).map { w ->
    Font(R.font.jetbrains_mono, FontWeight(w), variationSettings = FontVariation.Settings(FontVariation.weight(w)))
})

/**
 * The reading font chosen in Settings (Manrope by default, as on Linux and
 * Windows), or an imported font by family name.
 */
internal fun readingFontFamily(font: String, imported: (String) -> java.io.File?): FontFamily = when (font) {
    "Manrope", "sans", "" -> MANROPE
    "roboto", "noto" -> FontFamily.SansSerif
    "serif" -> FontFamily.Serif
    "mono" -> JETBRAINS_MONO
    "system" -> FontFamily.Default
    else -> imported(font)?.let { file -> runCatching { FontFamily(Font(file)) }.getOrNull() } ?: MANROPE
}

/** The reading column: [percent] of the screen, or of a 720 dp measure on wider ones, never closer than 12 dp to the edges. */
internal fun readingColumn(available: Float, percent: Float): Float =
    minOf(available - 24f, minOf(available, 720f) * percent.coerceIn(50f, 150f) / 100f).coerceAtLeast(200f.coerceAtMost(available))
