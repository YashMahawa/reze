package dev.supermd.studio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorMenusTest {
    private val label: (SlashCommand) -> String = { it.id }

    @Test fun slashQueryFollowsTheCaretAndClosesOnSpaceOrMove() {
        val text = "Intro\n/tab"
        val request = EditorMenuRequest("slash", 7)
        assertEquals("tab", editorMenuQuery(text, request, text.length))
        assertEquals("", editorMenuQuery(text, request, 7))
        assertNull(editorMenuQuery(text, request, 5))
        assertNull(editorMenuQuery("Intro\n/ta b", request, 11))
        // The `/` itself was deleted: close.
        assertNull(editorMenuQuery("Intro\ntab", request, 9))
    }

    @Test fun wikilinkQueryStopsAtBracketsAndNewLines() {
        val request = EditorMenuRequest("wikilink", 2)
        assertEquals("Opt", editorMenuQuery("[[Opt]]", request, 5))
        assertNull(editorMenuQuery("[[Opt]]x", request, 8))
        assertNull(editorMenuQuery("[Opt", request, 4))
    }

    @Test fun slashCommandsMatchByPrefixFirst() {
        val matches = slashMatches("ta", label)
        assertEquals(setOf("tasks", "table"), matches.take(2).map { it.id }.toSet())
        assertEquals("diagram", slashMatches("dia", label).first().id)
        assertEquals(SLASH_COMMANDS, slashMatches("", label))
        assertTrue(slashMatches("zzz", label).isEmpty())
    }

    @Test fun wikilinkSuggestionsRankByScoreAndDropDuplicates() {
        val notes = listOf("Lens" to "Physics/Optics/lens.md", "lens" to "lens.md", "Waves" to "Physics/waves.md")
        val score: (String, List<String>) -> List<Int?> = { q, names -> names.map { if (it.contains(q, true)) 10 - it.length else null } }
        assertEquals(listOf("Lens"), wikilinkSuggestions("le", notes, score).map { it.first })
        assertEquals(2, wikilinkSuggestions("", notes, score).size)
    }

    /** The desktop's rule (smd_document::anchors), so a link works on every platform. */
    @Test fun headingSlugsMatchGithubStyle() {
        assertEquals("fourier-transform-basics", anchorSlug("Fourier Transform: Basics"))
        assertEquals("getting-started", anchorSlug("  Getting Started! "))
        assertEquals("snake_case-and-dash", anchorSlug("snake_case and-dash"))
        // Each space is a dash; nothing is collapsed.
        assertEquals("a--b", anchorSlug("a  b"))
        // Empty after cleaning: "section".
        assertEquals("section", anchorSlug("!!!"))
        assertEquals("section", anchorSlug(""))
        // Unicode letters stay, lower-cased, in NFC: both spellings of é agree.
        assertEquals("café-au-lait", anchorSlug("Café au lait"))
        assertEquals(anchorSlug("Café"), anchorSlug("Cafe\u0301"))
        assertEquals("ünïcödé-αβγ", anchorSlug("Ünïcödé ΑΒΓ"))
        // As Rust's char::is_alphanumeric: vowel signs stay, the virama goes; numerals of every kind stay.
        assertEquals("नमसते-दुनिया", anchorSlug("नमस्ते दुनिया"))
        assertEquals("ⅻ-½-x²", anchorSlug("Ⅻ ½ x²"))
        // Repeats are numbered in reading order.
        assertEquals(listOf("notes", "intro", "notes-1", "notes-2", "section", "section-1"),
            headingAnchors(listOf("Notes", "Intro", "Notes", "notes!", "???", "")))
        // Fragments are %-decoded before slugging.
        assertEquals("study-notes", fragmentSlug("Study%20notes"))
        assertEquals("café", fragmentSlug("Caf%C3%A9"))
        assertEquals("ab", fragmentSlug("a+b"))
        assertEquals(null, fragmentSlug("%20"))
        val titles = listOf("Study notes", "Intro", "Study notes")
        assertEquals(0, headingForFragment(titles, "Study%20notes"))
        assertEquals(0, headingForFragment(titles, "study-notes"))
        assertEquals(2, headingForFragment(titles, "study-notes-1"))
        assertEquals(null, headingForFragment(titles, "missing"))
        val markdown = "# Study notes\n\ntext\n\n## Intro\n\n## Study notes\n"
        assertEquals(markdown.indexOf("## Study"), sourceAnchorOffset(markdown, "study-notes-1"))
        assertEquals(0, sourceAnchorOffset(markdown, "Study%20notes"))
    }
}
