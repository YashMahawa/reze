package dev.agichaos.reze

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.pm.ProviderInfo
import android.graphics.Bitmap
import android.net.Uri
import android.view.inputmethod.EditorInfo
import androidx.core.content.FileProvider
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowContentResolver

/** A picture Reze copied (its own share address) pastes into a note, by the menu, the keys or the keyboard. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class PastePictureTest {
    private val app = RuntimeEnvironment.getApplication()

    @Before fun provider() {
        GuardedIo.bind(app)
        val provider = FileProvider()
        provider.attachInfo(app, ProviderInfo().apply {
            authority = "${app.packageName}.share"; exported = false; grantUriPermissions = true
            metaData = android.os.Bundle().apply { putInt("android.support.FILE_PROVIDER_PATHS", R.xml.share_paths) }
        })
        ShadowContentResolver.registerProviderInternal("${app.packageName}.share", provider)
    }

    private fun copied(): Uri = runBlocking { viewerPng(app, Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888), "Tree diagram")!! }

    @Test fun aPictureRezeCopiedIsStoredWithTheNote() {
        val batch = MediaStorage(app).importDroppedUris(listOf(copied()))
        assertEquals(0, batch.skippedCount)
        assertEquals(1, batch.images.length())
        // Nothing else of the app's own is.
        val other = Uri.parse("content://${app.packageName}.share/shared-notes/note.png")
        assertEquals(1, MediaStorage(app).importDroppedUris(listOf(other)).skippedCount)
    }

    private fun editors(check: (NativeSourceEditor, List<Uri>) -> Unit) {
        listOf<(android.content.Context) -> NativeSourceEditor>({ NativeSourceEditor(it) {} }, { NativeLiveEditor(it, {}, { null }) }).forEach { make ->
            val activity = org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).setup().get()
            val pasted = ArrayList<Uri>()
            val editor = make(activity).apply { onPasteImage = { uri, _ -> pasted += uri } }
            activity.setContentView(editor)
            editor.arm()
            editor.requestFocus()
            check(editor, pasted)
        }
    }

    @Test fun theMenuAndCtrlVPasteIt() = editors { editor, pasted ->
        val uri = copied()
        app.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newUri(app.contentResolver, "Tree diagram", uri))
        assertTrue(editor.onTextContextMenuItem(android.R.id.paste))
        assertEquals(listOf(uri), pasted)
        val now = android.os.SystemClock.uptimeMillis()
        val key = android.view.KeyEvent(now, now, android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_V, 0, android.view.KeyEvent.META_CTRL_ON)
        assertTrue(editor.onKeyShortcut(android.view.KeyEvent.KEYCODE_V, key))
        assertEquals(listOf(uri, uri), pasted)
    }

    @Test fun theKeyboardMayInsertPictures() = editors { editor, pasted ->
        val uri = copied()
        val field = EditorInfo()
        val connection = editor.onCreateInputConnection(field)!!
        assertEquals(listOf("image/*"), EditorInfoCompat.getContentMimeTypes(field).toList())
        val content = InputContentInfoCompat(uri, ClipDescription("Tree diagram", arrayOf("image/png")), null)
        assertTrue(InputConnectionCompat.commitContent(connection, field, content, 0, null))
        assertEquals(listOf(uri), pasted)
    }

    @Test fun svgTextPastesAsAPictureOutsideCode() = editors { editor, pasted ->
        val svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"><rect width=\"9\" height=\"9\"/></svg>"
        app.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("svg", svg))
        assertTrue(editor.onTextContextMenuItem(android.R.id.paste))
        assertEquals(1, pasted.size)
        assertEquals(1, app.contentResolver.openInputStream(pasted[0])!!.use { Regex("<rect").findAll(it.readBytes().decodeToString()).count() })
    }
}
