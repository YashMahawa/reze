package dev.supermd.studio

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.zIndex

/** What the modes' panes tell [ModePanes], and the editors it keeps (main thread only). */
internal class PaneGate {
    /** The visit Read last had its page laid out and placed for. */
    var readReady = -1
    /** The latest visit: one per mode switch, never repeated. */
    var visit = 0
    var live: LiveHost? = null
    var source: NativeLiveEditor? = null

    fun editor(mode: String): NativeLiveEditor? = when (mode) { "live" -> live?.editor; "editor" -> source; else -> null }
    fun ready(mode: String, visit: Int): Boolean = if (mode == "reader") readReady == visit else editor(mode)?.presentable == true

    /** [mode] is hidden: its editor stops updating and drawing. */
    fun park(mode: String) {
        editor(mode)?.park()
        (if (mode == "live") live else if (mode == "editor") source else null)?.visibility = android.view.View.INVISIBLE
    }
    /** [mode] is on its way to the screen, at [offset]. */
    fun unpark(mode: String, offset: Int?) {
        val editor = editor(mode) ?: return
        if (!editor.parked) return
        (if (mode == "live") live else source)?.visibility = android.view.View.VISIBLE
        editor.unpark(offset)
    }
    /** Memory is short: hidden editors let go of their text and cards. */
    fun shed() { live?.editor?.shed(); source?.shed() }
}

/**
 * Live, Source and Read of one note. The mode being left stays on screen
 * while the next one gets ready behind it, a few milliseconds a frame, and
 * then they cross-fade; a mode already visited is kept (hidden, not drawn,
 * not recomposed), so coming back to it takes a frame.
 */
@Composable
internal fun ModePanes(noteId: String, mode: String, trims: Int, motion: Boolean, hold: Boolean, gate: PaneGate, pane: @Composable (mode: String, visit: Int) -> Unit) {
    val kept = remember(noteId, trims) { ArrayList<String>(3) }
    val visit = remember(noteId, mode) { ++gate.visit }
    // The pane on screen; a note opened at a remembered place shows once it is there.
    var shown by remember(noteId) { mutableStateOf(if (hold) null else mode) }
    var incoming by remember(noteId) { mutableStateOf<String?>(null) }
    val fade = remember(noteId) { Animatable(0f) }
    // Read composes its first screen a piece a frame while it is hidden.
    var growth by remember(noteId) { mutableFloatStateOf(1f) }
    val first = mode !in kept
    if (first) kept += mode
    LaunchedEffect(noteId, mode) {
        val leaving = shown
        // A switch overtaken by this one: what it was bringing in goes back.
        incoming?.takeIf { it != mode && it != leaving }?.let(gate::park)
        if (leaving == mode) { incoming = null; return@LaunchedEffect }
        fade.snapTo(0f)
        growth = if (first && leaving != null) FIRST_PIECE else 1f
        incoming = mode
        leaving?.let { gate.editor(it)?.endEditing() }
        val begun = withFrameNanos { it }
        var now = begun
        while (!gate.ready(mode, visit) && now - begun < LONGEST_WAIT_NS) now = withFrameNanos { it }
        while (growth < 1f) { growth = (growth + PIECE).coerceAtMost(1f); withFrameNanos { } }
        // One more frame records the finished page, so the fade only blends.
        withFrameNanos { }
        if (motion && leaving != null) fade.animateTo(1f, tween(FADE_MS, easing = FastOutSlowInEasing))
        shown = mode
        incoming = null
        leaving?.let(gate::park)
    }
    fun opacity(of: String): Float = when {
        of == shown -> if (of != mode && incoming == mode) 1f - fade.value else 1f
        // Nearly nothing, not nothing: the page's glyphs and pictures are on the GPU before it fades in.
        of == mode && incoming == mode -> maxOf(fade.value, 0.01f)
        else -> 0f
    }
    // A box of their own keeps that zIndex from lifting the page over what the
    // caller draws after the panes (the loader, snackbar, suggestion menu).
    Box(Modifier.fillMaxSize()) { kept.toList().forEach { each -> key(noteId, each) {
        val content = remember { mutableStateOf<@Composable () -> Unit>({}) }
        if (each == mode) content.value = { pane(mode, visit) }
        Box(Modifier.fillMaxSize().zIndex(if (each == mode) 1f else 0f).layout { measurable, constraints ->
            val part = if (each == "reader" && each == mode) growth else 1f
            val page = measurable.measure(if (part >= 1f) constraints else
                Constraints.fixed(constraints.maxWidth, (constraints.maxHeight * part).toInt().coerceAtLeast(1)))
            layout(constraints.maxWidth, constraints.maxHeight) {
                // Hidden panes are not placed: nothing of them is drawn or touched.
                if (each == shown || each == incoming) page.placeWithLayer(0, 0) {
                    alpha = opacity(each)
                    // Blended as it is drawn, with no full-screen buffer.
                    compositingStrategy = CompositingStrategy.ModulateAlpha
                }
            }
        }) { KeptPane(content) }
    } } }
}

/** Recomposes only for a new [content]: a hidden pane keeps the one it was last shown with. */
@Composable private fun KeptPane(content: State<@Composable () -> Unit>) = content.value()

private const val FADE_MS = 140
private const val FIRST_PIECE = 0.4f
private const val PIECE = 0.2f
/** The next mode is shown by then, ready or not. */
private const val LONGEST_WAIT_NS = 700_000_000L
