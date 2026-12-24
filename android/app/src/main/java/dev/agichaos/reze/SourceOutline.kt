package dev.agichaos.reze

import org.json.JSONArray
import org.json.JSONObject

/** One heading in a note's Markdown source; [offset] is its first character (UTF-16). */
internal data class SourceHeading(val title: String, val level: Int, val offset: Int)

private val atxHeading = Regex("""^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$""")
private val setextUnderline = Regex("""^ {0,3}(=+|-+)[ \t]*$""")
private val fence = Regex("""^ {0,3}(`{3,}|~{3,})""")
private val inlineLink = Regex("""!?\[([^\]]*)]\([^)]*\)""")
private val emphasis = Regex("""(\*\*|__|~~|`)""")

/**
 * The headings of [markdown] for the outline in Live and Source, which edit
 * the source itself: ATX (`# Title`) and setext (`Title` over `===`/`---`)
 * headings outside fenced code and front matter. Linear in the note's size.
 */
internal fun sourceHeadings(markdown: String, limit: Int = 2000): List<SourceHeading> {
    val out = ArrayList<SourceHeading>()
    var fenceMarker: String? = null
    var lineStart = 0
    var previous: Pair<String, Int>? = null
    var index = 0
    var inFrontMatter = markdown.startsWith("---\n") || markdown.startsWith("---\r\n")
    while (lineStart <= markdown.length && out.size < limit) {
        val end = markdown.indexOf('\n', lineStart).let { if (it < 0) markdown.length else it }
        val line = markdown.substring(lineStart, end).trimEnd('\r')
        val open = fenceMarker
        when {
            inFrontMatter -> { if (index > 0 && (line == "---" || line == "...")) inFrontMatter = false; previous = null }
            open != null -> { if (line.trimStart().startsWith(open) && line.trim().all { it == open[0] }) fenceMarker = null; previous = null }
            fence.containsMatchIn(line) -> { fenceMarker = fence.find(line)!!.groupValues[1]; previous = null }
            else -> {
                val atx = atxHeading.matchEntire(line)
                val underline = setextUnderline.matchEntire(line)
                val prior = previous
                if (atx != null) {
                    out += SourceHeading(cleanHeading(atx.groupValues[2]), atx.groupValues[1].length, lineStart)
                    previous = null
                } else if (underline != null && prior != null) {
                    out += SourceHeading(cleanHeading(prior.first), if (underline.groupValues[1][0] == '=') 1 else 2, prior.second)
                    previous = null
                } else {
                    previous = if (line.isBlank() || line.startsWith("    ") || line.trimStart().let { it.startsWith(">") || it.startsWith("|") }) null
                        else line to lineStart
                }
            }
        }
        index++
        lineStart = end + 1
    }
    return out.filter { it.title.isNotEmpty() }
}

private fun cleanHeading(raw: String): String =
    raw.replace(inlineLink) { it.groupValues[1] }.replace(emphasis, "").trim()

/** The outline payload the workspace keeps, as Read reports it. */
internal fun sourceOutlineJson(headings: List<SourceHeading>): JSONArray = JSONArray(headings.map {
    JSONObject().put("id", "source:${it.offset}").put("title", it.title).put("level", it.level).put("offset", it.offset)
})

/** Where a link fragment points in the source: a `^block` id or a heading (by slug or title). */
internal fun sourceAnchorOffset(markdown: String, fragment: String): Int? {
    val wanted = fragment.trim()
    if (wanted.isEmpty()) return null
    if (wanted.startsWith("^")) return MarkdownEditing.blockOffset(markdown, wanted.removePrefix("^"))
    val headings = sourceHeadings(markdown)
    return headingForFragment(headings.map { it.title }, wanted)?.let { headings[it].offset }
        ?: headings.firstOrNull { it.title.equals(wanted, ignoreCase = true) }?.offset
}

/**
 * A heading's anchor, as every Reze app names it (reze_document::anchors):
 * the title in NFC, lower-cased, keeping letters, digits, `_` and `-`, with
 * each space a `-`; a title with none of those is `section`.
 */
internal fun anchorSlug(title: String): String {
    val clean = StringBuilder()
    java.text.Normalizer.normalize(title, java.text.Normalizer.Form.NFC).codePoints().forEach { point ->
        String(Character.toChars(point)).lowercase(java.util.Locale.ROOT).codePoints().forEach { c ->
            if (slugLetter(c) || slugSpace(c) || c == '_'.code || c == '-'.code) clean.appendCodePoint(c)
        }
    }
    val slug = StringBuilder()
    clean.toString().trimSlugSpace().codePoints().forEach { c -> if (slugSpace(c)) slug.append('-') else slug.appendCodePoint(c) }
    return slug.toString().ifEmpty { "section" }
}

// Rust's char::is_alphanumeric (Alphabetic or Numeric) and char::is_whitespace (White_Space).
private fun slugLetter(c: Int): Boolean = Character.isAlphabetic(c) || when (Character.getType(c).toByte()) {
    Character.DECIMAL_DIGIT_NUMBER, Character.LETTER_NUMBER, Character.OTHER_NUMBER -> true
    else -> false
}
private fun slugSpace(c: Int): Boolean = c in 0x09..0x0d || c == 0x20 || c == 0x85 || c == 0xa0 || c == 0x1680 ||
    c in 0x2000..0x200a || c == 0x2028 || c == 0x2029 || c == 0x202f || c == 0x205f || c == 0x3000
private fun String.trimSlugSpace(): String {
    var start = 0; var end = length
    while (start < end && slugSpace(codePointAt(start))) start += Character.charCount(codePointAt(start))
    while (end > start && slugSpace(codePointBefore(end))) end -= Character.charCount(codePointBefore(end))
    return substring(start, end)
}

/** Anchors for headings in reading order: a repeated slug gets `-1`, `-2`, … */
internal fun headingAnchors(titles: List<String>): List<String> {
    val seen = HashMap<String, Int>()
    return titles.map { title ->
        val slug = anchorSlug(title)
        val prior = seen[slug] ?: 0
        seen[slug] = prior + 1
        if (prior == 0) slug else "$slug-$prior"
    }
}

/** What a link's `#fragment` asks for, as a slug: %-decoded first, so
 *  `#Study%20notes` equals `#study-notes`. Null for an empty fragment. */
internal fun fragmentSlug(fragment: String): String? {
    val decoded = percentDecode(fragment).trim()
    return if (decoded.isEmpty()) null else anchorSlug(decoded)
}

/** The heading (an index into [titles]) a `#fragment` names. */
internal fun headingForFragment(titles: List<String>, fragment: String): Int? {
    val wanted = fragmentSlug(fragment) ?: return null
    return headingAnchors(titles).indexOf(wanted).takeIf { it >= 0 }
}

/** %XX escapes decoded as UTF-8 bytes (malformed text replaced); anything else kept, `+` included. */
private fun percentDecode(text: String): String {
    if ('%' !in text) return text
    val bytes = java.io.ByteArrayOutputStream()
    val raw = text.toByteArray(Charsets.UTF_8)
    var i = 0
    while (i < raw.size) {
        val b = raw[i]
        val hi = if (b == '%'.code.toByte() && i + 2 < raw.size) Character.digit(raw[i + 1].toInt(), 16) else -1
        val lo = if (hi >= 0) Character.digit(raw[i + 2].toInt(), 16) else -1
        if (hi >= 0 && lo >= 0) { bytes.write(hi * 16 + lo); i += 3 } else { bytes.write(b.toInt()); i++ }
    }
    return String(bytes.toByteArray(), Charsets.UTF_8)
}
