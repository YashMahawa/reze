package dev.agichaos.reze

import android.os.Looper
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** A finished export downloads over the quick link, through the link its job status gives. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PhoneMcpDownloadTest {
    private val file = ByteArray(700_000) { (it % 251).toByte() }
    private val sha = MessageDigest.getInstance("SHA-256").digest(file).joinToString("") { "%02x".format(it) }

    private fun <T> offMain(work: () -> T): T {
        val task = java.util.concurrent.FutureTask(work)
        Thread(task).start()
        while (!task.isDone) { shadowOf(Looper.getMainLooper()).idle(); Thread.sleep(5) }
        return task.get()
    }

    @Test fun jobStatusLinksTheExportAndTheLinkServesItsBytes() {
        val server = PhoneMcpServer(RuntimeEnvironment.getApplication(), "secret", { request, reply ->
            val meta = JSONObject().put("jobId", "job1").put("filename", "Plan é.reze").put("mimeType", "application/vnd.reze")
                .put("bytes", file.size).put("sha256", sha)
            if (request.getString("documentAction") == "job_status") reply(meta.put("phase", "completed").put("downloadable", true), null)
            else {
                val offset = request.getInt("offset")
                val chunk = file.copyOfRange(offset, offset + request.getInt("limit"))
                reply(meta.put("offset", offset).put("body", java.util.Base64.getEncoder().encodeToString(chunk)), null)
            }
        }, {})
        val port = server.start()
        try {
            val answer = offMain {
                val call = URL("http://127.0.0.1:$port/s/secret/mcp").openConnection() as HttpURLConnection
                call.doOutput = true
                call.outputStream.write(JSONObject("""{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"document_action","arguments":{"documentAction":"job_status","options":{"jobId":"job1"}}}}""").toString().toByteArray())
                JSONObject(call.inputStream.reader().readText())
            }
            val link = answer.getJSONObject("result").getJSONArray("content").getJSONObject(0)
            assertEquals("resource_link", link.getString("type"))
            assertEquals("Plan é.reze", link.getString("name"))
            assertTrue(link.getString("uri").startsWith("http://127.0.0.1:$port/download/"))
            offMain {
                val download = URL(link.getString("uri")).openConnection() as HttpURLConnection
                assertEquals(200, download.responseCode)
                assertEquals("attachment; filename*=UTF-8''Plan%20%C3%A9.reze", download.getHeaderField("Content-Disposition"))
                assertArrayEquals(file, download.inputStream.readBytes())
                val wrong = URL("http://127.0.0.1:$port/download/nope").openConnection() as HttpURLConnection
                assertEquals(404, wrong.responseCode)
            }
        } finally { server.stop() }
    }
}
