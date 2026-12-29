package dev.agichaos.reze

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class GrammarCheckTest {
    private fun flagged(text: String) = GrammarCheck.issues(text, "en").map { text.substring(it.start, it.end) to it.fix }

    @Test fun repeatedWordsAndArticlesAreFlagged() {
        assertEquals(listOf("the the" to "the", "a" to "an", "An" to "A"), flagged("Read the the note. Take a apple. An useful hint."))
    }

    @Test fun soundNotSpellingDecidesTheArticle() {
        assertEquals(emptyList<Pair<String, String>>(), flagged("an hour, a one-off, a user, an idea, a house"))
    }

    @Test fun codeMathsLinksAndFrontMatterAreSkipped() {
        val text = "---\ntitle: the the\n---\n`a apple` \$a apple\$ [x](a/apple) and and\n```\nthe the\n```\n"
        assertEquals(listOf("and and" to "and"), flagged(text))
    }

    @Test fun lineBreaksAndPunctuationEndARepeat() {
        assertEquals(emptyList<Pair<String, String>>(), flagged("that, that\nthat"))
    }

    @Test fun frontMatterLanguageDecides() {
        assertTrue(GrammarCheck.issues("---\nlang: hi\n---\nthe the", "en").isEmpty())
        assertEquals(1, GrammarCheck.issues("---\nlang: [hi, en]\n---\nthe the", "fr").size)
        assertEquals(1, GrammarCheck.issues("the the", "en").size)
        assertTrue(GrammarCheck.issues("the the", "de").isEmpty())
    }

    @Test fun offsetsAreUtf16AndQuotedCodeIsSkipped() {
        val text = "😀 é a apple\n> ```\n> the the\n> ```\nsee www.the.the and and"
        assertEquals(listOf("a" to "an", "and and" to "and"), flagged(text))
    }
}
