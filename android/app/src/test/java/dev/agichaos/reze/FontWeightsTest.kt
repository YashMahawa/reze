package dev.agichaos.reze

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FontWeightsTest {
    @Test fun aVariableFontGivesItsWeights() = assertEquals(200..800, fontWeights(File("src/main/res/font/manrope.ttf")))

    @Test fun otherFilesHaveNone() {
        assertNull(fontWeights(File("src/main/AndroidManifest.xml")))
        assertNull(fontWeights(File("missing.ttf")))
    }
}
