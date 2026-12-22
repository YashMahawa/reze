package dev.supermd.studio

import dev.agichaos.reze.R
import dev.agichaos.reze.BuildConfig

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.ContentValues
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.core.app.NotificationCompat
import androidx.core.content.FileProvider
import androidx.core.content.pm.PackageInfoCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.update
import org.bouncycastle.crypto.params.Ed25519PublicKeyParameters
import org.bouncycastle.crypto.signers.Ed25519Signer
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

internal data class UpdateRelease(val version:String,val name:String,val url:String,val sums:String,val size:Long,val signature:String="$sums.sig")
/** [checking] covers any short busy step; [percent] belongs to a running or [paused] download. */
data class UpdateState(val status:String="",val checking:Boolean=false,val version:String?=null,val ready:Boolean=false,val automatic:Boolean=false,val checkOnOpen:Boolean=true,val publicCopy:Boolean=false,val downloading:Boolean=false,val paused:Boolean=false,val percent:Int=0) {
    val busy get()=checking||downloading
}
/** Where releases come from and whose signature they need. [testOrigin] is only ever set by debug builds. */
internal data class UpdateEndpoints(val latest:String,val key:String,val testOrigin:String?=null)
internal val officialEndpoints=UpdateEndpoints("https://api.github.com/repos/YashMahawa/reze/releases/latest",BuildConfig.UPDATE_KEY)
internal const val LATEST_RELEASE_PAGE="https://github.com/YashMahawa/reze/releases/latest"
internal data class PublicUpdateEntry(val owner:String?,val size:Long?,val pending:Boolean)

internal fun requirePublishedUpdateCopy(updatedRows:Int,entry:PublicUpdateEntry?,expectedSize:Long,packageName:String) {
    require(updatedRows>0 && entry?.owner==packageName && entry.size==expectedSize && !entry.pending) {
        "Android did not make the verified APK visible in Downloads"
    }
}

internal fun updateDownloadStatus(publicCopy:Boolean,error:String?=null):String = when {
    publicCopy -> "Verified APK ready to install. A copy is saved in Downloads → Reze."
    !error.isNullOrBlank() -> "Verified APK ready to install, but the Downloads copy failed: $error. You can retry saving it."
    else -> "Verified APK ready to install. Save a copy to Downloads, or install it from Reze's private storage."
}

private const val VERSION_PATTERN="""\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?"""
private val APK_NAME=Regex("Reze-"+VERSION_PATTERN+"-(arm64|x86_64|armeabi-v7a)-release\\.apk")
/** major, minor, patch, then alpha < beta < rc < stable, then the pre-release number. */
internal fun releaseVersion(value:String):List<Int> {
    val match=requireNotNull(Regex("v?(\\d{1,9})\\.(\\d{1,9})\\.(\\d{1,9})(?:-(alpha|beta|rc)\\.(\\d{1,9}))?").matchEntire(value)){"Invalid release version"}
    val (major,minor,patch,stage,number)=match.destructured
    return listOf(major.toInt(),minor.toInt(),patch.toInt(),when(stage){"alpha"->0;"beta"->1;"rc"->2;else->3},number.toIntOrNull() ?: 0)
}
internal fun newerVersion(candidate:String,current:String):Boolean {
    val a=releaseVersion(candidate);val b=releaseVersion(current)
    for(i in a.indices)if(a[i]!=b[i])return a[i]>b[i]
    return false
}
internal fun officialAsset(raw:String,testOrigin:String?=null):String {
    if(testOrigin!=null && raw.startsWith("$testOrigin/"))return raw
    val url=Uri.parse(raw)
    require(url.scheme=="https" && url.encodedAuthority=="github.com" && url.path?.startsWith("/YashMahawa/reze/releases/download/")==true && url.query==null && url.fragment==null){"Untrusted update asset"}
    return raw
}
/** The release workflow signs SHA256SUMS with Ed25519 (SHA256SUMS.sig), as the desktop updaters check it. */
internal fun requireSignedSums(key:String,sums:ByteArray,signature:ByteArray) {
    val public=java.util.Base64.getDecoder().decode(key.trim())
    require(public.size==32){"The built-in update key is damaged"}
    val verifier=Ed25519Signer().apply{init(false,Ed25519PublicKeyParameters(public,0));update(sums,0,sums.size)}
    require(signature.size==64 && verifier.verifySignature(signature)){"The update's signature does not match Reze's release key"}
}
internal fun releaseChecksum(text:String,name:String):String = text.lineSequence().mapNotNull {Regex("([a-fA-F0-9]{64})\\s+\\*?(.+)").matchEntire(it)}.firstOrNull{it.groupValues[2]==name}?.groupValues?.get(1)?.lowercase() ?: error("Release checksum is missing")

class AppUpdates internal constructor(
    private val app:Application,
    private val endpoints:UpdateEndpoints,
    private val openConnection:(URL)->HttpURLConnection,
) {
    constructor(app:Application):this(app,updateEndpoints(app),{it.openConnection() as HttpURLConnection})
    companion object {
        private var instance:AppUpdates?=null
        /** One per process: every window shows and controls the same download. */
        @Synchronized fun shared(app:Application):AppUpdates = instance?.takeIf{it.app===app} ?: AppUpdates(app).also{instance=it}
    }
    private val scope=CoroutineScope(SupervisorJob()+Dispatchers.Main.immediate)
    private val downloadLock=java.util.concurrent.atomic.AtomicBoolean()
    @Volatile private var pauseRequested=false
    @Volatile private var active:HttpURLConnection?=null
    private val prefs=app.getSharedPreferences("studio-updates",0)
    private val mutable=MutableStateFlow(UpdateState(automatic=prefs.getBoolean("automatic",false),checkOnOpen=prefs.getBoolean("checkOnOpen",true)))
    val state=mutable.asStateFlow()
    private var release:UpdateRelease?=null
    private var readyRelease:UpdateRelease?=null
    private var readyFile:File?=null
    private val folder get()=File(app.filesDir,"updates").apply{mkdirs()}
    private val receipt get()=File(folder,"ready.json")
    private val partialRecord get()=File(folder,"partial.json")
    private var restored=false
    private fun partFile(name:String)=File(folder,"$name.part")
    private fun writeAtomically(file:File,value:JSONObject) {
        val target=android.util.AtomicFile(file);val output=target.startWrite()
        try {output.write(value.toString().toByteArray(Charsets.UTF_8));target.finishWrite(output)}catch(error:Exception){target.failWrite(output);throw error}
    }
    /** Delete unfinished downloads other than [keep]. */
    private fun discardPartials(keep:String?=null) {
        folder.listFiles().orEmpty().filter{it.name.endsWith(".part") && it.name!=keep?.let{name->"$name.part"}}.forEach{it.delete()}
        if(keep==null)partialRecord.delete()
    }
    private fun percentOf(count:Long,size:Long)=(count*100/size).toInt().coerceIn(0,100)
    private fun hash(file:File):String {
        val digest=MessageDigest.getInstance("SHA-256")
        file.inputStream().use{input->val buffer=ByteArray(256*1024);while(true){val n=input.read(buffer);if(n<0)break;digest.update(buffer,0,n)}}
        return digest.digest().joinToString(""){"%02x".format(it)}
    }
    private fun saveReceipt(value:JSONObject) {
        if(receipt.isFile && receipt.length()<=8192) {
            val previous=runCatching{JSONObject(receipt.readText())}.getOrNull();val old=previous?.optString("version").orEmpty()
            if(Regex(VERSION_PATTERN).matches(old) && old!=value.getString("version"))writeAtomically(File(folder,"download-$old.json"),previous!!)
        }
        writeAtomically(receipt,value)
    }
    private fun publishDownload(file:File,saved:JSONObject):Boolean {
        if(Build.VERSION.SDK_INT>=29) {
            val existing=saved.optString("publicUri")
            if(existing.isNotEmpty()) {
                val uri=Uri.parse(existing)
                val complete=runCatching{app.contentResolver.query(uri,arrayOf(MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING,MediaStore.MediaColumns.OWNER_PACKAGE_NAME),null,null,null)?.use{cursor->
                    if(cursor.moveToFirst() && cursor.getString(2)==app.packageName){
                        if(cursor.getLong(0)==file.length()&&cursor.getInt(1)==0)true
                        else {app.contentResolver.delete(uri,null,null);false}
                    }else false
                } ?: false}.getOrDefault(false)
                if(complete)return true
            }
            val values=ContentValues().apply{put(MediaStore.MediaColumns.DISPLAY_NAME,file.name);put(MediaStore.MediaColumns.MIME_TYPE,"application/vnd.android.package-archive");put(MediaStore.MediaColumns.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS+"/Reze");put(MediaStore.MediaColumns.IS_PENDING,1)}
            val uri=app.contentResolver.insert(MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),values) ?: error("Could not create Downloads entry")
            // Persist ownership before copying so interrupted downloads can be cleaned up.
            saved.put("publicUri",uri.toString());saveReceipt(saved)
            try {
                app.contentResolver.openGuardedOutputStream(uri)?.use{output->file.inputStream().use{it.copyTo(output)}} ?: error("Could not write Downloads entry")
                val updated=app.contentResolver.update(uri,ContentValues().apply{put(MediaStore.MediaColumns.IS_PENDING,0)},null,null)
                val entry=app.contentResolver.query(uri,arrayOf(MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING,MediaStore.MediaColumns.OWNER_PACKAGE_NAME),null,null,null)?.use{cursor->
                    if(cursor.moveToFirst())PublicUpdateEntry(cursor.getString(2),cursor.getLong(0),cursor.getInt(1)!=0) else null
                }
                requirePublishedUpdateCopy(updated,entry,file.length(),app.packageName)
                return true
            }catch(error:Exception){app.contentResolver.delete(uri,null,null);saved.remove("publicUri");saveReceipt(saved);throw error}
        }
        if(app.checkSelfPermission(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)!=PackageManager.PERMISSION_GRANTED)return false
        @Suppress("DEPRECATION") val publicFolder=File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),"Reze").apply{mkdirs()}
        val previous=saved.optString("publicPath")
        if(previous.isNotBlank()) {
            val fileBefore=File(previous)
            if(fileBefore.canonicalFile.parentFile==publicFolder.canonicalFile && fileBefore.isFile && hash(fileBefore)==saved.getString("sha256"))return true
        }
        val target=File.createTempFile("Reze-${saved.getString("version")}-",".apk",publicFolder)
        saved.put("publicPath",target.canonicalPath);saveReceipt(saved)
        try {
            file.copyTo(target,overwrite=true)
            require(hash(target)==saved.getString("sha256")){"Downloads copy checksum mismatch"}
            android.media.MediaScannerConnection.scanFile(app,arrayOf(target.absolutePath),arrayOf("application/vnd.android.package-archive"),null)
            return true
        }catch(error:Exception){target.delete();saved.remove("publicPath");saveReceipt(saved);throw error}
    }
    private fun clearInstalled(saved:JSONObject,file:File,record:File=receipt) {
        if(Build.VERSION.SDK_INT>=29) {
            val uri=Uri.parse(saved.optString("publicUri"))
            if(uri.authority=="media" && Regex("/(external|external_primary)/downloads/[0-9]+").matches(uri.path.orEmpty()))runCatching {
                app.contentResolver.query(uri,arrayOf(MediaStore.MediaColumns.OWNER_PACKAGE_NAME),null,null,null)?.use{cursor->if(cursor.moveToFirst()&&cursor.getString(0)==app.packageName)app.contentResolver.delete(uri,null,null)}
            }
        }else {
            val path=saved.optString("publicPath")
            @Suppress("DEPRECATION") val parent=File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),"Reze").canonicalFile
            if(path.isNotBlank())runCatching {val publicFile=File(path);if(publicFile.canonicalFile.parentFile==parent && hash(publicFile)==saved.getString("sha256"))publicFile.delete()}
        }
        file.delete();record.delete()
    }
    suspend fun restore() {
        if(restored || mutable.value.busy)return
        restored=true;mutable.update{it.copy(checking=true)}
        var resume=false
        try {
            withContext(Dispatchers.IO) {
                for(record in folder.listFiles().orEmpty().filter{it.name.startsWith("download-") && it.name.endsWith(".json")}.take(64))runCatching {
                    require(record.length()<=8192);val previous=JSONObject(record.readText());val target=previous.getString("version");releaseVersion(target)
                    val name=previous.getString("name");require(APK_NAME.matches(name) && name.startsWith("Reze-$target-"))
                    if(!newerVersion(target,BuildConfig.VERSION_NAME)&&BuildConfig.VERSION_CODE.toLong()>=previous.getLong("versionCode"))clearInstalled(previous,File(folder,name),record)
                }
                runCatching{restoreReady()}.onFailure{error->mutable.update{it.copy(status="Saved update unavailable: ${error.message}")}}
                resume=runCatching{restorePartial()}.getOrElse{discardPartials();false}
            }
        }catch(error:Exception){mutable.update{it.copy(status="Saved update unavailable: ${error.message}")}}
        finally {mutable.update{it.copy(checking=false)}}
        if(resume)startDownload()
    }
    private fun restoreReady() {
        if(!receipt.exists())return
        require(receipt.length()<=8192)
        val saved=JSONObject(receipt.readText());val name=saved.getString("name");val target=saved.getString("version")
        releaseVersion(target);require(APK_NAME.matches(name) && name.startsWith("Reze-$target-"))
        val file=File(folder,name);require(file.canonicalFile.parentFile==folder.canonicalFile)
        // Installation success is observed on a subsequent app launch, not
        // inferred from opening (or cancelling) Android's installer.
        if(!newerVersion(target,BuildConfig.VERSION_NAME) && BuildConfig.VERSION_CODE.toLong()>=saved.getLong("versionCode")) {clearInstalled(saved,file);return}
        val info=UpdateRelease(target,name,officialAsset(saved.getString("url"),endpoints.testOrigin),officialAsset(saved.getString("sums"),endpoints.testOrigin),saved.getLong("size"))
        require(info.size in 1..536_870_912 && file.length()==info.size && hash(file)==saved.getString("sha256")){"Saved installer changed"}
        release=info;readyRelease=info;verifyUpgrade(file)
        readyFile=file
        val publication=runCatching{publishDownload(file,saved)}
        val public=publication.getOrDefault(false)
        mutable.update{it.copy(version=target,ready=true,publicCopy=public,status=updateDownloadStatus(public,publication.exceptionOrNull()?.message))}
    }
    /** An unfinished download is offered again; true when it should go on by itself. */
    private fun restorePartial():Boolean {
        if(!partialRecord.exists())return false
        require(partialRecord.length()<=8192)
        val saved=JSONObject(partialRecord.readText());val name=saved.getString("name");val target=saved.getString("version")
        require(APK_NAME.matches(name) && name.startsWith("Reze-$target-") && newerVersion(target,BuildConfig.VERSION_NAME))
        val info=UpdateRelease(target,name,officialAsset(saved.getString("url"),endpoints.testOrigin),officialAsset(saved.getString("sums"),endpoints.testOrigin),saved.getLong("size"),officialAsset(saved.getString("signature"),endpoints.testOrigin))
        val have=partFile(name).length()
        require(info.size in 1..536_870_912 && have<=info.size)
        release=info
        val percent=percentOf(have,info.size)
        mutable.update{it.copy(version=target,ready=false,publicCopy=false,paused=true,percent=percent,status="The download of Reze $target is unfinished.")}
        return mutable.value.automatic && !saved.optBoolean("paused")
    }
    fun preference(automatic:Boolean?=null,checkOnOpen:Boolean?=null) {
        mutable.update{it.copy(automatic=automatic ?: it.automatic,checkOnOpen=checkOnOpen ?: it.checkOnOpen)}
        prefs.edit().apply{automatic?.let{putBoolean("automatic",it)};checkOnOpen?.let{putBoolean("checkOnOpen",it)}}.apply()
        if(automatic==true && mutable.value.version!=null && !mutable.value.ready)startDownload()
    }
    /** Run in the app's own scope, so closing Settings or a window stops nothing. */
    fun startCheck() { scope.launch{check()} }
    fun startDownload() { scope.launch{download()} }
    fun pause() {
        if(!mutable.value.downloading)return
        pauseRequested=true
        // Wakes a read that is waiting on a stalled connection.
        active?.let{connection->scope.launch(Dispatchers.IO){runCatching{connection.disconnect()}}}
    }
    private fun connection(raw:String,from:Long=0):HttpURLConnection {
        var next=raw
        repeat(6){
            val url=URL(next)
            val test=endpoints.testOrigin?.let{next.startsWith("$it/")}==true
            require(test || url.protocol=="https" && url.host in setOf("api.github.com","github.com","release-assets.githubusercontent.com","objects.githubusercontent.com")){"Untrusted update redirect"}
            val connection=openConnection(url).apply{
                connectTimeout=15000;readTimeout=30000;instanceFollowRedirects=false;setRequestProperty("User-Agent","Reze-updater")
                // Ranges must count the file's own bytes, never a compressed stream's.
                setRequestProperty("Accept-Encoding","identity")
                if(from>0)setRequestProperty("Range","bytes=$from-")
            }
            val code=connection.responseCode
            if(code in 300..399){val location=connection.getHeaderField("Location") ?: error("Missing redirect");next=URL(url,location).toString();connection.disconnect()}
            else {require(code==200 || from>0 && (code==206 || code==416)){"Update server returned $code"};return connection}
        }
        error("Too many update redirects")
    }
    private fun read(raw:String,limit:Int):ByteArray {
        val conn=connection(raw)
        try {return conn.inputStream.use{input->val output=java.io.ByteArrayOutputStream();val buffer=ByteArray(8192);while(true){val count=input.read(buffer);if(count<0)break;require(output.size()+count<=limit){"Update response too large"};output.write(buffer,0,count)};output.toByteArray()}}
        finally{conn.disconnect()}
    }
    suspend fun check() {
        if(!restored)restore()
        if(mutable.value.busy)return
        mutable.update{it.copy(checking=true,status="Checking published releases…")}
        try {
            val info=withContext(Dispatchers.IO){
                val json=JSONObject(read(endpoints.latest,1_000_000).toString(Charsets.UTF_8))
                val version=json.getString("tag_name").removePrefix("v")
                if(json.optBoolean("draft") || json.optBoolean("prerelease") || !newerVersion(version,BuildConfig.VERSION_NAME))null
                else {
                    val abi=if("arm64-v8a" in Build.SUPPORTED_ABIS)"arm64" else if("x86_64" in Build.SUPPORTED_ABIS)"x86_64" else "armeabi-v7a"
                    val name="Reze-$version-$abi-release.apk";val assets=json.getJSONArray("assets")
                    val entries=(0 until assets.length()).map{assets.getJSONObject(it)}
                    fun asset(wanted:String,missing:String)=entries.firstOrNull{it.getString("name")==wanted} ?: error(missing)
                    fun link(entry:JSONObject)=officialAsset(entry.getString("browser_download_url"),endpoints.testOrigin)
                    val apk=asset(name,"No update APK for this phone architecture")
                    val size=apk.getLong("size");require(size in 1..536_870_912)
                    UpdateRelease(version,name,link(apk),link(asset("SHA256SUMS","Incomplete published release")),size,link(asset("SHA256SUMS.sig","The release is not signed")))
                }
            }
            if(info!=null && info.version==readyRelease?.version && readyFile?.isFile==true) {
                release=info
                mutable.update{it.copy(checking=false,version=info.version,ready=true,paused=false,status="Verified Reze ${info.version} is already downloaded.")};return
            }
            if(info==null && readyFile?.isFile==true) {mutable.update{it.copy(checking=false)};return}
            release=info
            val (partial,stoppedByReader)=withContext(Dispatchers.IO){
                discardPartials(info?.name)
                val saved=runCatching{JSONObject(partialRecord.readText())}.getOrNull()
                if(info!=null && saved?.optString("name")==info.name && partFile(info.name).isFile)percentOf(partFile(info.name).length(),info.size) to saved.optBoolean("paused")
                else null to false
            }
            mutable.update{it.copy(checking=false,version=info?.version,ready=false,publicCopy=false,paused=partial!=null,percent=partial ?: 0,status=if(info==null)"You're on the latest published version." else "Reze ${info.version} is available.")}
            if(info!=null){notifyAvailable();if(mutable.value.automatic && !stoppedByReader)download()}
        } catch(error:Exception){mutable.update{it.copy(checking=false,status="Couldn't check updates: ${error.message}. Notes still work offline.")}}
    }
    private class Paused:Exception()
    /** Download, or resume, the offered release and verify it. */
    suspend fun download() {
        val info=release ?: return
        if(mutable.value.checking)return
        if(readyFile?.isFile==true && readyRelease?.version==info.version) {
            saveToDownloads()
            return
        }
        if(!downloadLock.compareAndSet(false,true))return
        pauseRequested=false
        mutable.update{it.copy(downloading=true,paused=false,status="Downloading Reze ${info.version}…")}
        try {
            val (file,publication)=withContext(Dispatchers.IO){fetch(info)}
            readyFile=file;readyRelease=info
            val public=publication.getOrDefault(false)
            mutable.update{it.copy(downloading=false,percent=100,ready=true,publicCopy=public,status=updateDownloadStatus(public,publication.exceptionOrNull()?.message)+" Android will ask you to approve installation; the download is removed only after a successful upgrade.")}
            notifyAvailable()
        }catch(error:Exception){
            // Whatever is left of the part file can be continued from.
            val have=partFile(info.name).takeIf{it.isFile}?.length()
            val percent=percentOf(have ?: 0,info.size)
            val retained=readyFile?.isFile==true && readyRelease!=null
            val status=when {
                error is Paused -> "Download paused."
                retained -> "Update download failed: ${error.message}. Verified Reze ${readyRelease?.version} remains ready to install."
                else -> "Update download failed: ${error.message}"
            }
            mutable.update{it.copy(downloading=false,paused=have!=null,percent=percent,version=if(retained && have==null)readyRelease?.version else it.version,ready=retained && have==null,status=status)}
        }finally{active=null;downloadLock.set(false)}
    }
    private fun fetch(info:UpdateRelease):Pair<File,Result<Boolean>> {
        val sums=read(info.sums,65_536)
        // Unsigned or wrongly signed releases stop here, before the big file.
        requireSignedSums(endpoints.key,sums,read(info.signature,64))
        val expected=releaseChecksum(sums.toString(Charsets.UTF_8),info.name)
        val part=partFile(info.name)
        discardPartials(info.name)
        val previous=runCatching{JSONObject(partialRecord.readText())}.getOrNull()
        // Bytes kept from a republished file, or of unknown origin, are not continued.
        if(part.length()>info.size || previous?.optString("sha256")?.let{it.isNotEmpty() && it!=expected}==true || previous==null)part.delete()
        val record=JSONObject().put("version",info.version).put("name",info.name).put("url",info.url).put("sums",info.sums).put("signature",info.signature).put("size",info.size).put("sha256",expected).put("paused",false)
        writeAtomically(partialRecord,record)
        fun stopIfPaused() {
            if(!pauseRequested)return
            writeAtomically(partialRecord,record.put("paused",true))
            throw Paused()
        }
        stopIfPaused()
        var count=part.length()
        mutable.update{it.copy(percent=percentOf(count,info.size))}
        if(count<info.size) try {
            var conn=connection(info.url,count)
            if(conn.responseCode==416){conn.disconnect();part.delete();count=0;conn=connection(info.url)}
            active=conn
            try {
                val resumed=conn.responseCode==206
                require(!resumed || conn.getHeaderField("Content-Range")?.startsWith("bytes $count-")==true){"Update server resumed at the wrong place"}
                if(!resumed)count=0
                conn.inputStream.use{input->java.io.FileOutputStream(part,resumed).use{output->
                    val buffer=ByteArray(64*1024);var shown=percentOf(count,info.size)
                    mutable.update{it.copy(percent=shown)}
                    while(!pauseRequested){
                        val n=input.read(buffer);if(n<0)break
                        if(count+n>info.size){part.delete();error("The download is larger than the release says")}
                        output.write(buffer,0,n);count+=n
                        val percent=percentOf(count,info.size)
                        if(percent!=shown){shown=percent;mutable.update{it.copy(percent=percent)}}
                    }
                    output.fd.sync()
                }}
            }finally{conn.disconnect()}
        }catch(error:java.io.IOException){stopIfPaused();throw error}
        if(count<info.size) {
            stopIfPaused()
            throw java.io.IOException("The connection closed early")
        }
        val destination=File(folder,info.name)
        val versionCode=try {
            require(hash(part)==expected){"APK checksum mismatch"}
            verifyUpgrade(part,info)
        }catch(error:Exception){discardPartials();throw error}
        require(part.renameTo(destination)){"Could not stage APK"}
        val saved=JSONObject().put("version",info.version).put("name",info.name).put("url",info.url).put("sums",info.sums).put("size",info.size).put("sha256",expected).put("versionCode",versionCode)
        saveReceipt(saved)
        partialRecord.delete()
        // Downloads publishing is not required for safe installation.
        // A provider/storage failure must not discard a verified APK.
        return destination to runCatching{publishDownload(destination,saved)}
    }
    suspend fun saveToDownloads() {
        val file=readyFile?.takeIf{it.isFile} ?: return
        if(mutable.value.checking)return
        mutable.value=mutable.value.copy(checking=true,status="Saving verified APK to Downloads…")
        try {
            val public=withContext(Dispatchers.IO){
                require(receipt.isFile){"Saved update details are missing; check for updates again"}
                publishDownload(file,JSONObject(receipt.readText()))
            }
            mutable.value=mutable.value.copy(checking=false,publicCopy=public,status=updateDownloadStatus(public))
        }catch(error:Exception){
            mutable.value=mutable.value.copy(checking=false,publicCopy=false,status=updateDownloadStatus(false,error.message))
        }
    }
    fun storagePermissionDenied() {
        mutable.value=mutable.value.copy(publicCopy=false,status="Android storage permission was denied. The verified APK is still ready to install privately; you can grant storage access and retry saving a Downloads copy.")
    }
    internal fun verifyUpgrade(file:File,expected:UpdateRelease?=release):Long {
        val pm=app.packageManager
        val (incoming,installed)=if(Build.VERSION.SDK_INT>=Build.VERSION_CODES.TIRAMISU) {
            val flags=PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong())
            (pm.getPackageArchiveInfo(file.absolutePath,flags) ?: error("Invalid APK package")) to pm.getPackageInfo(app.packageName,flags)
        }else {
            val flags=if(Build.VERSION.SDK_INT>=Build.VERSION_CODES.P)PackageManager.GET_SIGNING_CERTIFICATES else {
                @Suppress("DEPRECATION")
                PackageManager.GET_SIGNATURES
            }
            @Suppress("DEPRECATION") val archive=pm.getPackageArchiveInfo(file.absolutePath,flags) ?: error("Invalid APK package")
            @Suppress("DEPRECATION") val current=pm.getPackageInfo(app.packageName,flags)
            archive to current
        }
        require(incoming.packageName==app.packageName && incoming.versionName==expected?.version){"APK identity mismatch"}
        require((incoming.applicationInfo?.flags ?: error("Missing APK application info")) and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE == 0){"Refusing a debug APK"}
        val code=PackageInfoCompat.getLongVersionCode(incoming)
        val oldCode=PackageInfoCompat.getLongVersionCode(installed)
        require(code>oldCode){"APK is not an upgrade"}
        fun signatures(info:android.content.pm.PackageInfo):List<android.content.pm.Signature>? {
            if(Build.VERSION.SDK_INT>=Build.VERSION_CODES.P)return info.signingInfo?.apkContentsSigners?.toList()
            @Suppress("DEPRECATION")
            return info.signatures?.toList()
        }
        val incomingSignatures=signatures(incoming)
        require(!incomingSignatures.isNullOrEmpty() && incomingSignatures.toSet()==signatures(installed)?.toSet()){ "APK upgrade certificate mismatch" }
        return code
    }
    /** The system page where the reader lets Reze open its installer, or null when already allowed. */
    fun installPermissionIntent():Intent? {
        if(app.packageManager.canRequestPackageInstalls())return null
        return Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,Uri.parse("package:${app.packageName}"))
    }
    fun installPermissionNeeded() { mutable.update{it.copy(status="Allow installs from Reze, then tap Install update again.")} }
    /** Check the download once more and hand it to Android's installer, which asks the reader. */
    suspend fun install(activity:android.app.Activity) {
        val file=readyFile ?: return
        withContext(Dispatchers.IO){
            require(hash(file)==JSONObject(receipt.readText()).getString("sha256")){"Saved installer changed"}
            verifyUpgrade(file,readyRelease)
        }
        val uri=FileProvider.getUriForFile(app,"${app.packageName}.share",file)
        activity.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri,"application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
    }
    fun notifyAvailable() {
        if(mutable.value.version==null)return
        if(Build.VERSION.SDK_INT>=33 && app.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED)return
        val manager=app.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel("updates","App updates",NotificationManager.IMPORTANCE_DEFAULT))
        val intent=PendingIntent.getActivity(app,91,Intent(app,MainActivity::class.java).putExtra("showUpdates",true),PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        manager.notify(91,NotificationCompat.Builder(app,"updates").setSmallIcon(R.drawable.symbol_file).setContentTitle("Reze update").setContentText(mutable.value.status).setContentIntent(intent).setAutoCancel(true).build())
    }
}
