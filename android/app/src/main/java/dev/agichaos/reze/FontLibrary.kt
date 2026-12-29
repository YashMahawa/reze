package dev.agichaos.reze

import android.content.Context
import android.net.Uri
import android.util.Base64
import android.util.AtomicFile
import androidx.documentfile.provider.DocumentFile
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/** Private font files, never base64 in note source or recovery snapshots. */
class FontLibrary(private val context: Context) {
    private val directory = File(context.filesDir, "fonts").apply { mkdirs() }
    private val index = File(directory, "index.json")
    /** One kept file: its families, and for a font Reze offers its name in the list and whether it is the slanted half. */
    private class Kept(val file: File, val families: List<String>, val name: String?, val italic: Boolean) {
        val shown get() = name ?: families.firstOrNull()
        fun holds(family: String) = name == family || family in families
        fun json(): JSONObject = JSONObject().put("file", file.name).put("families", JSONArray(families)).apply { name?.let { put("name", it).put("italic", italic) } }
    }
    private fun records(): List<Kept> = runCatching {
        val data = JSONArray(index.readText())
        (0 until minOf(data.length(), 96)).mapNotNull { i ->
            val record = data.getJSONObject(i); val filename = record.getString("file")
            if (!Regex("[0-9a-f]{64}\\.(ttf|otf)").matches(filename)) return@mapNotNull null
            val file = File(directory, filename)
            if (!file.isFile || file.length() !in 1..20_000_000) return@mapNotNull null
            val names = record.getJSONArray("families")
            Kept(file, (0 until names.length()).map { names.getString(it) }.filter { it.length in 1..120 }, record.optString("name").ifEmpty { null }, record.optBoolean("italic"))
        }
    }.getOrDefault(emptyList())
    private fun write(entries: List<Kept>) {
        val atomic = AtomicFile(index); val stream = atomic.startWrite()
        try { stream.write(JSONArray(entries.map { it.json() }).toString().toByteArray()); atomic.finishWrite(stream) } catch (error: Exception) { atomic.failWrite(stream); throw error }
    }
    val families get() = records().mapNotNull { it.shown }.distinct().sorted()
    fun import(uri: Uri): String = synchronized(lock) {
        val name = DocumentFile.fromSingleUri(context, uri)?.name ?: "Font.ttf"
        val extension = name.substringAfterLast('.').lowercase()
        require(extension in listOf("ttf", "otf")) { "Choose a TTF or OTF font under 20 MB" }
        val bytes = context.contentResolver.openGuardedInputStream(uri)?.use { readLimited(it, 20_000_000) } ?: error("Cannot read this font")
        require(bytes.isNotEmpty()) { "This font is empty" }
        val file = File(directory, "${hash(bytes)}.$extension")
        val entries = records()
        entries.find { it.file == file }?.shown?.let { return@synchronized it }
        val own = entries.filter { it.name == null }
        require(own.size < 32 && own.sumOf { it.file.length() } + bytes.size <= 64_000_000) { "Font library limit: 32 files or 64 MB" }
        val names = place(file, bytes)
        write(entries + Kept(file, names, null, false))
        names.first()
    }
    private fun place(file: File, bytes: ByteArray): List<String> {
        file.outputStream().use { it.write(bytes); it.fd.sync() }
        val names = JSONArray(PdfEngine.fontFamilies(file.absolutePath))
        if (names.length() == 0) { file.delete(); error("This file could not be read as a font") }
        return (0 until names.length()).map { names.getString(it) }
    }
    private fun hash(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    /** A font Reze offers for download, the same list as on iOS. */
    class Offer(val name: String, val serif: Boolean, internal val files: List<Triple<String, Int, String>>) { val size get() = files.sumOf { it.second.toLong() } }
    private val list by lazy { runCatching { JSONObject(context.assets.open("bundled/fonts.json").bufferedReader().use { it.readText() }) }.getOrDefault(JSONObject()) }
    val offers: List<Offer> by lazy {
        val fonts = list.optJSONArray("fonts") ?: JSONArray()
        (0 until fonts.length()).map { i ->
            val font = fonts.getJSONObject(i); val files = font.getJSONArray("files")
            Offer(font.getString("name"), font.getString("kind") == "serif", (0 until files.length()).map { files.getJSONObject(it) }.map { Triple(it.getString("path"), it.getInt("size"), it.getString("sha256")) })
        }
    }
    /** Fetches both halves of an offered font; a file that is not the one listed is refused. */
    fun download(name: String) {
        val offer = offers.first { it.name == name }
        val got = offer.files.map { (path, size, sha256) ->
            val connection = java.net.URL(list.getString("base") + path).openConnection() as java.net.HttpURLConnection
            connection.connectTimeout = 15_000; connection.readTimeout = 15_000; connection.instanceFollowRedirects = false
            val bytes = try {
                check(connection.responseCode == 200) { "HTTP ${connection.responseCode}" }
                connection.inputStream.use { readLimited(it, size) }
            } finally { connection.disconnect() }
            check(bytes.size == size && hash(bytes) == sha256) { "The font did not arrive whole. Try again." }
            sha256 to bytes
        }
        synchronized(lock) {
            val made = got.mapIndexed { i, (sha256, bytes) -> File(directory, "$sha256.ttf").let { Kept(it, place(it, bytes), name, i > 0) } }
            write(records().filterNot { it.name == name || it.file in made.map { new -> new.file } } + made)
        }
    }
    fun remove(family: String) = synchronized(lock) {
        val (gone, rest) = records().partition { it.holds(family) }
        write(rest); gone.forEach { it.file.delete() }
    }
    /** The files of [family], for drawing Read and Live in it. */
    fun filesFor(family: String): FontFiles? {
        val found = records().filter { it.holds(family) }
        return FontFiles((found.firstOrNull { !it.italic } ?: return null).file, found.firstOrNull { it.italic }?.file)
    }
    fun pdfFamily(family: String): String = records().find { it.holds(family) && !it.italic }?.families?.firstOrNull() ?: family
    fun addPdfFonts(family: String, assets: File) { records().filter { it.holds(family) }.forEach { it.file.copyTo(File(assets, "__font_${it.file.name}"), overwrite = false) } }
    companion object { private val lock = Any() }
}

/** A family's upright file, and its drawn italic when it has one. */
class FontFiles(val upright: File, val italic: File?)

/** The weights a variable font file can take, from its `fvar` table; null for one with a single weight. */
internal fun fontWeights(file: File): ClosedRange<Int>? = runCatching {
    java.io.RandomAccessFile(file, "r").use { data ->
        data.seek(4)
        val tables = data.readUnsignedShort()
        for (i in 0 until tables) {
            data.seek(12L + 16 * i)
            if (data.readInt() != 0x66766172) continue // fvar
            data.readInt()
            val start = data.readInt().toLong() and 0xffffffffL
            data.seek(start + 4)
            val first = data.readUnsignedShort(); data.readUnsignedShort()
            val count = data.readUnsignedShort(); val size = data.readUnsignedShort()
            for (axis in 0 until count) {
                data.seek(start + first + axis.toLong() * size)
                if (data.readInt() != 0x77676874) continue // wght
                val low = data.readInt() / 65536; data.readInt()
                return@use low..data.readInt() / 65536
            }
        }
        null
    }
}.getOrNull()
