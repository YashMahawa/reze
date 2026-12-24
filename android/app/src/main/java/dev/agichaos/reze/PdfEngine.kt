package dev.agichaos.reze

import org.json.JSONArray

internal fun markdownImageSourcesJson(markdown: String): String = try {
    PdfEngine.imageSources(markdown)
} catch (_: UnsatisfiedLinkError) {
    fallbackMarkdownImageSourcesJson(markdown)
} catch (_: NoClassDefFoundError) {
    fallbackMarkdownImageSourcesJson(markdown)
}

private fun fallbackMarkdownImageSourcesJson(markdown: String): String {
    val result = JSONArray()
    val pattern = Regex("""!\[(?:\\.|[^\]])*]\(\s*(?:<([^>\r\n]+)>|([^\s)\r\n]+))(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)""")
    pattern.findAll(markdown).forEach { match ->
        val source = (match.groupValues[1].ifEmpty { match.groupValues[2] }).trim()
        if (source.isNotEmpty()) result.put(source)
    }
    return result.toString()
}

object PdfEngine {
    init { System.loadLibrary("reze_core") }
    /** Writes [markdown] as a PDF to [output]: pictures staged in [assets], `data:` URL
     *  pictures, and web pictures found in the cache [webImages] ("" for none).
     *  An empty string, or the error. */
    @JvmStatic external fun export(markdown: String, options: String, assets: String, webImages: String, output: String): String
    @JvmStatic fun export(markdown: String, options: String, assets: String, output: String): String = export(markdown, options, assets, "", output)
    @JvmStatic external fun imageSources(markdown: String): String
    @JvmStatic external fun fontFamilies(path: String): String
    @JvmStatic external fun validateTheme(input:String):String
    /** The shared theme library (`reze_core::theme_library::request`). */
    @JvmStatic external fun themeLibrary(request:String):String
}

/** Match GTK's PDF accent adjustment for light paper, including dark themes. */
internal fun themedPdfOptions(options: String, primary: Int): String {
    val pdf = org.json.JSONObject(options)
    val r = (primary shr 16 and 0xff) / 255.0
    val g = (primary shr 8 and 0xff) / 255.0
    val b = (primary and 0xff) / 255.0
    val brightness = 0.2126 * r + 0.7152 * g + 0.0722 * b
    val scale = if (brightness > 0.45) 0.45 / brightness else 1.0
    val accent = listOf(r, g, b).joinToString(separator = "", prefix = "#") {
        kotlin.math.round(it * scale * 255).toInt().toString(16).padStart(2, '0')
    }
    return pdf.put("themeAccent", accent).toString()
}

/** One staged PDF asset name: a flat file name (fonts and older notes) or
 * Reze's `assets/<file>`, the way notes link their pictures. The native
 * engine reads each picture at its link's path under the staging folder. */
private val PDF_ASSET_FILE = Regex("[A-Za-z0-9_.-]{1,160}")
internal fun isPdfStagingKey(key: String): Boolean {
    val file = key.removePrefix("assets/")
    return PDF_ASSET_FILE.matches(file) && file != "." && file != ".."
}

/** Writes asset [key] under [dir] (creating `assets/`). [value] is a
 * picture's `data:` URL, as notes and bundles hold them, or bare base64. */
internal fun stagePdfAsset(dir: java.io.File, key: String, value: String) {
    require(isPdfStagingKey(key)) { "Unsafe PDF asset name: $key" }
    val encoded = if (value.startsWith("data:", ignoreCase = true)) value.substringAfter(',') else value
    val bytes = java.util.Base64.getMimeDecoder().decode(encoded)
    val file = java.io.File(dir, key)
    file.parentFile?.mkdirs()
    file.writeBytes(bytes)
}
