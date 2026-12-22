package dev.supermd.studio
import org.junit.Assert.*
import org.junit.Test
class AppUpdatesTest {
    @Test fun versionsOrderPreReleasesBeforeTheirStableRelease() {
        val ascending=listOf("0.8.9","0.9.0-alpha.2","0.9.0-beta.1","0.9.0-beta.2","0.9.0-beta.10","0.9.0-rc.1","0.9.0","0.9.1-beta.1","0.10.0")
        for((i,older) in ascending.withIndex())for((j,newer) in ascending.withIndex())assertEquals("$newer after $older",j>i,newerVersion("v$newer",older))
        for(value in listOf("1.2","1.2.3-beta","1.2.3-dev.1","https://evil.test","99999999999.0.0"))assertThrows(IllegalArgumentException::class.java){releaseVersion(value)}
    }
    @Test fun checksumRequiresExactFilename() {
        val hash="a".repeat(64)
        assertEquals(hash,releaseChecksum("$hash  Reze-0.4.9-arm64-release.apk\n","Reze-0.4.9-arm64-release.apk"))
        assertThrows(IllegalStateException::class.java){releaseChecksum("$hash  wrong.apk","right.apk")}
    }

    @Test fun downloadsCopyIsVisibleOnlyAfterProviderConfirmsPublication() {
        val entry=PublicUpdateEntry("dev.supermd.studio",4096,false)
        requirePublishedUpdateCopy(1,entry,4096,"dev.supermd.studio")
        assertThrows(IllegalArgumentException::class.java){requirePublishedUpdateCopy(0,entry,4096,"dev.supermd.studio")}
        assertThrows(IllegalArgumentException::class.java){requirePublishedUpdateCopy(1,entry.copy(pending=true),4096,"dev.supermd.studio")}
        assertThrows(IllegalArgumentException::class.java){requirePublishedUpdateCopy(1,entry.copy(owner="other.app"),4096,"dev.supermd.studio")}
        assertThrows(IllegalArgumentException::class.java){requirePublishedUpdateCopy(1,entry.copy(size=4095),4096,"dev.supermd.studio")}
    }

    @Test fun failedPublicCopyStillLeavesActionablePrivateInstallPath() {
        val failed=updateDownloadStatus(false,"provider refused to publish")
        assertTrue(failed.contains("ready to install"))
        assertTrue(failed.contains("retry saving it"))
        assertTrue(updateDownloadStatus(true).contains("Downloads"))
    }
}

@org.junit.runner.RunWith(org.robolectric.RobolectricTestRunner::class)
@org.robolectric.annotation.Config(
    sdk = [26, 28, 33],
    shadows = [RecordingShadowPackageManager::class, RecordingShadowApplicationPackageManager::class],
)
class AppUpdateVerificationTest {
    private val signerOne = byteArrayOf(0x30, 0x82.toByte(), 0x01, 0x22, 0x11, 0x22, 0x33, 0x44)
    private val signerTwo = byteArrayOf(0x30, 0x82.toByte(), 0x01, 0x22, 0x55, 0x66, 0x77, 0x78)

    @org.junit.Before fun setUp() {
        PackageQueryRecorder.reset()
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        java.io.File(app.filesDir, "updates").deleteRecursively()
        installCurrentPackage(versionName = "0.7.0-beta.3", versionCode = 1060L, certs = listOf(signerOne))
    }

    @org.junit.After fun tearDown() {
        PackageQueryRecorder.reset()
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        java.io.File(app.filesDir, "updates").deleteRecursively()
    }

    @Test fun acceptsValidUpgradeAndUsesExpectedOsPackageQueries() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val expectedCode = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) (1L shl 33) + 42L else 1061L
        val apkFile = stageFakeArchive(
            buildPackageInfo(
                packageName = app.packageName,
                versionName = "0.6.35",
                versionCode = expectedCode,
                debuggable = false,
                certs = listOf(signerOne),
            )
        )
        val release = sampleRelease("0.6.35", apkFile.length())
        val verifiedCode = AppUpdates(app).verifyUpgrade(apkFile, release)
        assertEquals(expectedCode, verifiedCode)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            assertEquals(1, PackageQueryRecorder.typedArchiveCalls)
            assertEquals(0, PackageQueryRecorder.intArchiveCalls)
            assertEquals(1, PackageQueryRecorder.typedInstalledCalls)
            assertEquals(0, PackageQueryRecorder.intInstalledCalls)
            assertEquals(android.content.pm.PackageManager.GET_SIGNING_CERTIFICATES.toLong(), PackageQueryRecorder.lastArchiveFlags)
        } else if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) {
            assertEquals(0, PackageQueryRecorder.typedArchiveCalls)
            assertEquals(1, PackageQueryRecorder.intArchiveCalls)
            assertEquals(0, PackageQueryRecorder.typedInstalledCalls)
            assertEquals(1, PackageQueryRecorder.intInstalledCalls)
            assertEquals(android.content.pm.PackageManager.GET_SIGNING_CERTIFICATES.toLong(), PackageQueryRecorder.lastArchiveFlags)
        } else {
            assertEquals(0, PackageQueryRecorder.typedArchiveCalls)
            assertEquals(1, PackageQueryRecorder.intArchiveCalls)
            assertEquals(0, PackageQueryRecorder.typedInstalledCalls)
            assertEquals(1, PackageQueryRecorder.intInstalledCalls)
            @Suppress("DEPRECATION")
            val legacyFlag = android.content.pm.PackageManager.GET_SIGNATURES.toLong()
            assertEquals(legacyFlag, PackageQueryRecorder.lastArchiveFlags)
        }
    }

    @Test fun rejectsWrongPackageIdentityAndMismatchedVersionName() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val wrongPackage = stageFakeArchive(
            buildPackageInfo(
                packageName = "com.example.tampered",
                versionName = "0.6.35",
                versionCode = 1061L,
                debuggable = false,
                certs = listOf(signerOne),
            ),
            fileName = "wrong-package.apk",
        )
        val wrongPackageError = assertThrows(IllegalArgumentException::class.java) {
            AppUpdates(app).verifyUpgrade(wrongPackage, sampleRelease("0.6.35", wrongPackage.length()))
        }
        assertEquals("APK identity mismatch", wrongPackageError.message)

        val wrongVersion = stageFakeArchive(
            buildPackageInfo(
                packageName = app.packageName,
                versionName = "0.6.36",
                versionCode = 1061L,
                debuggable = false,
                certs = listOf(signerOne),
            ),
            fileName = "wrong-version.apk",
        )
        val wrongVersionError = assertThrows(IllegalArgumentException::class.java) {
            AppUpdates(app).verifyUpgrade(wrongVersion, sampleRelease("0.6.35", wrongVersion.length()))
        }
        assertEquals("APK identity mismatch", wrongVersionError.message)
    }

    @Test fun rejectsDebuggableInstallerPackage() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val debugApk = stageFakeArchive(
            buildPackageInfo(
                packageName = app.packageName,
                versionName = "0.6.35",
                versionCode = 1061L,
                debuggable = true,
                certs = listOf(signerOne),
            )
        )
        val error = assertThrows(IllegalArgumentException::class.java) {
            AppUpdates(app).verifyUpgrade(debugApk, sampleRelease("0.6.35", debugApk.length()))
        }
        assertEquals("Refusing a debug APK", error.message)
    }

    @Test fun rejectsSameOrDowngradedVersionCode() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        for (nonUpgradeCode in listOf(1060L, 1059L)) {
            val apk = stageFakeArchive(
                buildPackageInfo(
                    packageName = app.packageName,
                    versionName = "0.6.35",
                    versionCode = nonUpgradeCode,
                    debuggable = false,
                    certs = listOf(signerOne),
                ),
                fileName = "code-$nonUpgradeCode.apk",
            )
            val error = assertThrows(IllegalArgumentException::class.java) {
                AppUpdates(app).verifyUpgrade(apk, sampleRelease("0.6.35", apk.length()))
            }
            assertEquals("APK is not an upgrade", error.message)
        }
    }

    @Test fun rejectsMismatchedOrMissingSigningCertificates() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        for ((label, certs) in listOf(
            "different-cert" to listOf(signerTwo),
            "empty-certs" to emptyList(),
            "extra-cert" to listOf(signerOne, signerTwo),
        )) {
            val apk = stageFakeArchive(
                buildPackageInfo(
                    packageName = app.packageName,
                    versionName = "0.6.35",
                    versionCode = 1061L,
                    debuggable = false,
                    certs = certs,
                ),
                fileName = "$label.apk",
            )
            val error = assertThrows(IllegalArgumentException::class.java) {
                AppUpdates(app).verifyUpgrade(apk, sampleRelease("0.6.35", apk.length()))
            }
            assertEquals("APK upgrade certificate mismatch", error.message)
        }
    }

    @Test fun downloadParsesStagedInstallerOnceAndPersistsVerifiedVersionCode(): Unit = kotlinx.coroutines.runBlocking {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val version = "99.1.0"
        val abi = if ("arm64-v8a" in android.os.Build.SUPPORTED_ABIS) "arm64" else if ("x86_64" in android.os.Build.SUPPORTED_ABIS) "x86_64" else "armeabi-v7a"
        val apkName = "Reze-$version-$abi-release.apk"
        val apkBytes = "verified-apk-binary-payload".toByteArray(Charsets.UTF_8)
        val sha256 = java.security.MessageDigest.getInstance("SHA-256").digest(apkBytes).joinToString("") { "%02x".format(it) }
        val apkUrl = "https://github.com/YashMahawa/reze/releases/download/v$version/$apkName"
        val sumsUrl = "https://github.com/YashMahawa/reze/releases/download/v$version/SHA256SUMS"
        val releaseJson = org.json.JSONObject()
            .put("tag_name", "v$version")
            .put("draft", false)
            .put("prerelease", false)
            .put("assets", org.json.JSONArray()
                .put(org.json.JSONObject().put("name", apkName).put("size", apkBytes.size).put("browser_download_url", apkUrl))
                .put(org.json.JSONObject().put("name", "SHA256SUMS").put("size", 128).put("browser_download_url", sumsUrl))
                .put(org.json.JSONObject().put("name", "SHA256SUMS.sig").put("size", 64).put("browser_download_url", "$sumsUrl.sig")))
            .toString()
            .toByteArray(Charsets.UTF_8)
        val sumsBytes = "$sha256  $apkName\n".toByteArray(Charsets.UTF_8)
        val expectedVersionCode = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) (1L shl 32) + 77L else 2099L
        val candidateInfo = buildPackageInfo(
            packageName = app.packageName,
            versionName = version,
            versionCode = expectedVersionCode,
            debuggable = false,
            certs = listOf(signerOne),
        )
        PackageQueryRecorder.archiveResolver = { path ->
            if (java.io.File(path).exists()) candidateInfo else null
        }

        val updates = AppUpdates(app, testEndpoints) { url ->
            when (url.toString()) {
                "https://api.github.com/repos/YashMahawa/reze/releases/latest" -> fakeHttpsConnection(url, 200, releaseJson)
                sumsUrl -> fakeHttpsConnection(url, 200, sumsBytes)
                "$sumsUrl.sig" -> fakeHttpsConnection(url, 200, sign(sumsBytes))
                apkUrl -> fakeHttpsConnection(url, 200, apkBytes)
                else -> fakeHttpsConnection(url, 404, ByteArray(0))
            }
        }
        updates.check()
        assertEquals(version, updates.state.value.version)
        PackageQueryRecorder.resetCounters()

        updates.download()

        assertTrue(updates.state.value.ready)
        assertEquals(1, PackageQueryRecorder.typedArchiveCalls + PackageQueryRecorder.intArchiveCalls)
        val receiptFile = java.io.File(java.io.File(app.filesDir, "updates"), "ready.json")
        assertTrue(receiptFile.isFile)
        val saved = org.json.JSONObject(receiptFile.readText())
        assertEquals(expectedVersionCode, saved.getLong("versionCode"))
        assertEquals(version, saved.getString("version"))
        assertTrue(java.io.File(java.io.File(app.filesDir, "updates"), apkName).isFile)
    }

    @Test fun downloadAndRestoreRejectTamperedInstallerAcrossSupportedOsVersions(): Unit = kotlinx.coroutines.runBlocking {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val version = "99.2.0"
        val abi = if ("arm64-v8a" in android.os.Build.SUPPORTED_ABIS) "arm64" else if ("x86_64" in android.os.Build.SUPPORTED_ABIS) "x86_64" else "armeabi-v7a"
        val apkName = "Reze-$version-$abi-release.apk"
        val apkBytes = "tampered-signer-apk-payload".toByteArray(Charsets.UTF_8)
        val sha256 = java.security.MessageDigest.getInstance("SHA-256").digest(apkBytes).joinToString("") { "%02x".format(it) }
        val apkUrl = "https://github.com/YashMahawa/reze/releases/download/v$version/$apkName"
        val sumsUrl = "https://github.com/YashMahawa/reze/releases/download/v$version/SHA256SUMS"
        val releaseJson = org.json.JSONObject()
            .put("tag_name", "v$version")
            .put("draft", false)
            .put("prerelease", false)
            .put("assets", org.json.JSONArray()
                .put(org.json.JSONObject().put("name", apkName).put("size", apkBytes.size).put("browser_download_url", apkUrl))
                .put(org.json.JSONObject().put("name", "SHA256SUMS").put("size", 128).put("browser_download_url", sumsUrl))
                .put(org.json.JSONObject().put("name", "SHA256SUMS.sig").put("size", 64).put("browser_download_url", "$sumsUrl.sig")))
            .toString()
            .toByteArray(Charsets.UTF_8)
        val sumsBytes = "$sha256  $apkName\n".toByteArray(Charsets.UTF_8)
        PackageQueryRecorder.archiveResolver = { path ->
            if (java.io.File(path).exists()) buildPackageInfo(
                packageName = app.packageName,
                versionName = version,
                versionCode = 3000L,
                debuggable = false,
                certs = listOf(signerTwo),
            ) else null
        }

        val updates = AppUpdates(app, testEndpoints) { url ->
            when (url.toString()) {
                "https://api.github.com/repos/YashMahawa/reze/releases/latest" -> fakeHttpsConnection(url, 200, releaseJson)
                sumsUrl -> fakeHttpsConnection(url, 200, sumsBytes)
                "$sumsUrl.sig" -> fakeHttpsConnection(url, 200, sign(sumsBytes))
                apkUrl -> fakeHttpsConnection(url, 200, apkBytes)
                else -> fakeHttpsConnection(url, 404, ByteArray(0))
            }
        }
        updates.check()
        PackageQueryRecorder.resetCounters()
        updates.download()

        val updatesDir = java.io.File(app.filesDir, "updates")
        assertFalse(updates.state.value.ready)
        assertEquals(1, PackageQueryRecorder.typedArchiveCalls + PackageQueryRecorder.intArchiveCalls)
        assertFalse(java.io.File(updatesDir, apkName).exists())
        assertFalse(java.io.File(updatesDir, "ready.json").exists())

        // Also verify startup restore rejects a persisted APK whose certificate does not match.
        val staged = java.io.File(updatesDir, apkName).apply { writeBytes(apkBytes) }
        java.io.File(updatesDir, "ready.json").writeText(
            org.json.JSONObject()
                .put("version", version)
                .put("name", apkName)
                .put("url", apkUrl)
                .put("sums", sumsUrl)
                .put("size", apkBytes.size)
                .put("sha256", sha256)
                .put("versionCode", 3000L)
                .toString()
        )
        val restored = AppUpdates(app)
        restored.restore()
        assertFalse(restored.state.value.ready)
        assertTrue(restored.state.value.status.contains("APK upgrade certificate mismatch"))
        staged.delete()
    }

    private val releaseKey = org.bouncycastle.crypto.params.Ed25519PrivateKeyParameters(java.security.SecureRandom())
    private val testEndpoints get() = officialEndpoints.copy(key = java.util.Base64.getEncoder().encodeToString(releaseKey.generatePublicKey().encoded))
    private fun sign(message: ByteArray): ByteArray = org.bouncycastle.crypto.signers.Ed25519Signer().run {
        init(true, releaseKey)
        update(message, 0, message.size)
        generateSignature()
    }

    /** A release server which honours Range; [onApk] sees each body as it is opened. */
    private inner class Server(val version: String, val apk: ByteArray, var signature: ((ByteArray) -> ByteArray) = ::sign) {
        val name = "Reze-$version-${if ("arm64-v8a" in android.os.Build.SUPPORTED_ABIS) "arm64" else if ("x86_64" in android.os.Build.SUPPORTED_ABIS) "x86_64" else "armeabi-v7a"}-release.apk"
        private val base = "https://github.com/YashMahawa/reze/releases/download/v$version"
        private val sums = java.security.MessageDigest.getInstance("SHA-256").digest(apk).joinToString("") { "%02x".format(it) }.let { "$it  $name\n".toByteArray() }
        val ranges = mutableListOf<String?>()
        var onApk: (java.io.InputStream) -> java.io.InputStream = { it }
        private val json = org.json.JSONObject().put("tag_name", "v$version").put("assets", org.json.JSONArray().also { assets ->
            for ((asset, size) in listOf(name to apk.size, "SHA256SUMS" to sums.size, "SHA256SUMS.sig" to 64))
                assets.put(org.json.JSONObject().put("name", asset).put("size", size).put("browser_download_url", "$base/$asset"))
        }).toString().toByteArray()

        fun open(url: java.net.URL): java.net.HttpURLConnection = when (url.toString().substringAfterLast('/')) {
            "latest" -> fakeHttpsConnection(url, 200, json)
            "SHA256SUMS" -> fakeHttpsConnection(url, 200, sums)
            "SHA256SUMS.sig" -> fakeHttpsConnection(url, 200, signature(sums))
            else -> object : java.net.HttpURLConnection(url) {
                private val from get() = getRequestProperty("Range")?.removePrefix("bytes=")?.removeSuffix("-")?.toInt()
                override fun connect() = Unit
                override fun disconnect() = Unit
                override fun usingProxy() = false
                override fun getResponseCode() = if (from == null) 200 else 206
                override fun getHeaderField(header: String) = if (header == "Content-Range") from?.let { "bytes $it-${apk.size - 1}/${apk.size}" } else null
                override fun getInputStream(): java.io.InputStream {
                    ranges.add(getRequestProperty("Range"))
                    return onApk(java.io.ByteArrayInputStream(apk, from ?: 0, apk.size - (from ?: 0)))
                }
            }
        }
    }

    private fun upgrade(version: String) = buildPackageInfo(org.robolectric.RuntimeEnvironment.getApplication().packageName, version, 5000L, false, listOf(signerOne))

    @Test fun pausedDownloadResumesFromItsBytesAfterARestart(): Unit = kotlinx.coroutines.runBlocking {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val server = Server("99.3.0-beta.2", ByteArray(400_000) { (it * 31).toByte() })
        PackageQueryRecorder.archiveResolver = { upgrade(server.version) }
        val first = AppUpdates(app, testEndpoints, server::open)
        server.onApk = { body -> object : java.io.FilterInputStream(body) {
            var reads = 0
            override fun read(buffer: ByteArray): Int {
                if (++reads == 2) first.pause()
                return super.read(buffer)
            }
        } }
        first.check()
        first.download()
        assertTrue(first.state.value.paused)
        assertFalse(first.state.value.downloading)
        assertFalse(first.state.value.ready)
        val have = java.io.File(app.filesDir, "updates/${server.name}.part").length()
        assertTrue(have in 1 until server.apk.size)

        // A new process: the unfinished download is offered again, and stays paused.
        server.onApk = { it }
        val second = AppUpdates(app, testEndpoints, server::open)
        second.preference(automatic = false)
        second.restore()
        assertTrue(second.state.value.paused)
        assertEquals(server.version, second.state.value.version)
        assertEquals((have * 100 / server.apk.size).toInt(), second.state.value.percent)
        second.download()
        assertTrue(second.state.value.status, second.state.value.ready)
        assertEquals(listOf(null, "bytes=$have-"), server.ranges)
        assertArrayEquals(server.apk, java.io.File(app.filesDir, "updates/${server.name}").readBytes())
        assertFalse(java.io.File(app.filesDir, "updates/partial.json").exists())
    }

    @Test fun aDroppedConnectionKeepsItsBytesForResume(): Unit = kotlinx.coroutines.runBlocking {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val server = Server("99.4.0", ByteArray(300_000) { (it % 251).toByte() })
        PackageQueryRecorder.archiveResolver = { upgrade(server.version) }
        server.onApk = { java.io.ByteArrayInputStream(it.readBytes().copyOf(100_000)) }
        val updates = AppUpdates(app, testEndpoints, server::open)
        updates.check()
        updates.download()
        assertTrue(updates.state.value.paused)
        assertEquals(33, updates.state.value.percent)
        server.onApk = { it }
        updates.download()
        assertTrue(updates.state.value.status, updates.state.value.ready)
        assertEquals("bytes=100000-", server.ranges.last())
    }

    @Test fun refusesUnsignedOrWronglySignedChecksumsAndAlteredBytes(): Unit = kotlinx.coroutines.runBlocking {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val server = Server("99.5.0", ByteArray(1000) { 7 }, signature = { ByteArray(64) })
        PackageQueryRecorder.archiveResolver = { upgrade(server.version) }
        val updates = AppUpdates(app, testEndpoints, server::open)
        updates.check()
        updates.download()
        assertTrue(updates.state.value.status.contains("signature"))
        assertFalse(updates.state.value.ready)
        assertTrue(server.ranges.isEmpty())
        // The real release key does not accept the throwaway signature either.
        server.signature = ::sign
        val official = AppUpdates(app, officialEndpoints, server::open)
        official.check()
        official.download()
        assertTrue(official.state.value.status.contains("signature"))
        assertTrue(server.ranges.isEmpty())
        server.onApk = { java.io.ByteArrayInputStream(ByteArray(1000) { 8 }) }
        updates.download()
        assertTrue(updates.state.value.status.contains("checksum"))
        assertFalse(updates.state.value.paused)
        assertFalse(java.io.File(app.filesDir, "updates/${server.name}.part").exists())
    }

    private fun sampleRelease(version: String, size: Long): UpdateRelease {
        val name = "Reze-$version-arm64-release.apk"
        return UpdateRelease(
            version = version,
            name = name,
            url = "https://github.com/YashMahawa/reze/releases/download/v$version/$name",
            sums = "https://github.com/YashMahawa/reze/releases/download/v$version/SHA256SUMS",
            size = size,
        )
    }

    private fun installCurrentPackage(versionName: String, versionCode: Long, certs: List<ByteArray>) {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val info = buildPackageInfo(
            packageName = app.packageName,
            versionName = versionName,
            versionCode = versionCode,
            debuggable = false,
            certs = certs,
        )
        PackageQueryRecorder.installedPackages[app.packageName] = info
    }

    private fun stageFakeArchive(info: android.content.pm.PackageInfo, fileName: String = "candidate.apk"): java.io.File {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val dir = java.io.File(app.filesDir, "updates").apply { mkdirs() }
        val file = java.io.File(dir, fileName).apply { writeText("apk-archive") }
        PackageQueryRecorder.archivePackages[file.absolutePath] = info
        return file
    }

    private fun buildPackageInfo(
        packageName: String,
        versionName: String,
        versionCode: Long,
        debuggable: Boolean,
        certs: List<ByteArray>,
    ): android.content.pm.PackageInfo {
        val signatures = certs.map { android.content.pm.Signature(it) }.toTypedArray()
        return android.content.pm.PackageInfo().apply {
            this.packageName = packageName
            this.versionName = versionName
            this.applicationInfo = android.content.pm.ApplicationInfo().apply {
                this.packageName = packageName
                this.flags = if (debuggable) android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE else 0
            }
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) {
                setLongVersionCode(versionCode)
                val signing = android.content.pm.SigningInfo()
                if (signatures.isNotEmpty()) {
                    org.robolectric.Shadows.shadowOf(signing).setSignatures(signatures)
                }
                this.signingInfo = signing
            } else {
                @Suppress("DEPRECATION")
                this.versionCode = versionCode.toInt()
                @Suppress("DEPRECATION")
                this.signatures = if (signatures.isEmpty()) emptyArray() else signatures
            }
        }
    }

    private fun fakeHttpsConnection(url: java.net.URL, code: Int, body: ByteArray): java.net.HttpURLConnection =
        object : java.net.HttpURLConnection(url) {
            override fun connect() = Unit
            override fun disconnect() = Unit
            override fun usingProxy(): Boolean = false
            override fun getResponseCode(): Int = code
            override fun getInputStream(): java.io.InputStream = java.io.ByteArrayInputStream(body)
        }
}

internal object PackageQueryRecorder {
    var typedArchiveCalls = 0
    var intArchiveCalls = 0
    var typedInstalledCalls = 0
    var intInstalledCalls = 0
    var lastArchiveFlags = 0L
    val installedPackages = mutableMapOf<String, android.content.pm.PackageInfo>()
    val archivePackages = mutableMapOf<String, android.content.pm.PackageInfo>()
    var archiveResolver: ((String) -> android.content.pm.PackageInfo?)? = null

    fun resetCounters() {
        typedArchiveCalls = 0
        intArchiveCalls = 0
        typedInstalledCalls = 0
        intInstalledCalls = 0
        lastArchiveFlags = 0L
    }

    fun reset() {
        resetCounters()
        installedPackages.clear()
        archivePackages.clear()
        archiveResolver = null
    }
}

@org.robolectric.annotation.Implements(android.content.pm.PackageManager::class)
open class RecordingShadowPackageManager : org.robolectric.shadows.ShadowPackageManager() {
    @androidx.annotation.RequiresApi(android.os.Build.VERSION_CODES.TIRAMISU)
    @org.robolectric.annotation.Implementation(minSdk = android.os.Build.VERSION_CODES.TIRAMISU)
    protected open fun getPackageArchiveInfo(
        archiveFilePath: String,
        flags: android.content.pm.PackageManager.PackageInfoFlags,
    ): android.content.pm.PackageInfo? {
        PackageQueryRecorder.typedArchiveCalls++
        PackageQueryRecorder.lastArchiveFlags = flags.value
        return PackageQueryRecorder.archiveResolver?.invoke(archiveFilePath)
            ?: PackageQueryRecorder.archivePackages[archiveFilePath]
    }

    @org.robolectric.annotation.Implementation
    override fun getPackageArchiveInfo(archiveFilePath: String, flags: Int): android.content.pm.PackageInfo? {
        PackageQueryRecorder.intArchiveCalls++
        PackageQueryRecorder.lastArchiveFlags = flags.toLong() and 0xffffffffL
        return PackageQueryRecorder.archiveResolver?.invoke(archiveFilePath)
            ?: PackageQueryRecorder.archivePackages[archiveFilePath]
    }
}

@org.robolectric.annotation.Implements(className = "android.app.ApplicationPackageManager")
class RecordingShadowApplicationPackageManager : RecordingShadowPackageManager() {
    @androidx.annotation.RequiresApi(android.os.Build.VERSION_CODES.TIRAMISU)
    @org.robolectric.annotation.Implementation(minSdk = android.os.Build.VERSION_CODES.TIRAMISU)
    protected fun getPackageInfo(
        packageName: String,
        flags: android.content.pm.PackageManager.PackageInfoFlags,
    ): android.content.pm.PackageInfo {
        PackageQueryRecorder.typedInstalledCalls++
        return PackageQueryRecorder.installedPackages[packageName]
            ?: throw android.content.pm.PackageManager.NameNotFoundException(packageName)
    }

    @org.robolectric.annotation.Implementation
    protected fun getPackageInfo(packageName: String, flags: Int): android.content.pm.PackageInfo {
        PackageQueryRecorder.intInstalledCalls++
        return PackageQueryRecorder.installedPackages[packageName]
            ?: throw android.content.pm.PackageManager.NameNotFoundException(packageName)
    }
}
