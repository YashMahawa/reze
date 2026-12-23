package dev.supermd.studio

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb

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
/** A built-in palette's scheme, with the roles its document leaves out derived as the
 * desktop derives them (`Palette::with_scheme` in desktop/gpui/src/palette.rs):
 * tonal buttons and chosen rows are the raised surface with a touch of the accent,
 * and lines and fills can be told from the page and the bars. */
internal fun builtInScheme(scheme:ColorScheme,accent:String,theme:org.json.JSONObject,dark:Boolean):ColorScheme {
    val grounds=listOf(scheme.surface,scheme.surfaceContainerLow)
    val tertiary=seedScheme(Hct.of(namedSeed(accent)?:seedOf(theme.optString("seed"))?:seedOf(DEFAULT_SEED)!!),dark)
    val tonal=mix(scheme.surfaceContainerHigh,scheme.primary,if(dark).12f else .1f)
    return scheme.copy(secondaryContainer=standOut(tonal,scheme.primary,grounds,1.3f),onSecondaryContainer=scheme.onSurface,
        outlineVariant=standOut(scheme.outlineVariant,scheme.primary,grounds,1.55f),
        tertiary=tertiary.tertiary,onTertiary=tertiary.onTertiary,tertiaryContainer=tertiary.tertiaryContainer,onTertiaryContainer=tertiary.onTertiaryContainer,
        surfaceContainerLowest=scheme.surface,surfaceDim=scheme.surface,surfaceBright=scheme.surfaceContainerHigh,surfaceVariant=scheme.surfaceContainerHigh,
        inverseSurface=scheme.onSurface,inverseOnSurface=scheme.surfaceContainerHigh)
}
/** [ink] over [ground]; `compositeOver` would round the amount to a 255th first. */
private fun mix(ground:Color,ink:Color,amount:Float)=
    Color(ground.red+(ink.red-ground.red)*amount,ground.green+(ink.green-ground.green)*amount,ground.blue+(ink.blue-ground.blue)*amount)
/** [color], mixed towards [ink] until it has [least] contrast with every one of [grounds]. */
private fun standOut(color:Color,ink:Color,grounds:List<Color>,least:Float):Color=
    (0..12).map {mix(color,ink,it*.05f)}.let {mixed->mixed.firstOrNull {c->grounds.all {contrast(c,it)>=least}}?:mixed.last()}

/** [ink], lighter on a dark [ground] or darker on a light one until it reads on it (WCAG AA). Its hue stays. */
internal fun legible(ink:Color,ground:Color,least:Float=4.5f):Color {
    if(contrast(ink,ground)>=least)return ink
    val hsl=FloatArray(3);androidx.core.graphics.ColorUtils.colorToHSL(ink.toArgb(),hsl)
    val step=if(contrast(ground,Color.Black)>contrast(ground,Color.White))-.02f else .02f
    var out=ink
    while(contrast(out,ground)<least&&hsl[2]+step in .08f..0.94f){hsl[2]+=step;out=Color(androidx.core.graphics.ColorUtils.HSLToColor(hsl))}
    return out
}

/** The colours the desktop derives from a theme's roles beyond Material's: headings, links, code,
 * tables, marks and panels. ThemeColoursTest holds them to the desktop's own values
 * (test-fixtures/theme-colours.json), so change both together. */
internal data class ThemeInk(
    val heading:Color?,val link:Color,
    /** Inline code. */
    val codeBg:Color,val codeText:Color,
    /** Code cards take the tables' two fills; an imported theme's own code roles win. */
    val codeBody:Color,val codeHead:Color,val codeLine:Color,val codeRing:Color?,val codeHeadText:Color,val codeLabel:Color,
    /** By token kind, readable on [codeBody], and the same for the bare page (Source). */
    val syntax:List<Color>,val pageSyntax:List<Color>,
    /** A Python cell's output card, and a failed one's. */
    val outputFill:Color,val outputText:Color,val outputLabel:Color,val errorFill:Color,val errorText:Color,
    val rowLine:Color,val selection:Color,val find:Color,val findCurrent:Color,
    /** Settings cards, and menus. */
    val panel:Color,val menu:Color,
)
internal val LocalThemeInk=androidx.compose.runtime.staticCompositionLocalOf<ThemeInk?> {null}
/** The theme's inks, or those the Material scheme alone gives. */
@androidx.compose.runtime.Composable internal fun themeInk():ThemeInk {
    val scheme=androidx.compose.material3.MaterialTheme.colorScheme
    return LocalThemeInk.current?:androidx.compose.runtime.remember(scheme) {themeInk(scheme,null,"",scheme.surface.luminance()<.5f,false)}
}
internal fun themeInk(scheme:ColorScheme,theme:org.json.JSONObject?,mode:String,dark:Boolean,imported:Boolean):ThemeInk {
    val roles=(themeVariant(theme,mode,dark)?:themeVariant(theme,"dark",true).takeIf {mode=="black"})?.optJSONObject("colors")
    fun role(name:String)=roles?.optString(name)?.takeIf {Regex("#[0-9a-fA-F]{6}").matches(it)}?.let {Color(android.graphics.Color.parseColor(it))}
    fun own(name:String)=if(imported)role(name)else null
    val paper=scheme.surface;val low=scheme.surfaceContainerLow;val high=scheme.surfaceContainerHigh
    val text=scheme.onSurface;val muted=scheme.onSurfaceVariant;val primary=scheme.primary
    fun Color.over(ground:Color,alpha:Float)=mix(ground,this,alpha)
    fun readable(name:String)=role(name)?.takeIf {contrast(it,paper)>=4.5f}
    val body=own("code-bg")?:low
    val codeText=legible(role("code-text")?:text,body)
    val head=own("code-header-bg")?:own("code-bg")?.let {codeText.over(it,.07f)}?:high
    val output=head.over(body,.5f)
    val lightBody=contrast(body,Color.Black)>contrast(body,Color.White)
    val red=if(lightBody)Color(0xffba1a1a)else Color(0xffffb4ab)
    val failed=red.over(body,.12f)
    fun syntaxOn(ground:Color)=(TOKEN_KEYWORD..TOKEN_COMMENT).map {kind->
        legible(syntaxColor(kind,contrast(ground,Color.Black)<=contrast(ground,Color.White))?.let {Color(it)}?:muted,ground)
    }
    // The strongest accent tint, up to 40%, that keeps the text under it readable.
    val tint=(10 downTo 3).map {it*.04f}.firstOrNull {contrast(primary.over(text,it),primary.over(paper,it))>=4.5f}?:.12f
    return ThemeInk(
        heading=readable("heading"),link=readable("link")?:primary,
        codeBg=role("code-bg")?:when {!dark->high;mode=="black"->low;else->Color(paper.red*.86f,paper.green*.86f,paper.blue*.86f)},
        codeText=codeText,codeBody=body,codeHead=head,codeLine=own("code-border")?:scheme.outlineVariant.copy(alpha=.8f),codeRing=own("code-border"),
        codeHeadText=legible(own("code-header-text")?:text,head),codeLabel=legible(own("code-header-text")?:muted,head),
        syntax=syntaxOn(body),pageSyntax=syntaxOn(paper),
        outputFill=output,outputText=legible(codeText,output),outputLabel=legible(muted,output),errorFill=failed,errorText=legible(red,failed),
        rowLine=scheme.outlineVariant.copy(alpha=.8f),selection=primary.copy(alpha=tint),find=scheme.tertiary.copy(alpha=.32f),findCurrent=primary.copy(alpha=.42f),
        panel=high.over(low,.5f),menu=if(dark)high else Color.White.over(low,.55f),
    )
}
/** HCT chroma of a full-strength wallpaper palette; muted styles (vivo's is Spritz) fall well under. */
private const val SYSTEM_FULL_CHROMA = 24.0
/** Below this the palette is white or grey: its hue means nothing. */
private const val SYSTEM_HUE_CHROMA = 4.0

/**
 * The phone's own colours. A muted wallpaper palette still carries the chosen
 * hue, so it is built up again from that hue at Material's usual strength. A
 * grey one falls back to the wallpaper's colours. Not the device theme's
 * accent: some phones leave that at their stock blue.
 */
internal fun systemColors(context: android.content.Context, dark: Boolean): ColorScheme {
    val accent = if (android.os.Build.VERSION.SDK_INT >= 31) context.getColor(android.R.color.system_accent1_500) else null
    val chroma = accent?.let { Hct.of(it).chroma } ?: 0.0
    fun dynamic() = if (dark) androidx.compose.material3.dynamicDarkColorScheme(context) else androidx.compose.material3.dynamicLightColorScheme(context)
    if (android.os.Build.VERSION.SDK_INT >= 31) {
        if (chroma >= SYSTEM_FULL_CHROMA) return dynamic()
        if (chroma >= SYSTEM_HUE_CHROMA) return seedScheme(Hct.of(accent!!), dark)
    }
    val wallpaper = if (android.os.Build.VERSION.SDK_INT >= 27) runCatching {
        android.app.WallpaperManager.getInstance(context).getWallpaperColors(android.app.WallpaperManager.FLAG_SYSTEM)
            ?.let { listOfNotNull(it.primaryColor, it.secondaryColor, it.tertiaryColor).map { colour -> colour.toArgb() } }
    }.getOrNull().orEmpty() else emptyList()
    val seed = wallpaper.firstOrNull { Hct.of(it).chroma >= SYSTEM_HUE_CHROMA * 3 } ?: seedOf(DEFAULT_SEED)!!
    return seedScheme(Hct.of(seed), dark)
}

// Google's Material Color Utilities TONALSPOT roles, same seeds as desktop.
internal fun accentColors(base:ColorScheme,name:String,dark:Boolean):ColorScheme {
    namedSeed(name)?.let { return seedScheme(Hct.of(it), dark) }
    return if(name=="system") base else manualAccent(name,dark)
}
