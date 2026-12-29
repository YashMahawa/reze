package dev.agichaos.reze

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb

/**
 * HCT (CAM16 hue and chroma, L* tone), by the shared core
 * (`reze_document::seed_color`), so a seed gives the same tones in every app.
 */
internal data class Hct(val hue: Double, val chroma: Double, val tone: Double) {
    val argb: Int get() = solve(hue, chroma, tone)

    companion object {
        fun of(argb: Int): Hct = SharedCore.hct(argb).let { (hue, chroma, tone) -> Hct(hue, chroma, tone) }

        /** The exact colour, or the most chromatic in sRGB. */
        fun solve(hueDegrees: Double, chroma: Double, tone: Double): Int = SharedCore.solve(hueDegrees, chroma, tone)
    }
}

/** "#rrggbb" seed accent, or null for named accents. */
internal fun seedOf(accent: String): Int? =
    accent.takeIf { it.length == 7 && it[0] == '#' }?.substring(1)?.toIntOrNull(16)?.let { it or (0xff shl 24) }
internal fun seedHex(argb: Int) = "#%06x".format(argb and 0xffffff)

/** The light or dark scheme a seed gives, the same as on the desktop. */
internal fun seedScheme(seed: Hct, dark: Boolean): ColorScheme =
    schemeOfRoles(dark, SharedCore.seedRoles(seed.hue, seed.chroma, seed.tone, dark).map { Color(it) })

/** The named accents as seeds, the same hues as Linux; Reze red is the fallback. */
internal val NAMED_SEEDS = mapOf("red" to "#c42424", "blue" to "#386aaf", "green" to "#386a57", "violet" to "#7255a5", "rose" to "#a34569", "amber" to "#996300")
internal const val DEFAULT_SEED = "#c42424"
/** First-run accent: the Reze red palette, not the wallpaper (System stays a choice). */
internal const val DEFAULT_ACCENT = "red"
internal fun namedSeed(accent: String): Int? = seedOf(accent) ?: NAMED_SEEDS[accent]?.let(::seedOf)

/** Seed tone moved only as far as legibility needs: light primaries against tone 90 surfaces, dark against tone 22. */
internal fun seedPrimaryTone(tone: Double, dark: Boolean): Double = SharedCore.seedPrimaryTone(tone, dark)

/** Keeps a seed's primary and on-primary at 4.5:1 on every surface. */
internal fun keepSeedReadable(scheme: ColorScheme, dark: Boolean): ColorScheme {
    val surfaces = listOf(scheme.surface, scheme.surfaceContainerLow, scheme.surfaceContainerHigh, scheme.surfaceContainerHighest)
    var primary = scheme.primary
    var hct = Hct.of(primary.toArgb())
    var tone = hct.tone
    while (surfaces.any { contrast(primary, it) < 4.5f } && tone in 1.0..99.0) { tone += if (dark) 1 else -1; primary = Color(Hct.solve(hct.hue, hct.chroma, tone)) }
    val onPrimary = if (contrast(scheme.onPrimary, primary) >= 4.5f) scheme.onPrimary else listOf(Color.White, Color(0xff111111)).maxBy { contrast(it, primary) }
    return scheme.copy(primary = primary, surfaceTint = primary, onPrimary = onPrimary)
}
