package dev.supermd.studio

import android.app.Application
import org.json.JSONObject
import java.io.File

/**
 * Debug builds can be pointed at a local release server with a throwaway key:
 * files/update-test.json holding {"url":"http://127.0.0.1:PORT","key":"base64"},
 * written with `adb shell run-as`. Release builds compile the other source file.
 */
internal fun updateEndpoints(app:Application):UpdateEndpoints = runCatching {
    val config=JSONObject(File(app.filesDir,"update-test.json").readText())
    val url=config.getString("url").trimEnd('/')
    require(Regex("http://127\\.0\\.0\\.1:\\d+").matches(url))
    UpdateEndpoints("$url/release.json",config.getString("key"),url)
}.getOrDefault(officialEndpoints)
