package dev.agichaos.reze

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import androidx.documentfile.provider.DocumentFile

internal val WORKSPACE_NOTE_EXTENSIONS = listOf("md", "reze", "smd", "fmd", "markdown", "txt")

data class PendingHeadingJump(
    val noteId: String,
    val heading: String,
    val token: String,
)

data class WorkspaceFolderPrompt(
    val noteId: String,
    val noteName: String,
    val initialUri: Uri,
    val target: String,
    val fragment: String,
    val wikilink: Boolean,
)

internal enum class ReaderUrlDecision {
    BLOCK_INTERNAL,
    OPEN_EXTERNAL,
}

/** Where a tapped note link may go: web and mail links open outside the app; nothing else leaves it. */
internal fun classifyReaderNavigationUrl(url: Uri?, isForMainFrame: Boolean): ReaderUrlDecision {
    val scheme = url?.scheme?.lowercase() ?: return ReaderUrlDecision.BLOCK_INTERNAL
    if (url.host.equals("appassets.androidplatform.net", ignoreCase = true)) return ReaderUrlDecision.BLOCK_INTERNAL
    return if (isForMainFrame && scheme in setOf("https", "http", "mailto")) ReaderUrlDecision.OPEN_EXTERNAL else ReaderUrlDecision.BLOCK_INTERNAL
}

internal class WorkspaceLinkException(message: String) : IllegalArgumentException(message)

internal data class WorkspaceResolvedNote(
    val uri: Uri,
    val name: String,
    val relative: String,
)

internal data class WorkspaceTreeChild(
    val documentId: String,
    val name: String,
    val uri: Uri,
    val isDirectory: Boolean,
    val isVirtualOrLink: Boolean = false,
)

internal interface WorkspaceTreeLister {
    fun rootDocumentId(treeUri: Uri): String
    fun listChildren(treeUri: Uri, parentDocumentId: String): List<WorkspaceTreeChild>
}

internal class ContentResolverTreeLister(private val context: Context) : WorkspaceTreeLister {
    private val resolver: ContentResolver get() = context.contentResolver

    override fun rootDocumentId(treeUri: Uri): String = DocumentsContract.getTreeDocumentId(treeUri)

    override fun listChildren(treeUri: Uri, parentDocumentId: String): List<WorkspaceTreeChild> {
        val childrenUri = runCatching {
            DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocumentId)
        }.getOrNull()
        if (childrenUri != null) {
            val queried = try {
                val results = mutableListOf<WorkspaceTreeChild>()
                resolver.query(
                    childrenUri,
                    arrayOf(
                        DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                        DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                        DocumentsContract.Document.COLUMN_MIME_TYPE,
                        DocumentsContract.Document.COLUMN_FLAGS,
                    ),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    val idIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                    val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    val mimeIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
                    val flagsIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_FLAGS)
                    while (cursor.moveToNext()) {
                        val docId = if (idIdx >= 0 && !cursor.isNull(idIdx)) cursor.getString(idIdx) else continue
                        val name = if (nameIdx >= 0 && !cursor.isNull(nameIdx)) cursor.getString(nameIdx) else continue
                        if (name.isNullOrBlank()) continue
                        val mime = if (mimeIdx >= 0 && !cursor.isNull(mimeIdx)) cursor.getString(mimeIdx) else ""
                        val flags = if (flagsIdx >= 0 && !cursor.isNull(flagsIdx)) cursor.getInt(flagsIdx) else 0
                        val isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR
                        val isVirtual = (flags and DocumentsContract.Document.FLAG_VIRTUAL_DOCUMENT) != 0
                        val childUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                        results += WorkspaceTreeChild(
                            documentId = docId,
                            name = name,
                            uri = childUri,
                            isDirectory = isDir,
                            isVirtualOrLink = isVirtual,
                        )
                    }
                    results
                }
            } catch (security: SecurityException) {
                throw security
            } catch (_: Exception) {
                null
            }
            if (queried != null) return queried
        }

        // Fallback for providers that only expose DocumentFile traversal.
        val root = DocumentFile.fromTreeUri(context, treeUri) ?: return emptyList()
        val targetDir = if (parentDocumentId == rootDocumentId(treeUri)) {
            root
        } else {
            val rootId = rootDocumentId(treeUri)
            val rel = extractRelativeFromDocId(rootId, parentDocumentId) ?: return emptyList()
            var current: DocumentFile = root
            for (part in rel.split('/').filter { it.isNotEmpty() }) {
                current = current.findFile(part) ?: return emptyList()
            }
            current
        }
        return targetDir.listFiles().mapNotNull { file ->
            val name = file.name?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
            val docId = runCatching { DocumentsContract.getDocumentId(file.uri) }.getOrDefault(name)
            WorkspaceTreeChild(
                documentId = docId,
                name = name,
                uri = file.uri,
                isDirectory = file.isDirectory,
                isVirtualOrLink = file.isVirtual,
            )
        }
    }
}

internal fun extractRelativeFromDocId(rootId: String, documentId: String): String? = when {
    documentId == rootId -> ""
    documentId.startsWith("${rootId.trimEnd('/')}/") -> documentId.removePrefix("${rootId.trimEnd('/')}/")
    rootId.endsWith(':') && documentId.startsWith(rootId) -> documentId.removePrefix(rootId).trimStart('/')
    else -> null
}

internal fun isExplicitRelativeWorkspaceTarget(rawTarget: String, wikilink: Boolean): Boolean =
    !wikilink ||
        rawTarget.startsWith("./") ||
        rawTarget.startsWith("../") ||
        rawTarget.startsWith(".\\") ||
        rawTarget.startsWith("..\\")

private val ENCODED_NUL_REGEX = Regex("%00", RegexOption.IGNORE_CASE)

internal fun sanitizeWorkspaceLinkTarget(rawTarget: String): String {
    if (rawTarget.contains('\u0000') || ENCODED_NUL_REGEX.containsMatchIn(rawTarget)) {
        throw WorkspaceLinkException("Invalid relative note path.")
    }
    val cleaned = rawTarget.trim().substringBefore('#').substringBefore('?').trim()
    if (cleaned.isEmpty()) {
        throw WorkspaceLinkException("Invalid relative note path.")
    }
    return cleaned
}

/**
 * Resolves a workspace-relative path against `parentRelative` without allowing
 * absolute paths, URL schemes, encoded path separators, or `..` escapes above the folder root.
 */
internal fun workspaceRelativePathParts(parentRelative: String, rawTarget: String): List<String> =
    try {
        readerAssetPathParts(parentRelative.replace('\\', '/').trim('/'), rawTarget.trim())
    } catch (_: IllegalStateException) {
        throw WorkspaceLinkException("Linked note is outside the authorized folder.")
    } catch (error: IllegalArgumentException) {
        throw WorkspaceLinkException(
            if (error.message?.contains("Encoded path separators", ignoreCase = true) == true) {
                "Encoded path separators are not allowed."
            } else {
                "Invalid relative note path."
            },
        )
    }

internal fun splitWorkspaceNameAndExt(name: String): Pair<String, String> {
    val dot = name.lastIndexOf('.')
    return if (dot <= 0 || dot == name.lastIndex) {
        name to ""
    } else {
        name.substring(0, dot) to name.substring(dot + 1).lowercase()
    }
}

internal fun expandWorkspaceCandidatePaths(
    parentRelative: String,
    cleanedTarget: String,
    wikilink: Boolean,
): List<List<String>> {
    val primaryParts = workspaceRelativePathParts(parentRelative, cleanedTarget)
    val (_, explicitExt) = splitWorkspaceNameAndExt(primaryParts.last())
    if (!wikilink && explicitExt.isNotEmpty() && explicitExt !in WORKSPACE_NOTE_EXTENSIONS) {
        throw WorkspaceLinkException("Only Markdown and Reze notes can be opened from relative links.")
    }
    val baseLists = buildList {
        add(primaryParts)
        val decodedSegments = Uri.decode(cleanedTarget).replace('\\', '/').split('/')
        if (parentRelative.isNotEmpty()
            && !cleanedTarget.startsWith("./")
            && !cleanedTarget.startsWith("../")
            && !decodedSegments.contains("..")
        ) {
            val rootParts = workspaceRelativePathParts("", cleanedTarget)
            if (rootParts != primaryParts) add(rootParts)
        }
    }
    val expanded = ArrayList<List<String>>()
    for (parts in baseLists) {
        val (_, ext) = splitWorkspaceNameAndExt(parts.last())
        if (ext in WORKSPACE_NOTE_EXTENSIONS) {
            if (parts !in expanded) expanded += parts
        } else {
            for (noteExt in WORKSPACE_NOTE_EXTENSIONS) {
                val withExt = parts.dropLast(1) + "${parts.last()}.$noteExt"
                if (withExt !in expanded) expanded += withExt
            }
        }
    }
    return expanded
}

internal fun resolveLocalFileWorkspaceLink(
    sourceUri: Uri,
    rawTarget: String,
    wikilink: Boolean,
): WorkspaceResolvedNote? {
    if (sourceUri.scheme != "file") return null
    val rawPath = sourceUri.path ?: return null
    val sourceFile = java.io.File(rawPath)
    if (java.nio.file.Files.isSymbolicLink(sourceFile.toPath())) {
        throw WorkspaceLinkException("Linked note symlink paths are not allowed.")
    }
    val parentDir = runCatching { sourceFile.canonicalFile.parentFile }.getOrNull()?.takeIf { it.isDirectory }
        ?: throw WorkspaceLinkException("Invalid note path.")
    val cleaned = sanitizeWorkspaceLinkTarget(rawTarget)
    val candidateLists = expandWorkspaceCandidatePaths("", cleaned, wikilink)
    val boundaryPath = parentDir.toPath()
    for (parts in candidateLists) {
        var cur = parentDir
        for (segment in parts) {
            val next = java.io.File(cur, segment)
            if (java.nio.file.Files.isSymbolicLink(next.toPath())) {
                throw WorkspaceLinkException("Linked note symlink paths are not allowed.")
            }
            cur = next
        }
        if (!cur.isFile) continue
        val resolved = runCatching { cur.canonicalFile }.getOrNull() ?: continue
        val resolvedPath = resolved.toPath()
        if (!resolvedPath.startsWith(boundaryPath)) {
            throw WorkspaceLinkException("Linked note is outside the authorized folder.")
        }
        return WorkspaceResolvedNote(
            uri = Uri.fromFile(resolved),
            name = resolved.name,
            relative = boundaryPath.relativize(resolvedPath).toString().replace('\\', '/'),
        )
    }
    throw WorkspaceLinkException("Linked note not found: ${Uri.decode(cleaned)}")
}

/**
 * Bounded, in-memory cache of notes inside a granted SAF tree.
 * Never writes index files or hidden metadata to disk.
 */
internal class WorkspaceLinkCache(
    private val lister: WorkspaceTreeLister,
    private val maxFiles: Int = MAX_SCAN_FILES,
    private val maxDirectories: Int = MAX_SCAN_DIRECTORIES,
    private val maxDepth: Int = MAX_SCAN_DEPTH,
    private val ttlMillis: Long = CACHE_TTL_MILLIS,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    private class CachedTree(
        val treeKey: String,
        val builtAtMillis: Long,
        val entries: List<WorkspaceResolvedNote>,
    ) {
        /** Every note's path, as the shared core takes them. */
        val paths = entries.joinToString(SharedCore.SEPARATOR) { it.relative }
    }

    @Volatile
    private var cached: CachedTree? = null
    private val lock = Any()

    fun invalidate() {
        synchronized(lock) {
            cached = null
        }
    }

    /**
     * Determines the note's relative path inside `treeUri` (e.g. `"sub/Note.md"`),
     * or `null` if `noteUri` does not belong to `treeUri`.
     */
    fun noteRelativeInTree(treeUri: Uri, noteUri: Uri, knownRelative: String? = null): String? {
        if (
            noteUri.scheme == "content" &&
            treeUri.scheme == "content" &&
            noteUri.authority == treeUri.authority &&
            isKnownPathDocumentProvider(treeUri.authority)
        ) {
            val rootId = runCatching { lister.rootDocumentId(treeUri) }.getOrNull()
            val docId = runCatching { DocumentsContract.getDocumentId(noteUri) }.getOrNull()
            if (rootId != null && docId != null && isKnownPathContainedInTree(treeUri.authority, rootId, docId)) {
                extractRelativeFromDocId(rootId, docId)?.takeIf { it.isNotEmpty() }?.let { return it }
            }
        }
        val index = ensureIndexed(treeUri)
        if (!knownRelative.isNullOrBlank()) {
            val cleaned = knownRelative.trim('/')
            index.entries.firstOrNull { it.relative.equals(cleaned, ignoreCase = true) && sameDocument(it.uri, noteUri) }?.let { return it.relative }
        }
        return index.entries.firstOrNull { sameDocument(it.uri, noteUri) }?.relative
    }

    fun resolve(
        treeUri: Uri,
        noteRelative: String?,
        rawTarget: String,
        wikilink: Boolean,
    ): WorkspaceResolvedNote =
        resolveCandidates(treeUri, noteRelative, rawTarget, wikilink).first()

    fun resolveCandidates(
        treeUri: Uri,
        noteRelative: String?,
        rawTarget: String,
        wikilink: Boolean,
    ): List<WorkspaceResolvedNote> {
        val cleaned = sanitizeWorkspaceLinkTarget(rawTarget)
        val noteParentDir = noteRelative?.let { if ('/' in it) it.substringBeforeLast('/') else "" }
        if (isExplicitRelativeWorkspaceTarget(cleaned, wikilink)) {
            if (noteRelative == null) {
                throw WorkspaceLinkException("Choose the folder containing this note to follow relative links.")
            }
            val parentRelative = noteParentDir ?: ""
            val candidateLists = expandWorkspaceCandidatePaths(parentRelative, cleaned, wikilink)
            val index = ensureIndexed(treeUri)
            val wanted = candidateLists.joinToString(SharedCore.SEPARATOR) { it.joinToString("/") }
            val found = SharedCore.notesAt(index.paths, wanted).map(index.entries::get)
            if (found.isNotEmpty()) return found
            throw WorkspaceLinkException("Linked note not found: ${Uri.decode(cleaned)}")
        }

        // Wikilink resolution (sibling, root, or ranked name/subpath inside the granted folder)
        val query = workspaceRelativePathParts("", cleaned).joinToString("/")
        val index = ensureIndexed(treeUri)
        val found = SharedCore.notesNamed(index.paths, query, noteParentDir).map(index.entries::get)
        if (found.isNotEmpty()) return found
        throw WorkspaceLinkException("Note not found in folder: ${Uri.decode(cleaned)}")
    }

    private fun ensureIndexed(treeUri: Uri): CachedTree {
        val key = treeUri.toString()
        val now = clock()
        cached?.takeIf { it.treeKey == key && now - it.builtAtMillis in 0..ttlMillis }?.let { return it }
        synchronized(lock) {
            val againNow = clock()
            cached?.takeIf { it.treeKey == key && againNow - it.builtAtMillis in 0..ttlMillis }?.let { return it }
            val built = scanTree(treeUri, key, againNow)
            cached = built
            return built
        }
    }

    private fun scanTree(treeUri: Uri, treeKey: String, now: Long): CachedTree {
        val rootDocId = lister.rootDocumentId(treeUri)
        val entries = ArrayList<WorkspaceResolvedNote>()
        val queue = ArrayDeque<Triple<String, String, Int>>()
        queue.addLast(Triple(rootDocId, "", 0))
        val visitedDirs = HashSet<String>()
        visitedDirs.add(rootDocId)
        var scannedDirs = 0

        while (queue.isNotEmpty() && scannedDirs < maxDirectories && entries.size < maxFiles) {
            val (dirDocId, prefix, depth) = queue.removeFirst()
            scannedDirs++
            val children = (if (depth == 0) {
                lister.listChildren(treeUri, dirDocId)
            } else {
                runCatching { lister.listChildren(treeUri, dirDocId) }.getOrDefault(emptyList())
            }).sortedWith(compareBy<WorkspaceTreeChild> { it.name.lowercase() }.thenBy { it.name })
            for (child in children) {
                val name = child.name
                if (name.isBlank() || name.startsWith('.') || child.isVirtualOrLink) continue
                if (name.contains('/') || name.contains('\\') || name.contains('\u0000')) continue
                val relative = if (prefix.isEmpty()) name else "$prefix/$name"
                if (child.isDirectory) {
                    if (depth + 1 <= maxDepth && visitedDirs.add(child.documentId) && scannedDirs + queue.size < maxDirectories) {
                        queue.addLast(Triple(child.documentId, relative, depth + 1))
                    }
                } else {
                    if (entries.size >= maxFiles) break
                    if (splitWorkspaceNameAndExt(name).second !in WORKSPACE_NOTE_EXTENSIONS) continue
                    entries += WorkspaceResolvedNote(uri = child.uri, name = name, relative = relative)
                }
            }
        }

        return CachedTree(treeKey, now, entries)
    }

    companion object {
        const val MAX_SCAN_FILES = 6_000
        const val MAX_SCAN_DIRECTORIES = 2_000
        const val MAX_SCAN_DEPTH = 16
        const val CACHE_TTL_MILLIS = 5_000L
    }
}

/**
 * Every file in a granted folder, with hidden and virtual ones left out as the
 * app's lists do; null when there are more than [maxFiles] or [maxDirectories].
 */
internal fun listWorkspaceFiles(
    lister: WorkspaceTreeLister,
    treeUri: Uri,
    maxFiles: Int = 20_000,
    maxDirectories: Int = 2_000,
): List<WorkspaceResolvedNote>? {
    val files = ArrayList<WorkspaceResolvedNote>()
    val root = lister.rootDocumentId(treeUri)
    val visited = hashSetOf(root)
    val queue = ArrayDeque(listOf(root to ""))
    while (queue.isNotEmpty()) {
        val (directory, prefix) = queue.removeFirst()
        for (child in lister.listChildren(treeUri, directory)) {
            val name = child.name
            if (name.isBlank() || name.startsWith('.') || child.isVirtualOrLink) continue
            if (name.contains('/') || name.contains('\\') || name.contains('\u0000')) continue
            val relative = if (prefix.isEmpty()) name else "$prefix/$name"
            if (!child.isDirectory) files += WorkspaceResolvedNote(child.uri, name, relative)
            else if (visited.add(child.documentId)) queue.addLast(child.documentId to relative)
        }
        if (files.size > maxFiles || visited.size > maxDirectories) return null
    }
    return files
}

internal fun launchExternalReaderUri(context: android.content.Context, uri: Uri) {
    val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, uri).apply {
        if (context !is android.app.Activity) addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    runCatching { context.startActivity(intent) }
}
