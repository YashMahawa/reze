package dev.agichaos.reze

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Find options shared by Read, Live and Source, as on the desktop apps. */
internal object FindOptions {
    var matchCase by mutableStateOf(false)
    var wholeWord by mutableStateOf(false)
    var regex by mutableStateOf(false)
}

/**
 * The pattern for [query] under the find options, or null when it cannot
 * match (empty, or an unfinished regular expression while typing).
 */
internal fun findPattern(
    query: String,
    matchCase: Boolean = FindOptions.matchCase,
    wholeWord: Boolean = FindOptions.wholeWord,
    regex: Boolean = FindOptions.regex,
): FindPattern? {
    if (query.isEmpty()) return null
    var pattern = if (regex) query else Regex.escape(query)
    if (wholeWord) pattern = "(?<![\\p{L}\\p{N}_])(?:$pattern)(?![\\p{L}\\p{N}_])"
    val options = if (matchCase) emptySet() else setOf(RegexOption.IGNORE_CASE)
    return runCatching { Regex(pattern, options) }.getOrNull()
        ?.let { FindPattern(it, if (regex) null else pastedPattern(query, matchCase, wholeWord)) }
}

/**
 * Every match of [pattern] in [text] (empty matches skipped), at most [limit].
 * With none, those of the query as a pasted copy (see [pastedPattern]), as the desktop.
 */
internal fun findMatches(text: CharSequence, pattern: FindPattern?, limit: Int = 10_000): List<IntRange> {
    if (pattern == null) return emptyList()
    fun all(regex: Regex) = regex.findAll(text).filter { it.range.last >= it.range.first }.take(limit).map { it.range }.toList()
    return all(pattern.exact).ifEmpty { pattern.pasted?.let(::all).orEmpty() }
}

/** What Find looks for: the words as typed, else ([pasted]) as text copied from a note. */
internal class FindPattern(val exact: Regex, val pasted: Regex?)

/**
 * [query] as copied text pasted back: Copy writes formulas with their `$`
 * delimiters and the field has one line, while Read is searched by the formula
 * alone and Source may break lines and carry Markdown marks. The pattern is the
 * desktop's (`reze_document::find::pasted`), run by the platform's own regex
 * engine as the rest of Find is. Null when there is nothing but delimiters to
 * look for.
 */
internal fun pastedPattern(query: String, matchCase: Boolean, wholeWord: Boolean): Regex? {
    if (query.length > 4_000) return null
    val words = SharedCore.pastedPattern(query) ?: return null
    val pattern = if (wholeWord) "(?<![\\p{L}\\p{N}_])(?:$words)(?![\\p{L}\\p{N}_])" else words
    return runCatching { Regex(pattern, if (matchCase) emptySet() else setOf(RegexOption.IGNORE_CASE)) }.getOrNull()
}

/** What a match becomes: [replacement] as typed, or with $1 groups when finding by regex. */
internal fun replacementFor(matched: String, pattern: FindPattern, replacement: String, regex: Boolean = FindOptions.regex): String =
    if (regex) runCatching { pattern.exact.replaceFirst(matched, replacement) }.getOrDefault(replacement) else replacement
