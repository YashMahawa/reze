package dev.supermd.studio

import android.content.res.AssetManager
import org.json.JSONObject
import java.util.Base64

/** The note a first start opens: public/welcome, the same one the desktop ships, staged into the app's assets. */
internal object WelcomeNote {
    private const val FOLDER = "bundled/welcome"
    /** Its names: portable with its pictures, or the empty note standing in when it cannot be read. */
    val NAMES = setOf("Welcome.reze", "Welcome.md")

    fun text(assets: AssetManager): String = assets.open("$FOLDER/Welcome.md").use { it.readBytes().toString(Charsets.UTF_8) }

    private fun pictures(assets: AssetManager): JSONObject = JSONObject().apply {
        assets.list("$FOLDER/assets").orEmpty().forEach { name ->
            val type = when (name.substringAfterLast('.')) { "svg" -> "image/svg+xml"; "gif" -> "image/gif"; "png" -> "image/png"; else -> return@forEach }
            put("assets/$name", "data:$type;base64," + Base64.getEncoder().encodeToString(assets.open("$FOLDER/assets/$name").use { it.readBytes() }))
        }
    }

    fun open(assets: AssetManager, media: MediaStorage): Note? = runCatching {
        val text = text(assets)
        Note(name = "Welcome.reze", content = text, saved = text, assetDirectory = media.materializePortableDirectory(pictures(assets)))
    }.getOrNull()
}
