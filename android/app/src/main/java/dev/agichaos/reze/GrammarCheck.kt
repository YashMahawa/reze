package dev.agichaos.reze

import org.json.JSONArray

/**
 * Offline grammar hints, the desktop's rules (`reze_document::proofread`): a
 * word typed twice ("the the") and "a"/"an" against the next word's sound, in
 * notes written in English. Code, maths, links, HTML and front matter are left
 * alone.
 */
internal object GrammarCheck {
    /** A flagged span (UTF-16) and the text that would fix it. */
    data class Issue(val start: Int, val end: Int, val fix: String)

    /** The note's front matter `lang:` says whether it is in English, else [deviceLanguage]. */
    fun issues(text: CharSequence, deviceLanguage: String = java.util.Locale.getDefault().language): List<Issue> {
        val rows = JSONArray(SharedCore.grammar(text.toString(), deviceLanguage))
        return (0 until rows.length()).map { rows.getJSONArray(it) }.map { Issue(it.getInt(0), it.getInt(1), it.getString(2)) }
    }
}
