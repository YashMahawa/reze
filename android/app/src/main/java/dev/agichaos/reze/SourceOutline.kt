package dev.agichaos.reze

import org.json.JSONArray
import org.json.JSONObject

/** One heading in a note's Markdown source; [offset] is its first character (UTF-16). */
internal data class SourceHeading(val title: String, val level: Int, val offset: Int)

/**
 * The headings of [markdown] for the outline in Live and Source, which edit
 * the source itself (`reze_document::outline`): those outside fenced code and
 * front matter.
 */
internal fun sourceHeadings(markdown: String, limit: Int = 2000): List<SourceHeading> {
    val rows = JSONArray(SharedCore.headings(markdown, limit))
    return (0 until rows.length()).map { rows.getJSONArray(it) }.map { SourceHeading(it.getString(0), it.getInt(1), it.getInt(2)) }
}

/** The outline payload the workspace keeps, as Read reports it. */
internal fun sourceOutlineJson(headings: List<SourceHeading>): JSONArray = JSONArray(headings.map {
    JSONObject().put("id", "source:${it.offset}").put("title", it.title).put("level", it.level).put("offset", it.offset)
})

/** Where a link fragment points in the source: a `^block` id or a heading (by slug or title). */
internal fun sourceAnchorOffset(markdown: String, fragment: String): Int? =
    SharedCore.anchorOffset(markdown, fragment).takeIf { it >= 0 }

/** The heading (an index into [titles]) a `#fragment` names, by the anchor every Reze app gives it. */
internal fun headingForFragment(titles: List<String>, fragment: String): Int? =
    if (titles.isEmpty()) null else SharedCore.headingNamed(titles.joinToString(SharedCore.SEPARATOR), fragment).takeIf { it >= 0 }
