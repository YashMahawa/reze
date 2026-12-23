package dev.supermd.studio

import dev.agichaos.reze.R

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.toUpperCase
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

internal data class DeckStep(val label: String, val body: String)

internal data class StepDeck(val title: String, val intro: String, val steps: List<DeckStep>)

internal fun decodeStepDeck(deck: JSONObject): StepDeck? {
    val steps = deck.getJSONArray("steps")
    if (steps.length() == 0) return null
    return StepDeck(deck.getString("title"), deck.getString("intro"), List(steps.length()) { index ->
        val step = steps.getJSONObject(index)
        DeckStep(step.getString("label"), step.getString("body"))
    })
}

internal data class StepPresentation(val deck: StepDeck, val page: Int, val context: ReadContext)

@Composable
internal fun ReadStepFence(source: String, context: ReadContext, fallback: @Composable () -> Unit) {
    val deck = key(source) { produceState<Result<StepDeck?>?>(null) {
        value = withContext(Dispatchers.Default) {
            val result = NativeRender.edit(JSONObject().put("op", "steps").put("text", source).toString())
            Result.success(if (result == "null") null else decodeStepDeck(JSONObject(result)))
        }
    } }
    val result = deck.value
    if (result != null) {
        val parsed = result.getOrNull()
        if (parsed == null) fallback() else StepDeckContent(parsed, context, motion = context.motion, source = source)
    }
}

/** [text] with Find's matches tinted. */
private fun tinted(text: String, context: ReadContext) = androidx.compose.ui.text.buildAnnotatedString {
    append(text)
    if (context.highlight.isNotEmpty()) findMatches(text, findPattern(context.highlight)).forEach {
        addStyle(androidx.compose.ui.text.SpanStyle(background = context.highlightColor), it.first, it.last + 1)
    }
}

/** A deck as it stands in the page, for Live to lay over its source. */
@Composable
internal fun ReadStepDeck(deck: StepDeck, context: ReadContext) = StepDeckContent(deck, context, motion = context.motion)

@Composable
internal fun StepPresenter(request: StepPresentation, motion: Boolean, onClose: () -> Unit) {
    val view = LocalView.current
    DisposableEffect(view) {
        val activity = view.context as? android.app.Activity
        val controller = activity?.let { WindowCompat.getInsetsController(it.window, view) }
        controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller?.hide(WindowInsetsCompat.Type.systemBars())
        // The page decides the bars again as the presenter closes; showing them
        // here flashed them over a full-screen note.
        onDispose {}
    }
    BackHandler(onBack = onClose)
    // The colours of now, not of when the card was opened.
    val colors = MaterialTheme.colorScheme
    val dark = colors.surface.luminance() < .5f
    val context = remember(request.context, motion, colors.surface, colors.onSurface, colors.primary) {
        request.context.copy(motion = request.context.motion && motion, dark = dark, ink = colors.onSurface, accent = colors.primary, paper = colors.surface,
            sizeByLabels = false, onCard = false)
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
        StepDeckContent(request.deck, context, request.page, onClose, motion)
    }
}

@Composable
private fun StepDeckContent(
    deck: StepDeck,
    readContext: ReadContext,
    initialPage: Int = 0,
    onClose: (() -> Unit)? = null,
    motion: Boolean = true,
    /** Its fence's text, by which Find turns it to the step holding a match. */
    source: String? = null,
) {
    val presenting = onClose != null
    val context = if (presenting) readContext else remember(readContext) { readContext.copy(onCard = true) }
    val pager = rememberPagerState(initialPage = initialPage) { deck.steps.size }
    val wanted = LocalFindStep.current?.takeIf { !presenting && it.deck == source }
    LaunchedEffect(wanted) {
        if (wanted != null && wanted.step in deck.steps.indices) if (motion) pager.animateScrollToPage(wanted.step) else pager.scrollToPage(wanted.step)
    }
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    val modifier = if (presenting) Modifier.fillMaxSize().safeDrawingPadding() else Modifier.fillMaxWidth()
    Surface(modifier, shape = if (presenting) MaterialTheme.shapes.extraSmall else androidx.compose.foundation.shape.RoundedCornerShape(16.dp),
        color = if (presenting) colors.surface else colors.surfaceContainerLow,
        border = if (presenting) null else androidx.compose.foundation.BorderStroke(1.dp, colors.outlineVariant)) {
        Column(Modifier.padding(if (presenting) 16.dp else 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text(deck.title, Modifier.weight(1f).semantics { heading() },
                    style = if (presenting) MaterialTheme.typography.titleLarge else MaterialTheme.typography.titleMedium,
                    fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold)
                Text(stringResource(R.string.step_counter, pager.currentPage + 1, deck.steps.size),
                    Modifier.clip(CircleShape).background(colors.primaryContainer).padding(horizontal = 10.dp, vertical = 3.dp),
                    style = MaterialTheme.typography.labelLarge, color = colors.onPrimaryContainer)
                if (onClose != null) FilledTonalIconButton(onClick = onClose) {
                    Icon(Icons.Filled.Close, stringResource(R.string.close))
                } else context.presentSteps?.let { present ->
                    androidx.compose.material3.IconButton(onClick = { present(StepPresentation(deck, pager.currentPage, context)) }) {
                        Icon(Icons.Filled.Fullscreen, stringResource(R.string.present_steps))
                    }
                }
            }
            if (!presenting && deck.intro.isNotEmpty()) ReadStepMarkdown(deck.intro, context)
            HorizontalPager(
                state = pager,
                // Presented, the neighbours are ready before a swipe reaches them
                // (in the page that would be three diagrams composed per card).
                beyondViewportPageCount = if (presenting) 1 else 0,
                modifier = if (presenting) Modifier.weight(1f) else Modifier.heightIn(max = 560.dp),
                verticalAlignment = Alignment.Top,
            ) { index ->
                val step = deck.steps[index]
                @Composable fun stepHeading() {
                    // As on Linux: a small accent "STEP n" over the step's title.
                    Text(stringResource(R.string.step_label, index + 1).toUpperCase(LocaleList.current),
                        style = MaterialTheme.typography.labelMedium, color = colors.primary,
                        letterSpacing = androidx.compose.ui.unit.TextUnit(1.2f, androidx.compose.ui.unit.TextUnitType.Sp))
                    if (step.label.isNotBlank()) Text(remember(step.label, context.highlight, context.highlightColor) { tinted(step.label, context) }, Modifier.semantics { heading() }.padding(top = 2.dp, bottom = 8.dp),
                        style = MaterialTheme.typography.headlineSmall, color = colors.onSurface)
                }
                if (presenting) androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize()) {
                    // As the Linux presenter: in landscape the picture sits left and
                    // the text right; the whole slide is scaled to fit the height,
                    // never cut off above Previous and Next.
                    val wide = maxWidth > maxHeight * 1.2f && maxWidth >= 560.dp
                    // Diagrams are drawn at the size the slide shows them (as GTK
                    // fits them to the room), not drawn big and then scaled down
                    // with the slide, which made their labels soft.
                    val room = with(androidx.compose.ui.platform.LocalDensity.current) { (maxHeight - 12.dp).toPx() }
                    if (wide && hasPictures(step.body)) Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(24.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        val pictures = remember(context, room) { context.copy(pictureMaxHeight = room) }
                        FitToHeight(Modifier.weight(1.15f).fillMaxSize()) { Column { ReadStepMarkdown(step.body, pictures, part = true) } }
                        FitToHeight(Modifier.weight(1f).fillMaxSize()) { Column { stepHeading(); ReadStepMarkdown(step.body, context, part = false) } }
                    } else if (wide) FitToHeight(Modifier.fillMaxSize()) { Column { stepHeading(); ReadStepMarkdown(step.body, context) } }
                    else Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 4.dp)) {
                        // Upright, a diagram keeps most of the screen and its text
                        // starts below it (as GTK's 60% rule).
                        val pictures = remember(context, room) { context.copy(pictureMaxHeight = room * 0.6f) }
                        stepHeading(); ReadStepMarkdown(step.body, pictures)
                    }
                } else Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 4.dp)) {
                    // On the card the picture leaves room for its heading and buttons.
                    val tallest = with(androidx.compose.ui.platform.LocalDensity.current) { 400.dp.toPx() }
                    val pictures = remember(context, tallest) { context.copy(pictureMaxHeight = minOf(context.pictureMaxHeight * 0.65f, tallest)) }
                    stepHeading(); ReadStepMarkdown(step.body, pictures)
                }
            }
            fun navigate(page: Int) {
                scope.launch { if (motion) pager.animateScrollToPage(page) else pager.scrollToPage(page) }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                FilledTonalIconButton(onClick = { navigate(pager.currentPage - 1) }, enabled = pager.currentPage > 0) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.previous_step))
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    if (deck.steps.size > 1) Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                        val firstDot = (pager.currentPage - 4).coerceIn(0, (deck.steps.size - 9).coerceAtLeast(0))
                        repeat(minOf(9, deck.steps.size)) { dot ->
                            val current = firstDot + dot == pager.currentPage
                            Box(Modifier.size(if (current) 8.dp else 6.dp)
                                .background(if (current) colors.primary else colors.outlineVariant, CircleShape))
                        }
                    }
                }
                FilledTonalIconButton(onClick = { navigate(pager.currentPage + 1) }, enabled = pager.currentPage < deck.steps.lastIndex) {
                    Icon(Icons.AutoMirrored.Filled.ArrowForward, stringResource(R.string.next_step))
                }
            }
        }
    }
}

/**
 * Lays [content] out at the full width and its natural height; when that is
 * taller than the space, the whole of it is scaled down (centred) to fit.
 */
@Composable
private fun FitToHeight(modifier: Modifier, content: @Composable () -> Unit) {
    androidx.compose.ui.layout.Layout(content, modifier.then(Modifier.clipToBounds())) { measurables, constraints ->
        val width = constraints.maxWidth
        val placeable = measurables.first().measure(androidx.compose.ui.unit.Constraints(maxWidth = width))
        val height = if (constraints.hasBoundedHeight) constraints.maxHeight else placeable.height
        val scale = if (placeable.height > height && height > 0) height.toFloat() / placeable.height else 1f
        val top = ((height - placeable.height * scale) / 2).toInt().coerceAtLeast(0)
        layout(width, height) {
            placeable.placeWithLayer(((width - placeable.width * scale) / 2).toInt(), top) {
                scaleX = scale; scaleY = scale
                transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0f)
            }
        }
    }
}
