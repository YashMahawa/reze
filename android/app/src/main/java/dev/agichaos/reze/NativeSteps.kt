package dev.agichaos.reze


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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.toUpperCase
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.drop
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
        if (parsed == null) fallback() else StepCard(parsed, context, source)
    }
}

/** What Find marks in [content] is in the deck's step [index]. */
@Composable
private fun InStep(index: Int, content: @Composable () -> Unit) {
    val place = LocalFindPlace.current
    androidx.compose.runtime.CompositionLocalProvider(LocalFindPlace provides remember(place, index) { place?.let { FindPlace(it.page, it.row, index) } }, content)
}

/** A deck as it stands in the page, for Live to lay over its source. */
@Composable
internal fun ReadStepDeck(deck: StepDeck, context: ReadContext) = StepCard(deck, context)

/** From this width a card on a landscape screen lays its steps out as the presenter does. */
private val BESIDE_WIDTH = 560.dp

@Composable
private fun StepCard(deck: StepDeck, context: ReadContext, source: String? = null) {
    val window = androidx.compose.ui.platform.LocalWindowInfo.current.containerSize
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth()) {
        StepDeckContent(deck, context, motion = context.motion, source = source, landscape = window.width > window.height && maxWidth >= BESIDE_WIDTH)
    }
}

/**
 * Whether pictures [shape] times as wide as tall show larger beside the text
 * than above it, on a card [width] by [room] whose picture boxes take [frame]
 * by [rim]. Any one unit. Pictures of unknown shape go beside.
 */
internal fun picturesBeside(shape: Float?, width: Float, room: Float, frame: Float, rim: Float): Boolean {
    if (shape == null) return true
    val beside = minOf((width * PICTURE_COLUMN - frame) / shape, room - rim)
    val above = minOf((width - frame) / shape, room * PICTURE_ABOVE - rim)
    return beside >= above
}

/** The share of a landscape slide's width its pictures take beside the text, and of its height above it. */
private const val PICTURE_COLUMN = 1.15f / 2.15f
private const val PICTURE_ABOVE = 0.55f

/** The shapes of step pictures already worked out, so a card seen before is laid out at once. */
private val pictureShapes = java.util.concurrent.ConcurrentHashMap<String, Float>()

/**
 * One step of a landscape card, as the presenter's: pictures beside the text
 * unless they are so wide that they show larger above it. A step taller than
 * [room] (px) is scaled down a little, and past that scrolls.
 */
@Composable
private fun LandscapeStep(step: DeckStep, context: ReadContext, width: androidx.compose.ui.unit.Dp, room: Float, heading: @Composable () -> Unit) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val pictured = hasPictures(step.body)
    val shape = if (!pictured) null else key(step.body) { produceState(pictureShapes[step.body]) {
        if (value == null) value = withContext(Dispatchers.Default) { runCatching { pictureShape(step.body, context.openAsset) }.getOrNull() }
            ?.also { pictureShapes[step.body] = it }
    } }.value
    // A drawing's box: 16 dp either side, 14 and 4 above and below.
    val rim = with(density) { 36.dp.toPx() }
    val beside = pictured && with(density) { picturesBeside(shape, width.toPx(), room, 32.dp.toPx(), rim) }
    val tallest = ((if (beside) room else room * PICTURE_ABOVE) - rim).coerceAtLeast(rim)
    val pictures = remember(context, tallest) { context.copy(pictureMaxHeight = tallest) }
    if (beside) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(20.dp), verticalAlignment = Alignment.CenterVertically) {
        FitToHeight(Modifier.weight(1.15f), room) { Column { ReadStepMarkdown(step.body, pictures, part = true) } }
        FitToHeight(Modifier.weight(1f), room) { Column { heading(); ReadStepMarkdown(step.body, context, part = false) } }
    } else FitToHeight(Modifier.fillMaxWidth(), room) { Column { heading(); ReadStepMarkdown(step.body, pictures) } }
}

/** Lays [pager] out as tall as the tallest of [steps], measured but never shown, up to [room] px: one size for the deck. */
@Composable
private fun TallestStep(room: Float, steps: @Composable () -> Unit, pager: @Composable () -> Unit) {
    // Unseen text must not join a selection.
    val unseen: @Composable () -> Unit = { androidx.compose.foundation.text.selection.DisableSelection {
        androidx.compose.runtime.CompositionLocalProvider(LocalFindPlace provides null) { steps() }
    } }
    androidx.compose.ui.layout.Layout(listOf(unseen, pager)) { (measured, shown), constraints ->
        val natural = androidx.compose.ui.unit.Constraints(maxWidth = constraints.maxWidth)
        val height = (measured.maxOfOrNull { it.measure(natural).height } ?: 0).coerceIn(1, room.toInt().coerceAtLeast(1))
        val placeable = shown.first().measure(androidx.compose.ui.unit.Constraints.fixed(constraints.maxWidth, height))
        layout(constraints.maxWidth, height) { placeable.place(0, 0) }
    }
}

@Composable
internal fun StepPresenter(request: StepPresentation, motion: Boolean, font: androidx.compose.ui.text.font.FontFamily, onClose: () -> Unit) {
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
        // The note's reading font, as on its card in the page.
        androidx.compose.material3.ProvideTextStyle(androidx.compose.material3.LocalTextStyle.current.copy(fontFamily = font)) {
            StepDeckContent(request.deck, context, request.page, onClose, motion)
        }
    }
}

/** A landscape card's buttons: room is short there. */
private val CARD_BUTTON = 40.dp

@Composable
private fun StepDeckContent(
    deck: StepDeck,
    readContext: ReadContext,
    initialPage: Int = 0,
    onClose: (() -> Unit)? = null,
    motion: Boolean = true,
    /** Its fence's text, by which Find turns it to the step holding a match. */
    source: String? = null,
    /** A card on a landscape screen: whole on it, laid out as the presenter. */
    landscape: Boolean = false,
) {
    val presenting = onClose != null
    val context = if (presenting) readContext else remember(readContext) { readContext.copy(onCard = true) }
    // The step a card shows is kept with the note's folds: scrolled away, in Live or turned round, it comes back at it.
    val turned = remember(deck) { "steps/${deck.title}/${deck.hashCode()}" }
    val pager = rememberPagerState(initialPage = (if (presenting) initialPage else context.folds[turned] ?: initialPage).coerceIn(deck.steps.indices)) { deck.steps.size }
    if (!presenting) {
        LaunchedEffect(pager, turned) { snapshotFlow { context.folds[turned] }.collect { if (it != null && it in deck.steps.indices && it != pager.settledPage && !pager.isScrollInProgress) pager.scrollToPage(it) } }
        LaunchedEffect(pager, turned) { snapshotFlow { pager.settledPage }.drop(1).collect { context.folds[turned] = it } }
    }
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
        val density = androidx.compose.ui.platform.LocalDensity.current
        // The title and introduction as laid out; a landscape card's steps get what they leave.
        var above by remember { androidx.compose.runtime.mutableIntStateOf(with(density) { CARD_BUTTON.roundToPx() }) }
        val button = if (landscape) Modifier.size(CARD_BUTTON) else Modifier
        Column(if (landscape) Modifier.padding(horizontal = 12.dp, vertical = 8.dp) else Modifier.padding(if (presenting) 16.dp else 12.dp),
            verticalArrangement = Arrangement.spacedBy(if (landscape) 6.dp else 10.dp)) {
            Column(Modifier.onSizeChanged { above = it.height }, verticalArrangement = Arrangement.spacedBy(if (landscape) 6.dp else 10.dp)) {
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
                    androidx.compose.material3.IconButton(onClick = { present(StepPresentation(deck, pager.currentPage, context)) }, modifier = button) {
                        Icon(Icons.Filled.Fullscreen, stringResource(R.string.present_steps))
                    }
                }
            }
            if (!presenting && deck.intro.isNotEmpty()) ReadStepMarkdown(deck.intro, context)
            }
            @Composable fun stepHeading(index: Int) {
                val step = deck.steps[index]
                // As on Linux: a small accent "STEP n" over the step's title.
                Text(stringResource(R.string.step_label, index + 1).toUpperCase(LocaleList.current),
                    style = MaterialTheme.typography.labelMedium, color = colors.primary,
                    letterSpacing = androidx.compose.ui.unit.TextUnit(1.2f, androidx.compose.ui.unit.TextUnitType.Sp))
                val (found, marks) = rememberFoundText(step.label, context)
                if (step.label.isNotBlank()) Text(step.label, Modifier.semantics { heading() }.padding(top = 2.dp, bottom = 8.dp).findMarks(marks, context), onTextLayout = { found.layout = it },
                    style = MaterialTheme.typography.headlineSmall, color = colors.onSurface)
            }
            if (landscape) androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth()) {
                val width = maxWidth
                // The page less the card's own title, buttons and margins, and a little page around it.
                val room = with(density) { (context.pageHeight - above - (CARD_BUTTON + 40.dp).toPx()).coerceIn(140.dp.toPx(), 440.dp.toPx()) }
                TallestStep(room, steps = {
                    deck.steps.forEachIndexed { index, step -> Box { LandscapeStep(step, context, width, room) { stepHeading(index) } } }
                }) {
                    HorizontalPager(state = pager, beyondViewportPageCount = 0, verticalAlignment = Alignment.CenterVertically) { index ->
                        InStep(index) { Box(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
                            LandscapeStep(deck.steps[index], context, width, room) { stepHeading(index) }
                        } }
                    }
                }
            } else HorizontalPager(
                state = pager,
                // Presented, the neighbours are ready before a swipe reaches them
                // (in the page that would be three diagrams composed per card).
                beyondViewportPageCount = if (presenting) 1 else 0,
                modifier = if (presenting) Modifier.weight(1f) else Modifier.heightIn(max = 560.dp),
                verticalAlignment = Alignment.Top,
            ) { index ->
                val step = deck.steps[index]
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
                        FitToHeight(Modifier.weight(1f).fillMaxSize()) { Column { stepHeading(index); ReadStepMarkdown(step.body, context, part = false) } }
                    } else if (wide) FitToHeight(Modifier.fillMaxSize()) { Column { stepHeading(index); ReadStepMarkdown(step.body, context) } }
                    else Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 4.dp)) {
                        // Upright, a diagram keeps most of the screen and its text
                        // starts below it (as GTK's 60% rule).
                        val pictures = remember(context, room) { context.copy(pictureMaxHeight = room * 0.6f) }
                        stepHeading(index); ReadStepMarkdown(step.body, pictures)
                    }
                } else InStep(index) { Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 4.dp)) {
                    // On the card the picture leaves room for its heading and buttons.
                    val tallest = with(androidx.compose.ui.platform.LocalDensity.current) { 400.dp.toPx() }
                    val pictures = remember(context, tallest) { context.copy(pictureMaxHeight = minOf(context.pictureMaxHeight * 0.65f, tallest)) }
                    stepHeading(index); ReadStepMarkdown(step.body, pictures)
                } }
            }
            fun navigate(page: Int) {
                scope.launch { if (motion) pager.animateScrollToPage(page) else pager.scrollToPage(page) }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                FilledTonalIconButton(onClick = { navigate(pager.currentPage - 1) }, modifier = button, enabled = pager.currentPage > 0) {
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
                FilledTonalIconButton(onClick = { navigate(pager.currentPage + 1) }, modifier = button, enabled = pager.currentPage < deck.steps.lastIndex) {
                    Icon(Icons.AutoMirrored.Filled.ArrowForward, stringResource(R.string.next_step))
                }
            }
        }
    }
}

/**
 * Lays [content] out at the full width and its natural height; when that is
 * taller than the space, the whole of it is scaled down (centred) to fit.
 * On a card the space is [room] px, it is only as tall as its content, and it
 * is never scaled past reading size (the card scrolls then).
 */
@Composable
private fun FitToHeight(modifier: Modifier, room: Float? = null, content: @Composable () -> Unit) {
    androidx.compose.ui.layout.Layout(content, modifier.then(Modifier.clipToBounds())) { measurables, constraints ->
        val width = constraints.maxWidth
        val placeable = measurables.first().measure(androidx.compose.ui.unit.Constraints(maxWidth = width))
        val scale: Float
        val height: Int
        if (room != null) {
            scale = if (placeable.height > room) (room / placeable.height).coerceAtLeast(0.75f) else 1f
            height = (placeable.height * scale).toInt()
        } else {
            height = if (constraints.hasBoundedHeight) constraints.maxHeight else placeable.height
            scale = if (placeable.height > height && height > 0) height.toFloat() / placeable.height else 1f
        }
        val top = ((height - placeable.height * scale) / 2).toInt().coerceAtLeast(0)
        layout(width, height) {
            placeable.placeWithLayer(((width - placeable.width * scale) / 2).toInt(), top) {
                scaleX = scale; scaleY = scale
                transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0f)
            }
        }
    }
}
