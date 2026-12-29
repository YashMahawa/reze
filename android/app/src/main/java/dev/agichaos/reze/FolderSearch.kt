package dev.agichaos.reze

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import androidx.documentfile.provider.DocumentFile
import java.io.File
import java.io.InputStream
import java.nio.file.Files
import java.util.Locale
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import org.json.JSONObject

private val SEARCHABLE_EXTENSIONS = setOf("md", "reze", "smd", "fmd", "markdown", "txt")
private const val MAX_WALK_ENTRIES = 10_000
private const val MAX_FOLDER_DEPTH = 32
private const val MAX_SEARCH_MATCHES = 500
private const val MAX_MATCHES_PER_NOTE = 50
private const val BATCH_SIZE = 20
private const val SEARCH_WINDOW_CONCURRENCY = 6
private const val WALK_DIR_CONCURRENCY = 4

internal fun isSearchableNoteName(name: String): Boolean {
    if (name.isBlank() || name.startsWith('.')) return false
    val dot = name.lastIndexOf('.')
    if (dot <= 0 || dot == name.lastIndex) return false
    return name.substring(dot + 1).lowercase(Locale.ROOT) in SEARCHABLE_EXTENSIONS
}

data class FolderSearchMatch(
    val key: String,
    val tabId: String?,
    val uri: String?,
    val name: String,
    val relative: String,
    val line: Int,
    val column: Int,
    val snippet: String,
    val matchStart: Int,
    val matchEnd: Int,
    val dirty: Boolean,
    val isOpen: Boolean,
    val sourceStart: Int = -1,
    val sourceEnd: Int = -1,
    val matchText: String = "",
)

data class FolderSearchState(
    val visible: Boolean = false,
    val query: String = "",
    val caseSensitive: Boolean = false,
    val includeDiagrams: Boolean = false,
    val matches: List<FolderSearchMatch> = emptyList(),
    val scanning: Boolean = false,
    val scannedFiles: Int = 0,
    val truncated: Boolean = false,
)

internal sealed interface SearchTreeNode {
    val name: String
    val uriString: String
    val isDirectory: Boolean
    suspend fun listChildren(): List<SearchTreeNode>

    class LocalFileNode(private val file: File) : SearchTreeNode {
        override val name: String get() = file.name
        override val uriString: String get() = Uri.fromFile(file).toString()
        override val isDirectory: Boolean get() = file.isDirectory

        override suspend fun listChildren(): List<SearchTreeNode> {
            coroutineContext.ensureActive()
            val children = file.listFiles() ?: return emptyList()
            return children.mapNotNull { child ->
                val childName = child.name
                if (childName.isNullOrEmpty() || childName.startsWith('.')) return@mapNotNull null
                if (runCatching { Files.isSymbolicLink(child.toPath()) }.getOrDefault(false)) return@mapNotNull null
                if (child.isDirectory || child.isFile) LocalFileNode(child) else null
            }
        }
    }

    class SafFastNode(
        private val context: Context,
        private val treeUri: Uri,
        private val documentId: String,
        override val name: String,
        override val isDirectory: Boolean,
    ) : SearchTreeNode {
        override val uriString: String by lazy(LazyThreadSafetyMode.PUBLICATION) {
            DocumentsContract.buildDocumentUriUsingTree(treeUri, documentId).toString()
        }

        override suspend fun listChildren(): List<SearchTreeNode> {
            coroutineContext.ensureActive()
            if (!isDirectory) return emptyList()
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, documentId)
            val projection = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_FLAGS,
            )
            return runCatching {
                val list = ArrayList<SearchTreeNode>()
                context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                    val idIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                    val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    val mimeIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
                    val flagsIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_FLAGS)
                    while (cursor.moveToNext()) {
                        coroutineContext.ensureActive()
                        if (idIdx < 0 || nameIdx < 0) continue
                        val childId = cursor.getString(idIdx) ?: continue
                        val childName = cursor.getString(nameIdx) ?: continue
                        if (childName.isEmpty() || childName.startsWith('.')) continue
                        val flags = if (flagsIdx >= 0 && !cursor.isNull(flagsIdx)) cursor.getInt(flagsIdx) else 0
                        if ((flags and DocumentsContract.Document.FLAG_VIRTUAL_DOCUMENT) != 0) continue
                        val mime = if (mimeIdx >= 0 && !cursor.isNull(mimeIdx)) cursor.getString(mimeIdx) else ""
                        list.add(SafFastNode(context, treeUri, childId, childName, mime == DocumentsContract.Document.MIME_TYPE_DIR))
                    }
                }
                list
            }.getOrElse { emptyList() }
        }
    }

    class DocumentFileNode(private val doc: DocumentFile) : SearchTreeNode {
        override val name: String = doc.name.orEmpty()
        override val uriString: String = doc.uri.toString()
        override val isDirectory: Boolean = doc.isDirectory

        override suspend fun listChildren(): List<SearchTreeNode> {
            coroutineContext.ensureActive()
            if (!isDirectory) return emptyList()
            return doc.listFiles().mapNotNull { child ->
                val childName = child.name
                if (childName.isNullOrEmpty() || childName.startsWith('.') || child.isVirtual) null
                else DocumentFileNode(child)
            }
        }
    }
}

internal fun resolveSearchRoot(context: Context, folderUri: Uri?): SearchTreeNode? {
    if (folderUri == null) return null
    if (folderUri.scheme == "file") {
        val path = folderUri.path ?: return null
        val dir = File(path)
        if (!dir.isDirectory || runCatching { Files.isSymbolicLink(dir.toPath()) }.getOrDefault(false)) return null
        return SearchTreeNode.LocalFileNode(dir)
    }
    val treeDocId = runCatching { DocumentsContract.getTreeDocumentId(folderUri) }.getOrNull()
    if (!treeDocId.isNullOrEmpty()) {
        return SearchTreeNode.SafFastNode(
            context = context,
            treeUri = folderUri,
            documentId = treeDocId,
            name = "",
            isDirectory = true,
        )
    }
    return DocumentFile.fromTreeUri(context, folderUri)?.takeIf { it.isDirectory }?.let(SearchTreeNode::DocumentFileNode)
}

internal suspend fun walkFolderTree(
    root: SearchTreeNode?,
    maxEntries: Int = MAX_WALK_ENTRIES,
): List<FileEntry> {
    if (root == null || !root.isDirectory || maxEntries <= 0) return emptyList()
    val results = ArrayList<FileEntry>()
    val entryCount = java.util.concurrent.atomic.AtomicInteger(0)
    coroutineScope {
        val dirSemaphore = Semaphore(WALK_DIR_CONCURRENCY)

        suspend fun visit(node: SearchTreeNode, prefix: String, depth: Int, prefetched: List<SearchTreeNode>? = null) {
            coroutineContext.ensureActive()
            if (depth > MAX_FOLDER_DEPTH || entryCount.get() >= maxEntries) return
            val children = prefetched ?: node.listChildren()
            val dirs = ArrayList<Pair<SearchTreeNode, String>>()
            val files = ArrayList<FileEntry>()
            for (child in children) {
                coroutineContext.ensureActive()
                val childName = child.name
                if (childName.isEmpty() || childName.startsWith('.')) continue
                val rel = if (prefix.isEmpty()) childName else "$prefix/$childName"
                if (child.isDirectory) {
                    dirs.add(child to rel)
                } else if (isSearchableNoteName(childName)) {
                    files.add(FileEntry(childName, child.uriString, directory = false, relative = rel))
                }
            }
            files.sortBy { it.name.lowercase(Locale.ROOT) }
            for (entry in files) {
                if (entryCount.get() >= maxEntries) return
                results.add(entry)
                entryCount.incrementAndGet()
            }
            if (dirs.isEmpty() || depth + 1 > MAX_FOLDER_DEPTH || entryCount.get() >= maxEntries) return
            dirs.sortBy { it.first.name.lowercase(Locale.ROOT) }
            if (dirs.size == 1) {
                val (dirNode, rel) = dirs[0]
                visit(dirNode, rel, depth + 1)
                return
            }
            val prefetchedDirs: List<Deferred<List<SearchTreeNode>>> = dirs.map { (dirNode, _) ->
                async(Dispatchers.IO) {
                    dirSemaphore.withPermit {
                        if (entryCount.get() >= maxEntries) emptyList() else dirNode.listChildren()
                    }
                }
            }
            try {
                for (i in dirs.indices) {
                    if (entryCount.get() >= maxEntries) break
                    val (dirNode, rel) = dirs[i]
                    visit(dirNode, rel, depth + 1, prefetchedDirs[i].await())
                }
            } finally {
                for (job in prefetchedDirs) {
                    if (!job.isCompleted) job.cancel()
                }
            }
        }

        visit(root, "", 0)
    }
    return results
}

internal fun clampUtf16Boundary(text: String, index: Int): Int {
    val clamped = index.coerceIn(0, text.length)
    return if (clamped > 0 && clamped < text.length &&
        Character.isHighSurrogate(text[clamped - 1]) &&
        Character.isLowSurrogate(text[clamped])
    ) {
        clamped - 1
    } else {
        clamped
    }
}

/** One note's matches, found by the shared core, and whether [remainingBudget] left some out. */
private fun searchNote(
    markdown: String,
    query: String,
    caseSensitive: Boolean,
    excludeDiagrams: Boolean,
    keyPrefix: String,
    tabId: String?,
    uri: String?,
    name: String,
    relative: String,
    dirty: Boolean,
    isOpen: Boolean,
    remainingBudget: Int,
): Pair<List<FolderSearchMatch>, Boolean> {
    if (markdown.isEmpty() || query.isEmpty() || remainingBudget <= 0) return emptyList<FolderSearchMatch>() to false
    val limit = minOf(MAX_MATCHES_PER_NOTE, remainingBudget)
    val reply = SharedCore.search(markdown, query, caseSensitive, !excludeDiagrams, limit)
    if (reply == "null") return emptyList<FolderSearchMatch>() to false
    val json = JSONObject(reply)
    val rows = json.getJSONArray("matches")
    val found = (0 until rows.length()).map { index ->
        val row = rows.getJSONArray(index)
        val line = row.getInt(0)
        val column = row.getInt(1)
        val start = row.getInt(2)
        val end = row.getInt(3)
        FolderSearchMatch(
            key = "$keyPrefix:$line:$column",
            tabId = tabId,
            uri = uri,
            name = name,
            relative = relative,
            line = line,
            column = column + 1,
            snippet = row.getString(4),
            matchStart = row.getInt(5),
            matchEnd = row.getInt(6),
            dirty = dirty,
            isOpen = isOpen,
            sourceStart = start,
            sourceEnd = end,
            matchText = markdown.substring(start, end),
        )
    }
    return found to (json.getBoolean("more") && found.size >= remainingBudget)
}

internal suspend fun streamTextSearch(
    query: String,
    tabs: List<Note>,
    recents: List<RecentNote>,
    folderRoot: SearchTreeNode?,
    media: MediaStorage,
    openUriStream: (Uri) -> InputStream?,
    activeTabId: String = "",
    caseSensitive: Boolean = false,
    excludeDiagrams: Boolean = true,
    maxMatches: Int = MAX_SEARCH_MATCHES,
    onBatch: (suspend (batch: List<FolderSearchMatch>, scannedFiles: Int, truncated: Boolean, done: Boolean) -> Unit)? = null,
): FolderSearchState {
    if (query.isBlank()) {
        onBatch?.invoke(emptyList(), 0, false, true)
        return FolderSearchState(query = query, caseSensitive = caseSensitive, includeDiagrams = !excludeDiagrams)
    }

    val seenKeys = HashSet<String>(maxOf(16, tabs.size * 2))
    fun markSeenUri(uriStr: String?): Uri? {
        if (uriStr.isNullOrBlank()) return null
        val parsed = runCatching { Uri.parse(uriStr) }.getOrNull() ?: return null
        if (!seenKeys.add(canonicalDocumentKey(parsed))) return null
        return parsed
    }

    val orderedTabs = tabs.sortedBy { if (it.id == activeTabId) 0 else 1 }
    val allMatches = ArrayList<FolderSearchMatch>()
    val pending = ArrayList<FolderSearchMatch>()
    var scannedFiles = 0
    var truncated = false

    suspend fun flush(done: Boolean) {
        if (onBatch != null && (pending.isNotEmpty() || done)) {
            val snapshot = pending.toList()
            pending.clear()
            onBatch(snapshot, scannedFiles, truncated, done)
        }
    }

    for (tab in orderedTabs) {
        coroutineContext.ensureActive()
        if (tab.id.isEmpty()) continue
        markSeenUri(tab.uri)
        scannedFiles++
        val (found, hitCap) = searchNote(
            markdown = tab.content,
            query = query,
            caseSensitive = caseSensitive,
            excludeDiagrams = excludeDiagrams,
            keyPrefix = tab.uri ?: "tab:${tab.id}",
            tabId = tab.id,
            uri = tab.uri,
            name = tab.name,
            relative = tab.relative?.takeIf(String::isNotBlank) ?: tab.name,
            dirty = tab.dirty,
            isOpen = true,
            remainingBudget = maxMatches - allMatches.size,
        )
        if (found.isNotEmpty()) {
            allMatches.addAll(found)
            pending.addAll(found)
            if (pending.size >= BATCH_SIZE) flush(done = false)
        }
        if (hitCap || allMatches.size >= maxMatches) {
            truncated = true
            flush(done = true)
            return FolderSearchState(
                query = query,
                caseSensitive = caseSensitive,
                includeDiagrams = !excludeDiagrams,
                matches = allMatches,
                scanning = false,
                scannedFiles = scannedFiles,
                truncated = true,
            )
        }
    }

    val candidates: List<FileEntry> = if (folderRoot != null) {
        walkFolderTree(folderRoot)
    } else {
        orderedRecents(recents).map { rec ->
            FileEntry(rec.name, rec.uri, directory = false, relative = rec.relative?.takeIf(String::isNotBlank) ?: rec.name)
        }
    }

    val dedupedCandidates = ArrayList<Pair<FileEntry, Uri>>(candidates.size)
    for (entry in candidates) {
        coroutineContext.ensureActive()
        val parsedUri = markSeenUri(entry.uri) ?: continue
        dedupedCandidates.add(entry to parsedUri)
    }

    if (dedupedCandidates.isNotEmpty()) {
        coroutineScope {
            val inflight = ArrayDeque<Deferred<Pair<List<FolderSearchMatch>, Boolean>?>>(SEARCH_WINDOW_CONCURRENCY)
            var nextToSubmit = 0

            fun submitNext() {
                while (inflight.size < SEARCH_WINDOW_CONCURRENCY && nextToSubmit < dedupedCandidates.size) {
                    val (entry, parsedUri) = dedupedCandidates[nextToSubmit++]
                    inflight.addLast(
                        async(Dispatchers.IO) {
                            coroutineContext.ensureActive()
                            val markdown = runCatching {
                                openUriStream(parsedUri)?.use { stream -> media.readSearchableNote(stream) }
                            }.getOrNull() ?: return@async null
                            searchNote(
                                markdown = markdown,
                                query = query,
                                caseSensitive = caseSensitive,
                                excludeDiagrams = excludeDiagrams,
                                keyPrefix = entry.uri,
                                tabId = null,
                                uri = entry.uri,
                                name = entry.name,
                                relative = entry.relative.ifBlank { entry.name },
                                dirty = false,
                                isOpen = false,
                                remainingBudget = MAX_MATCHES_PER_NOTE,
                            )
                        },
                    )
                }
            }

            try {
                submitNext()
                while (inflight.isNotEmpty()) {
                    coroutineContext.ensureActive()
                    val task = inflight.removeFirst()
                    submitNext()
                    val scannedResult = task.await() ?: continue
                    scannedFiles++
                    val (found, _) = scannedResult
                    val remaining = maxMatches - allMatches.size
                    if (found.isNotEmpty() && remaining > 0) {
                        val accepted = if (found.size > remaining) found.subList(0, remaining) else found
                        allMatches.addAll(accepted)
                        pending.addAll(accepted)
                        if (pending.size >= BATCH_SIZE) flush(done = false)
                    }
                    if (found.size > remaining || allMatches.size >= maxMatches) {
                        truncated = true
                        break
                    }
                }
            } finally {
                for (task in inflight) {
                    if (!task.isCompleted) task.cancel()
                }
            }
        }
    }

    coroutineContext.ensureActive()
    flush(done = true)
    return FolderSearchState(
        query = query,
        caseSensitive = caseSensitive,
        includeDiagrams = !excludeDiagrams,
        matches = allMatches,
        scanning = false,
        scannedFiles = scannedFiles,
        truncated = truncated,
    )
}
