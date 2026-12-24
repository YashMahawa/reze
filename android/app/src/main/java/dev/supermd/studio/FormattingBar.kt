package dev.supermd.studio

import dev.agichaos.reze.R

import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.rounded.AddCircleOutline
import androidx.compose.material.icons.rounded.Calculate
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DataArray
import androidx.compose.material.icons.rounded.FormatListNumbered
import androidx.compose.material.icons.rounded.HorizontalRule
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.MoreHoriz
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

/** The pill's buttons left to right. "heading", "list" and "insert" open menus. */
internal val PILL_BUTTONS = listOf("heading", "bold", "italic", "strike", "highlight", "inline_code",
    "link", "wikilink", "list", "task", "quote", "inline_math", "insert")

/** The most used first: the last ones move under "more" when a pane is narrow. */
private val PILL_PRIORITY = listOf("bold", "italic", "heading", "list", "task", "link", "highlight", "quote",
    "strike", "inline_code", "wikilink", "inline_math", "insert")

internal const val PILL_SLOT_DP = 44

/** The buttons a pane [widthDp] wide shows, and those under "more". */
internal fun fitPill(widthDp: Float): Pair<List<String>, List<String>> {
    // Margins and padding, then a slot each; the hide button takes one.
    val slots = ((widthDp - 24) / PILL_SLOT_DP).toInt()
    if (slots > PILL_BUTTONS.size) return PILL_BUTTONS to emptyList()
    val kept = PILL_PRIORITY.take((slots - 2).coerceAtLeast(2)).toSet()
    return PILL_BUTTONS.partition { it in kept }
}

/** What a button with a menu offers; any other button is its own action. */
internal fun pillMenu(button: String): List<String> = when (button) {
    "heading" -> listOf("heading1", "heading2", "heading3", "paragraph")
    "list" -> listOf("list", "numbered")
    "insert" -> listOf("table", "callout", "codeblock", "mathblock", "divider", "image")
    else -> emptyList()
}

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
    "insert" to Icons.Rounded.AddCircleOutline, "numbered" to Icons.Rounded.FormatListNumbered, "paragraph" to Icons.AutoMirrored.Rounded.Notes,
    "heading1" to Icons.Rounded.Title, "heading2" to Icons.Rounded.Title, "heading3" to Icons.Rounded.Title,
    "table" to Icons.Rounded.TableChart, "callout" to Icons.Rounded.Info, "codeblock" to Icons.Rounded.DataArray,
    "mathblock" to Icons.Rounded.Calculate, "divider" to Icons.Rounded.HorizontalRule, "image" to Icons.Rounded.Image,
)

@Composable
private fun pillLabel(action: String): String = when (action) {
    "heading1", "heading2", "heading3" -> stringResource(R.string.slash_heading, action.last().digitToInt())
    "paragraph" -> stringResource(R.string.fmt_paragraph)
    "numbered" -> stringResource(R.string.slash_numbers)
    "insert" -> stringResource(R.string.fmt_insert)
    "table" -> stringResource(R.string.slash_table)
    "callout" -> stringResource(R.string.slash_callout)
    "codeblock" -> stringResource(R.string.slash_code)
    "mathblock" -> stringResource(R.string.slash_maths)
    "divider" -> stringResource(R.string.slash_divider)
    "image" -> stringResource(R.string.slash_picture)
    else -> stringResource(MARKDOWN_FORMAT_SPECS.first { it.id == action }.label)
}

/** Height of the pill and its collapsed button, and the gap under them. */
internal val PILL_HEIGHT = 48.dp
internal val PILL_GAP = 8.dp

/**
 * The floating pill of formatting buttons at the foot of the writing pane, or
 * the round button it collapses to. Never takes the keyboard from the note.
 */
@Composable
internal fun FormattingPill(
    open: Boolean,
    onOpen: (Boolean) -> Unit,
    lit: Set<String>,
    onFormat: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = MaterialTheme.colorScheme
    val barLabel = stringResource(R.string.markdown_formatting)
    val still = Modifier.focusProperties { canFocus = false }
    BoxWithConstraints(modifier.fillMaxWidth().padding(bottom = PILL_GAP), contentAlignment = Alignment.BottomCenter) {
        if (!open) {
            Surface(onClick = { onOpen(true) }, shape = CircleShape, color = palette.surfaceContainerHigh, shadowElevation = 6.dp,
                modifier = still.size(PILL_HEIGHT).testTag("formatting_show")) {
                Box(contentAlignment = Alignment.Center) { Icon(Icons.Rounded.Title, stringResource(R.string.show_formatting), Modifier.size(22.dp)) }
            }
            return@BoxWithConstraints
        }
        val (shown, rest) = fitPill(maxWidth.value)
        var menu by remember { mutableStateOf<String?>(null) }
        Surface(shape = CircleShape, color = palette.surfaceContainerHigh, contentColor = palette.onSurface, shadowElevation = 6.dp,
            modifier = still.testTag("formatting_pill").semantics { contentDescription = barLabel }) {
            Row(Modifier.padding(horizontal = 4.dp).height(PILL_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
                @Composable
                fun button(id: String, icon: ImageVector, label: String, on: Boolean, choices: List<String>, click: () -> Unit) {
                    Box {
                        Box(still.width(PILL_SLOT_DP.dp).height(40.dp).clip(CircleShape)
                            .background(if (on) palette.secondaryContainer else Color.Transparent)
                            .clickable(onClick = click).testTag("format_$id"), contentAlignment = Alignment.Center) {
                            Icon(icon, label, Modifier.size(22.dp), tint = if (on) palette.onSecondaryContainer else palette.onSurface)
                        }
                        if (choices.isNotEmpty()) DropdownMenu(menu == id, { menu = null }, properties = PopupProperties(focusable = false)) {
                            choices.forEach { action ->
                                DropdownMenuItem(
                                    text = { Text(pillLabel(action)) },
                                    leadingIcon = { Icon(PILL_ICONS.getValue(action), null) },
                                    trailingIcon = if (action in lit) ({ Icon(Icons.Rounded.Check, null) }) else null,
                                    onClick = { menu = null; onFormat(action) },
                                    modifier = still.testTag("format_$action"),
                                )
                            }
                        }
                    }
                }
                shown.forEach { id ->
                    val choices = pillMenu(id)
                    button(id, PILL_ICONS.getValue(id), pillLabel(id), id in lit || id == "list" && "numbered" in lit, choices) {
                        if (choices.isEmpty()) onFormat(id) else menu = id
                    }
                }
                if (rest.isNotEmpty()) button("more", Icons.Rounded.MoreHoriz, stringResource(R.string.more_formatting), rest.any { it in lit },
                    rest.flatMap { pillMenu(it).ifEmpty { listOf(it) } }) { menu = "more" }
                button("hide", Icons.Rounded.KeyboardArrowDown, stringResource(R.string.hide_formatting), false, emptyList()) { onOpen(false) }
            }
        }
    }
}

/** [FormattingPill] lit by where [editor]'s caret is. */
@Composable
internal fun EditorFormattingPill(
    editor: NativeSourceEditor?,
    content: String,
    open: Boolean,
    onOpen: (Boolean) -> Unit,
    onFormat: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    var moved by remember(editor) { mutableIntStateOf(0) }
    var lit by remember(editor) { mutableStateOf(emptySet<String>()) }
    DisposableEffect(editor) {
        editor?.onCaretMoved = { moved++ }
        onDispose { editor?.onCaretMoved = null }
    }
    LaunchedEffect(editor, open, moved, content) {
        delay(80)
        lit = if (open && editor?.hasFocus() == true) editor.formatsHere() else emptySet()
    }
    FormattingPill(open, onOpen, lit, onFormat, modifier)
}
