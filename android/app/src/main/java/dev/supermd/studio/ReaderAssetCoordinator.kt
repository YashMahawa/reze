package dev.supermd.studio

import android.content.ContentResolver
import android.content.SharedPreferences
import android.net.Uri
import android.util.Base64
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

internal class ReaderAssetCoordinator(
    private val prefs: SharedPreferences,
    private val resolver: ContentResolver,
    private val media: MediaStorage,
    private val readerFolderIndex: ReaderFolderIndex,
    private val readState: () -> StudioState,
    private val sameDocumentUri: (String, String) -> Boolean,
    private val noteForAsset: (String) -> Note,
    private val resolveLinkedAssetUri: (Note, String) -> Uri,
    private val openWorkspaceLink: suspend (documentPath: String, target: String, fragment: String, wikilink: Boolean) -> JSONObject,
    /** A web picture's cached file (see [WebImages]), or null. */
    private val webImage: (String) -> java.io.File? = { null },
) {
    fun invalidateNoteAssets(noteId: String) {
        readerFolderIndex.clearNote(noteId)
    }

    fun invalidateAllNoteAssets() {
        readerFolderIndex.clear()
    }

    fun matchesReaderAssetNote(noteId: String, target: ReaderAssetTarget? = null): Boolean {
        val note = readState().tabs.firstOrNull { it.id == noteId } ?: return false
        if (target == null) return true
        return note.uri == target.noteUri && note.relative == target.noteRelative && note.assetDirectory == target.assetDirectory
    }

    fun linkedAssetUri(note: Note, source: String): Uri? = runCatching {
        val grants = JSONArray(prefs.getString("linkedAssetGrants", "[]"))
        (0 until minOf(grants.length(), 256)).asSequence().map { grants.getJSONObject(it) }
            .firstOrNull { record -> record.optString("source") == source && sameDocumentUri(record.optString("document"), note.uri ?: note.id) }
            ?.getString("uri")?.let(Uri::parse)
    }.getOrNull()

    fun rememberLinkedAsset(note: Note, source: String, uri: Uri) {
        val previous = runCatching { JSONArray(prefs.getString("linkedAssetGrants", "[]")) }.getOrDefault(JSONArray())
        val records = JSONArray().put(JSONObject().put("document", note.uri ?: note.id).put("source", source).put("uri", uri.toString()))
        for (i in 0 until minOf(previous.length(), 255)) {
            val record = previous.optJSONObject(i) ?: continue
            if (!(record.optString("source") == source && sameDocumentUri(record.optString("document"), note.uri ?: note.id))) records.put(record)
        }
        prefs.edit().putString("linkedAssetGrants", records.toString()).apply()
    }

    suspend fun openRelativeNote(documentPath: String, target: String, heading: String? = null): JSONObject =
        openWorkspaceLink(documentPath, target, heading.orEmpty(), false)

    suspend fun textAsset(document: String, source: String): JSONObject = withContext(Dispatchers.IO) {
        require(Uri.decode(source).substringBefore('?').substringBefore('#').substringAfterLast('.').lowercase() in setOf("mmd", "mermaid")) { "Choose a Mermaid source file" }
        val uri = resolveLinkedAssetUri(noteForAsset(document), source)
        querySafAssetMetadata(resolver, uri)
        val bytes = resolver.openGuardedInputStream(uri)?.use { readLimited(it, 2_000_000) } ?: error("Cannot read diagram source")
        val text = Charsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(bytes)).toString()
        JSONObject().put("text", text)
    }

    suspend fun asset(document: String, source: String): String = withContext(Dispatchers.IO) {
        val note = noteForAsset(document)
        media.localTarget(source, note.assetDirectory, note.uri, note.relative)?.let { return@withContext media.data(it.file) }
        val uri = resolveLinkedAssetUri(note, source)
        val meta = querySafAssetMetadata(resolver, uri)
        if (meta.size >= 0L) require(meta.size <= MAX_READER_ASSET_BYTES) { "Image exceeds 25 MB" }
        val bytes = resolver.openGuardedInputStream(uri)?.use { readLimited(it, 25_000_000) } ?: error("Cannot read image")
        val mime = media.imageMime(meta.displayName ?: Uri.decode(source).substringAfterLast('/'), meta.mimeType)
        "data:$mime;base64," + Base64.encodeToString(bytes, Base64.NO_WRAP)
    }

    fun resolveReaderAsset(document: String, source: String): Pair<String, ReaderAssetSource> {
        val note = noteForAsset(document)
        // A picture written into the note as a data: URL is its own file.
        if (source.startsWith("data:", ignoreCase = true)) {
            val (mime, bytes) = media.decodePortableImage(source)
            val fingerprint = readerAssetFingerprint("data|${source.length}|${source.hashCode()}", bytes.size.toLong(), 0L) { bytes.inputStream() }
            return note.id to ReaderAssetSource(mime, fingerprint, bytes.size.toLong(), { bytes.inputStream() })
        }
        if (WebImages.maybeWeb(source)) {
            webImage(source)?.let { file ->
                val mime = media.imageMime(file.name, null)
                val fingerprint = readerAssetFingerprint("web|$source", file.length(), file.lastModified())
                return note.id to ReaderAssetSource(mime, fingerprint, file.length(), { file.inputStream() })
            }
            if (source.contains("://") || source.startsWith("//")) error("Web image is not cached")
        }
        media.localTarget(source, note.assetDirectory, note.uri, note.relative)?.let { return note.id to media.readerAsset(it) }
        val uri = resolveLinkedAssetUri(note, source)
        val meta = querySafAssetMetadata(resolver, uri)
        if (meta.size >= 0L) require(meta.size <= MAX_READER_ASSET_BYTES) { "Image exceeds 25 MB" }
        val open = { resolver.openGuardedInputStream(uri) ?: error("Cannot read image") }
        val mime = media.imageMime(meta.displayName ?: Uri.decode(source).substringAfterLast('/'), meta.mimeType)
        val identity = "${note.id}|$source|$uri"
        val fingerprint = readerAssetFingerprint(identity, meta.size, meta.lastModified, open)
        val target = ReaderAssetTarget.SafDocument(uri, identity, note.uri, note.relative, note.assetDirectory)
        return note.id to ReaderAssetSource(mime, fingerprint, meta.size, open, target)
    }
}
