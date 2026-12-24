package dev.agichaos.reze


import android.view.KeyEvent
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.rounded.Calculate
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DataArray
import androidx.compose.material.icons.rounded.FormatListNumbered
import androidx.compose.material.icons.rounded.HorizontalRule
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.automirrored.rounded.Notes
import androidx.compose.material.icons.rounded.TableChart
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.window.PopupProperties
import kotlinx.coroutines.delay
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.FormatListBulleted
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.BorderColor
import androidx.compose.material.icons.rounded.CheckBox
import androidx.compose.material.icons.rounded.DataObject
import androidx.compose.material.icons.rounded.FormatStrikethrough
import androidx.compose.material.icons.rounded.FormatBold
import androidx.compose.material.icons.rounded.FormatItalic
import androidx.compose.material.icons.rounded.FormatQuote
import androidx.compose.material.icons.rounded.Functions
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Title
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

internal data class MarkdownFormatSpec(
    val id: String,
    @androidx.annotation.StringRes val label: Int,
    val shortcutHint: String,
    val icon: ImageVector,
)

internal val MARKDOWN_FORMAT_SPECS: List<MarkdownFormatSpec> = listOf(
    MarkdownFormatSpec("bold", R.string.fmt_bold, "Ctrl+B", Icons.Rounded.FormatBold),
    MarkdownFormatSpec("italic", R.string.fmt_italic, "Ctrl+I", Icons.Rounded.FormatItalic),
    MarkdownFormatSpec("inline_code", R.string.fmt_inline_code, "Ctrl+E", Icons.Rounded.Code),
    MarkdownFormatSpec("link", R.string.fmt_link, "Ctrl+K", Icons.Rounded.Link),
    MarkdownFormatSpec("heading", R.string.fmt_heading, "Ctrl+Shift+H", Icons.Rounded.Title),
    MarkdownFormatSpec("list", R.string.fmt_list, "Ctrl+Shift+L", Icons.AutoMirrored.Rounded.FormatListBulleted),
    MarkdownFormatSpec("quote", R.string.fmt_quote, "Ctrl+Shift+Q", Icons.Rounded.FormatQuote),
    MarkdownFormatSpec("inline_math", R.string.fmt_inline_math, "Ctrl+Shift+M", Icons.Rounded.Functions),
    MarkdownFormatSpec("strike", R.string.fmt_strike, "Ctrl+Shift+X", Icons.Rounded.FormatStrikethrough),
    MarkdownFormatSpec("highlight", R.string.fmt_highlight, "Ctrl+Shift+E", Icons.Rounded.BorderColor),
    MarkdownFormatSpec("task", R.string.fmt_task, "Ctrl+Shift+C", Icons.Rounded.CheckBox),
    MarkdownFormatSpec("wikilink", R.string.fmt_wikilink, "Ctrl+Shift+K", Icons.Rounded.DataObject),
)

private val EDITABLE_MODES = setOf("editor", "split", "live")

internal fun canTriggerHardwareFormatShortcut(
    mode: String,
    editorFocused: Boolean,
    readerReady: Boolean,
    readerOverlay: Boolean,
    modalOpen: Boolean,
): Boolean = readerReady && editorFocused && !readerOverlay && !modalOpen && mode in EDITABLE_MODES

/** The pill shows wherever a note is being written, keyboard up or not. */
internal fun shouldShowFormattingPill(
    mode: String,
    editorReady: Boolean,
    readerOverlay: Boolean,
    fullscreen: Boolean,
): Boolean = editorReady && !readerOverlay && !fullscreen && mode in EDITABLE_MODES

/** The pill's buttons left to right; "+" opens the tools panel. */
internal val PILL_BUTTONS = listOf("heading", "bold", "italic", "list", "task", "link")

/** The tools panel's tiles, in reading order; "image" is the wide button under them. */
internal val PANEL_TILES = listOf("strike", "highlight", "inline_code", "wikilink", "quote", "numbered",
    "inline_math", "mathblock", "table", "callout", "codeblock", "divider")

private val INLINE_TOOLS = setOf("strike", "highlight", "inline_code", "wikilink", "quote", "numbered", "inline_math")

/**
 * Whether the panel stays after [action]: a toggle on a selection does, so the
 * next one is a tap away; anything that wants typing brings the keyboard back.
 */
internal fun panelStaysOpen(action: String, hasSelection: Boolean): Boolean = hasSelection && action in INLINE_TOOLS

/** The tools panel: gone, up in the keyboard's place, or handing back to it. */
internal enum class ToolsPanel { Closed, Open, Returning }

/**
 * The room kept at the foot of the page. While the panel is up or leaving it
 * holds the panel's height whatever the keyboard is doing, so nothing jumps.
 */
internal fun toolsReserve(panel: ToolsPanel, ime: Int, panelHeight: Int): Int =
    if (panel == ToolsPanel.Closed) ime else maxOf(ime, panelHeight)

/**
 * Whether the keyboard has taken the panel's place back: as tall as the panel,
 * or at rest at a height of its own ([target]). Let go any sooner, the pill
 * dropped to the keyboard still on its way up and rose with it again.
 */
internal fun keyboardBack(ime: Int, target: Int, panelHeight: Int): Boolean =
    ime >= panelHeight || ime == target && ime > panelHeight / 2

/** Whether text following [before] is inside a code or maths block. */
internal fun inFence(before: CharSequence): Boolean {
    var code: String? = null
    var maths = false
    for (line in before.lineSequence()) {
        val bare = line.trimStart(' ', '\t', '>')
        val open = code
        when {
            open != null -> if (bare.startsWith(open)) code = null
            bare.startsWith("```") -> code = "```"
            bare.startsWith("~~~") -> code = "~~~"
            bare.trimEnd() == "$$" -> maths = !maths
        }
    }
    return code != null || maths
}

internal fun markdownFormatActionForKey(
    keyCode: Int,
    isCtrlPressed: Boolean,
    isShiftPressed: Boolean,
    isAltPressed: Boolean,
    isMetaPressed: Boolean = false,
): String? {
    val primaryModifier = (isCtrlPressed && !isMetaPressed) || (isMetaPressed && !isCtrlPressed)
    if (!primaryModifier) return null
    if (isAltPressed) {
        return if (!isShiftPressed && keyCode == KeyEvent.KEYCODE_Q) "quote" else null
    }
    return if (!isShiftPressed) {
        when (keyCode) {
            KeyEvent.KEYCODE_B -> "bold"
            KeyEvent.KEYCODE_I -> "italic"
            KeyEvent.KEYCODE_E, KeyEvent.KEYCODE_GRAVE -> "inline_code"
            KeyEvent.KEYCODE_K -> "link"
            else -> null
        }
    } else {
        when (keyCode) {
            KeyEvent.KEYCODE_H -> "heading"
            KeyEvent.KEYCODE_L -> "list"
            KeyEvent.KEYCODE_Q -> "quote"
            KeyEvent.KEYCODE_M -> "inline_math"
            KeyEvent.KEYCODE_X -> "strike"
            KeyEvent.KEYCODE_E -> "highlight"
            KeyEvent.KEYCODE_C -> "task"
            KeyEvent.KEYCODE_K -> "wikilink"
            else -> null
        }
    }
}

private val PILL_ICONS: Map<String, ImageVector> = mapOf(
    "heading" to Icons.Rounded.Title, "bold" to Icons.Rounded.FormatBold, "italic" to Icons.Rounded.FormatItalic,
    "strike" to Icons.Rounded.FormatStrikethrough, "highlight" to Icons.Rounded.BorderColor, "inline_code" to Icons.Rounded.Code,
    "link" to Icons.Rounded.Link, "wikilink" to Icons.Rounded.DataObject, "list" to Icons.AutoMirrored.Rounded.FormatListBulleted,
    "task" to Icons.Rounded.CheckBox, "quote" to Icons.Rounded.FormatQuote, "inline_math" to Icons.Rounded.Functions,
    "numbered" to Icons.Rounded.FormatListNumbered, "paragraph" to Icons.AutoMirrored.Rounded.Notes,
    "heading1" to Icons.Rounded.Title, "heading2" to Icons.Rounded.Title, "heading3" to Icons.Rounded.Title,
    "table" to Icons.Rounded.TableChart, "callout" to Icons.Rounded.Info, "codeblock" to Icons.Rounded.DataArray,
    "mathblock" to Icons.Rounded.Calculate, "divider" to Icons.Rounded.HorizontalRule, "image" to Icons.Rounded.Image,
)

/** A tool's name, short enough for a tile. */
@Composable
private fun toolLabel(action: String): String = when (action) {
    "heading1", "heading2", "heading3" -> stringResource(R.string.slash_heading, action.last().digitToInt())
    "paragraph" -> stringResource(R.string.fmt_paragraph)
    "strike" -> stringResource(R.string.tool_strike)
    "inline_code" -> stringResource(R.string.tool_code)
    "wikilink" -> stringResource(R.string.tool_note_link)
    "quote" -> stringResource(R.string.tool_quote)
    "numbered" -> stringResource(R.string.tool_numbered)
    "inline_math" -> stringResource(R.string.tool_maths)
    "mathblock" -> stringResource(R.string.slash_maths)
    "table" -> stringResource(R.string.slash_table)
    "callout" -> stringResource(R.string.slash_callout)
    "codeblock" -> stringResource(R.string.slash_code)
    "divider" -> stringResource(R.string.slash_divider)
    "image" -> stringResource(R.string.tool_image)
    else -> stringResource(MARKDOWN_FORMAT_SPECS.first { it.id == action }.label)
}

/** Height of the pill, and the gap under it. */
internal val PILL_HEIGHT = 56.dp
internal val PILL_GAP = 8.dp
/** The tools panel's height when no keyboard has been seen. */
internal val PANEL_HEIGHT = 290.dp

private val still = Modifier.focusProperties { canFocus = false }

/**
 * The floating pill of formatting buttons at the foot of the writing pane.
 * Never takes the keyboard from the note.
 */
@Composable
internal fun FormattingPill(
    panelOpen: Boolean,
    onPanel: () -> Unit,
    lit: Set<String>,
    onFormat: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = MaterialTheme.colorScheme
    val barLabel = stringResource(R.string.markdown_formatting)
    var headings by remember { mutableStateOf(false) }
    Box(modifier.fillMaxWidth().padding(bottom = PILL_GAP), contentAlignment = Alignment.BottomCenter) {
        Surface(shape = CircleShape, color = palette.surfaceContainerHigh, contentColor = palette.onSurface, shadowElevation = 6.dp,
            modifier = still.testTag("formatting_pill").semantics { contentDescription = barLabel }) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp).height(PILL_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
                PILL_BUTTONS.forEach { id ->
                    val on = id in lit
                    Box {
                        Box(still.size(48.dp).clip(CircleShape).background(if (on) palette.secondaryContainer else Color.Transparent)
                            .clickable { if (id == "heading") headings = true else onFormat(id) }.testTag("format_$id"),
                            contentAlignment = Alignment.Center) {
                            Icon(PILL_ICONS.getValue(id), toolLabel(id), Modifier.size(24.dp), tint = if (on) palette.onSecondaryContainer else palette.onSurface)
                        }
                        if (id == "heading") DropdownMenu(headings, { headings = false }, properties = PopupProperties(focusable = false)) {
                            listOf("heading1", "heading2", "heading3", "paragraph").forEach { action ->
                                DropdownMenuItem(
                                    text = { Text(toolLabel(action)) },
                                    leadingIcon = { Icon(PILL_ICONS.getValue(action), null) },
                                    trailingIcon = if (action in lit) ({ Icon(Icons.Rounded.Check, null) }) else null,
                                    onClick = { headings = false; onFormat(action) },
                                    modifier = still.testTag("format_$action"),
                                )
                            }
                        }
                    }
                }
                Spacer(Modifier.width(4.dp))
                Box(still.size(48.dp).clip(if (panelOpen) RoundedCornerShape(16.dp) else CircleShape).background(palette.primary)
                    .clickable(onClick = onPanel).testTag("format_more"), contentAlignment = Alignment.Center) {
                    Icon(if (panelOpen) Icons.Rounded.Keyboard else Icons.Rounded.Add,
                        stringResource(if (panelOpen) R.string.show_keyboard else R.string.more_formatting), Modifier.size(24.dp), tint = palette.onPrimary)
                }
            }
        }
    }
}

/** The tools that stand where the keyboard was: every one with its icon and name. */
@Composable
internal fun FormattingPanel(lit: Set<String>, onFormat: (String) -> Unit, modifier: Modifier = Modifier) {
    val palette = MaterialTheme.colorScheme
    BoxWithConstraints(modifier.fillMaxWidth().background(palette.surfaceContainerLow).testTag("formatting_panel"), contentAlignment = Alignment.TopCenter) {
        val columns = if (maxWidth >= 600.dp) 6 else 4
        Column(Modifier.widthIn(max = 720.dp).fillMaxSize().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            PANEL_TILES.chunked(columns).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { action ->
                        val on = action in lit
                        Surface(onClick = { onFormat(action) }, shape = RoundedCornerShape(18.dp),
                            color = if (on) palette.secondaryContainer else palette.surfaceContainerHigh,
                            contentColor = if (on) palette.onSecondaryContainer else palette.onSurface,
                            modifier = still.weight(1f).height(64.dp).testTag("format_$action")) {
                            Column(Modifier.padding(horizontal = 4.dp), Arrangement.Center, Alignment.CenterHorizontally) {
                                Icon(PILL_ICONS.getValue(action), null, Modifier.size(22.dp))
                                Text(toolLabel(action), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
            Surface(onClick = { onFormat("image") }, shape = RoundedCornerShape(18.dp), color = palette.surfaceContainerHigh,
                modifier = still.fillMaxWidth().height(52.dp).testTag("format_image")) {
                Row(Modifier.padding(horizontal = 12.dp), Arrangement.Center, Alignment.CenterVertically) {
                    Icon(PILL_ICONS.getValue("image"), null, Modifier.size(22.dp))
                    Spacer(Modifier.width(12.dp))
                    Text(toolLabel("image"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** The formats around [editor]'s caret, for what the pill and panel light. */
@Composable
internal fun litFormats(editor: NativeSourceEditor?, content: String): Set<String> {
    var moved by remember(editor) { mutableIntStateOf(0) }
    var lit by remember(editor) { mutableStateOf(emptySet<String>()) }
    DisposableEffect(editor) {
        editor?.onCaretMoved = { moved++ }
        onDispose { editor?.onCaretMoved = null }
    }
    LaunchedEffect(editor, moved, content) {
        delay(80)
        lit = if (editor?.hasFocus() == true) editor.formatsHere() else emptySet()
    }
    return lit
}

/** The marker yellow behind `==highlighted==` text, thin enough to read through. */
internal fun highlightWash(dark: Boolean): Int = if (dark) 0x52f6c945 else 0x7af6c945
