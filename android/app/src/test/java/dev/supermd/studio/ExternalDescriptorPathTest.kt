package dev.supermd.studio

import android.app.Application
import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/**
 * Which real files behind a content provider's descriptor Reze may read as
 * a note. Apps such as Claude share a document from their own private
 * folder through their own provider; that must open. Reze's own private
 * files and system files must not, whoever's provider hands them over.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ExternalDescriptorPathTest {
    private val app: Application = RuntimeEnvironment.getApplication()
    private val pkg = app.packageName

    private fun forbidden(path: String) = ExternalDocumentEntryGuard.isForbiddenDescriptorPath(app, path)

    @Test
    fun aDocumentSharedFromAnotherAppsPrivateFolderOpens() {
        assertFalse(forbidden("/data/user/0/com.anthropic.claude/cache/shared/research gaps.md"))
        assertFalse(forbidden("/data/data/com.google.android.gm/cache/attachments/notes.reze"))
        assertFalse(forbidden("/data/user/10/org.telegram.messenger/files/Telegram Documents/plan.md"))
        assertFalse(forbidden("/storage/emulated/0/Download/notes.md"))
        // A package whose name only starts like Reze's is another app.
        assertFalse(forbidden("/data/user/0/${pkg}x/files/note.md"))
    }

    @Test
    fun rezesOwnPrivateFilesAndSystemFilesStayBlocked() {
        assertTrue(forbidden("/data/user/0/$pkg/files/workspaces/hijack.json"))
        assertTrue(forbidden("/data/data/$pkg/shared_prefs/settings.xml"))
        assertTrue(forbidden("/data/user_de/0/$pkg/files/x"))
        assertTrue(forbidden("/data/user/0/$pkg"))
        assertTrue(forbidden("/data/user/0/com.anthropic.claude/../$pkg/files/x"))
        assertTrue(forbidden("/storage/emulated/0/Android/data/$pkg/files/x.md"))
        assertTrue(forbidden(File(app.filesDir, "workspaces/state.json").path))
        assertTrue(forbidden(File(app.cacheDir, "x.md").path))
        assertTrue(forbidden("/proc/self/environ"))
        assertTrue(forbidden("/data/misc/keystore/x"))
    }

    @Test
    fun plainFilePathsIntoAnyAppsPrivateFolderStayBlocked() {
        // file:// paths are not vouched for by any provider, so the old,
        // stricter check still applies to them.
        assertTrue(ExternalDocumentEntryGuard.isForbiddenExternalPath(app, "/data/user/0/com.anthropic.claude/cache/x.md"))
    }
}
