package dev.supermd.studio

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class WelcomeNoteTest {
    @Test fun opensWithEveryPictureItShows() {
        val app = RuntimeEnvironment.getApplication()
        val note = WelcomeNote.open(app.assets, MediaStorage(app))!!
        assertEquals("Welcome.reze", note.name)
        assertEquals(note.content, note.saved)
        val shown = Regex("]\\((assets/[^)\\s]+)\\)").findAll(note.content).map { it.groupValues[1] }.toSet()
        assertTrue(shown.size >= 7)
        val kept = app.filesDir.walkTopDown().plus(app.cacheDir.walkTopDown()).filter(File::isFile).filter { note.assetDirectory!! in it.path }.count()
        assertTrue("$kept of ${shown.size}", kept >= shown.size)
    }
}
