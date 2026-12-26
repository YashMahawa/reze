package dev.agichaos.reze

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.net.Uri
import android.provider.DocumentsContract
import android.util.Base64
import androidx.documentfile.provider.DocumentFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

internal fun relayNoteName(name: String): Boolean =
    name.length in 1..1024 && !name.startsWith('~') && name.none { it == '\\' || it == ':' || it.isISOControl() } &&
        name.split('/').all { it.isNotBlank() && !it.startsWith('.') && !it.endsWith('.') && !it.endsWith(' ') } &&
        isSearchableNoteName(name)

// Resolve by exact membership in a fresh traversal, never by parsing a supplied URI.
internal suspend fun MainActivity.relayWorkspace(model: StudioViewModel, request: JSONObject): JSONObject {
    val folder = checkNotNull(model.state.value.folder)
    val tree = Uri.parse(folder)
    val device = checkNotNull(agentConfigForThisWindow()?.takeIf { it.personal }).deviceId
    fun checkAccess() {
        check(agentAccessState.enabled && model.state.value.folder == folder &&
            agentConfigForThisWindow()?.deviceId == device && agentRelayState == AgentRelayClient.State.CONNECTED)
    }
    checkAccess()
    val action = request.getString("action")
    suspend fun open(uri: Uri, relative: String): JSONObject = withContext(Dispatchers.Main) {
        checkAccess()
        model.open(uri, relative).join()
        checkAccess()
        val note = model.state.value.tabs.single { it.uri == uri.toString() }
        JSONObject().put("tabId", "tab:$device:$agentWorkspaceKey:${note.id}").put("noteId", relative)
            .put("revision", agentRevision(note.content)).put("created", action == "create_note")
    }
    return withContext(Dispatchers.IO) {
        if (action == "create_note") {
            val name = request.getString("filename")
            require(relayNoteName(name) && '/' !in name && name.length <= 200 && name.endsWith(".md", true))
            val content = request.getString("content").toByteArray()
            require(content.size <= 65536 && DocumentsContract.isTreeUri(tree))
            val parent = checkNotNull(DocumentFile.fromTreeUri(this@relayWorkspace, tree))
            check(parent.findFile(name) == null)
            checkAccess()
            val (created, actual) = model.media.writeAgentDocument(name, NativeExportFormat.MARKDOWN.mimeType, folder) { _, out ->
                checkAccess()
                out.write(content)
            }
            return@withContext open(created, actual)
        }
        val root = checkNotNull(resolveSearchRoot(this@relayWorkspace, tree))
        val files = walkFolderTree(root, 20000).filter { relayNoteName(it.relative) }.sortedBy { it.relative }
        if (action == "open_note") {
            val file = files.single { it.relative == request.getString("noteId") }
            return@withContext open(Uri.parse(file.uri), file.relative)
        }
        val offset = request.optInt("offset").coerceIn(0, files.size)
        val end = minOf(files.size, offset + request.optInt("limit", 20).coerceIn(1, 40))
        val notes = JSONArray()
        var skipped = 0
        for (file in files.subList(offset, end)) {
            checkAccess()
            val row = JSONObject().put("noteId", file.relative)
            if (action == "search_notes") {
                val text = runCatching {
                    contentResolver.openGuardedInputStream(Uri.parse(file.uri))?.use { model.media.readSearchableNote(it) }
                }.getOrNull()
                if (text == null) { skipped++; continue }
                val search = JSONObject().put("action", "search_tab").put("query", request.getString("query")).put("limit", 1).put("context", 90)
                val match = nativeAgent(search, text).getJSONArray("matches").optJSONObject(0) ?: continue
                row.put("snippet", match.getString("text"))
            }
            notes.put(row)
        }
        checkAccess()
        JSONObject().put("notes", notes).put("skipped", skipped)
            .put("truncated", files.size >= 20000).put("nextOffset", if (end < files.size) end else JSONObject.NULL)
    }
}

// Owned by a window. Composed cells unregister when their reader is disposed.
internal class RelayCells {
    val cells = mutableMapOf<CellRun, Pair<String, String>>()
    data class Output(val id: String, val kind: String, val value: String)
    fun completed(note: Note): List<Output> = buildList {
        for ((cell, identity) in cells) {
            if (identity.first != note.id || cell.running || !note.content.contains(identity.second.trim())) continue
            val result = cell.output ?: continue
            fun addOutput(kind: String, value: String) {
                if (value.isNotEmpty()) add(Output("$kind:${agentContentRevision(value)}", kind, value))
            }
            addOutput("stdout", result.optString("stdout"))
            addOutput("stderr", result.optString("stderr"))
            result.optJSONArray("images")?.let { images ->
                for (i in 0 until images.length()) addOutput("plot", images.getString(i))
            }
        }
    }.distinctBy { it.id }
}

internal suspend fun MainActivity.relayFigures(note: Note, request: JSONObject, model: StudioViewModel): JSONObject {
    val outputs = relayCells.completed(note)
    if (request.getString("action") == "list_figures") {
        val offset = request.optInt("offset")
        val limit = request.optInt("limit", 20).coerceIn(1, 40)
        val rows = JSONArray()
        outputs.drop(offset).take(limit).forEach { rows.put(JSONObject().put("id", it.id).put("kind", it.kind)) }
        val page = nativeAgent(JSONObject().put("action", "list_diagrams").put("offset", maxOf(0, offset - outputs.size))
            .put("limit", maxOf(1, limit - rows.length())), note.content)
        val diagrams = page.getJSONArray("diagrams")
        for (i in 0 until diagrams.length()) {
            if (rows.length() >= limit) break
            rows.put(diagrams.getJSONObject(i).apply { remove("assetReference") })
        }
        val end = offset + rows.length()
        return JSONObject().put("figures", rows).put("nextOffset", if (end < outputs.size + page.getInt("total")) end else JSONObject.NULL)
    }
    val key = request.getString("figureId")
    val width = request.optInt("width", 1200).coerceIn(64, 1600)
    val output = outputs.firstOrNull { it.id == key }
    if (output == null) {
        val diagram = nativeAgent(JSONObject().put("action", "diagram_source").put("diagramId", key)
            .put("expectedRevision", request.getString("expectedRevision")), note.content)
        return agentDiagramImage(model, note, diagram, width, "png", true)
    }
    if (output.kind == "plot") {
        val svg = withContext(Dispatchers.Default) {
            val source = String(Base64.decode(output.value.substringAfter(','), Base64.DEFAULT))
            val request = JSONObject().put("op", "plotSvg").put("text", source)
            org.json.JSONTokener(NativeRender.edit(request.toString())).nextValue() as String
        }
        return encodeAgentImage(checkNotNull(Pictures.vector(svg, false, false, width)).bitmap, "png")
    }
    return withContext(Dispatchers.Default) {
        require(output.value.length <= 32000)
        val lines = output.value.lines()
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 20f; typeface = Typeface.MONOSPACE }
        val w = lines.maxOf { paint.measureText(it) }.toInt() + 40
        val h = lines.size * 28 + 40
        val scale = minOf(width.toFloat() / w, 4096f / h)
        val bitmap = Bitmap.createBitmap((w * scale).toInt() + 1, (h * scale).toInt() + 1, Bitmap.Config.ARGB_8888)
        try {
            Canvas(bitmap).apply {
                drawColor(Color.WHITE)
                scale(scale, scale)
                lines.forEachIndexed { i, line -> drawText(line, 20f, 40f + i * 28, paint) }
            }
            encodeAgentImage(bitmap, "png")
        } finally { bitmap.recycle() }
    }
}

internal suspend fun agentDiagramImage(model: StudioViewModel, note: Note, diagram: JSONObject, width: Int, format: String, personal: Boolean): JSONObject {
    val drawn = when (val kind = diagram.getString("kind")) {
        "svg", "mermaid" -> Pictures.vector(diagram.getString("source"), kind == "mermaid", false, width)
        "reze-tree", "reze-diagram", "reze-chart" -> {
            val svg = withContext(Dispatchers.Default) {
                val request = JSONObject().put("op", "diagramSvg").put("kind", kind).put("text", diagram.getString("source"))
                org.json.JSONTokener(NativeRender.edit(request.toString())).nextValue() as? String
            }
            Pictures.vector(checkNotNull(svg), false, false, width)
        }
        "image" -> {
            val url = diagram.getString("url")
            if (personal && !url.startsWith("data:")) {
                val path = validateRelativeAssetSource(url)
                require(!path.contains('\\') && !path.contains(':') && path.split('/').all { it.isNotBlank() && !it.startsWith('.') })
            }
            val asset = withContext(Dispatchers.IO) { model.resolveReaderAsset(note.id, url).second }
            if (personal && !url.startsWith("data:")) {
                val target = asset.target
                if (target is ReaderAssetTarget.SafDocument) require(model.relativeInOpenFolder(target.uri) != null)
                else require(note.assetDirectory != null && url in model.bundlePortableAssetKeys(note.assetDirectory))
            }
            Pictures.image(asset.fingerprint, width, asset.mime.contains("svg"), open = asset.open)
        }
        else -> error("Unsupported Android figure")
    } ?: error("Could not draw this diagram")
    return encodeAgentImage(drawn.bitmap, format).put("diagramId", diagram.getString("id"))
}
