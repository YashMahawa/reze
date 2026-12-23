package dev.supermd.studio

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance

internal fun contrast(foreground: Color, background: Color): Float {
    val a=foreground.luminance();val b=background.luminance()
    return (maxOf(a,b)+.05f)/(minOf(a,b)+.05f)
}
/** Pure black: neutral surfaces and an ink short of white, which glares on
 * black (as desktop's `black_role`). The accent keeps its hue; an imported
 * theme without a black variant gets a grey one. */
internal fun pureBlack(base:ColorScheme,imported:Boolean):ColorScheme {
    val neutral=manualAccent("neutral",true)
    val accented=if(imported)neutral.copy(primary=Color(0xffd4d4d4),onPrimary=Color(0xff151515),primaryContainer=Color(0xff303030),onPrimaryContainer=Color(0xffeeeeee))else base
    return accented.copy(background=Color.Black,surface=Color.Black,surfaceDim=Color.Black,surfaceContainerLowest=Color.Black,
        surfaceContainerLow=Color(0xff0f0f0f),surfaceContainer=Color(0xff0f0f0f),surfaceContainerHigh=Color(0xff212121),surfaceContainerHighest=Color(0xff212121),
        surfaceBright=neutral.surfaceBright,surfaceVariant=Color(0xff212121),onBackground=Color(0xffd6d6d6),onSurface=Color(0xffd6d6d6),onSurfaceVariant=Color(0xffadadad),
        outline=neutral.outline,outlineVariant=Color(0xff484848))
}
/** Tonal buttons and chosen rows of the built-in palettes: the raised surface
 * with a touch of the accent, as on the desktop. */
internal fun calmContainers(scheme:ColorScheme,dark:Boolean):ColorScheme =
    scheme.copy(secondaryContainer=scheme.primary.copy(alpha=if(dark).12f else .1f).compositeOver(scheme.surfaceContainerHigh),onSecondaryContainer=scheme.onSurface)
/** The theme's own colours for headings and links in Read, where it has readable ones. */
internal data class ReadInk(val heading:Color?=null,val link:Color?=null)
internal val LocalReadInk=androidx.compose.runtime.staticCompositionLocalOf {ReadInk()}
internal fun readInk(theme:org.json.JSONObject?,mode:String,dark:Boolean,paper:Color):ReadInk {
    val roles=themeVariant(theme,mode,dark)?.optJSONObject("colors")
    fun ink(role:String)=roles?.optString(role)?.takeIf {Regex("#[0-9a-fA-F]{6}").matches(it)}
        ?.let {Color(android.graphics.Color.parseColor(it))}?.takeIf {contrast(it,paper)>=4.5f}
    return ReadInk(ink("heading"),ink("link"))
}
// Google's Material Color Utilities TONALSPOT roles, same seeds as desktop.
internal fun accentColors(base:ColorScheme,name:String,dark:Boolean):ColorScheme {
    namedSeed(name)?.let { return seedScheme(Hct.of(it), dark) }
    return if(name=="system") base else manualAccent(name,dark)
}
