package dev.agichaos.reze

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NoteFindTest {
    private fun starts(text: String, query: String, case: Boolean = false, word: Boolean = false, regex: Boolean = false) =
        findMatches(text, findPattern(query, case, word, regex)).map { it.first }

    @Test fun ignoresCaseByDefault() = assertEquals(listOf(0, 9), starts("Fourier, fourier", "fourier"))
    @Test fun matchCase() = assertEquals(listOf(9), starts("Fourier, fourier", "fourier", case = true))
    @Test fun wholeWord() = assertEquals(listOf(5), starts("sine sin sinh", "sin", word = true))
    @Test fun literalByDefault() = assertEquals(listOf(4), starts("a.b a+b", "a+b"))
    @Test fun regexAndGroups() {
        val pattern = findPattern("x_(\\d)", false, false, true)!!
        assertEquals(listOf(0, 4), findMatches("x_1 x_2", pattern).map { it.first })
        assertEquals("x^{1}", replacementFor("x_1", pattern, "x^{$1}", regex = true))
    }
    @Test fun unfinishedRegexMatchesNothing() = assertNull(findPattern("(", false, false, true))

    @Test fun aCopiedFormulaIsFoundWithOrWithoutItsDelimiters() {
        // Read is searched by the formula alone; Copy gives it in dollars.
        val read = "so O(\\log n) repair sites"
        for (copied in listOf("\$O(\\log n)\$", "\$\$O(\\log n)\$\$", "\\(O(\\log n)\\)", "O(\\log n)"))
            assertEquals(copied, listOf(3 until 12), findMatches(read, findPattern(copied, false, false, false)))
        // Source and Live hold the delimiters, and the line breaks of display maths.
        val source = "**Link:** see:\n\n\$\$\n\\frac{1}{x}\n\$\$\n"
        assertEquals(1, starts(source, "\$\$\\frac{1}{x}\$\$").size)
        assertEquals(listOf(2), starts(source, "Link: see: \$\$\\frac{1}{x}\$\$"))
        assertEquals(listOf(3), starts("so \$O(1)\$ amortised", "\$O(1)\$"))
        assertEquals(listOf(0), starts("so O(1) amortised", "so \$O(1)\$ amortised"))
        assertEquals(emptyList<Int>(), starts(read, "\$O(n)\$"))
    }
    @Test fun aPastedCopyIsNeverARegexNorOnlyDelimiters() {
        assertEquals(emptyList<Int>(), starts("a x b", "\$x\$", regex = true))
        assertEquals(emptyList<Int>(), starts("a x b", "\$\$"))
        assertEquals(emptyList<Int>(), starts("a X b", "\$x\$", case = true))
    }
}
