package dev.agichaos.reze

import android.graphics.Bitmap
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CompletableDeferred
import kotlin.math.ceil
import kotlin.math.sqrt

/** Most pixels, and the longest side, of a copied table: a very long one is drawn smaller, never cut. */
private const val PICTURE_PIXELS = 24_000_000f
private const val PICTURE_SIDE = 16_000f

/** How much a table [width] by [height] px is scaled in its picture: at least twice its dp size, within the limits. */
internal fun tablePictureScale(width: Float, height: Float, density: Float): Float {
    if (width <= 0f || height <= 0f) return 0f
    return minOf(maxOf(1f, 2f / density), sqrt(PICTURE_PIXELS / (width * height)), PICTURE_SIDE / maxOf(width, height))
}

/** Asks a table drawn with [tablePicture] for itself as a bitmap, at its next frame. */
internal class TablePicture {
    var wanted by mutableStateOf<CompletableDeferred<Bitmap?>?>(null)
        private set
    /** While the picture is drawn: what belongs to the screen alone (the find ring) stays out. */
    var drawing = false

    suspend fun take(): Bitmap? {
        val asked = CompletableDeferred<Bitmap?>()
        wanted = asked
        return try { asked.await() } finally { wanted = null }
    }
}

/**
 * Draws the content into [picture] when it is asked for. Inside the sideways
 * scroll, so a wide table is whole; on the page's [paper], as on the desktop.
 */
internal fun Modifier.tablePicture(picture: TablePicture, paper: Color, card: Color, outline: Color): Modifier = drawWithContent {
    picture.wanted?.takeIf { it.isActive }?.let { asked ->
        picture.drawing = true
        asked.complete(try { runCatching { drawTablePicture(paper, card, outline) }.getOrNull() } finally { picture.drawing = false })
    }
    drawContent()
}

private fun ContentDrawScope.drawTablePicture(paper: Color, card: Color, outline: Color): Bitmap? {
    val margin = 1.dp.toPx()
    val whole = Size(size.width + 2 * margin, size.height + 2 * margin)
    val scale = tablePictureScale(whole.width, whole.height, density)
    if (scale <= 0f) return null
    val bitmap = Bitmap.createBitmap(ceil(whole.width * scale).toInt(), ceil(whole.height * scale).toInt(), Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap.asImageBitmap())
    val screen = drawContext.canvas
    drawContext.canvas = canvas
    try {
        drawRect(paper, size = Size(bitmap.width.toFloat(), bitmap.height.toFloat()))
        canvas.save()
        canvas.scale(scale, scale)
        canvas.translate(margin, margin)
        val corner = CornerRadius(16.dp.toPx())
        val shape = Path().apply { addRoundRect(RoundRect(Rect(Offset.Zero, size), corner)) }
        canvas.save()
        canvas.clipPath(shape)
        drawRect(card)
        drawContent()
        canvas.restore()
        if (paper == Color.Black) drawPath(shape, outline, style = Stroke(1.dp.toPx()))
        canvas.restore()
    } finally {
        drawContext.canvas = screen
    }
    return bitmap
}

/**
 * A double tap anywhere on the content, its words included: seen before the
 * text under it, which would select a word. Every other touch passes through.
 */
internal fun Modifier.onDoubleTapFirst(key: Any?, action: () -> Unit): Modifier = pointerInput(key) {
    awaitEachGesture {
        val first = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { tapped(first, consume = false) }?.takeIf { it } ?: return@awaitEachGesture
        val second = withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        } ?: return@awaitEachGesture
        if ((second.position - first.position).getDistance() > DOUBLE_TAP_REACH.toPx()) return@awaitEachGesture
        second.consume()
        if (tapped(second, consume = true)) action()
    }
}

/** How far apart the two taps may land, as in Android's own double tap. */
private val DOUBLE_TAP_REACH = 100.dp

/** Waits for [down] to lift: true for a tap, false once it moves or a second finger joins. */
private suspend fun AwaitPointerEventScope.tapped(down: PointerInputChange, consume: Boolean): Boolean {
    while (true) {
        val event = awaitPointerEvent(PointerEventPass.Initial)
        val change = event.changes.singleOrNull()?.takeIf { it.id == down.id } ?: return false
        if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) return false
        if (consume) change.consume()
        if (!change.pressed) return true
    }
}
