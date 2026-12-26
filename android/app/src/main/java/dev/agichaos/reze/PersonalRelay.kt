package dev.agichaos.reze

import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.util.concurrent.TimeUnit

internal object PersonalRelay {
    private val client = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
        .callTimeout(15, TimeUnit.SECONDS).retryOnConnectionFailure(false).build()

    fun post(host: String, path: String, body: JSONObject, config: AgentAccessConfig? = null, setup: String? = null): JSONObject {
        val origin = AgentAccessState.validateOrigin(host)
        require(origin.matches(Regex("https://[a-z0-9.-]+(:[0-9]{1,5})?")))
        val request = Request.Builder().url("$origin/v2/$path")
            .post(body.toString().toRequestBody("application/json".toMediaType()))
        if (setup != null) {
            require(path == "create" && config == null && setup.matches(Regex("[0-9a-f]{64}")))
            request.header("Authorization", "Bearer $setup")
        }
        if (config != null) {
            require(config.personal && config.serverOrigin == origin)
            request.header("Authorization", "Bearer ${config.deviceKey}")
        }
        return client.newCall(request.build()).execute().use {
            check(it.isSuccessful)
            val bytes = it.peekBody(8193).bytes()
            require(bytes.size <= 8192)
            JSONObject(bytes.toString(Charsets.UTF_8))
        }
    }

    fun enroll(state: AgentAccessState, host: String, invitation: JSONObject) {
        val body = JSONObject().put("platform", "android")
        require(invitation.getInt("version") == 2)
        val code = if (invitation.getString("format") == "reze-owner-setup") invitation.getString("code") else null
        val path = if (code != null) "create" else {
            require(invitation.getString("format") == "reze-agent-pairing" && invitation.getInt("version") == 2)
            val group = invitation.getString("groupId")
            require(group.matches(Regex("[0-9a-f]{32}")))
            body.put("invite", invitation.getString("invite").also { require(it.matches(Regex("[0-9a-f]{64}"))) })
            "$group/join"
        }
        state.savePersonal(host, post(host, path, body, setup = code))
    }
}
